//! Bounded continuous video preview. Still-frame scrubbing uses the reference decoder.
use prism_media::{DecodedVideoFrame, FfprobeInspector, MediaProcessControl, StreamKind};
use prism_timeline::{RationalTime, RoundingMode};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

/// How a clip looks in the Program monitor: its transform and its effects
/// compiled by [`prism_render::ffmpeg_effect_filters`]. A bare transform has
/// no effects.
///
/// `motion` is the transform a keyframed clip's keyframes give at this
/// frame. With it, continuous playback decodes the clip's layer once (crop,
/// fit, effects and anchor from `transform`) and finishes each frame with
/// [`prism_render::composite_clip_layer`] (`docs/QUESTIONS.md`, "Keyframed
/// visual motion during continuous playback"). A decoder session is reused
/// whatever its value, as long as there is one.
#[derive(Clone, Debug, Default)]
pub(crate) struct ClipLook {
    pub transform: prism_project::ClipTransform,
    pub effects: String,
    pub motion: Option<prism_project::ClipTransform>,
    /// A corner pin, the last effect, that Prism draws on each decoded
    /// picture and then pads (#546); `effects` holds those before it. Only
    /// a moving look or one with the default transform has one.
    pub pin: Option<[f32; 8]>,
    /// The `minterpolate` mode that makes the frames between source frames
    /// of a retimed clip (#565), or `None` for the nearest frame.
    pub sampling: Option<&'static str>,
}

impl PartialEq for ClipLook {
    fn eq(&self, other: &Self) -> bool {
        self.transform == other.transform
            && self.effects == other.effects
            && self.motion.is_some() == other.motion.is_some()
            && self.pin == other.pin
            && self.sampling == other.sampling
    }
}

impl ClipLook {
    /// `frame` (the decoded layer when the look moves) as the Program
    /// monitor shows it on a `canvas`-sized frame.
    pub(crate) fn finish(
        &self,
        frame: DecodedVideoFrame,
        canvas: prism_project::SequenceCanvas,
    ) -> DecodedVideoFrame {
        let Some(motion) = self.motion else {
            return frame;
        };
        let size = |value: u32| usize::try_from(value).unwrap_or(0);
        DecodedVideoFrame {
            width: canvas.width,
            height: canvas.height,
            rgba: prism_render::composite_clip_layer(
                &frame.rgba,
                (size(frame.width), size(frame.height)),
                motion,
                (size(canvas.width), size(canvas.height)),
            ),
        }
    }
}

impl From<prism_project::ClipTransform> for ClipLook {
    fn from(transform: prism_project::ClipTransform) -> Self {
        Self {
            transform,
            effects: String::new(),
            motion: None,
            pin: None,
            sampling: None,
        }
    }
}

/// How a decoder steps through the source at `frame_rate` from `base`: the
/// seek time and the filter. The nearest frame is the `fps` filter. A look
/// with smooth sampling (#565) runs `minterpolate` as export does, from a
/// few frames early so the frame at `base` is drawn from the source frames
/// on both sides of it, and drops those.
fn stepping(
    look: &ClipLook,
    frame_rate: RationalTime,
    base: RationalTime,
) -> (RationalTime, String) {
    let rate = format!("fps={}/{}", frame_rate.value(), frame_rate.timescale());
    let Some(mode) = look.sampling else {
        return (base, rate);
    };
    let early = prism_export::frame_sampling_preroll(frame_rate, base).unwrap_or(0);
    let preroll = RationalTime::from_integer(early)
        .checked_mul_ratio(RationalTime::from_integer(1), frame_rate)
        .unwrap_or(RationalTime::ZERO);
    let filter = if early > 0 {
        format!(
            "minterpolate={rate}:{mode},trim=start={:.9},setpts=PTS-STARTPTS",
            preroll.as_seconds_f64()
        )
    } else {
        format!("minterpolate={rate}:{mode}")
    };
    (base.checked_sub(preroll).unwrap_or(base), filter)
}

