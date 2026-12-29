//! File › Project Manager (`docs/QUESTIONS.md`, "Project Manager"): a
//! copy of the open project with the media, proxies and LUTs it uses, in
//! one folder that can be moved, archived or handed on. The open project is
//! never changed.
//!
//! "Collect and copy" copies whole files, each checked against the original
//! by SHA-256. "Trim to used ranges" keeps only the part of each file the
//! timeline uses plus handles, re-encoded to the chosen codec (`ProRes` 422
//! HQ unless another is picked; 24-bit sound for sound) so it starts on the
//! exact frame, with the original's timecode moved on to match (#723);
//! clips are moved to match. Media
//! whose timing depends on the whole file (multicam angles, time remaps,
//! frame holds, stabilisation, source markers), stills, and media trimming
//! would hardly shorten are copied whole. Missing files are reported and
//! stay pointing where they were.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_core::{LutId, MediaAssetId};
use prism_media::{
    FfprobeInspector, StreamKind, TrimCodec, TrimRequest, copy_file_verified, shifted_timecode,
    trim_media,
};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// Trimming that keeps more than this share of a file copies it whole.
const WORTH_TRIMMING: f64 = 0.9;

/// What the Project Manager dialog asks.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ManagerOptions {
    /// Trim to used ranges instead of copying whole files.
    pub(super) trim: bool,
    /// Seconds kept before and after each used range when trimming.
    pub(super) handles: f64,
    /// Leave out media no clip or multicam angle uses.
    pub(super) exclude_unused: bool,
    /// Copy proxies too.
    pub(super) include_proxies: bool,
    /// The folder the collected project's folder goes in.
    pub(super) destination: Option<PathBuf>,
    /// The codec trimmed pictures are written in.
    pub(super) codec: TrimCodec,
}

impl Default for ManagerOptions {
    fn default() -> Self {
        Self {
            trim: false,
            handles: 1.0,
            exclude_unused: true,
            include_proxies: false,
            destination: None,
            codec: TrimCodec::default(),
        }
    }
}

/// What probing a media file found.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct MediaFacts {
    /// Whether it has a picture.
    pub(super) video: bool,
    /// Its frame rate, when it has a picture.
    pub(super) rate: Option<RationalTime>,
    /// Its length.
    pub(super) length: RationalTime,
    /// The timecode of its first frame, when it records one.
    pub(super) timecode: Option<String>,
}

/// How one media file is brought over.
#[derive(Clone, Debug, PartialEq)]
enum Action {
    /// Copied whole; `why` says why when trimming was asked for.
    Copy { why: Option<String> },
    /// Only `start` to `start + duration` is kept.
    Trim {
        start: RationalTime,
        duration: RationalTime,
        video: bool,
        /// The copy's first timecode: the original's moved on by `start`.
        timecode: Option<String>,
    },
}

#[derive(Clone, Debug)]
struct PlanItem {
    media: MediaAssetId,
    source: PathBuf,
    action: Action,
    /// Where it goes, under the collected folder.
    target: PathBuf,
    /// Its proxy and where that goes, when proxies are copied.
    proxy: Option<(PathBuf, PathBuf)>,
}

/// Everything a collection will do.
#[derive(Clone, Debug, Default)]
struct Plan {
    items: Vec<PlanItem>,
    luts: Vec<(LutId, PathBuf, PathBuf)>,
    missing: Vec<String>,
    unused: Vec<MediaAssetId>,
}

/// The first `name` not in `taken` (`name (2).ext`, `name (3).ext`…).
fn unique(folder: &str, name: &str, taken: &mut BTreeSet<String>) -> PathBuf {
    let (stem, extension) = name
        .rsplit_once('.')
        .map_or((name, String::new()), |(stem, extension)| {
            (stem, format!(".{extension}"))
        });
    let mut candidate = name.to_owned();
    let mut number = 2;
    while !taken.insert(candidate.to_lowercase()) {
        candidate = format!("{stem} ({number}){extension}");
        number += 1;
    }
    Path::new(folder).join(candidate)
}

