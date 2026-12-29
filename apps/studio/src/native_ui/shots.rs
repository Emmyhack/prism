//! The Shots panel (`docs/QUESTIONS.md`, "Shots panel (#729)"): every shot
//! of the active sequence as a card with its graded frame, for moving from
//! shot to shot while grading, using any shot as the colour reference, and
//! copying a grade from one shot to others.
//!
//! A shot is a video clip on top at its own middle: on a visible track,
//! enabled, not an adjustment layer, and not covered there by a clip on a
//! higher video track. Its picture is the sequence frame at that middle,
//! rendered in the background exactly as export renders it, and kept by
//! what makes the shot's look so an edit renders again only the shots it
//! changes.

use super::effects_ui::{first_sequence, set};
use super::toolkit::Image;
use super::{NativeExportRuntime, PrismStudio, media_tool, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::ClipRef;
use prism_core::ClipId;
use prism_project::{Project, TrackKind, VideoEffect, VideoEffectKind};
use prism_timeline::RationalTime;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::mpsc;

/// How wide a card's picture is kept, in pixels.
const THUMBNAIL_WIDTH: u32 = 320;

/// One shot of the active sequence.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shot {
    /// The clip.
    pub(crate) clip: ClipRef,
    /// The clip's place in the timeline's clip order, as selections count.
    pub(crate) index: i32,
    /// The clip's media name.
    pub(crate) name: String,
    /// Where the clip starts in the sequence.
    pub(crate) start: RationalTime,
    /// The frame its card shows: the first frame at or before its middle.
    pub(crate) middle: RationalTime,
    /// Whether it has colour effects.
    pub(crate) graded: bool,
    /// Names what makes its look, so a changed shot renders again.
    pub(crate) key: String,
}

/// The effects a grade is made of: the Colour panel's sections and LUTs.
pub(crate) fn is_grade(kind: &VideoEffectKind) -> bool {
    kind.name() == "LUT" || super::colour_ui::grade_kind_names().contains(&kind.name())
}

/// The first frame at or before `time`, at `rate` frames a second.
fn frame_floor(time: RationalTime, rate: RationalTime) -> RationalTime {
    prism_timeline::Timecode::new(rate, false)
        .and_then(|numbering| {
            let frame = numbering.frame_at(time);
            RationalTime::new(
                frame.checked_mul(i64::from(rate.timescale()))?,
                u32::try_from(rate.value()).ok()?,
            )
            .ok()
        })
        .unwrap_or(time)
}