/// Reads one PAM image (`P7` with `WIDTH`, `HEIGHT`, `DEPTH 4`): a moving
/// clip's layer changes size with its crop and anchor, so each frame says
/// its own.
fn read_pam(reader: &mut impl Read) -> Result<DecodedVideoFrame, String> {
    let mut header = Vec::new();
    let mut byte = [0_u8; 1];
    while !header.ends_with(b"ENDHDR\n") {
        reader
            .read_exact(&mut byte)
            .map_err(|error| format!("Continuous video decode ended: {error}"))?;
        header.push(byte[0]);
        if header.len() > 256 {
            return Err("Malformed layer frame header".into());
        }
    }
    let text = String::from_utf8_lossy(&header);
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.trim().parse::<u32>().ok())
            .ok_or_else(|| format!("Layer frame header lacks {name}"))
    };
    let (width, height, depth) = (field("WIDTH")?, field("HEIGHT")?, field("DEPTH")?);
    if depth != 4 || width == 0 || height == 0 {
        return Err("Layer frames must be RGBA".into());
    }
    let bytes = usize::try_from(u64::from(width) * u64::from(height) * 4)
        .map_err(|error| error.to_string())?;
    let mut rgba = vec![0; bytes];
    reader
        .read_exact(&mut rgba)
        .map_err(|error| format!("Continuous video decode ended: {error}"))?;
    Ok(DecodedVideoFrame {
        width,
        height,
        rgba,
    })
}

#[derive(Clone, Debug, Default)]
pub(crate) struct StreamControl {
    active: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    /// The session's decoders: GPU playback streams one per layer at once
    /// (#558), so a new decoder must not end the others; each stream ends
    /// its own when dropped, and stopping ends them all.
    children: Arc<Mutex<Vec<Child>>>,
    cancellation: Arc<Mutex<Arc<AtomicBool>>>,
}

/// Seeks into `path` at `base`, or loops it when it is a still image (one
/// frame with no duration, so seeking past it yields nothing). Video is
/// decoded in hardware when chosen (`docs/QUESTIONS.md`, "Hardware
/// decoding").
fn open_input(command: &mut Command, path: &Path, base: RationalTime) {
    command.args(prism_media::hardware_decode_arguments(path));
    if prism_media::is_still_image(path) {
        command.args(["-loop", "1"]);
    } else {
        command
            .arg("-ss")
            .arg(format!("{:.9}", base.as_seconds_f64()));
    }
    command.arg("-i").arg(path);
}

