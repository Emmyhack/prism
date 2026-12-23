//! Mask tracking (`docs/QUESTIONS.md`, "Masks", step 4). The selected
//! clip's mask follows what is under its centre, forward from the playhead.
//! The clip is decoded in the background in the mask's own picture space
//! (cropped, fitted, grey, [`TRACK_WIDTH`] pixels wide). Prism's block-matching
//! point tracker follows the centre frame by frame, and the movement becomes
//! linear keyframes on the mask's position, saved as one undoable edit.
//!
//! With Scale & Rotation (step 9) two points either side of the centre are
//! followed instead: their midpoint moves the mask, their spread scales it
//! and the turn of the line between them turns it. With Perspective, the
//! plane under the mask is followed instead (`super::planar_tracking`).

use super::effects_ui::first_sequence;
use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_commands::{ClipRef, Command};
use prism_effects::{GrayFrame, track_point};
use prism_project::{AnimatedProperty, KeyframeInterpolation, VideoEffectKind};
use prism_timeline::RationalTime;
use std::io::Read as _;
use std::process::{Command as Process, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Width of the pictures the tracker compares.
const TRACK_WIDTH: usize = 480;

/// Half the side of the square the tracker matches, in tracking pixels.
pub(super) const PATCH_RADIUS: usize = 12;

/// How far the centre may move between frames, in tracking pixels.
const SEARCH_RADIUS: usize = 24;

/// The tracker's least similarity (1 is identical) to accept a match.
const LEAST_CONFIDENCE: f32 = 0.8;

/// Most a match may disagree with the match back, in tracking pixels.
const MOST_DISAGREEMENT: f32 = 2.0;

/// A point is matched against the frame where it was last anchored, so
/// movement of under a pixel a frame adds up instead of rounding away. It
/// is anchored again once it has moved this far, in tracking pixels...
const ANCHOR_DISTANCE: usize = 6;

/// ...or after this many frames, before its patch changes too much.
const ANCHOR_FRAMES: usize = 10;

/// How far a thinned-out keyframe may be from the line between its
/// neighbours, in tracking pixels.
const THIN_TOLERANCE: f64 = 0.5;

/// How the tracked subject has moved since the first frame: the offset of
/// its centre in picture fractions, how many times larger it is, and how
/// far it has turned, in radians clockwise on screen. A tracked plane also
/// carries the perspective transform from the first frame, in picture
/// fractions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Motion {
    pub(super) offset: (f64, f64),
    pub(super) scale: f64,
    pub(super) angle: f64,
    pub(super) plane: Option<[f64; 9]>,
}

impl Motion {
    /// No movement.
    pub(super) const STILL: Self = Self {
        offset: (0.0, 0.0),
        scale: 1.0,
        angle: 0.0,
        plane: None,
    };
}

/// What tracking follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrackMode {
    /// The mask's centre: it moves only.
    Position,
    /// Two points either side of the centre: it also scales and turns.
    ScaleRotation,
    /// The plane under the mask, from many points: it takes the plane's
    /// perspective too.
    Perspective,
}

/// What tracking found: each frame's motion from the first, the distance
/// between the two followed points on the first frame in tracking pixels
/// (0 when one point is followed), and whether the tracker lost the subject
/// before the frames ran out.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Tracked {
    pub(super) motions: Vec<Motion>,
    pub(super) spread: f64,
    pub(super) lost: bool,
}

/// A followed point: where it is now, and the frame and place it is
/// matched from, with how many frames ago that was.
pub(super) struct Anchored {
    pub(super) at: (usize, usize),
    from: Rc<Vec<u8>>,
    from_at: (usize, usize),
    age: usize,
}

impl Anchored {
    /// A point at `at` in `frame`, anchored there.
    pub(super) fn new(at: (usize, usize), frame: &Rc<Vec<u8>>) -> Self {
        Self {
            at,
            from: Rc::clone(frame),
            from_at: at,
            age: 0,
        }
    }