/// `time` rounded down to a whole frame at `rate` frames a second.
fn frame_floor(time: RationalTime, rate: RationalTime) -> Option<RationalTime> {
    let frames = (i128::from(time.value()) * i128::from(rate.value()))
        .div_euclid(i128::from(time.timescale()) * i128::from(rate.timescale()));
    let value = i64::try_from(frames * i128::from(rate.timescale())).ok()?;
    RationalTime::new(value, u32::try_from(rate.value()).ok()?).ok()
}

fn seconds(value: f64) -> RationalTime {
    #[allow(clippy::cast_possible_truncation)]
    let millis = (value.max(0.0) * 1000.0).round() as i64;
    RationalTime::new(millis, 1000).unwrap_or(RationalTime::ZERO)
}

/// Why `media` must be copied whole even when trimming, if it must.
fn whole_reason(project: &Project, media: MediaAssetId) -> Option<&'static str> {
    if project
        .multicam_sources()
        .any(|source| source.angles.iter().any(|angle| angle.media_id == media))
    {
        return Some("a multicam angle");
    }
    if project.stabilisation_analysis(media).is_some() {
        return Some("stabilised");
    }
    if project
        .source_markers()
        .iter()
        .any(|marker| marker.media_id == media)
    {
        return Some("has source markers");
    }
    let clips = project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .filter(|clip| clip.media_id == media);
    for clip in clips {
        if project.clip_time_remap(clip.id).is_some() {
            return Some("time remapped");
        }
        if project.clip_hold(clip.id).is_some() {
            return Some("has a frame hold");
        }
    }
    None
}

