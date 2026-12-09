//! Mask tracking (`docs/QUESTIONS.md`, "Masks", step 4). The selected
//! clip's mask follows what is under its centre, forward from the playhead.
//! The clip is decoded in the background in the mask's own picture space
//! (cropped, fitted, grey, [`TRACK_WIDTH`] pixels wide). Prism's block-matching
//! point tracker follows the centre frame by frame, and the movement becomes
//! linear keyframes on the mask's position, saved as one undoable edit.
//!
//! Tracking moves the mask; it does not turn or resize it.

use super::effects_ui::first_sequence;
use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_commands::{ClipRef, Command};
use prism_effects::{GrayFrame, track_point};
use prism_project::{AnimatedProperty, KeyframeInterpolation, VideoEffectKind};
use prism_timeline::RationalTime;
use std::io::Read as _;
use std::process::{Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Width of the pictures the tracker compares.
const TRACK_WIDTH: usize = 480;

/// Half the side of the square the tracker matches, in tracking pixels.
const PATCH_RADIUS: usize = 12;

/// How far the centre may move between frames, in tracking pixels.
const SEARCH_RADIUS: usize = 24;

/// The tracker's least similarity (1 is identical) to accept a match.
const LEAST_CONFIDENCE: f32 = 0.8;

/// Most a match may disagree with the match back, in tracking pixels.
const MOST_DISAGREEMENT: f32 = 2.0;

/// How far a thinned-out keyframe may be from the line between its
/// neighbours, in tracking pixels.
const THIN_TOLERANCE: f64 = 0.5;

/// Where a tracked centre went: its offset from the first frame on each
/// frame, in picture fractions, and whether the tracker lost it before the
/// frames ran out.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Tracked {
    pub(super) offsets: Vec<(f64, f64)>,
    pub(super) lost: bool,
}

/// Follows the point at picture fractions `start` through `frames` of
/// `width` by `height` grey pixels; the first frame is where it starts.
/// Stops early when `cancel` is set. `progress` hears each frame done.
pub(super) fn follow(
    frames: impl IntoIterator<Item = Vec<u8>>,
    (width, height): (usize, usize),
    start: (f64, f64),
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> Tracked {
    #[allow(clippy::cast_precision_loss)]
    let size = (width as f64, height as f64);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let first = (
        (start.0 * size.0).round().max(0.0) as usize,
        (start.1 * size.1).round().max(0.0) as usize,
    );
    let mut tracked = Tracked::default();
    let mut previous: Option<Vec<u8>> = None;
    let mut at = first;
    for (index, frame) in frames.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Some(reference) = previous.as_deref() {
            let matched = GrayFrame::new(width, height, reference)
                .and_then(|reference| {
                    let current = GrayFrame::new(width, height, &frame)?;
                    track_point(reference, current, at.0, at.1, PATCH_RADIUS, SEARCH_RADIUS)
                })
                .ok()
                .filter(|matched| {
                    matched.confidence >= LEAST_CONFIDENCE
                        && matched.forward_backward_error <= MOST_DISAGREEMENT
                });
            let Some(matched) = matched else {
                tracked.lost = true;
                break;
            };
            at = (matched.x, matched.y);
        }
        #[allow(clippy::cast_precision_loss)]
        tracked.offsets.push((
            (at.0 as f64 - first.0 as f64) / size.0,
            (at.1 as f64 - first.1 as f64) / size.1,
        ));
        previous = Some(frame);
        progress(index + 1);
    }
    tracked
}