    /// The point in `frame`, matched from its anchor or, failing that,
    /// from `previous`; anchored again when it has moved or aged enough.
    pub(super) fn step(
        &self,
        size: (usize, usize),
        previous: &Rc<Vec<u8>>,
        frame: &Rc<Vec<u8>>,
    ) -> Option<Self> {
        let (at, from, from_at, age) = match step(size, &self.from, frame, self.from_at) {
            Some(at) => (at, Rc::clone(&self.from), self.from_at, self.age + 1),
            None => (
                step(size, previous, frame, self.at)?,
                Rc::clone(previous),
                self.at,
                ANCHOR_FRAMES,
            ),
        };
        let distance = at.0.abs_diff(from_at.0).max(at.1.abs_diff(from_at.1));
        Some(if distance >= ANCHOR_DISTANCE || age >= ANCHOR_FRAMES {
            Self {
                at,
                from: Rc::clone(frame),
                from_at: at,
                age: 0,
            }
        } else {
            Self {
                at,
                from,
                from_at,
                age,
            }
        })
    }
}

/// One point's match from `reference` to `frame`, when it is reliable.
fn step(
    (width, height): (usize, usize),
    reference: &[u8],
    frame: &[u8],
    (x, y): (usize, usize),
) -> Option<(usize, usize)> {
    GrayFrame::new(width, height, reference)
        .and_then(|reference| {
            let current = GrayFrame::new(width, height, frame)?;
            track_point(reference, current, x, y, PATCH_RADIUS, SEARCH_RADIUS)
        })
        .ok()
        .filter(|matched| {
            matched.confidence >= LEAST_CONFIDENCE
                && matched.forward_backward_error <= MOST_DISAGREEMENT
        })
        .map(|matched| (matched.x, matched.y))
}

/// The motion from points at `first` to the same points at `now`, in
/// tracking pixels of a `size` picture: one point moves only; two also
/// scale and turn.
#[allow(clippy::cast_precision_loss)]
fn motion(first: &[(usize, usize)], now: &[(usize, usize)], size: (f64, f64)) -> Motion {
    let point = |at: (usize, usize)| (at.0 as f64, at.1 as f64);
    match (first, now) {
        ([a0, b0], [a1, b1]) => {
            let (a0, b0, a1, b1) = (point(*a0), point(*b0), point(*a1), point(*b1));
            let middle =
                |a: (f64, f64), b: (f64, f64)| (f64::midpoint(a.0, b.0), f64::midpoint(a.1, b.1));
            let (from, to) = (middle(a0, b0), middle(a1, b1));
            let (before, after) = ((b0.0 - a0.0, b0.1 - a0.1), (b1.0 - a1.0, b1.1 - a1.1));
            let length = before.0.hypot(before.1);
            let mut angle = after.1.atan2(after.0) - before.1.atan2(before.0);
            if angle > std::f64::consts::PI {
                angle -= std::f64::consts::TAU;
            } else if angle < -std::f64::consts::PI {
                angle += std::f64::consts::TAU;
            }
            Motion {
                offset: ((to.0 - from.0) / size.0, (to.1 - from.1) / size.1),
                scale: if length > 0.0 {
                    after.0.hypot(after.1) / length
                } else {
                    1.0
                },
                angle,
                plane: None,
            }
        }
        _ => match (first.first(), now.first()) {
            (Some(a0), Some(a1)) => Motion {
                offset: (
                    (point(*a1).0 - point(*a0).0) / size.0,
                    (point(*a1).1 - point(*a0).1) / size.1,
                ),
                ..Motion::STILL
            },
            _ => Motion::STILL,
        },
    }
}