/// The source range each media's clips use, widened by `handles` and by
/// the longest transition touching each clip.
fn used_ranges(
    project: &Project,
    handles: RationalTime,
) -> BTreeMap<MediaAssetId, (RationalTime, RationalTime)> {
    let mut ranges: BTreeMap<MediaAssetId, (RationalTime, RationalTime)> = BTreeMap::new();
    for sequence in project.sequences.values() {
        for clip in sequence.tracks.iter().flat_map(|track| &track.clips) {
            let pad = sequence
                .transitions
                .iter()
                .filter(|transition| {
                    transition.outgoing_clip == clip.id || transition.incoming_clip == clip.id
                })
                .map(|transition| transition.duration)
                .fold(handles, RationalTime::max);
            let start = clip
                .source_start
                .checked_sub(pad)
                .unwrap_or(clip.source_start);
            let end = clip
                .source_start
                .checked_add(clip.source_duration)
                .and_then(|end| end.checked_add(pad))
                .unwrap_or(clip.source_start);
            let range = ranges.entry(clip.media_id).or_insert((start, end));
            range.0 = range.0.min(start);
            range.1 = range.1.max(end);
        }
    }
    ranges
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "media".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Works out what collecting `project` will do; `probe` inspects a file.
fn plan(
    project: &Project,
    options: &ManagerOptions,
    probe: &mut dyn FnMut(&Path) -> Option<MediaFacts>,
) -> Plan {
    let mut plan = Plan::default();
    let ranges = used_ranges(project, seconds(options.handles));
    let mut taken = BTreeSet::new();
    let mut proxies_taken = BTreeSet::new();
    for asset in project.media.values() {
        if asset.is_nested_sequence() {
            continue;
        }
        if options.exclude_unused && !project.media_referenced(asset.id) {
            plan.unused.push(asset.id);
            continue;
        }
        let source = PathBuf::from(&asset.source_path);
        if !source.is_file() {
            plan.missing.push(asset.source_path.clone());
            continue;
        }
        let name = file_name(&source);
        let mut action = Action::Copy { why: None };
        if options.trim {
            let facts = probe(&source);
            let why = if prism_media::is_still_image(&source) {
                Some("a still picture".to_owned())
            } else if let Some(reason) = whole_reason(project, asset.id) {
                Some(reason.to_owned())
            } else if facts.is_none() {
                Some("its length could not be read".to_owned())
            } else {
                None
            };
            action = match (why, facts, ranges.get(&asset.id)) {
                (Some(why), _, _) => Action::Copy { why: Some(why) },
                (None, Some(facts), Some((start, end))) => {
                    let mut start = (*start).max(RationalTime::ZERO);
                    if let Some(rate) = facts.rate.filter(|rate| rate.is_positive()) {
                        start = frame_floor(start, rate).unwrap_or(start);
                    }
                    let end = (*end).min(facts.length);
                    let kept = end.checked_sub(start).unwrap_or(facts.length);
                    if kept.as_seconds_f64() >= facts.length.as_seconds_f64() * WORTH_TRIMMING {
                        Action::Copy {
                            why: Some("it uses most of the file".to_owned()),
                        }
                    } else {
                        Action::Trim {
                            start,
                            duration: kept,
                            video: facts.video,
                            timecode: facts.timecode.as_deref().zip(facts.rate).and_then(
                                |(timecode, rate)| shifted_timecode(timecode, rate, start),
                            ),
                        }
                    }
                }
                _ => Action::Copy {
                    why: Some("no clip uses it".to_owned()),
                },
            };
        }
        let target_name = match &action {
            Action::Trim { video, .. } => {
                let stem = source
                    .file_stem()
                    .map_or_else(|| "media".into(), |stem| stem.to_string_lossy());
                let extension = if *video { "mov" } else { "wav" };
                format!("{stem}.{extension}")
            }
            Action::Copy { .. } => name,
        };
        let target = unique("Media", &target_name, &mut taken);
        let proxy = asset
            .proxy_path
            .as_ref()
            .map(PathBuf::from)
            .filter(|proxy| {
                options.include_proxies && proxy.is_file() && matches!(action, Action::Copy { .. })
            })
            .map(|proxy| {
                let target = unique("Proxies", &file_name(&proxy), &mut proxies_taken);
                (proxy, target)
            });
        plan.items.push(PlanItem {
            media: asset.id,
            source,
            action,
            target,
            proxy,
        });
    }
    let mut luts_taken = BTreeSet::new();
    for (id, path) in project.luts() {
        let source = PathBuf::from(path);
        if source.is_file() {
            let target = unique("LUTs", &file_name(&source), &mut luts_taken);
            plan.luts.push((*id, source, target));
        } else {
            plan.missing.push(path.clone());
        }
    }
    plan
}

/// The collected project: `project` with unused media left out and every
/// copied file's new place, clips on trimmed media moved to match.
fn collected_project(project: &Project, plan: &Plan, folder: &Path) -> Result<Project, String> {
    let mut collected = project.clone();
    for media in &plan.unused {
        collected.remove_unused_media(*media);
    }
    for item in &plan.items {
        if let Action::Trim { start, .. } = &item.action {
            for clip in collected
                .sequences
                .values_mut()
                .flat_map(|sequence| sequence.tracks.iter_mut())
                .flat_map(|track| track.clips.iter_mut())
                .filter(|clip| clip.media_id == item.media)
            {
                clip.source_start = clip
                    .source_start
                    .checked_sub(*start)
                    .map_err(|error| error.to_string())?;
            }
        }
        let Some(asset) = collected.media.get_mut(&item.media) else {
            continue;
        };
        asset.source_path = folder.join(&item.target).display().to_string();
        if let Some((_, target)) = &item.proxy {
            asset.proxy_path = Some(folder.join(target).display().to_string());
        } else {
            asset.proxy_path = None;
            asset.proxy_source_fingerprint = None;
        }
    }
    for (id, _, target) in &plan.luts {
        collected.set_lut_path(*id, folder.join(target).display().to_string());
    }
    collected.validate().map_err(|error| error.to_string())?;
    Ok(collected)
}

fn report(project: &Project, plan: &Plan, folder: &Path, lines: &[String]) -> String {
    let mut text = format!(
        "Prism Project Manager report\nProject: {}\nCollected into: {}\n\nFiles:\n",
        project.name,
        folder.display()
    );
    for line in lines {
        let _ = writeln!(text, "{line}");
    }
    if !plan.missing.is_empty() {
        text.push_str("\nMissing (the collected project still points at these):\n");
        for path in &plan.missing {
            let _ = writeln!(text, "MISSING  {path}");
        }
    }
    if !plan.unused.is_empty() {
        let _ = writeln!(
            text,
            "\nLeft out {} unused media item(s).",
            plan.unused.len()
        );
    }
    text
}

/// A Project Manager run in progress.
pub(super) struct ManagerJob {
    receiver: mpsc::Receiver<ManagerMessage>,
    cancelled: Arc<AtomicBool>,
}

enum ManagerMessage {
    Progress(String),
    Done(Result<(PathBuf, String), String>),
}

/// Copies files for one collection, counting and reporting as it goes.
struct Run<'a> {
    folder: &'a Path,
    cancelled: &'a AtomicBool,
    progress: &'a dyn Fn(String),
    done: usize,
    total: usize,
    lines: Vec<String>,
}