/// The frames to keep keyframes on: the first, the last, and each one the
/// line between its kept neighbours misses by more than `tolerance`.
#[must_use]
pub(super) fn thin(offsets: &[(f64, f64)], tolerance: f64) -> Vec<usize> {
    let Some(last) = offsets.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut kept = vec![0];
    for index in 1..last {
        let from = offsets[kept[kept.len() - 1]];
        let (here, next) = (offsets[index], offsets[index + 1]);
        let gap = index - kept[kept.len() - 1];
        // Where the line from the last kept frame to the next frame passes
        // at this frame.
        #[allow(clippy::cast_precision_loss)]
        let share = gap as f64 / (gap + 1) as f64;
        let on_line = (
            from.0 + (next.0 - from.0) * share,
            from.1 + (next.1 - from.1) * share,
        );
        if (here.0 - on_line.0).hypot(here.1 - on_line.1) > tolerance {
            kept.push(index);
        }
    }
    if last > 0 {
        kept.push(last);
    }
    kept
}

/// The keyframes that move `kind` (as it is on the first frame) by
/// `offset`: each setting the position lives in, and its moved value.
#[must_use]
pub(super) fn moved_settings(kind: &VideoEffectKind, offset: (f64, f64)) -> Vec<(u8, f32)> {
    #[allow(clippy::cast_possible_truncation)]
    let shift = |value: f32, by: f64, low: f32, high: f32| {
        ((f64::from(value) + by) as f32).clamp(low, high)
    };
    match *kind {
        VideoEffectKind::Mask {
            center_x, center_y, ..
        } => vec![
            (0, shift(center_x, offset.0, 0.0, 1.0)),
            (1, shift(center_y, offset.1, 0.0, 1.0)),
        ],
        VideoEffectKind::PathMask { points, count, .. } => points
            .iter()
            .take(usize::from(count))
            .zip(0_u8..)
            .flat_map(|(point, index)| {
                let first = 3 + index * 6;
                [
                    (first, shift(point.x, offset.0, -1.0, 2.0)),
                    (first + 1, shift(point.y, offset.1, -1.0, 2.0)),
                ]
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The point tracking starts from: the mask's centre (for a path mask, the
/// middle of its points), in picture fractions.
#[must_use]
pub(super) fn mask_centre(kind: &VideoEffectKind) -> Option<(f64, f64)> {
    match *kind {
        VideoEffectKind::Mask {
            center_x, center_y, ..
        } => Some((f64::from(center_x), f64::from(center_y))),
        VideoEffectKind::PathMask { points, count, .. } => {
            let used = &points[..usize::from(count).min(points.len())];
            #[allow(clippy::cast_precision_loss)]
            let count = used.len() as f64;
            (count > 0.0).then(|| {
                let (x, y) = used.iter().fold((0.0, 0.0), |(x, y), point| {
                    (x + f64::from(point.x), y + f64::from(point.y))
                });
                (x / count, y / count)
            })
        }
        _ => None,
    }
}

/// Which way tracking runs from the playhead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    /// To the clip's last frame.
    Forward,
    /// To the clip's first frame.
    Backward,
}

/// Frames decoded at a time when tracking backward: each run is decoded
/// forward and then read back to front, so memory stays small however long
/// the clip is.
const BACKWARD_CHUNK: usize = 60;

/// What the tracking thread reports.
enum Report {
    /// Frames tracked so far.
    Progress(usize),
    Done(Result<Tracked, String>),
}

/// A tracking run in progress.
pub(super) struct MaskTracking {
    receiver: Receiver<Report>,
    cancel: Arc<AtomicBool>,
    clip: ClipRef,
    effect: usize,
    /// The mask as it is where tracking starts.
    kind: VideoEffectKind,
    /// The clip-local time of each frame to track, in tracking order.
    times: Vec<RationalTime>,
    direction: Direction,
    done: usize,
}

/// One decode for tracking: the file, where and how long, and the picture.
#[derive(Clone)]
struct Decode {
    path: std::path::PathBuf,
    start_seconds: f64,
    frames: usize,
    frame_rate: RationalTime,
    /// Crop left, top, right and bottom, as fractions of the source.
    crop: [f32; 4],
    size: (usize, usize),
}

impl Decode {
    /// The decoded frames, read as they arrive; the decoder is stopped
    /// when the reader stops.
    fn frames(&self) -> Result<impl Iterator<Item = Vec<u8>>, String> {
        let [left, top, right, bottom] = self.crop;
        let filter = format!(
            "fps={}/{},crop=iw*(1-{left:.6}-{right:.6}):ih*(1-{top:.6}-{bottom:.6}):iw*{left:.6}:ih*{top:.6},\
             scale={}:{}:flags=area,format=gray",
            self.frame_rate.value(),
            self.frame_rate.timescale(),
            self.size.0,
            self.size.1,
        );
        let mut child = Process::new(media_tool("ffmpeg"))
            .args(["-nostdin", "-v", "error", "-ss"])
            .arg(format!("{:.6}", self.start_seconds))
            .arg("-i")
            .arg(&self.path)
            .args(["-an", "-sn", "-dn", "-vf", &filter])
            .args(["-frames:v", &self.frames.to_string()])
            .args(["-f", "rawvideo", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("could not start ffmpeg: {error}"))?;
        let mut output = child.stdout.take().ok_or("ffmpeg gave no output")?;
        let bytes = self.size.0 * self.size.1;
        let mut child = Some(child);
        Ok(std::iter::from_fn(move || {
            let mut frame = vec![0; bytes];
            if output.read_exact(&mut frame).is_ok() {
                Some(frame)
            } else {
                if let Some(mut child) = child.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                None
            }
        }))
    }
}

impl Decode {
    /// The frames from last to first. They are decoded [`BACKWARD_CHUNK`]
    /// at a time from the end, each run read back to front; a run that
    /// cannot be decoded ends the frames there.
    #[allow(clippy::cast_precision_loss)]
    fn backward_frames(&self) -> impl Iterator<Item = Vec<u8>> + '_ {
        // Frame counts and rate values are far below 2^52.
        let frame_seconds =
            f64::from(self.frame_rate.timescale()) / self.frame_rate.value().max(1) as f64;
        let mut end = self.frames;
        let mut run: Vec<Vec<u8>> = Vec::new();
        std::iter::from_fn(move || {
            if run.is_empty() && end > 0 {
                let start = end.saturating_sub(BACKWARD_CHUNK);
                let piece = Decode {
                    path: self.path.clone(),
                    start_seconds: self.start_seconds + start as f64 * frame_seconds,
                    frames: end - start,
                    frame_rate: self.frame_rate,
                    crop: self.crop,
                    size: self.size,
                };
                run = piece.frames().map(Iterator::collect).unwrap_or_default();
                // A short run means the decode failed; stop after it.
                end = if run.len() == end - start { start } else { 0 };
            }
            run.pop()
        })
    }
}

/// Each frame's clip-local time from `first` to `last`, `frame` apart.
fn frame_times(first: RationalTime, last: RationalTime, frame: RationalTime) -> Vec<RationalTime> {
    let mut times = vec![first];
    while let Some(next) = times
        .last()
        .and_then(|time| time.checked_add(frame).ok())
        .filter(|next| *next <= last)
    {
        times.push(next);
    }
    times
}

fn run(
    decode: &Decode,
    direction: Direction,
    start: (f64, f64),
    cancel: &AtomicBool,
    sender: &Sender<Report>,
) {
    let progress = |done| {
        let _ = sender.send(Report::Progress(done));
    };
    let result = match direction {
        Direction::Forward => decode
            .frames()
            .map(|frames| follow(frames, decode.size, start, cancel, progress)),
        Direction::Backward => Ok(follow(
            decode.backward_frames(),
            decode.size,
            start,
            cancel,
            progress,
        )),
    };
    let _ = sender.send(Report::Done(result));
}

impl NativeExportRuntime {
    /// Starts tracking the selected clip's mask from the playhead in
    /// `direction`.
    pub(super) fn start_mask_tracking(
        &self,
        ui: &PrismStudio,
        direction: Direction,
    ) -> Result<(), String> {
        if self.mask_tracking.borrow().is_some() {
            return Err("A mask is already being tracked".to_owned());
        }
        let target = self
            .mask_target(ui)
            .ok_or("Select a clip with a mask, with the playhead on it")?;
        let start = mask_centre(&target.kind).ok_or("Only masks can be tracked")?;
        let (decode, times) = self.tracking_plan(&target, direction)?;
        let (sender, receiver) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        std::thread::spawn(move || run(&decode, direction, start, &stop, &sender));
        *self.mask_tracking.borrow_mut() = Some(MaskTracking {
            receiver,
            cancel,
            clip: target.clip,
            effect: target.effect,
            kind: target.kind,
            times,
            direction,
            done: 0,
        });
        ui.set_feedback("Tracking the mask…".into());
        Ok(())
    }

    /// What to decode to track `target` in `direction`, and the clip-local
    /// time of each frame in tracking order.
    fn tracking_plan(
        &self,
        target: &super::program_mask::MaskTarget,
        direction: Direction,
    ) -> Result<(Decode, Vec<RationalTime>), String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let sequence_id = first_sequence(project)?;
        let clip = project.sequences[&sequence_id]
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|clip| clip.id == target.clip.clip_id)
            .ok_or("The clip is no longer in the sequence")?;
        if clip.speed != prism_project::NORMAL_SPEED
            || project.clip_time_remap(clip.id).is_some()
            || project.clip_hold(clip.id).is_some()
        {
            return Err(
                "Tracking needs a clip at normal speed, without a hold or time remapping"
                    .to_owned(),
            );
        }
        let asset = project
            .media
            .get(&clip.media_id)
            .ok_or("The clip's media is missing")?;
        let path = self.program_media_path(project, asset);
        if super::nest_ui::is_nest_path(&path.to_string_lossy()) {
            return Err(
                "The nested sequence is still rendering; track it when it shows".to_owned(),
            );
        }
        let frame = self.frame_duration();
        let here = self
            .playhead
            .get()
            .checked_sub(clip.timeline_start)
            .map_err(|error| error.to_string())?;
        let (first, times) = match direction {
            Direction::Forward => {
                let last = clip
                    .source_duration
                    .checked_sub(frame)
                    .map_err(|error| error.to_string())?;
                (here, frame_times(here, last, frame))
            }
            Direction::Backward => {
                let mut times = frame_times(RationalTime::ZERO, here, frame);
                times.reverse();
                (RationalTime::ZERO, times)
            }
        };
        if times.len() < 2 {
            return Err(match direction {
                Direction::Forward => "Move the playhead before the clip's last frame to track",
                Direction::Backward => "Move the playhead after the clip's first frame to track",
            }
            .to_owned());
        }
        let (picture_width, picture_height) = target.map.picture();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss
        )]
        let height = ((TRACK_WIDTH as f64 * picture_height / picture_width / 2.0).round() as usize
            * 2)
        .max(2 * PATCH_RADIUS + 2);
        let transform = clip.transform;
        let decode = Decode {
            path,
            start_seconds: clip
                .source_start
                .checked_add(first)
                .map_err(|error| error.to_string())?
                .as_seconds_f64(),
            frames: times.len(),
            frame_rate: self.frame_rate(),
            crop: [
                transform.crop_left,
                transform.crop_top,
                transform.crop_right,
                transform.crop_bottom,
            ],
            size: (TRACK_WIDTH, height),
        };
        Ok((decode, times))
    }

    /// Stops tracking; what was tracked so far is kept.
    pub(super) fn stop_mask_tracking(&self) {
        if let Some(tracking) = self.mask_tracking.borrow().as_ref() {
            tracking.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// How far tracking has got, 0 to 1, while it runs.
    pub(super) fn mask_tracking_progress(&self) -> Option<f32> {
        self.mask_tracking.borrow().as_ref().map(|tracking| {
            #[allow(clippy::cast_precision_loss)]
            let share = tracking.done as f32 / tracking.times.len().max(1) as f32;
            share.clamp(0.0, 1.0)
        })
    }

    /// Collects tracking progress and, when it finishes, saves the
    /// keyframes; called from the poll loop.
    pub(super) fn poll_mask_tracking(&self, ui: &PrismStudio) {
        let finished = {
            let mut state = self.mask_tracking.borrow_mut();
            let Some(tracking) = state.as_mut() else {
                return;
            };
            let mut finished = None;
            while let Ok(report) = tracking.receiver.try_recv() {
                match report {
                    Report::Progress(done) => tracking.done = done,
                    Report::Done(result) => finished = Some(result),
                }
            }
            match finished {
                Some(result) => state.take().map(|tracking| (tracking, result)),
                None => None,
            }
        };
        let Some((tracking, result)) = finished else {
            return;
        };
        let outcome = result.and_then(|tracked| self.save_tracking(ui, &tracking, &tracked));
        ui.set_feedback(
            match outcome {
                Ok(message) => message,
                Err(error) => format!("Mask tracking failed: {error}"),
            }
            .into(),
        );
    }

    /// Saves `tracked` as keyframes on the mask `tracking` follows; what
    /// to tell the user.
    fn save_tracking(
        &self,
        ui: &PrismStudio,
        tracking: &MaskTracking,
        tracked: &Tracked,
    ) -> Result<String, String> {
        let frames = tracked.offsets.len();
        if frames < 2 {
            return Err("the subject could not be followed past the first frame".to_owned());
        }
        let effect = u8::try_from(tracking.effect).map_err(|_| "unknown effect")?;
        let times = &tracking.times[..frames.min(tracking.times.len())];
        let (first, last) = (times[0], times[times.len() - 1]);
        let (earliest, latest) = (first.min(last), first.max(last));
        let settings: Vec<u8> = moved_settings(&tracking.kind, (0.0, 0.0))
            .into_iter()
            .map(|(setting, _)| setting)
            .collect();
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            // Keyframes already in the tracked stretch are replaced.
            let mut commands: Vec<Command> = project
                .clip_keyframes(tracking.clip.clip_id)
                .iter()
                .filter(|keyframe| {
                    matches!(keyframe.property, AnimatedProperty::Effect { effect: at, setting }
                        if at == effect && settings.contains(&setting))
                        && keyframe.time >= earliest
                        && keyframe.time <= latest
                })
                .map(|keyframe| Command::DeleteClipKeyframe {
                    sequence_id,
                    track_id: tracking.clip.track_id,
                    clip_id: tracking.clip.clip_id,
                    property: keyframe.property,
                    time: keyframe.time,
                })
                .collect();
            #[allow(clippy::cast_precision_loss)]
            let tolerance = THIN_TOLERANCE / TRACK_WIDTH as f64;
            for index in thin(&tracked.offsets, tolerance) {
                for (setting, value) in moved_settings(&tracking.kind, tracked.offsets[index]) {
                    commands.push(Command::SetClipKeyframe {
                        sequence_id,
                        track_id: tracking.clip.track_id,
                        clip_id: tracking.clip.clip_id,
                        property: AnimatedProperty::Effect { effect, setting },
                        time: times[index],
                        value,
                        interpolation: KeyframeInterpolation::Linear,
                    });
                }
            }
            commands
        };
        self.commit_commands(ui, commands, "Track mask")?;
        self.update_inspector(ui);
        self.seek_time(ui, self.playhead.get());
        let seconds = latest
            .checked_sub(earliest)
            .map_or(0.0, RationalTime::as_seconds_f64);
        let end = match tracking.direction {
            Direction::Forward => "end",
            Direction::Backward => "start",
        };
        Ok(if tracked.lost {
            format!("Mask tracked for {seconds:.1} s, then the subject was lost")
        } else if frames < tracking.times.len() {
            format!("Mask tracked for {seconds:.1} s, then tracking stopped")
        } else {
            format!("Mask tracked to the {end} of the clip ({seconds:.1} s)")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Tracked, follow, mask_centre, moved_settings, thin};
    use prism_project::{DEFAULT_PATH_POINTS, VideoEffectKind};
    use std::sync::atomic::AtomicBool;

    /// A grey frame with a textured bright square whose top-left corner is
    /// at (`x`, `y`).
    fn frame(width: usize, height: usize, x: usize, y: usize) -> Vec<u8> {
        let mut pixels = vec![40; width * height];
        for row in y..y + 20 {
            for column in x..x + 20 {
                // A pattern inside the square, so it matches in one place.
                let shade = 150 + ((row - y) * 7 + (column - x) * 3) % 100;
                pixels[row * width + column] = u8::try_from(shade).unwrap_or(255);
            }
        }
        pixels
    }

    #[test]
    fn a_moving_square_is_followed() {
        let (width, height) = (160, 120);
        // The square moves 3 right and 2 down each frame.
        let frames: Vec<Vec<u8>> = (0..10)
            .map(|step| frame(width, height, 40 + step * 3, 30 + step * 2))
            .collect();
        let start = (50.0 / 160.0, 40.0 / 120.0);
        let mut seen = 0;
        let tracked = follow(
            frames,
            (width, height),
            start,
            &AtomicBool::new(false),
            |done| {
                seen = done;
            },
        );
        assert!(!tracked.lost);
        assert_eq!((tracked.offsets.len(), seen), (10, 10));
        let (x, y) = tracked.offsets[9];
        assert!((x - 27.0 / 160.0).abs() < 1e-9 && (y - 18.0 / 120.0).abs() < 1e-9);
    }

    #[test]
    fn tracking_stops_where_the_subject_is_lost() {
        let (width, height) = (160, 120);
        let mut frames: Vec<Vec<u8>> = (0..3)
            .map(|step| frame(width, height, 40 + step, 30))
            .collect();
        // The square vanishes.
        frames.push(vec![40; width * height]);
        let start = (50.0 / 160.0, 40.0 / 120.0);
        let tracked = follow(
            frames,
            (width, height),
            start,
            &AtomicBool::new(false),
            |_| {},
        );
        assert!(tracked.lost);
        assert_eq!(tracked.offsets.len(), 3);
        let cancelled = follow(
            vec![frame(width, height, 40, 30); 5],
            (width, height),
            start,
            &AtomicBool::new(true),
            |_| {},
        );
        assert_eq!(cancelled, Tracked::default());
    }

    /// A real decode: a test pattern moving right 60 pixels a second over
    /// black is followed, through `FFmpeg`, at the tracker's resolution.
    #[test]
    fn a_decoded_clip_is_followed() -> Result<(), Box<dyn std::error::Error>> {
        let Some(ffmpeg) = std::env::var_os("PRISM_FFMPEG") else {
            return Ok(());
        };
        let folder = std::env::temp_dir().join(format!("prism-track-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let video = folder.join("moving.mp4");
        let status = std::process::Command::new(ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=black:s=320x240:r=30:d=3",
            ])
            .args(["-f", "lavfi", "-i", "testsrc2=s=48x48:r=30:d=3"])
            .args([
                "-filter_complex",
                // The pattern's first frame, held, so only its place changes.
                "[1]trim=end_frame=1,loop=loop=-1:size=1[still];\
                 [0][still]overlay=x='60+t*60':y=96:shortest=1",
            ])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-qp", "0"])
            .arg(&video)
            .status()?;
        assert!(status.success());
        let decode = super::Decode {
            path: video,
            start_seconds: 0.0,
            frames: 31,
            frame_rate: prism_timeline::RationalTime::from_integer(30),
            crop: [0.0; 4],
            size: (super::TRACK_WIDTH, 360),
        };
        // The pattern's centre starts at (84, 120) of 320 x 240.
        let tracked = follow(
            decode.frames()?,
            decode.size,
            (84.0 / 320.0, 120.0 / 240.0),
            &AtomicBool::new(false),
            |_| {},
        );
        // Backward from the last frame, over more than one decoded run.
        let whole = super::Decode {
            frames: 90,
            ..decode.clone()
        };
        let backward: Vec<Vec<u8>> = whole.backward_frames().collect();
        // At frame 89 the centre is at 84 + 89 * 2 = 262.
        let back = follow(
            backward.clone(),
            whole.size,
            (262.0 / 320.0, 120.0 / 240.0),
            &AtomicBool::new(false),
            |_| {},
        );
        let forward: Vec<Vec<u8>> = whole.frames()?.collect();
        std::fs::remove_dir_all(&folder)?;
        assert!(!tracked.lost, "the pattern stays in view");
        assert_eq!(tracked.offsets.len(), 31);
        // One second later it is 60 pixels (0.1875 picture) to the right.
        let (x, y) = tracked.offsets[30];
        assert!((x - 0.1875).abs() < 0.01, "moved {x}");
        assert!(y.abs() < 0.01, "stayed level {y}");
        assert_eq!(backward.len(), 90);
        assert!(
            backward.iter().rev().eq(forward.iter()),
            "the backward frames are the forward frames reversed"
        );
        assert!(!back.lost, "the pattern stays in view going back");
        assert_eq!(back.offsets.len(), 90);
        // Back at the first frame it is 178 pixels to the left.
        let (x, y) = back.offsets[89];
        assert!((x + 178.0 / 320.0).abs() < 0.01, "moved {x}");
        assert!(y.abs() < 0.01, "stayed level {y}");
        Ok(())
    }

    #[test]
    fn straight_runs_keep_only_their_ends() {
        let line: Vec<(f64, f64)> = (0..10).map(|step| (f64::from(step) * 0.01, 0.0)).collect();
        assert_eq!(thin(&line, 0.001), vec![0, 9]);
        // A turn at frame 5 is kept.
        let turn: Vec<(f64, f64)> = (0..10)
            .map(|step| {
                let step = f64::from(step);
                (step.min(5.0) * 0.01, (step - 5.0).max(0.0) * 0.01)
            })
            .collect();
        assert_eq!(thin(&turn, 0.001), vec![0, 5, 9]);
        assert_eq!(thin(&[(0.0, 0.0)], 0.001), vec![0]);
        assert!(thin(&[], 0.001).is_empty());
    }

    #[test]
    fn both_kinds_of_mask_move_by_their_position() {
        let mask = VideoEffectKind::Mask {
            center_x: 0.5,
            center_y: 0.5,
            width: 0.5,
            height: 0.5,
            roundness: 1.0,
            feather: 0.1,
            invert: 0.0,
        };
        assert_eq!(mask_centre(&mask), Some((0.5, 0.5)));
        assert_eq!(moved_settings(&mask, (0.1, 0.6)), vec![(0, 0.6), (1, 1.0)]);
        let path = VideoEffectKind::path_mask(&DEFAULT_PATH_POINTS, 0.02, 0.0, 0.0).unwrap_or(mask);
        let centre = mask_centre(&path).unwrap_or_default();
        assert!((centre.0 - 0.5).abs() < 1e-6 && (centre.1 - 0.5).abs() < 1e-6);
        let moved = moved_settings(&path, (0.1, 0.0));
        assert_eq!(moved.len(), 8);
        assert_eq!(moved[0].0, 3);
        assert!((moved[0].1 - 0.85).abs() < 1e-6);
        assert_eq!(moved[7].0, 3 + 3 * 6 + 1);
    }
}