/// Follows the points at picture fractions `starts` (one, or two whose
/// spread and turn are measured) through `frames` of `width` by `height`
/// grey pixels; the first frame is where they start. Stops early when
/// `cancel` is set, or when any point is lost. `progress` hears each frame
/// done.
pub(super) fn follow(
    frames: impl IntoIterator<Item = Vec<u8>>,
    (width, height): (usize, usize),
    starts: &[(f64, f64)],
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> Tracked {
    #[allow(clippy::cast_precision_loss)]
    let size = (width as f64, height as f64);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let first: Vec<(usize, usize)> = starts
        .iter()
        .map(|start| {
            (
                (start.0 * size.0).round().max(0.0) as usize,
                (start.1 * size.1).round().max(0.0) as usize,
            )
        })
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let spread = match first.as_slice() {
        [a, b] => (b.0 as f64 - a.0 as f64).hypot(b.1 as f64 - a.1 as f64),
        _ => 0.0,
    };
    let mut tracked = Tracked {
        spread,
        ..Tracked::default()
    };
    // Each point: where it is, and the frame and place it is matched from.
    let mut points: Vec<Anchored> = Vec::new();
    let mut previous: Option<Rc<Vec<u8>>> = None;
    for (index, frame) in frames.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let frame = Rc::new(frame);
        if let Some(previous) = &previous {
            let moved: Option<Vec<Anchored>> = points
                .iter()
                .map(|point| point.step((width, height), previous, &frame))
                .collect();
            let Some(moved) = moved else {
                tracked.lost = true;
                break;
            };
            points = moved;
        } else {
            points = first.iter().map(|at| Anchored::new(*at, &frame)).collect();
        }
        let at: Vec<(usize, usize)> = points.iter().map(|point| point.at).collect();
        tracked.motions.push(motion(&first, &at, size));
        previous = Some(frame);
        progress(index + 1);
    }
    tracked
}

/// Each motion as distances in tracking pixels, for thinning: the centre's
/// movement, and how far the scale and turn move a followed point.
#[must_use]
pub(super) fn marks(tracked: &Tracked, size: (usize, usize)) -> Vec<[f64; 4]> {
    #[allow(clippy::cast_precision_loss)]
    let (width, height) = (size.0 as f64, size.1 as f64);
    let reach = tracked.spread / 2.0;
    tracked
        .motions
        .iter()
        .map(|motion| {
            [
                motion.offset.0 * width,
                motion.offset.1 * height,
                (motion.scale - 1.0) * reach,
                motion.angle * reach,
            ]
        })
        .collect()
}

/// The frames to keep keyframes on: the first, the last, and each one the
/// line between its kept neighbours misses by more than `tolerance`.
#[must_use]
pub(super) fn thin<const N: usize>(offsets: &[[f64; N]], tolerance: f64) -> Vec<usize> {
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
        let miss: f64 = (0..N)
            .map(|axis| {
                let on_line = from[axis] + (next[axis] - from[axis]) * share;
                (here[axis] - on_line).powi(2)
            })
            .sum();
        if miss.sqrt() > tolerance {
            kept.push(index);
        }
    }
    if last > 0 {
        kept.push(last);
    }
    kept
}