impl Run<'_> {
    fn step(&mut self, label: &str, source: &Path) {
        self.done += 1;
        (self.progress)(format!(
            "Project Manager: {label} {} of {} ({})…",
            self.done,
            self.total,
            file_name(source)
        ));
    }

    /// Copies `source` to `target` (under the folder) with a check; `counted`
    /// says whether it is one of the counted steps (a proxy is not).
    fn copy(&mut self, source: &Path, target: &Path, counted: bool) -> Result<(), String> {
        if counted {
            self.step("copying", source);
        }
        let hash = copy_file_verified(
            source,
            &self.folder.join(target),
            self.cancelled,
            &mut |_| {},
        )
        .map_err(|error| error.to_string())?;
        self.lines
            .push(format!("COPIED   {hash}  {}", target.display()));
        Ok(())
    }
}

/// The report's line for a trimmed copy: where it came from and, for a
/// picture, its codec and first timecode.
fn trimmed_line(item: &PlanItem, codec: TrimCodec, action: &Action) -> String {
    let Action::Trim {
        start,
        duration,
        video,
        timecode,
    } = action
    else {
        return String::new();
    };
    let mut line = format!(
        "TRIMMED  {}  from {:.3} s for {:.3} s of {}",
        item.target.display(),
        start.as_seconds_f64(),
        duration.as_seconds_f64(),
        item.source.display()
    );
    if *video {
        let _ = write!(line, "  ({}", codec.label());
        if let Some(timecode) = timecode {
            let _ = write!(line, ", timecode {timecode}");
        }
        line.push(')');
    }
    line
}

/// Runs `plan` into `folder` and saves the collected project there.
fn collect(
    project: &Project,
    options: &ManagerOptions,
    folder: &Path,
    cancelled: &AtomicBool,
    progress: &dyn Fn(String),
) -> Result<(PathBuf, String), String> {
    let inspector = FfprobeInspector::new(media_tool("ffprobe"));
    let plan = plan(project, options, &mut |path| {
        let metadata = inspector.inspect(path).ok()?;
        let video = metadata
            .streams
            .iter()
            .find_map(|stream| match &stream.kind {
                StreamKind::Video(video) => Some(video),
                _ => None,
            });
        Some(MediaFacts {
            video: video.is_some(),
            rate: video.and_then(|video| video.average_frame_rate.or(video.nominal_frame_rate)),
            length: metadata.duration?,
            timecode: video
                .and_then(|video| video.timecode.clone())
                .or_else(|| metadata.tags.get("timecode").cloned()),
        })
    });
    for sub in ["Media", "Proxies", "LUTs"] {
        std::fs::create_dir_all(folder.join(sub)).map_err(|error| error.to_string())?;
    }
    let ffmpeg = media_tool("ffmpeg");
    let mut run = Run {
        folder,
        cancelled,
        progress,
        done: 0,
        total: plan.items.len() + plan.luts.len(),
        lines: Vec::new(),
    };
    for item in &plan.items {
        match &item.action {
            Action::Copy { why } => {
                run.copy(&item.source, &item.target, true)?;
                if let Some(why) = why
                    && let Some(line) = run.lines.last_mut()
                {
                    let _ = write!(line, "  (whole: {why})");
                }
            }
            Action::Trim {
                start,
                duration,
                video,
                timecode,
            } => {
                run.step("trimming", &item.source);
                trim_media(
                    &ffmpeg,
                    &TrimRequest {
                        source: item.source.clone(),
                        start: *start,
                        duration: *duration,
                        output: folder.join(&item.target),
                        video: *video,
                        codec: options.codec,
                        timecode: timecode.clone(),
                    },
                    cancelled,
                )
                .map_err(|error| error.to_string())?;
                run.lines
                    .push(trimmed_line(item, options.codec, &item.action));
            }
        }
        if let Some((proxy, target)) = &item.proxy {
            run.copy(proxy, target, false)?;
        }
    }
    for (_, source, target) in &plan.luts {
        run.copy(source, target, true)?;
    }
    let lines = run.lines;
    let collected = collected_project(project, &plan, folder)?;
    let path = folder.join(format!("{}.prism", project.name));
    prism_persistence::save_atomic(&collected, &path).map_err(|error| error.to_string())?;
    std::fs::write(
        folder.join("Project Manager report.txt"),
        report(project, &plan, folder, &lines),
    )
    .map_err(|error| error.to_string())?;
    let mut summary = format!(
        "Collected {} into {} ({} file(s))",
        project.name,
        folder.display(),
        lines.len()
    );
    if !plan.missing.is_empty() {
        let _ = write!(
            summary,
            "; {} missing file(s) listed in the report",
            plan.missing.len()
        );
    }
    Ok((path, summary))
}