/// The shots of `project`'s active sequence, in timeline order.
pub(crate) fn shots(project: &Project, rate: RationalTime) -> Vec<Shot> {
    let Some(sequence) = project.active_sequence() else {
        return Vec::new();
    };
    let shows = |track: &prism_project::Track| track.visible && track.kind == TrackKind::Video;
    let counts = |clip: &prism_project::Clip| {
        project.clip_enabled(clip.id) && !project.is_adjustment_media(clip.media_id)
    };
    let mut found = Vec::new();
    let mut index = -1;
    for (place, track) in sequence.tracks.iter().enumerate() {
        for clip in &track.clips {
            index += 1;
            if !shows(track) || !counts(clip) {
                continue;
            }
            let Ok(end) = clip.timeline_end() else {
                continue;
            };
            let length = end
                .checked_sub(clip.timeline_start)
                .unwrap_or(RationalTime::ZERO);
            let middle = RationalTime::new(length.value(), length.timescale().saturating_mul(2))
                .ok()
                .and_then(|half| clip.timeline_start.checked_add(half).ok())
                .map_or(clip.timeline_start, |middle| frame_floor(middle, rate))
                .max(clip.timeline_start);
            let covered = sequence.tracks[place + 1..]
                .iter()
                .filter(|track| shows(track))
                .flat_map(|track| &track.clips)
                .filter(|other| counts(other))
                .any(|other| {
                    other
                        .timeline_end()
                        .is_ok_and(|end| other.timeline_start <= middle && middle < end)
                });
            if covered {
                continue;
            }
            let effects = project.clip_effects(clip.id);
            let mut hasher = DefaultHasher::new();
            format!(
                "{:?}|{effects:?}|{:?}|{middle:?}",
                clip,
                project.clip_blend_mode(clip.id)
            )
            .hash(&mut hasher);
            let name = project
                .media
                .get(&clip.media_id)
                .and_then(|asset| {
                    std::path::Path::new(&asset.source_path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_default();
            found.push(Shot {
                clip: ClipRef {
                    track_id: track.id,
                    clip_id: clip.id,
                },
                index,
                name,
                start: clip.timeline_start,
                middle,
                graded: effects.iter().any(|effect| is_grade(&effect.kind)),
                key: format!("{:016x}", hasher.finish()),
            });
        }
    }
    found.sort_by_key(|shot| (shot.start, shot.index));
    found
}

/// A finished render: the card's picture and the full frame's file.
type Rendered = Result<(Image, PathBuf), String>;

/// The cards' pictures, rendered one at a time in the background.
#[derive(Default)]
pub(crate) struct ShotPictures {
    /// Each rendered shot's card picture and full frame, by key.
    pictures: BTreeMap<String, (Image, PathBuf)>,
    /// Shots that could not be rendered, by key, with why.
    failed: BTreeMap<String, String>,
    /// The render under way: its key and where its result comes.
    job: Option<(String, mpsc::Receiver<Rendered>)>,
    /// Where full frames are written for this session.
    folder: Option<PathBuf>,
}

impl ShotPictures {
    /// The card picture for `key`, if rendered.
    pub(crate) fn picture(&self, key: &str) -> Option<Image> {
        self.pictures.get(key).map(|(image, _)| image.clone())
    }

    /// Why `key` could not be rendered, if it could not.
    pub(crate) fn failure(&self, key: &str) -> Option<&str> {
        self.failed.get(key).map(String::as_str)
    }

    /// Whether a render is under way.
    pub(crate) const fn busy(&self) -> bool {
        self.job.is_some()
    }
}

/// Reads the PNG at `path` as a picture, `width` pixels across at most.
fn load_picture(path: &std::path::Path, width: Option<u32>) -> Result<Image, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    let decoded = match width {
        Some(width) if decoded.width() > width => {
            let height = (u64::from(decoded.height()) * u64::from(width)
                / u64::from(decoded.width().max(1)))
            .max(1);
            decoded.thumbnail(width, u32::try_from(height).unwrap_or(1))
        }
        _ => decoded,
    };
    let rgba = decoded.to_rgba8();
    Ok(Image::from_rgba(rgba.as_raw(), rgba.width(), rgba.height()))
}

impl NativeExportRuntime {
    /// The active sequence's shots.
    pub(crate) fn current_shots(&self) -> Vec<Shot> {
        let rate = self.frame_rate();
        self.project
            .borrow()
            .as_ref()
            .map(|project| shots(project, rate))
            .unwrap_or_default()
    }

    /// Takes a finished render, then starts the next shot still without a
    /// picture. Returns whether a render is under way.
    pub(crate) fn poll_shot_pictures(&self, shots: &[Shot]) -> bool {
        let mut pictures = self.shot_pictures.borrow_mut();
        if let Some((key, receiver)) = &pictures.job {
            match receiver.try_recv() {
                Ok(result) => {
                    let key = key.clone();
                    pictures.job = None;
                    match result {
                        Ok(done) => {
                            pictures.pictures.insert(key, done);
                        }
                        Err(why) => {
                            pictures.failed.insert(key, why);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let key = key.clone();
                    pictures.job = None;
                    pictures.failed.insert(key, "the render stopped".to_owned());
                }
            }
        }
        let Some(shot) = shots.iter().find(|shot| {
            !pictures.pictures.contains_key(&shot.key) && !pictures.failed.contains_key(&shot.key)
        }) else {
            return false;
        };
        let Some(project) = self.project.borrow().clone() else {
            return false;
        };
        let Ok(sequence_id) = first_sequence(&project) else {
            return false;
        };
        let folder = pictures
            .folder
            .get_or_insert_with(|| {
                std::env::temp_dir().join(format!("prism-shots-{}", std::process::id()))
            })
            .clone();
        let (sender, receiver) = mpsc::channel();
        let (time, rate, key) = (shot.middle, self.frame_rate(), shot.key.clone());
        pictures.job = Some((key.clone(), receiver));
        drop(pictures);
        std::thread::spawn(move || {
            let render = || -> Rendered {
                std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
                let output = folder.join(format!("{key}.png"));
                if !output.is_file() {
                    prism_export::BasicMp4Exporter::new(
                        media_tool("ffmpeg"),
                        media_tool("ffprobe"),
                    )
                    .export_sequence_frame(&project, sequence_id, time, rate, &output)
                    .map_err(|error| error.to_string())?;
                }
                Ok((load_picture(&output, Some(THUMBNAIL_WIDTH))?, output))
            };
            let _ = sender.send(render());
        });
        true
    }

    /// Forgets every card picture so they render again.
    pub(crate) fn refresh_shot_pictures(&self) {
        let mut pictures = self.shot_pictures.borrow_mut();
        if let Some(folder) = pictures.folder.take() {
            let _ = std::fs::remove_dir_all(folder);
        }
        pictures.pictures.clear();
        pictures.failed.clear();
        pictures.job = None;
    }

    /// The full rendered frame of the shot named by `key`, for the
    /// reference.
    pub(crate) fn shot_frame(&self, key: &str) -> Option<Image> {
        let path = self.shot_pictures.borrow().pictures.get(key)?.1.clone();
        load_picture(&path, None).ok()
    }

    /// `shots.go.<index>`, `shots.copy_grade.<index>` and
    /// `shots.paste_grade.<index>`, `<index>` naming the shot's clip.
    pub(super) fn shots_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let rest = command
            .strip_prefix("shots.")
            .ok_or("Unknown shot action")?;
        if rest == "refresh" {
            self.refresh_shot_pictures();
            return Ok(());
        }
        let (action, index) = rest.split_once('.').ok_or("Unknown shot action")?;
        let index: i32 = index.parse().map_err(|_| "Unknown shot")?;
        let shot = self
            .current_shots()
            .into_iter()
            .find(|shot| shot.index == index)
            .ok_or("That shot is no longer in the sequence")?;
        match action {
            "go" => {
                self.select_clip(ui, shot.index);
                self.seek_time(ui, shot.middle);
                Ok(())
            }
            "copy_grade" => {
                self.copy_grade(ui, &shot);
                Ok(())
            }
            "paste_grade" => self.paste_grade(ui, &shot),
            _ => Err("Unknown shot action".to_owned()),
        }
    }

    fn copy_grade(&self, ui: &PrismStudio, shot: &Shot) {
        let grade: Vec<VideoEffect> = self
            .project
            .borrow()
            .as_ref()
            .map(|project| {
                project
                    .clip_effects(shot.clip.clip_id)
                    .iter()
                    .filter(|effect| is_grade(&effect.kind))
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        let count = grade.len();
        *self.copied_grade.borrow_mut() = Some(grade);
        ui.set_feedback(
            if count == 0 {
                format!(
                    "Copied {}'s grade: none, so pasting removes grades",
                    shot.name
                )
            } else {
                format!("Copied {}'s grade ({count} colour effects)", shot.name)
            }
            .into(),
        );
    }

    /// Whether a grade has been copied.
    pub(crate) fn has_copied_grade(&self) -> bool {
        self.copied_grade.borrow().is_some()
    }

    /// Gives `shot`, or every selected shot when it is selected, the copied
    /// grade in place of its own, keeping its other effects: one step.
    fn paste_grade(&self, ui: &PrismStudio, shot: &Shot) -> Result<(), String> {
        let grade = self
            .copied_grade
            .borrow()
            .clone()
            .ok_or("Copy a shot's grade first")?;
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let selected: BTreeSet<ClipId> = selection::selected_ids(project, ui);
            let targets: Vec<ClipRef> = if selected.contains(&shot.clip.clip_id) {
                shots(project, self.frame_rate())
                    .into_iter()
                    .filter(|other| selected.contains(&other.clip.clip_id))
                    .map(|other| other.clip)
                    .collect()
            } else {
                vec![shot.clip]
            };
            targets
                .into_iter()
                .map(|clip| {
                    let mut effects: Vec<VideoEffect> = project
                        .clip_effects(clip.clip_id)
                        .iter()
                        .filter(|effect| !is_grade(&effect.kind))
                        .copied()
                        .collect();
                    effects.extend(grade.iter().copied());
                    set(sequence_id, clip, effects)
                })
                .collect::<Vec<_>>()
        };
        let count = commands.len();
        self.commit_commands(ui, commands, "Paste grade")?;
        self.update_inspector(ui);
        ui.set_feedback(
            if count == 1 {
                "Pasted the grade onto 1 shot".to_owned()
            } else {
                format!("Pasted the grade onto {count} shots")
            }
            .into(),
        );
        Ok(())
    }
}