/// The keyframes that move `kind` (as it is on the first frame) by
/// `motion`, in a picture `aspect` (width over height) wide: each setting
/// and its new value. With [`TrackMode::ScaleRotation`], a Mask's size and
/// a path's handles are keyframed too, so scale and turn reach them; a Mask
/// cannot turn. With [`TrackMode::Perspective`], the motion's plane moves
/// every point and handle.
#[must_use]
pub(super) fn moved_settings(
    kind: &VideoEffectKind,
    motion: Motion,
    aspect: f64,
    mode: TrackMode,
) -> Vec<(u8, f32)> {
    if mode == TrackMode::Perspective {
        let plane = motion.plane.unwrap_or(super::planar_tracking::IDENTITY);
        return super::planar_tracking::planar_settings(kind, &plane, aspect);
    }
    let whole = mode == TrackMode::ScaleRotation;
    #[allow(clippy::cast_possible_truncation)]
    let fit = |value: f64, low: f32, high: f32| (value as f32).clamp(low, high);
    let (sin, cos) = motion.angle.sin_cos();
    // Turned and scaled in a square space: x in picture heights.
    let turn = |(x, y): (f64, f64)| {
        let (x, y) = (x * aspect, y);
        (
            (x * cos - y * sin) * motion.scale / aspect,
            (x * sin + y * cos) * motion.scale,
        )
    };
    match *kind {
        VideoEffectKind::Mask {
            center_x,
            center_y,
            width,
            height,
            ..
        } => {
            let mut settings = vec![
                (0, fit(f64::from(center_x) + motion.offset.0, 0.0, 1.0)),
                (1, fit(f64::from(center_y) + motion.offset.1, 0.0, 1.0)),
            ];
            if whole {
                settings.push((2, fit(f64::from(width) * motion.scale, 0.0, 2.0)));
                settings.push((3, fit(f64::from(height) * motion.scale, 0.0, 2.0)));
            }
            settings
        }
        VideoEffectKind::PathMask { points, count, .. } => {
            let centre = mask_centre(kind).unwrap_or((0.5, 0.5));
            points
                .iter()
                .take(usize::from(count))
                .zip(0_u8..)
                .flat_map(|(point, index)| {
                    let first = 3 + index * 6;
                    let (x, y) =
                        turn((f64::from(point.x) - centre.0, f64::from(point.y) - centre.1));
                    let mut settings = vec![
                        (first, fit(centre.0 + motion.offset.0 + x, -1.0, 2.0)),
                        (first + 1, fit(centre.1 + motion.offset.1 + y, -1.0, 2.0)),
                    ];
                    if whole {
                        let handle_in = turn((f64::from(point.in_x), f64::from(point.in_y)));
                        let handle_out = turn((f64::from(point.out_x), f64::from(point.out_y)));
                        settings.extend([
                            (first + 2, fit(handle_in.0, -2.0, 2.0)),
                            (first + 3, fit(handle_in.1, -2.0, 2.0)),
                            (first + 4, fit(handle_out.0, -2.0, 2.0)),
                            (first + 5, fit(handle_out.1, -2.0, 2.0)),
                        ]);
                    }
                    settings
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The points to follow on `kind`, in picture fractions of a `size`
/// tracking picture: its centre, or with `whole` two points either side of
/// it, 60% of the way to its sides, kept clear of the picture's edges.
pub(super) fn track_starts(
    kind: &VideoEffectKind,
    size: (usize, usize),
    whole: bool,
) -> Result<Vec<(f64, f64)>, String> {
    let centre = mask_centre(kind).ok_or("Only masks can be tracked")?;
    if !whole {
        return Ok(vec![centre]);
    }
    let half = match *kind {
        VideoEffectKind::Mask { width, .. } => f64::from(width) / 2.0,
        VideoEffectKind::PathMask { points, count, .. } => {
            let used = &points[..usize::from(count).min(points.len())];
            let (low, high) = used
                .iter()
                .fold((f64::MAX, f64::MIN), |(low, high), point| {
                    (low.min(f64::from(point.x)), high.max(f64::from(point.x)))
                });
            (high - low) / 2.0
        }
        _ => 0.0,
    };
    #[allow(clippy::cast_precision_loss)]
    let pixel = 1.0 / size.0 as f64;
    #[allow(clippy::cast_precision_loss)]
    let margin = (PATCH_RADIUS + 2) as f64 * pixel;
    let room = (centre.0 - margin).min(1.0 - margin - centre.0);
    #[allow(clippy::cast_precision_loss)]
    let least = (2 * PATCH_RADIUS) as f64 * pixel;
    let reach = (half * 0.6).max(least).min(room);
    if reach < least {
        return Err(
            "The mask is too near the picture's edge to measure scale and rotation".to_owned(),
        );
    }
    Ok(vec![
        (centre.0 - reach, centre.1),
        (centre.0 + reach, centre.1),
    ])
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
    /// What is followed.
    mode: TrackMode,
    /// The tracking picture's size in pixels, and the picture's width over
    /// its height.
    size: (usize, usize),
    aspect: f64,
    done: usize,
}

/// One decode for tracking: the file, where and how long, and the picture.
#[derive(Clone)]
pub(super) struct Decode {
    pub(super) path: std::path::PathBuf,
    pub(super) start_seconds: f64,
    pub(super) frames: usize,
    pub(super) frame_rate: RationalTime,
    /// Crop left, top, right and bottom, as fractions of the source.
    pub(super) crop: [f32; 4],
    pub(super) size: (usize, usize),
}

impl Decode {
    /// The decoded frames, read as they arrive; the decoder is stopped
    /// when the reader stops.
    pub(super) fn frames(&self) -> Result<impl Iterator<Item = Vec<u8>>, String> {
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

/// What the tracking thread follows: points, or the plane under a box.
enum Follow {
    Points(Vec<(f64, f64)>),
    Plane([f64; 4]),
}

fn run(
    decode: &Decode,
    direction: Direction,
    follows: &Follow,
    cancel: &AtomicBool,
    sender: &Sender<Report>,
) {
    let progress = |done| {
        let _ = sender.send(Report::Progress(done));
    };
    let track = |frames: Box<dyn Iterator<Item = Vec<u8>> + '_>| match follows {
        Follow::Points(starts) => Ok(follow(frames, decode.size, starts, cancel, progress)),
        Follow::Plane(region) => {
            super::planar_tracking::follow_plane(frames, decode.size, *region, cancel, progress)
        }
    };
    let result = match direction {
        Direction::Forward => decode.frames().and_then(|frames| track(Box::new(frames))),
        Direction::Backward => track(Box::new(decode.backward_frames())),
    };
    let _ = sender.send(Report::Done(result));
}

impl NativeExportRuntime {
    /// Starts tracking the selected clip's mask from the playhead in
    /// `direction`, following what `mode` says.
    pub(super) fn start_mask_tracking(
        &self,
        ui: &PrismStudio,
        direction: Direction,
        mode: TrackMode,
    ) -> Result<(), String> {
        if self.mask_tracking.borrow().is_some() {
            return Err("A mask is already being tracked".to_owned());
        }
        let target = self
            .mask_target(ui)
            .ok_or("Select a clip with a mask, with the playhead on it")?;
        let (decode, times) = self.tracking_plan(&target, direction)?;
        let follows = if mode == TrackMode::Perspective {
            Follow::Plane(
                super::planar_tracking::plane_region(&target.kind)
                    .ok_or("Only masks can be tracked")?,
            )
        } else {
            Follow::Points(track_starts(
                &target.kind,
                decode.size,
                mode == TrackMode::ScaleRotation,
            )?)
        };
        let (picture_width, picture_height) = target.map.picture();
        let (sender, receiver) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let size = decode.size;
        std::thread::spawn(move || run(&decode, direction, &follows, &stop, &sender));
        *self.mask_tracking.borrow_mut() = Some(MaskTracking {
            receiver,
            cancel,
            clip: target.clip,
            effect: target.effect,
            kind: target.kind,
            times,
            direction,
            mode,
            size,
            aspect: picture_width / picture_height.max(1.0),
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
        if asset.is_adjustment_layer() {
            return Err("An adjustment layer has no picture of its own to track".to_owned());
        }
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
        let frames = tracked.motions.len();
        if frames < 2 {
            return Err("the subject could not be followed past the first frame".to_owned());
        }
        let effect = u8::try_from(tracking.effect).map_err(|_| "unknown effect")?;
        let times = &tracking.times[..frames.min(tracking.times.len())];
        let (first, last) = (times[0], times[times.len() - 1]);
        let (earliest, latest) = (first.min(last), first.max(last));
        let settings: Vec<u8> = moved_settings(&tracking.kind, Motion::STILL, 1.0, tracking.mode)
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
            let kept = match super::planar_tracking::plane_region(&tracking.kind) {
                Some(region) if tracking.mode == TrackMode::Perspective => thin(
                    &super::planar_tracking::plane_marks(&tracked.motions, region, tracking.size),
                    THIN_TOLERANCE,
                ),
                _ => thin(&marks(tracked, tracking.size), THIN_TOLERANCE),
            };
            for index in kept {
                let motion = tracked.motions[index];
                for (setting, value) in
                    moved_settings(&tracking.kind, motion, tracking.aspect, tracking.mode)
                {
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
    use super::{
        Motion, TrackMode, Tracked, follow, mask_centre, moved_settings, thin, track_starts,
    };
    use prism_project::{DEFAULT_PATH_POINTS, MaskPoint, VideoEffectKind};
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
            &[start],
            &AtomicBool::new(false),
            |done| {
                seen = done;
            },
        );
        assert!(!tracked.lost);
        assert_eq!((tracked.motions.len(), seen), (10, 10));
        let (x, y) = tracked.motions[9].offset;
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
            &[start],
            &AtomicBool::new(false),
            |_| {},
        );
        assert!(tracked.lost);
        assert_eq!(tracked.motions.len(), 3);
        let cancelled = follow(
            vec![frame(width, height, 40, 30); 5],
            (width, height),
            &[start],
            &AtomicBool::new(true),
            |_| {},
        );
        assert_eq!(cancelled, Tracked::default());
    }

    /// A real decode: a still texture turning 0.3 radians and growing 20%
    /// a second about the picture's centre, as a camera might roll and
    /// push in, is measured by a pair of points through `FFmpeg`.
    #[test]
    fn a_decoded_turn_and_zoom_are_measured() -> Result<(), Box<dyn std::error::Error>> {
        let Some(ffmpeg) = std::env::var_os("PRISM_FFMPEG") else {
            return Ok(());
        };
        let folder = std::env::temp_dir().join(format!("prism-turn-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let video = folder.join("turning.mp4");
        let status = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            // Smooth blobs: noise drawn small and scaled up.
            .arg("nullsrc=s=200x150:r=30:d=1,geq=lum='random(1)*255':cb=128:cr=128,scale=800x600")
            .args([
                "-vf",
                "trim=end_frame=1,loop=loop=30:size=1,setpts=N/30/TB,\
                 zoompan=z='1+0.2*on/30':d=1:x='iw/2-iw/zoom/2':y='ih/2-ih/zoom/2':s=320x240:fps=30,\
                 rotate=a='0.3*n/30':c=black",
            ])
            .args(["-frames:v", "31", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-qp", "0"])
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
        let starts = [(0.35, 0.5), (0.65, 0.5)];
        let tracked = follow(
            decode.frames()?,
            decode.size,
            &starts,
            &AtomicBool::new(false),
            |_| {},
        );
        std::fs::remove_dir_all(&folder)?;
        assert!(!tracked.lost, "followed to the end");
        assert_eq!(tracked.motions.len(), 31);
        let last = tracked.motions[30];
        assert!((last.angle - 0.3).abs() < 0.02, "{last:?}");
        assert!((last.scale - 1.2).abs() < 0.01, "{last:?}");
        assert!(
            last.offset.0.abs() < 0.01 && last.offset.1.abs() < 0.01,
            "{last:?}"
        );
        Ok(())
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
            &[(84.0 / 320.0, 120.0 / 240.0)],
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
            &[(262.0 / 320.0, 120.0 / 240.0)],
            &AtomicBool::new(false),
            |_| {},
        );
        let forward: Vec<Vec<u8>> = whole.frames()?.collect();
        std::fs::remove_dir_all(&folder)?;
        assert!(!tracked.lost, "the pattern stays in view");
        assert_eq!(tracked.motions.len(), 31);
        // One second later it is 60 pixels (0.1875 picture) to the right.
        let (x, y) = tracked.motions[30].offset;
        assert!((x - 0.1875).abs() < 0.01, "moved {x}");
        assert!(y.abs() < 0.01, "stayed level {y}");
        assert_eq!(backward.len(), 90);
        assert!(
            backward.iter().rev().eq(forward.iter()),
            "the backward frames are the forward frames reversed"
        );
        assert!(!back.lost, "the pattern stays in view going back");
        assert_eq!(back.motions.len(), 90);
        // Back at the first frame it is 178 pixels to the left.
        let (x, y) = back.motions[89].offset;
        assert!((x + 178.0 / 320.0).abs() < 0.01, "moved {x}");
        assert!(y.abs() < 0.01, "stayed level {y}");
        Ok(())
    }

    #[test]
    fn straight_runs_keep_only_their_ends() {
        let line: Vec<[f64; 4]> = (0..10)
            .map(|step| [f64::from(step) * 10.0, 0.0, 0.0, 0.0])
            .collect();
        assert_eq!(thin(&line, 0.5), vec![0, 9]);
        // A turn at frame 5 is kept.
        let turn: Vec<[f64; 4]> = (0..10)
            .map(|step| {
                let step = f64::from(step);
                [step.min(5.0) * 10.0, (step - 5.0).max(0.0) * 10.0, 0.0, 0.0]
            })
            .collect();
        assert_eq!(thin(&turn, 0.5), vec![0, 5, 9]);
        // So is a change in a steady scale.
        let grow: Vec<[f64; 4]> = (0..10)
            .map(|step| [0.0, 0.0, f64::from(step).min(5.0) * 2.0, 0.0])
            .collect();
        assert_eq!(thin(&grow, 0.5), vec![0, 5, 9]);
        assert_eq!(thin(&[[0.0; 4]], 0.5), vec![0]);
        assert!(thin::<4>(&[], 0.5).is_empty());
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
        let shifted = Motion {
            offset: (0.1, 0.6),
            ..Motion::STILL
        };
        assert_eq!(
            moved_settings(&mask, shifted, 1.0, TrackMode::Position),
            vec![(0, 0.6), (1, 1.0)]
        );
        let path = VideoEffectKind::path_mask(&DEFAULT_PATH_POINTS, 0.02, 0.0, 0.0).unwrap_or(mask);
        let centre = mask_centre(&path).unwrap_or_default();
        assert!((centre.0 - 0.5).abs() < 1e-6 && (centre.1 - 0.5).abs() < 1e-6);
        let moved = moved_settings(
            &path,
            Motion {
                offset: (0.1, 0.0),
                ..Motion::STILL
            },
            1.0,
            TrackMode::Position,
        );
        assert_eq!(moved.len(), 8);
        assert_eq!(moved[0].0, 3);
        assert!((moved[0].1 - 0.85).abs() < 1e-6);
        assert_eq!(moved[7].0, 3 + 3 * 6 + 1);
    }

    /// A grey frame with two textured squares, different inside, centred
    /// at `a` and `b`.
    fn pair(width: usize, height: usize, a: (f64, f64), b: (f64, f64)) -> Vec<u8> {
        let mut pixels = vec![40; width * height];
        for (centre, seed) in [(a, 7), (b, 11)] {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (x, y) = (
                centre.0.round() as usize - 10,
                centre.1.round() as usize - 10,
            );
            for row in 0..20 {
                for column in 0..20 {
                    let shade = 120 + (row * seed + column * 3 + row * column) % 130;
                    pixels[(y + row) * width + x + column] = u8::try_from(shade).unwrap_or(255);
                }
            }
        }
        pixels
    }

    #[test]
    fn a_pair_measures_scale_and_turn() {
        let (width, height) = (200, 160);
        let centre = (100.0, 80.0);
        // The pair spreads 2% and turns 2 degrees clockwise each frame.
        let frames: Vec<Vec<u8>> = (0..10)
            .map(|step| {
                let step = f64::from(step);
                let reach = 30.0 * 1.02_f64.powf(step);
                let (sin, cos) = (step * 2.0_f64.to_radians()).sin_cos();
                pair(
                    width,
                    height,
                    (centre.0 - reach * cos, centre.1 - reach * sin),
                    (centre.0 + reach * cos, centre.1 + reach * sin),
                )
            })
            .collect();
        let starts = [(70.0 / 200.0, 0.5), (130.0 / 200.0, 0.5)];
        let tracked = follow(
            frames,
            (width, height),
            &starts,
            &AtomicBool::new(false),
            |_| {},
        );
        assert!(!tracked.lost);
        assert_eq!(tracked.motions.len(), 10);
        assert!((tracked.spread - 60.0).abs() < 1e-9);
        let last = tracked.motions[9];
        assert!((last.scale - 1.02_f64.powi(9)).abs() < 0.04, "{last:?}");
        assert!(
            (last.angle - 18.0_f64.to_radians()).abs() < 0.04,
            "{last:?}"
        );
        assert!(last.offset.0.abs() < 0.01 && last.offset.1.abs() < 0.01);
    }

    #[test]
    fn a_turn_and_scale_reach_the_whole_mask() {
        let square = [
            MaskPoint::corner(0.25, 0.25),
            MaskPoint::corner(0.75, 0.25),
            MaskPoint::corner(0.75, 0.75),
            MaskPoint::corner(0.25, 0.75),
        ];
        let Some(path) = VideoEffectKind::path_mask(&square, 0.02, 0.0, 0.0) else {
            panic!("a path mask");
        };
        // A quarter turn clockwise moves each corner onto the next.
        let turned = Motion {
            angle: std::f64::consts::FRAC_PI_2,
            ..Motion::STILL
        };
        let moved = moved_settings(&path, turned, 1.0, TrackMode::ScaleRotation);
        assert_eq!(moved.len(), 4 * 6, "places and handles");
        let place = |index: usize| (moved[index * 6].1, moved[index * 6 + 1].1);
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
        assert!(near(place(0), (0.75, 0.25)), "{:?}", place(0));
        assert!(near(place(1), (0.75, 0.75)), "{:?}", place(1));
        // On a picture twice as wide as high the turn is square on screen:
        // the corner a quarter width right and a quarter height up ends a
        // half height below and an eighth width right.
        let wide = moved_settings(&path, turned, 2.0, TrackMode::ScaleRotation);
        assert!((wide[6].1 - 0.625).abs() < 1e-6 && (wide[7].1 - 1.0).abs() < 1e-6);
        // A Mask doubles in size; it has no angle to turn.
        let mask = VideoEffectKind::Mask {
            center_x: 0.5,
            center_y: 0.5,
            width: 0.5,
            height: 0.3,
            roundness: 1.0,
            feather: 0.1,
            invert: 0.0,
        };
        let grown = Motion {
            scale: 2.0,
            ..turned
        };
        assert_eq!(
            moved_settings(&mask, grown, 1.0, TrackMode::ScaleRotation),
            vec![(0, 0.5), (1, 0.5), (2, 1.0), (3, 0.6)]
        );
    }

    #[test]
    fn pairs_start_inside_the_mask_and_clear_of_the_edge() -> Result<(), String> {
        let mask = |center_x: f32, width: f32| VideoEffectKind::Mask {
            center_x,
            center_y: 0.5,
            width,
            height: 0.5,
            roundness: 1.0,
            feather: 0.1,
            invert: 0.0,
        };
        let size = (480, 270);
        assert_eq!(
            track_starts(&mask(0.5, 0.5), size, false)?,
            vec![(0.5, 0.5)]
        );
        let starts = track_starts(&mask(0.5, 0.5), size, true)?;
        assert!((starts[0].0 - 0.35).abs() < 1e-6 && (starts[1].0 - 0.65).abs() < 1e-6);
        // Near the edge the pair closes in to stay clear of it.
        let edge = track_starts(&mask(0.9, 0.5), size, true)?;
        assert!(edge[1].0 <= 1.0 - 14.0 / 480.0 + 1e-9);
        assert!(track_starts(&mask(0.99, 0.5), size, true).is_err());
        Ok(())
    }
}