/// The folder a collection of `name` goes in, inside `destination`.
fn collected_folder(destination: &Path, name: &str) -> PathBuf {
    let safe: String = name
        .chars()
        .map(|character| {
            if matches!(character, '/' | '\\' | ':') {
                '-'
            } else {
                character
            }
        })
        .collect();
    destination.join(format!("{safe} (Collected)"))
}

impl NativeExportRuntime {
    /// `project.manager` opens the dialog, `project.manager_start` runs it,
    /// `project.manager_cancel` stops a run or closes the dialog.
    pub(super) fn project_manager_command(
        &self,
        command: &str,
        ui: &PrismStudio,
    ) -> Result<(), String> {
        match command {
            "project.manager" => {
                if self.project.borrow().is_none() {
                    return Err("Open a project first".to_owned());
                }
                let mut options = self.manager_options.borrow_mut();
                if options.is_none() {
                    *options = Some(ManagerOptions {
                        destination: self
                            .project_path
                            .borrow()
                            .as_deref()
                            .and_then(Path::parent)
                            .map(Path::to_path_buf),
                        ..ManagerOptions::default()
                    });
                }
                self.manager_open.set(true);
                Ok(())
            }
            "project.manager_cancel" => {
                if let Some(job) = self.manager_job.borrow_mut().take() {
                    job.cancelled.store(true, Ordering::Release);
                    ui.set_feedback("Cancelled Project Manager".into());
                }
                self.manager_open.set(false);
                Ok(())
            }
            "project.manager_start" => {
                let options = self.manager_options.borrow().clone().unwrap_or_default();
                self.start_project_manager(ui, &options)
            }
            _ => Err(format!("Unknown command {command}")),
        }
    }

