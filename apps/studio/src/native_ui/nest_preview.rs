//! The Program monitor's picture of nested sequences (`docs/QUESTIONS.md`,
//! "Nested sequences", step 4). A nest is drawn from a render of its
//! sequence, made in the background with the same sequence export and kept in
//! the project's cache folder. The render is named after a fingerprint of
//! everything that shapes the sequence's picture and sound, so an edit inside
//! the nested sequence (or a sequence it nests) makes a new one.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_core::SequenceId;
use prism_export::{BasicMp4Exporter, CaptionExport, SequenceMp4ExportRequest};
use prism_project::{MediaAsset, Project};
use prism_timeline::RationalTime;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

/// Video bitrate of a preview render: plenty for a monitor.
const PREVIEW_VIDEO_KBPS: u32 = 20_000;

/// A render's outcome, sent from its worker thread.
type RenderResult = Result<(), String>;

/// Nested-sequence renders for the Program monitor.
#[derive(Default)]
pub(super) struct NestPreviews {
    /// Fingerprints by project revision and sequence, so a frame request
    /// does not hash the sequence again.
    fingerprints: BTreeMap<(u64, SequenceId), u64>,
    /// Finished renders by sequence fingerprint.
    ready: BTreeMap<u64, PathBuf>,
    /// The render in progress, with its fingerprint and file.
    pending: Option<(u64, PathBuf, Receiver<RenderResult>)>,
    /// The last render that failed, by fingerprint, with why.
    failed: Option<(u64, String)>,
}

/// Everything that shapes `sequence_id`'s render, and that of every
/// sequence it nests, as one string to hash.
fn describe(project: &Project, sequence_id: SequenceId, out: &mut String) {
    let Some(sequence) = project.sequences.get(&sequence_id) else {
        return;
    };
    let _ = write!(
        out,
        "{sequence:?}{:?}{:?}{:?}{}",
        project.sequence_canvas(sequence_id),
        project.sequence_frame_rate(sequence_id),
        project.captions(sequence_id),
        project.master_gain(sequence_id),
    );
    for track in &sequence.tracks {
        let _ = write!(out, "{:?}", project.track_audio(track.id));
        for clip in &track.clips {
            let _ = write!(
                out,
                "{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
                project.clip_keyframes(clip.id),
                project.clip_effects(clip.id),
                project.clip_hold(clip.id),
                project.clip_time_remap(clip.id),
                project.clip_blend_mode(clip.id),
                project.clip_audio_type(clip.id),
                project.clip_audio_effects(clip.id),
                project.clip_fades(clip.id),
            );
            if let Some(asset) = project.media.get(&clip.media_id) {
                out.push_str(&asset.source_path);
                if let Some(inner) = asset.nested_sequence() {
                    describe(project, inner, out);
                }
            }
        }
    }
}

fn fingerprint(project: &Project, sequence_id: SequenceId) -> u64 {
    let mut description = String::new();
    describe(project, sequence_id, &mut description);
    let mut hasher = DefaultHasher::new();
    description.hash(&mut hasher);
    hasher.finish()
}

impl NativeExportRuntime {
    /// The file the Program monitor decodes for `asset`: its proxy or
    /// source, or for a nest its finished render. A nest without one yet
    /// keeps its nest path, which the monitor reports, and starts rendering.
    pub(super) fn program_media_path(&self, project: &Project, asset: &MediaAsset) -> PathBuf {
        if let Some(inner) = asset.nested_sequence() {
            if let Some(path) = self.nest_preview(project, inner) {
                return path;
            }
            return PathBuf::from(&asset.source_path);
        }
        let proxy_is_available = self.proxy_is_available(asset);
        PathBuf::from(if self.use_proxy.get() && proxy_is_available {
            asset.proxy_path.as_deref().unwrap_or(&asset.source_path)
        } else {
            &asset.source_path
        })
    }