impl StreamControl {
    pub fn request_token(&self) -> Arc<AtomicBool> {
        let Ok(mut token) = self.cancellation.lock() else {
            return Arc::new(AtomicBool::new(true));
        };
        if token.load(Ordering::Acquire) {
            *token = Arc::new(AtomicBool::new(false));
        }
        token.clone()
    }
    pub fn activate(&self) {
        self.request_token();
        self.active.store(true, Ordering::Release);
    }
    pub fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub fn stop(&self) {
        self.active.store(false, Ordering::Release);
        if let Ok(token) = self.cancellation.lock() {
            token.store(true, Ordering::Release);
        }
        self.epoch.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut children) = self.children.lock() {
            for mut child in children.drain(..) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
    fn install(&self, mut child: Child, epoch: u64) -> Result<(), String> {
        let Ok(mut children) = self.children.lock() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Video decoder control unavailable".into());
        };
        if !self.active() || epoch != self.epoch.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Video playback stopped".into());
        }
        children.push(child);
        Ok(())
    }
    fn release(&self, pid: u32) {
        if let Ok(mut children) = self.children.lock()
            && let Some(index) = children.iter().position(|child| child.id() == pid)
        {
            let mut child = children.swap_remove(index);
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    #[cfg(test)]
    fn pid(&self) -> Option<u32> {
        self.children.lock().ok()?.last().map(Child::id)
    }
}

pub(crate) struct StreamPreview {
    path: PathBuf,
    base: RationalTime,
    duration: RationalTime,
    width: u32,
    height: u32,
    frame_rate: RationalTime,
    look: ClipLook,
    catch_up_frames: usize,
    next_index: usize,
    epoch: u64,
    last: Option<DecodedVideoFrame>,
    /// The look's corner pin, drawn and padded on each picture.
    pin: Option<prism_render::LayerCornerPin>,
    stdout: ChildStdout,
    pid: u32,
    control: StreamControl,
    /// Whether the stream decodes in hardware (`docs/QUESTIONS.md`,
    /// "Hardware decoding"), and the tools to reopen it in software if
    /// that gives no frame.
    hardware: bool,
    tools: (PathBuf, PathBuf),
}

/// The filters and output format of a stream for `look` at `frame_rate` on
/// a `width` × `height` canvas: the finished picture as raw RGBA, or for a
/// moving look its layer as PAM images that carry their own size.
fn picture_arguments(
    command: &mut Command,
    (path, look): (&Path, &ClipLook),
    rate: &str,
    (width, height): (u32, u32),
) -> Result<(), String> {
    // An interlaced source becomes whole frames first (#624), and
    // non-square pixels square ones (#656).
    let rate = &format!("{}{rate}", prism_media::input_filter(path));
    if look.pin.is_some() {
        // Ends before the padding, which Prism adds after the pin; PAM
        // images say the fitted size.
        let graph = if look.motion.is_some() {
            format!(
                "[0:v:0]{rate},setpts=PTS-STARTPTS[rate];{}",
                prism_render::ffmpeg_clip_fitted_filter(
                    "rate",
                    "layer",
                    width,
                    height,
                    look.transform,
                    &look.effects,
                )
                .map_err(|error| error.to_string())?
            )
        } else if look.transform == prism_project::ClipTransform::default() {
            format!(
                "[0:v:0]{rate},scale={width}:{height}:force_original_aspect_ratio=decrease{},format=rgba[layer]",
                look.effects
            )
        } else {
            return Err("A corner pin drawn by Prism needs a moving or untransformed look".into());
        };
        command.args(["-filter_complex", &graph, "-map", "[layer]"]);
        command.args(["-c:v", "pam", "-f", "image2pipe"]);
        return Ok(());
    }
    if look.motion.is_some() {
        let mut graph = format!("[0:v:0]{rate},setpts=PTS-STARTPTS[rate];");
        graph.push_str(
            &prism_render::ffmpeg_clip_layer_filter(
                "rate",
                "layer",
                width,
                height,
                look.transform,
                &look.effects,
            )
            .map_err(|error| error.to_string())?,
        );
        command.args(["-filter_complex", &graph, "-map", "[layer]"]);
        command.args(["-c:v", "pam", "-f", "image2pipe"]);
    } else if look.transform == prism_project::ClipTransform::default() {
        command.args(["-map", "0:v:0", "-vf"]).arg(format!(
            "{rate},scale={width}:{height}:force_original_aspect_ratio=decrease{},pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1",
            look.effects
        ));
    } else {
        let mut graph = format!("[0:v:0]{rate},setpts=PTS-STARTPTS[rate];");
        graph.push_str(
            &prism_render::ffmpeg_composited_clip_transform_filter(
                "rate",
                "program",
                width,
                height,
                look.transform,
                &look.effects,
            )
            .map_err(|error| error.to_string())?,
        );
        command.args(["-filter_complex", &graph, "-map", "[program]"]);
    }
    if look.motion.is_none() {
        command.args(["-f", "rawvideo"]);
    }
    Ok(())
}

/// One frame of `path` at `time` with `look` on `canvas`, decoded with the
/// stream's own filters by a process of its own: for a look that changes
/// every frame (keyframed effects) or a held frame, which a stream cannot
/// serve. Past the end of the media it is the last frame, as a stream
/// holds it.
///
/// # Errors
///
/// When `FFmpeg` cannot start or gives no frame.
pub(crate) fn still_frame(
    path: &Path,
    (time, frame_rate): (RationalTime, RationalTime),
    look: &ClipLook,
    canvas: prism_project::SequenceCanvas,
    ffmpeg: &Path,
) -> Result<DecodedVideoFrame, String> {
    still_from(path, (time, frame_rate), look, canvas, ffmpeg, false)
        .or_else(|error| {
            // A failed hardware decode is tried again in software.
            if prism_media::decode_in_software(path) {
                still_from(path, (time, frame_rate), look, canvas, ffmpeg, false)
            } else {
                Err(error)
            }
        })
        .or_else(|_| still_from(path, (time, frame_rate), look, canvas, ffmpeg, true))
}

fn still_from(
    path: &Path,
    (time, frame_rate): (RationalTime, RationalTime),
    look: &ClipLook,
    canvas: prism_project::SequenceCanvas,
    ffmpeg: &Path,
    from_end: bool,
) -> Result<DecodedVideoFrame, String> {
    let (width, height) = (canvas.width, canvas.height);
    let mut command = Command::new(ffmpeg);
    command.args(["-nostdin", "-v", "error"]);
    let rate = if from_end {
        // The media's last half second, of which the last frame is kept.
        command.args(["-sseof", "-0.5", "-i"]).arg(path);
        stepping(look, frame_rate, RationalTime::ZERO).1
    } else {
        let (seek, rate) = stepping(look, frame_rate, time);
        open_input(&mut command, path, seek);
        rate
    };
    command.args(["-an", "-sn", "-dn", "-threads", "1", "-filter_threads", "1"]);
    picture_arguments(&mut command, (path, look), &rate, (width, height))?;
    if !from_end {
        command.args(["-frames:v", "1"]);
    }
    let output = command
        .args(["-pix_fmt", "rgba", "pipe:1"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("Could not start the frame decoder: {error}"))?;
    let mut frames = Vec::new();
    let mut reader = output.stdout.as_slice();
    while !reader.is_empty() {
        let frame = if look.pin.is_some() || look.motion.is_some() {
            read_pam(&mut reader)?
        } else {
            let bytes = usize::try_from(u64::from(width) * u64::from(height) * 4)
                .map_err(|error| error.to_string())?;
            let mut rgba = vec![0; bytes];
            reader
                .read_exact(&mut rgba)
                .map_err(|error| format!("The frame decoder stopped early: {error}"))?;
            DecodedVideoFrame {
                width,
                height,
                rgba,
            }
        };
        frames.push(frame);
    }
    let frame = frames.pop().ok_or("The frame decoder gave no frame")?;
    let Some(corners) = look.pin else {
        return Ok(frame);
    };
    let pad = if look.motion.is_some() {
        prism_render::LayerPad::Anchor {
            anchor_x: look.transform.anchor_x,
            anchor_y: look.transform.anchor_y,
        }
    } else {
        prism_render::LayerPad::Canvas { width, height }
    };
    let (rgba, width, height) = prism_render::LayerCornerPin::new(corners, pad)
        .finish(&frame.rgba, frame.width, frame.height)
        .ok_or("A corner-pinned picture could not be padded")?;
    Ok(DecodedVideoFrame {
        width,
        height,
        rgba,
    })
}

fn preview_size(width: u32, height: u32) -> Result<(u32, u32), String> {
    if width == 0 || height == 0 {
        return Err("Invalid source dimensions".into());
    }
    let scale = (960.0 / f64::from(width))
        .min(540.0 / f64::from(height))
        .min(1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok((
        (f64::from(width) * scale).floor().max(1.0) as u32,
        (f64::from(height) * scale).floor().max(1.0) as u32,
    ))
}
impl StreamPreview {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        path: &Path,
        base: RationalTime,
        frame_rate: RationalTime,
        look: impl Into<ClipLook>,
        canvas: prism_project::SequenceCanvas,
        ffmpeg: &Path,
        ffprobe: &Path,
        control: StreamControl,
        cancelled: &AtomicBool,
    ) -> Result<Self, String> {
        if !control.active() || cancelled.load(Ordering::Acquire) {
            return Err("Video playback stopped".into());
        }
        if !frame_rate.is_positive() {
            return Err("Video playback frame rate must be positive".into());
        }
        let look = look.into();
        let epoch = control.epoch.load(Ordering::Acquire);
        let metadata = FfprobeInspector::new(ffprobe)
            .inspect_with_control(
                path,
                MediaProcessControl {
                    timeout: std::time::Duration::from_secs(5),
                    cancelled,
                },
            )
            .map_err(|error| error.to_string())?;
        let (width, height) = metadata
            .streams
            .iter()
            .find_map(|stream| match &stream.kind {
                StreamKind::Video(video) => Some((video.width?, video.height?)),
                _ => None,
            })
            .ok_or("No video dimensions available")?;
        let _ = preview_size(width, height)?;
        let (width, height) = (canvas.width, canvas.height);
        let catch_up_frames = frame_rate
            .value()
            .checked_add(i64::from(frame_rate.timescale()).saturating_sub(1))
            .and_then(|value| value.checked_div(i64::from(frame_rate.timescale())))
            .and_then(|value| usize::try_from(value).ok())
            .unwrap_or(1)
            .max(1);
        if cancelled.load(Ordering::Acquire) {
            return Err("Video playback stopped".into());
        }
        let mut command = Command::new(ffmpeg);
        command.args(["-nostdin", "-v", "error"]);
        let (seek, rate) = stepping(&look, frame_rate, base);
        let hardware = !prism_media::hardware_decode_arguments(path).is_empty();
        open_input(&mut command, path, seek);
        command.args(["-an", "-sn", "-dn", "-threads", "1", "-filter_threads", "1"]);
        picture_arguments(&mut command, (path, &look), &rate, (width, height))?;
        let mut child = command
            .args(["-pix_fmt", "rgba", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("Could not start continuous video preview: {error}"))?;
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Video decoder output unavailable".into());
        };
        let pid = child.id();
        control.install(child, epoch)?;
        let pin = look.pin.map(|corners| {
            let pad = if look.motion.is_some() {
                prism_render::LayerPad::Anchor {
                    anchor_x: look.transform.anchor_x,
                    anchor_y: look.transform.anchor_y,
                }
            } else {
                prism_render::LayerPad::Canvas { width, height }
            };
            prism_render::LayerCornerPin::new(corners, pad)
        });
        Ok(Self {
            path: path.to_path_buf(),
            base,
            duration: metadata.duration.unwrap_or(RationalTime::ZERO),
            width,
            height,
            frame_rate,
            look,
            catch_up_frames,
            next_index: 0,
            epoch,
            last: None,
            pin,
            stdout,
            pid,
            control,
            hardware,
            tools: (ffmpeg.to_path_buf(), ffprobe.to_path_buf()),
        })
    }
    fn index(&self, time: RationalTime) -> Option<usize> {
        if time < self.base {
            return None;
        }
        let scale = u32::try_from(self.frame_rate.value()).ok()?;
        let ticks = time
            .checked_sub(self.base)
            .ok()?
            .to_ticks(scale, RoundingMode::Floor)
            .ok()?;
        usize::try_from(ticks.checked_div(i64::from(self.frame_rate.timescale()))?).ok()
    }
    /// The last frame decoded, for holding it past the end of the media.
    pub fn last_frame(&self) -> Option<(DecodedVideoFrame, RationalTime)> {
        self.last.clone().map(|frame| (frame, self.duration))
    }

    pub fn reusable(
        &self,
        path: &Path,
        time: RationalTime,
        frame_rate: RationalTime,
        look: impl Into<ClipLook>,
        canvas: prism_project::SequenceCanvas,
    ) -> bool {
        self.control.active()
            && self.epoch == self.control.epoch.load(Ordering::Acquire)
            && self.path == path
            && self.frame_rate == frame_rate
            && self.look == look.into()
            && self.width == canvas.width
            && self.height == canvas.height
            && self.index(time).is_some_and(|index| {
                index.saturating_add(1) >= self.next_index
                    && index < self.next_index.saturating_add(self.catch_up_frames)
            })
    }
    pub fn frame(
        &mut self,
        time: RationalTime,
    ) -> Result<(DecodedVideoFrame, RationalTime), String> {
        if !self.control.active() || self.epoch != self.control.epoch.load(Ordering::Acquire) {
            return Err("Video playback session stopped".into());
        }
        let target = self
            .index(time)
            .ok_or("Video seek precedes decoder session")?;
        if target >= self.next_index.saturating_add(self.catch_up_frames) {
            return Err("Video seek exceeds bounded preview window".into());
        }
        match self.read_through(target) {
            // A hardware decode that gives no frame at all is reopened in
            // software, and the file stays in software from then on.
            Err(_)
                if self.hardware
                    && self.last.is_none()
                    && self.control.active()
                    && prism_media::decode_in_software(&self.path) =>
            {
                let (ffmpeg, ffprobe) = self.tools.clone();
                *self = Self::open(
                    &self.path,
                    self.base,
                    self.frame_rate,
                    self.look.clone(),
                    prism_project::SequenceCanvas {
                        width: self.width,
                        height: self.height,
                    },
                    &ffmpeg,
                    &ffprobe,
                    self.control.clone(),
                    &AtomicBool::new(false),
                )?;
                self.read_through(target)
            }
            result => result,
        }
    }

    /// Reads the stream's frames up to and including frame `target`.
    fn read_through(&mut self, target: usize) -> Result<(DecodedVideoFrame, RationalTime), String> {
        while self.next_index <= target {
            if !self.control.active() {
                return Err("Video playback stopped".into());
            }
            if let Some(pin) = &mut self.pin {
                let fitted = read_pam(&mut self.stdout)?;
                let (rgba, width, height) = pin
                    .finish(&fitted.rgba, fitted.width, fitted.height)
                    .ok_or("A corner-pinned picture could not be padded")?;
                self.last = Some(DecodedVideoFrame {
                    width,
                    height,
                    rgba,
                });
                self.next_index += 1;
                continue;
            }
            if self.look.motion.is_some() {
                self.last = Some(read_pam(&mut self.stdout)?);
                self.next_index += 1;
                continue;
            }
            let bytes = usize::try_from(u64::from(self.width) * u64::from(self.height) * 4)
                .map_err(|error| error.to_string())?;
            let mut rgba = vec![0; bytes];
            self.stdout
                .read_exact(&mut rgba)
                .map_err(|error| format!("Continuous video decode ended: {error}"))?;
            self.last = Some(DecodedVideoFrame {
                width: self.width,
                height: self.height,
                rgba,
            });
            self.next_index += 1;
        }
        self.last
            .clone()
            .map(|frame| (frame, self.duration))
            .ok_or_else(|| "No preview frame decoded".into())
    }
}
impl Drop for StreamPreview {
    fn drop(&mut self) {
        self.control.release(self.pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restarting_does_not_reactivate_a_cancelled_request() {
        let control = StreamControl::default();
        let first = control.request_token();
        control.stop();
        control.activate();
        let second = control.request_token();
        assert!(first.load(Ordering::Acquire));
        assert!(!second.load(Ordering::Acquire));
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(
            StreamPreview::open(
                Path::new("source.mp4"),
                RationalTime::ZERO,
                RationalTime::from_integer(30),
                prism_project::ClipTransform::default(),
                prism_project::DEFAULT_SEQUENCE_CANVAS,
                Path::new("/nonexistent/ffmpeg"),
                Path::new("/nonexistent/ffprobe"),
                control,
                &first
            )
            .err()
            .as_deref(),
            Some("Video playback stopped")
        );
    }

    #[test]
    fn preview_dimensions_are_bounded_and_preserve_portrait_sources() -> Result<(), String> {
        assert_eq!(preview_size(3840, 2160)?, (960, 540));
        assert_eq!(preview_size(1080, 1920)?, (303, 540));
        assert_eq!(preview_size(320, 180)?, (320, 180));
        assert!(preview_size(0, 1080).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
    fn continuous_decode_reuses_process_and_stops_it() -> Result<(), Box<dyn std::error::Error>> {
        if std::env::var_os("PRISM_TEST_FFMPEG").is_none() {
            return Ok(());
        }
        let started = std::time::Instant::now();
        let control = StreamControl::default();
        control.activate();
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
        let ffmpeg =
            std::env::var_os("PRISM_FFMPEG").map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from);
        let ffprobe = std::env::var_os("PRISM_FFPROBE")
            .map_or_else(|| PathBuf::from("ffprobe"), PathBuf::from);
        let mut preview = StreamPreview::open(
            &path,
            RationalTime::ZERO,
            RationalTime::new(30_000, 1_001)?,
            prism_project::ClipTransform::default(),
            prism_project::SequenceCanvas::new(320, 180)?,
            &ffmpeg,
            &ffprobe,
            control.clone(),
            &control.request_token(),
        )?;
        let pid = control.pid().ok_or("Missing decoder process")?;
        let (first, _) = preview.frame(RationalTime::ZERO)?;
        let position = RationalTime::new(1, 2)?;
        let frame_rate = RationalTime::new(30_000, 1_001)?;
        assert!(preview.reusable(
            &path,
            position,
            frame_rate,
            prism_project::ClipTransform::default(),
            prism_project::SequenceCanvas::new(320, 180)?
        ));
        assert!(!preview.reusable(
            &path,
            position,
            frame_rate,
            prism_project::ClipTransform {
                opacity: 0.5,
                ..prism_project::ClipTransform::default()
            },
            prism_project::SequenceCanvas::new(320, 180)?
        ));
        let (later, _) = preview.frame(position)?;
        assert_eq!(control.pid(), Some(pid));
        assert_ne!(first.rgba, later.rgba);
        assert!(!preview.reusable(
            &path,
            RationalTime::ZERO,
            frame_rate,
            prism_project::ClipTransform::default(),
            prism_project::SequenceCanvas::new(320, 180)?
        ));
        assert!(!preview.reusable(
            Path::new("other.mp4"),
            position,
            frame_rate,
            prism_project::ClipTransform::default(),
            prism_project::SequenceCanvas::new(320, 180)?
        ));
        assert!(!preview.reusable(
            &path,
            RationalTime::new(5, 1)?,
            frame_rate,
            prism_project::ClipTransform::default(),
            prism_project::SequenceCanvas::new(320, 180)?
        ));
        assert!(!preview.reusable(
            &path,
            position,
            RationalTime::from_integer(25),
            prism_project::ClipTransform::default(),
            prism_project::SequenceCanvas::new(320, 180)?
        ));
        control.stop();
        assert!(control.pid().is_none());
        control.activate();
        assert!(!preview.reusable(
            &path,
            position,
            frame_rate,
            prism_project::ClipTransform::default(),
            prism_project::SequenceCanvas::new(320, 180)?
        ));
        assert!(preview.frame(RationalTime::new(3, 4)?).is_err());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "Continuous video fixture exceeded the 10-second acceptance budget"
        );
        #[cfg(unix)]
        assert!(
            !Command::new("/bin/kill")
                .args(["-0", &pid.to_string()])
                .stderr(Stdio::null())
                .status()?
                .success()
        );
        Ok(())
    }

    /// Plays a 2x clip of a red-then-blue source through one decoder that
    /// steps through the source at half the sequence rate.
    #[test]
    #[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
    fn a_re_timed_clip_plays_through_one_decoder_at_rate_over_speed()
    -> Result<(), Box<dyn std::error::Error>> {
        let (Some(ffmpeg), Some(ffprobe)) = (
            std::env::var_os("PRISM_FFMPEG").map(PathBuf::from),
            std::env::var_os("PRISM_FFPROBE").map(PathBuf::from),
        ) else {
            return Err("PRISM_FFMPEG and PRISM_FFPROBE are required".into());
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let folder =
            std::env::temp_dir().join(format!("prism-speed-stream-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&folder)?;
        let path = folder.join("red-blue.mp4");
        let status = Command::new(&ffmpeg)
            .args(["-v", "error", "-y"])
            .args(["-f", "lavfi", "-i", "color=c=red:s=320x180:r=30:d=1"])
            .args(["-f", "lavfi", "-i", "color=c=blue:s=320x180:r=30:d=1"])
            .args([
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1[v]",
                "-map",
                "[v]",
            ])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()?;
        if !status.success() {
            return Err("could not generate the source".into());
        }
        let control = StreamControl::default();
        control.activate();
        let speed = RationalTime::from_integer(2);
        let sequence_rate = RationalTime::from_integer(30);
        let rate = sequence_rate.checked_mul_ratio(RationalTime::from_integer(1), speed)?;
        let canvas = prism_project::SequenceCanvas::new(320, 180)?;
        let mut preview = StreamPreview::open(
            &path,
            RationalTime::ZERO,
            rate,
            prism_project::ClipTransform::default(),
            canvas,
            &ffmpeg,
            &ffprobe,
            control.clone(),
            &control.request_token(),
        )?;
        let pid = control.pid().ok_or("Missing decoder process")?;
        let redness = |frame: &DecodedVideoFrame| {
            let centre = ((frame.height / 2 * frame.width + frame.width / 2) * 4) as usize;
            i32::from(frame.rgba[centre]) - i32::from(frame.rgba[centre + 2])
        };
        // Sequence frame n plays source time n * speed / 30: red until the
        // source reaches 1 s at sequence frame 15, then blue.
        for n in 0..28_i64 {
            let source = RationalTime::new(n, 30)?
                .checked_mul_ratio(speed, RationalTime::from_integer(1))?;
            assert!(
                preview.reusable(
                    &path,
                    source,
                    rate,
                    prism_project::ClipTransform::default(),
                    canvas
                ) || n == 0
            );
            let (frame, _) = preview.frame(source)?;
            let red = redness(&frame);
            if n <= 13 {
                assert!(red > 150, "frame {n} is red: {red}");
            } else if n >= 16 {
                assert!(red < -150, "frame {n} is blue: {red}");
            }
        }
        assert_eq!(control.pid(), Some(pid), "one decoder for the whole clip");
        drop(preview);
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    /// An interlaced source plays as whole frames (#624): a bar moving
    /// between fields, which combs its edges when woven, shows clean edges
    /// in the stream and in a still.
    #[test]
    #[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
    fn an_interlaced_source_plays_without_combing() -> Result<(), Box<dyn std::error::Error>> {
        let (Some(ffmpeg), Some(ffprobe)) = (
            std::env::var_os("PRISM_FFMPEG").map(PathBuf::from),
            std::env::var_os("PRISM_FFPROBE").map(PathBuf::from),
        ) else {
            return Err("PRISM_FFMPEG and PRISM_FFPROBE are required".into());
        };
        let folder =
            std::env::temp_dir().join(format!("prism-interlaced-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir(&folder)?;
        let path = folder.join("bar.mpg");
        let status = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(
                "color=c=black:s=720x288:r=50:d=2,format=yuv420p,\
                 geq=lum='if(between(X\\,mod(24*N\\,480)\\,mod(24*N\\,480)+200)\\,235\\,16)':cb=128:cr=128,\
                 weave=first_field=top,setfield=tff",
            )
            .args(["-c:v", "mpeg2video", "-b:v", "12M", "-flags", "+ilme+ildct"])
            .arg(&path)
            .status()?;
        if !status.success() {
            return Err("could not generate the source".into());
        }
        // Mean difference between vertically neighbouring pixels' red.
        let comb = |frame: &DecodedVideoFrame| {
            let (width, height) = (frame.width as usize, frame.height as usize);
            let red = |x: usize, y: usize| i32::from(frame.rgba[(y * width + x) * 4]);
            let total: i64 = (0..height - 1)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .map(|(x, y)| i64::from((red(x, y) - red(x, y + 1)).abs()))
                .sum();
            total / i64::try_from(width * (height - 1)).unwrap_or(1)
        };
        let control = StreamControl::default();
        control.activate();
        let canvas = prism_project::SequenceCanvas::new(720, 576)?;
        let rate = RationalTime::from_integer(25);
        let mut preview = StreamPreview::open(
            &path,
            RationalTime::from_integer(1),
            rate,
            prism_project::ClipTransform::default(),
            canvas,
            &ffmpeg,
            &ffprobe,
            control.clone(),
            &control.request_token(),
        )?;
        let (frame, _) = preview.frame(RationalTime::from_integer(1))?;
        assert!(comb(&frame) < 2, "the stream combs: {}", comb(&frame));
        drop(preview);
        let still = still_frame(
            &path,
            (RationalTime::from_integer(1), rate),
            &prism_project::ClipTransform::default().into(),
            canvas,
            &ffmpeg,
        )?;
        assert!(comb(&still) < 2, "the still combs: {}", comb(&still));
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}