    /// Collects the open project as `options` say, in the background.
    pub(super) fn start_project_manager(
        &self,
        ui: &PrismStudio,
        options: &ManagerOptions,
    ) -> Result<(), String> {
        if self.manager_job.borrow().is_some() {
            return Err("Project Manager is already running".to_owned());
        }
        let project = self
            .project
            .borrow()
            .clone()
            .ok_or("Open a project first")?;
        let destination = options
            .destination
            .clone()
            .ok_or("Choose where the collected project goes")?;
        let folder = collected_folder(&destination, &project.name);
        if folder.exists() {
            return Err(format!(
                "{} already exists; choose another folder",
                folder.display()
            ));
        }
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let options = options.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |text: String| {
                let _ = progress_sender.send(ManagerMessage::Progress(text));
            };
            let result = collect(&project, &options, &folder, &worker_cancelled, &progress);
            if result.is_err() {
                // Leave nothing half made behind.
                let _ = std::fs::remove_dir_all(&folder);
            }
            let _ = sender.send(ManagerMessage::Done(result));
        });
        *self.manager_job.borrow_mut() = Some(ManagerJob {
            receiver,
            cancelled,
        });
        self.manager_open.set(false);
        ui.set_feedback("Project Manager: collecting…".into());
        Ok(())
    }

    /// Reports progress and the outcome; called from the poll loop.
    pub(super) fn poll_project_manager(&self, ui: &PrismStudio) {
        let mut finished = None;
        if let Some(job) = self.manager_job.borrow().as_ref() {
            loop {
                match job.receiver.try_recv() {
                    Ok(ManagerMessage::Progress(text)) => ui.set_feedback(text.into()),
                    Ok(ManagerMessage::Done(result)) => {
                        finished = Some(result);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        finished = Some(Err("Project Manager stopped".to_owned()));
                        break;
                    }
                }
            }
        }
        let Some(result) = finished else { return };
        let cancelled = self
            .manager_job
            .borrow_mut()
            .take()
            .is_some_and(|job| job.cancelled.load(Ordering::Acquire));
        if cancelled {
            return;
        }
        match result {
            Ok((path, summary)) => {
                *self.manager_last.borrow_mut() = Some(path);
                ui.set_feedback(summary.into());
            }
            Err(error) => ui.set_feedback(format!("Project Manager failed: {error}").into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Action, FfprobeInspector, ManagerOptions, MediaFacts, StreamKind, TrimCodec,
        collected_folder, collected_project, frame_floor, plan, unique,
    };
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Clip, MediaAsset, Project, Sequence, Track};
    use prism_timeline::RationalTime;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn time(value: i64, scale: u32) -> RationalTime {
        RationalTime::new(value, scale).unwrap_or(RationalTime::ZERO)
    }

    #[test]
    fn names_never_collide_and_frames_round_down() {
        let mut taken = BTreeSet::new();
        assert_eq!(
            unique("Media", "a.mov", &mut taken),
            Path::new("Media/a.mov")
        );
        assert_eq!(
            unique("Media", "A.mov", &mut taken),
            Path::new("Media/A (2).mov")
        );
        assert_eq!(
            unique("Media", "a.mov", &mut taken),
            Path::new("Media/a (3).mov")
        );
        let ntsc = time(30_000, 1001);
        // 1.5 s is frame 44.955…, so frame 44 at 44 × 1001/30000 s.
        assert_eq!(frame_floor(time(3, 2), ntsc), Some(time(44 * 1001, 30_000)));
        assert_eq!(
            frame_floor(time(2, 1), RationalTime::from_integer(25)),
            Some(RationalTime::from_integer(2))
        );
        assert_eq!(
            collected_folder(Path::new("/x"), "A/B"),
            Path::new("/x/A-B (Collected)")
        );
    }

    fn asset(id: MediaAssetId, path: &Path) -> MediaAsset {
        MediaAsset {
            id,
            source_path: path.display().to_string(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn trimming_keeps_the_used_range_with_handles_and_moves_clips() -> TestResult {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let folder =
            std::env::temp_dir().join(format!("prism-manager-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let long = folder.join("long.mov");
        let short = folder.join("short.mov");
        let unused = folder.join("unused.wav");
        for file in [&long, &short, &unused] {
            std::fs::write(file, b"x")?;
        }
        let mut project = Project::new("Trip");
        let (a, b, c, gone) = (
            MediaAssetId::new(),
            MediaAssetId::new(),
            MediaAssetId::new(),
            MediaAssetId::new(),
        );
        project.media.insert(a, asset(a, &long));
        project.media.insert(b, asset(b, &short));
        project.media.insert(c, asset(c, &unused));
        project
            .media
            .insert(gone, asset(gone, &folder.join("gone.mov")));
        let clip = |media, at: i64, start: i64, length: i64| Clip {
            id: ClipId::new(),
            media_id: media,
            timeline_start: RationalTime::from_integer(at),
            source_start: RationalTime::from_integer(start),
            source_duration: RationalTime::from_integer(length),
            transform: prism_project::ClipTransform::default(),
            speed: prism_project::NORMAL_SPEED,
        };
        let track = Track {
            id: TrackId::new(),
            kind: prism_project::TrackKind::Video,
            clips: vec![
                clip(a, 0, 100, 10),
                clip(a, 20, 200, 5),
                clip(b, 40, 0, 9),
                clip(gone, 60, 0, 1),
            ],
            locked: false,
            visible: true,
            muted: false,
        };
        let sequence = Sequence {
            id: SequenceId::new(),
            name: "Edit".into(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![track],
        };
        project.sequences.insert(sequence.id, sequence);
        let options = ManagerOptions {
            trim: true,
            ..ManagerOptions::default()
        };
        let mut probe = |path: &Path| {
            Some(MediaFacts {
                video: true,
                rate: Some(RationalTime::from_integer(25)),
                length: RationalTime::from_integer(if path == long { 600 } else { 10 }),
                timecode: Some("10:00:00:00".to_owned()),
            })
        };
        let planned = plan(&project, &options, &mut probe);
        assert_eq!(planned.unused, [c]);
        assert_eq!(
            planned.missing,
            [folder.join("gone.mov").display().to_string()]
        );
        let long_item = planned
            .items
            .iter()
            .find(|item| item.media == a)
            .ok_or("long")?;
        assert_eq!(
            long_item.action,
            Action::Trim {
                start: RationalTime::from_integer(99),
                duration: RationalTime::from_integer(107),
                video: true,
                timecode: Some("10:01:39:00".to_owned()),
            }
        );
        let short_item = planned
            .items
            .iter()
            .find(|item| item.media == b)
            .ok_or("short")?;
        assert_eq!(
            short_item.action,
            Action::Copy {
                why: Some("it uses most of the file".into())
            }
        );
        let target = PathBuf::from("/collected");
        let collected = collected_project(&project, &planned, &target)?;
        assert!(!collected.media.contains_key(&c));
        assert_eq!(
            collected.media[&a].source_path,
            target.join("Media/long.mov").display().to_string()
        );
        let starts: Vec<RationalTime> = collected
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .filter(|clip| clip.media_id == a)
            .map(|clip| clip.source_start)
            .collect();
        assert_eq!(
            starts,
            [
                RationalTime::from_integer(1),
                RationalTime::from_integer(101)
            ]
        );
        assert_eq!(
            collected.media[&gone].source_path,
            folder.join("gone.mov").display().to_string(),
            "missing media keeps its old place"
        );
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
    fn mean_difference(
        a: &prism_media::DecodedVideoFrame,
        b: &prism_media::DecodedVideoFrame,
    ) -> f64 {
        let (mut sum, mut count) = (0.0_f64, 0.0_f64);
        for y in 0..90 {
            for x in 0..160 {
                if let (Ok(Some(p)), Ok(Some(q))) = (a.pixel(x, y), b.pixel(x, y)) {
                    for channel in 0..3 {
                        sum += (f64::from(p[channel]) - f64::from(q[channel])).abs();
                        count += 1.0;
                    }
                }
            }
        }
        sum / count.max(1.0)
    }

    /// Real media: a trimmed copy starts on the right frame, a sound file is
    /// trimmed too, whole copies match, and the collected project opens.
    #[test]
    #[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
    #[allow(clippy::too_many_lines)]
    fn a_collected_project_plays_the_same_frames() -> TestResult {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let folder = std::env::temp_dir().join(format!(
            "prism-manager-media-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&folder)?;
        let movie = folder.join("count.mov");
        let sound = folder.join("tone.wav");
        let ffmpeg = super::media_tool("ffmpeg");
        let made = std::process::Command::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x90:r=30000/1001:d=20",
            ])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=f=330:d=20",
                "-shortest",
                "-c:v",
                "mpeg4",
                "-q:v",
                "2",
                "-c:a",
                "aac",
                "-timecode",
                "01:00:00;00",
            ])
            .arg(&movie)
            .status()?
            .success()
            && std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=f=440:d=20"])
                .arg(&sound)
                .status()?
                .success();
        if !made {
            return Err("could not make the media".into());
        }
        let mut project = Project::new("Collect Me");
        let (video_id, sound_id) = (MediaAssetId::new(), MediaAssetId::new());
        project.media.insert(video_id, asset(video_id, &movie));
        project.media.insert(sound_id, asset(sound_id, &sound));
        let clip = |media, at: i64, start: RationalTime, length: i64| Clip {
            id: ClipId::new(),
            media_id: media,
            timeline_start: RationalTime::from_integer(at),
            source_start: start,
            source_duration: RationalTime::from_integer(length),
            transform: prism_project::ClipTransform::default(),
            speed: prism_project::NORMAL_SPEED,
        };
        // 10.01 s is not on a frame: the trim starts on the frame before.
        let start = time(1001, 100);
        let track = |kind, clips| Track {
            id: TrackId::new(),
            kind,
            clips,
            locked: false,
            visible: true,
            muted: false,
        };
        let sequence = Sequence {
            id: SequenceId::new(),
            name: "Edit".into(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![
                track(
                    prism_project::TrackKind::Video,
                    vec![clip(video_id, 0, start, 2)],
                ),
                track(
                    prism_project::TrackKind::Audio,
                    vec![clip(sound_id, 0, RationalTime::from_integer(5), 1)],
                ),
            ],
        };
        project.sequences.insert(sequence.id, sequence);
        let never = std::sync::atomic::AtomicBool::new(false);
        let out = folder.join("out");
        std::fs::create_dir_all(&out)?;
        let options = ManagerOptions {
            trim: true,
            destination: Some(out.clone()),
            ..ManagerOptions::default()
        };
        let target = collected_folder(&out, &project.name);
        std::fs::create_dir_all(&target)?;
        let (path, summary) = super::collect(&project, &options, &target, &never, &|_| {})?;
        assert!(summary.starts_with("Collected Collect Me"), "{summary}");
        let collected = prism_persistence::load(&path)?;
        let copy = &collected.media[&video_id];
        assert_eq!(
            copy.source_path,
            target.join("Media/count.mov").display().to_string()
        );
        let new_start = collected
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .find(|clip| clip.media_id == video_id)
            .ok_or("no clip")?
            .source_start;
        let decoder = prism_media::FfmpegReferenceDecoder::new(&ffmpeg);
        let original = decoder.decode_video_frame_rgba(&movie, 0, start, 160, 90)?;
        let trimmed =
            decoder.decode_video_frame_rgba(Path::new(&copy.source_path), 0, new_start, 160, 90)?;
        let next = decoder.decode_video_frame_rgba(
            Path::new(&copy.source_path),
            0,
            new_start.checked_add(time(2002, 30_000))?,
            160,
            90,
        )?;
        let same = mean_difference(&original, &trimmed);
        let later = mean_difference(&original, &next);
        assert!(
            same < 4.0 && same * 3.0 < later,
            "same {same}, two frames later {later}"
        );
        let length = |path: &str| -> Result<f64, Box<dyn std::error::Error>> {
            Ok(super::super::source_length(Path::new(path))?
                .ok_or("no length")?
                .as_seconds_f64())
        };
        // Handles of 1 s each side: 9.0x s to 13.01 s, and 4 s to 7 s.
        assert!((length(&copy.source_path)? - 4.0).abs() < 0.1);
        let tone = &collected.media[&sound_id];
        assert!(tone.source_path.ends_with("Media/tone.wav"));
        assert!((length(&tone.source_path)? - 3.0).abs() < 0.05);
        assert!(target.join("Project Manager report.txt").is_file());

        // The copy's timecode starts where it was cut (#723): 9.009 s, 270
        // frames, after the original's 01:00:00;00.
        let probe = |path: &str, codec: &str| -> Result<(), Box<dyn std::error::Error>> {
            let metadata =
                FfprobeInspector::new(super::media_tool("ffprobe")).inspect(Path::new(path))?;
            let (stream, video) = metadata
                .streams
                .iter()
                .find_map(|stream| match &stream.kind {
                    StreamKind::Video(video) => Some((stream, video)),
                    _ => None,
                })
                .ok_or("no picture")?;
            let timecode = video
                .timecode
                .clone()
                .or_else(|| metadata.tags.get("timecode").cloned());
            assert_eq!(timecode.as_deref(), Some("01:00:09;00"));
            assert_eq!(stream.codec.as_deref(), Some(codec));
            Ok(())
        };
        probe(&copy.source_path, "prores")?;
        let smaller = folder.join("h264");
        std::fs::create_dir_all(&smaller)?;
        let (path, _) = super::collect(
            &project,
            &ManagerOptions {
                codec: TrimCodec::H264,
                ..options.clone()
            },
            &smaller,
            &never,
            &|_| {},
        )?;
        probe(
            &prism_persistence::load(&path)?.media[&video_id].source_path,
            "h264",
        )?;

        // Collect and copy: whole files, byte for byte.
        let whole = folder.join("whole");
        std::fs::create_dir_all(&whole)?;
        let (path, _) = super::collect(
            &project,
            &ManagerOptions::default(),
            &whole,
            &never,
            &|_| {},
        )?;
        let collected = prism_persistence::load(&path)?;
        assert_eq!(
            std::fs::read(&collected.media[&video_id].source_path)?,
            std::fs::read(&movie)?
        );
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}