    /// The finished render of `inner`, starting one when there is none and
    /// nothing else is rendering.
    fn nest_preview(&self, project: &Project, inner: SequenceId) -> Option<PathBuf> {
        let mut previews = self.nest_previews.borrow_mut();
        let revision = project.revision();
        previews.fingerprints.retain(|(at, _), _| *at == revision);
        let key = *previews
            .fingerprints
            .entry((project.revision(), inner))
            .or_insert_with(|| fingerprint(project, inner));
        if let Some(path) = previews.ready.get(&key) {
            return Some(path.clone());
        }
        let output = self
            .cache_root()?
            .join("nests")
            .join(format!("{}-{key:016x}.mp4", inner.as_uuid()));
        if output.is_file() {
            previews.ready.insert(key, output.clone());
            return Some(output);
        }
        let busy = previews.pending.is_some();
        let failed = previews.failed.as_ref().is_some_and(|(at, _)| *at == key);
        if !busy && !failed {
            previews.pending = Some((key, output.clone(), render(project, inner, output)));
        }
        None
    }

    /// `project` with each nest pointing at its finished render, for
    /// playback audio; nests still rendering play silent until then.
    pub(super) fn with_nest_renders<'a>(&self, project: &'a Project) -> Cow<'a, Project> {
        let nests: Vec<_> = project
            .media
            .values()
            .filter_map(|asset| Some((asset.id, asset.nested_sequence()?)))
            .collect();
        if nests.is_empty() {
            return Cow::Borrowed(project);
        }
        let mut resolved = project.clone();
        for (id, inner) in nests {
            if let (Some(path), Some(asset)) = (
                self.nest_preview(project, inner),
                resolved.media.get_mut(&id),
            ) {
                asset.source_path = path.to_string_lossy().into_owned();
            }
        }
        Cow::Owned(resolved)
    }

    /// What the Program monitor says over a nest it cannot draw yet.
    pub(super) fn nest_preview_status(&self) -> String {
        let previews = self.nest_previews.borrow();
        if previews.pending.is_some() {
            "Rendering the nested sequence for preview…".to_owned()
        } else if let Some((_, reason)) = &previews.failed {
            format!("Nested sequence preview failed: {reason}")
        } else {
            super::nest_ui::PROGRAM_STATUS.to_owned()
        }
    }

    /// Collects a finished render and redraws the Program monitor; called
    /// from the poll loop.
    pub(super) fn poll_nest_preview(&self, ui: &PrismStudio) {
        let finished = {
            let mut previews = self.nest_previews.borrow_mut();
            let Some(result) = previews
                .pending
                .as_ref()
                .and_then(|(_, _, receiver)| receiver.try_recv().ok())
            else {
                return;
            };
            let Some((key, output, _)) = previews.pending.take() else {
                return;
            };
            match result {
                Ok(()) => {
                    previews.ready.insert(key, output);
                }
                Err(reason) => previews.failed = Some((key, reason)),
            }
            true
        };
        if !finished {
            return;
        }
        if self.playing.get() {
            let project = self.project.borrow().clone();
            if let Some(project) = project {
                self.refresh_playback_mix(ui, &project);
            }
        } else {
            self.seek_time(ui, self.playhead.get());
        }
    }
}

/// Renders `inner` to `output` on a worker thread, at the sequence's own
/// frame size and frame rate.
fn render(project: &Project, inner: SequenceId, output: PathBuf) -> Receiver<RenderResult> {
    let (sender, receiver) = channel();
    let project = project.clone();
    std::thread::spawn(move || {
        let result = (|| {
            let canvas = project
                .sequence_canvas(inner)
                .ok_or("the nested sequence has no frame size")?;
            let frame_rate = project
                .sequence_frame_rate(inner)
                .unwrap_or_else(|| RationalTime::new(30, 1).unwrap_or(RationalTime::ZERO));
            if let Some(folder) = output.parent() {
                std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
            }
            BasicMp4Exporter::new(media_tool("ffmpeg"), media_tool("ffprobe"))
                .export_sequence_with_captions(
                    &project,
                    inner,
                    &SequenceMp4ExportRequest {
                        width: canvas.width,
                        height: canvas.height,
                        frame_rate,
                        video_bitrate_kbps: PREVIEW_VIDEO_KBPS,
                        audio_bitrate_kbps: 192,
                        output,
                    },
                    CaptionExport::default(),
                    None,
                    |_| {},
                )
                .map(|_| ())
                .map_err(|error| error.to_string())
        })();
        let _ = sender.send(result);
    });
    receiver
}
