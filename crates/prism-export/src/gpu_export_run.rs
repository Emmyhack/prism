//! The GPU export's processes and frame loop (see `gpu_export.rs`): one
//! `FFmpeg` decoder per picture on screen, `prism-gpu` drawing each frame,
//! and an `FFmpeg` encoder reading the frames from a pipe.

use super::gpu_export::{Decoder, PictureRenderer, Piece};
use super::{ExportCancellation, ExportError, SequenceExportPlan, SequenceMp4ExportRequest};
use prism_gpu::{Adjustment, Backend, FramePlan, FrameRenderer, Layer, Picture, Transition};
use prism_project::ClipTransform;
use prism_timeline::RationalTime;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

/// A running decoder and the last picture it gave.
struct Stream {
    child: Child,
    output: BufReader<ChildStdout>,
    errors: std::thread::JoinHandle<String>,
    last: Option<Picture>,
    pin: Option<prism_render::LayerCornerPin>,
}

impl Stream {
    fn open(ffmpeg: &Path, decoder: &Decoder) -> Result<Self, ExportError> {
        let mut inputs = decoder.input.clone();
        inputs.extend([
            OsString::from("-filter_complex"),
            OsString::from(&decoder.filter),
        ]);
        // An interlaced source is deinterlaced first (#624).
        super::deinterlace::deinterlace_arguments(None, &mut inputs);
        let mut command = Command::new(ffmpeg);
        command
            .args(["-v", "error", "-nostdin"])
            .args(&inputs)
            .args([
                "-map",
                "[out]",
                "-f",
                "image2pipe",
                "-c:v",
                "pam",
                "-pix_fmt",
                "rgba",
                "-",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let output = child
            .stdout
            .take()
            .map(BufReader::new)
            .ok_or(ExportError::InvalidOutput("decoder output"))?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or(ExportError::InvalidOutput("decoder diagnostics"))?;
        let errors = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        Ok(Self {
            child,
            output,
            errors,
            last: None,
            pin: decoder.pin.clone(),
        })
    }

    /// The next picture; past the stream's end its last picture again, as
    /// the export graph's trimmed segments end on their last frame.
    fn next(&mut self) -> Result<Picture, ExportError> {
        match read_pam(&mut self.output)? {
            Some(picture) => {
                let picture = match &mut self.pin {
                    Some(pin) => {
                        let (rgba, width, height) = pin
                            .finish(&picture.rgba, picture.width, picture.height)
                            .ok_or(ExportError::InvalidOutput("a corner-pinned picture"))?;
                        Picture::new(width, height, rgba)
                            .ok_or(ExportError::InvalidOutput("a corner-pinned picture"))?
                    }
                    None => picture,
                };
                self.last = Some(picture.clone());
                Ok(picture)
            }
            None => self.last.clone().ok_or_else(|| self.failure()),
        }
    }

    fn failure(&mut self) -> ExportError {
        let _ = self.child.kill();
        let status = self
            .child
            .wait()
            .ok()
            .and_then(|status| status.code())
            .unwrap_or(-1);
        let errors = std::mem::replace(&mut self.errors, std::thread::spawn(String::new));
        ExportError::Encoder {
            status,
            stderr: errors.join().unwrap_or_default(),
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One PAM picture from `reader`; `None` at the end of the stream.
fn read_pam(reader: &mut impl BufRead) -> Result<Option<Picture>, ExportError> {
    let (mut width, mut height, mut depth) = (0_u32, 0_u32, 0_u32);
    let mut line = String::new();
    let mut started = false;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return if started {
                Err(ExportError::InvalidOutput("a decoded picture ended early"))
            } else {
                Ok(None)
            };
        }
        started = true;
        let mut words = line.split_whitespace();
        let value = |word: Option<&str>| word.and_then(|word| word.parse::<u32>().ok());
        match words.next() {
            Some("WIDTH") => width = value(words.next()).unwrap_or(0),
            Some("HEIGHT") => height = value(words.next()).unwrap_or(0),
            Some("DEPTH") => depth = value(words.next()).unwrap_or(0),
            Some("ENDHDR") => break,
            _ => {}
        }
    }
    if depth != 4 || width == 0 || height == 0 {
        return Err(ExportError::InvalidOutput("a decoded picture is not RGBA"));
    }
    let bytes = usize::try_from(u64::from(width) * u64::from(height) * 4)
        .map_err(|_| ExportError::InvalidVideoSettings)?;
    let mut rgba = vec![0; bytes];
    reader.read_exact(&mut rgba)?;
    Picture::new(width, height, rgba)
        .map(Some)
        .ok_or(ExportError::InvalidOutput("a decoded picture is empty"))
}

/// One track's place in its pieces and the decoders of the piece on screen.
struct Lane {
    pieces: Vec<Piece>,
    current: Option<usize>,
    /// How many frames of the current piece have been drawn.
    drawn: i128,
    streams: Vec<Stream>,
}

impl Lane {
    /// The track's layer at `time`, opening and closing decoders as pieces
    /// begin and end.
    fn layer(
        &mut self,
        ffmpeg: &Path,
        (time, frame_rate): (RationalTime, RationalTime),
    ) -> Result<Option<Layer>, ExportError> {
        let found = self
            .pieces
            .iter()
            .position(|piece| piece.start <= time && time < piece.end);
        if found != self.current {
            self.streams.clear();
            self.current = found;
            self.drawn = 0;
            if let Some(piece) = found.map(|index| &self.pieces[index]) {
                self.streams
                    .push(Stream::open(ffmpeg, &piece.source.decoder)?);
                if let Some(incoming) = &piece.incoming {
                    self.streams
                        .push(Stream::open(ffmpeg, &incoming.source.decoder)?);
                }
            }
        }
        let Some(piece) = self.current.map(|index| &self.pieces[index]) else {
            return Ok(None);
        };
        let picture = self
            .streams
            .first_mut()
            .ok_or(ExportError::InvalidTrackLayout)?
            .next()?;
        let mut layer = Layer::new(
            picture,
            piece.source.transform_at(time),
            prism_compositor_mode(piece.mode),
        );
        if let Some(incoming) = &piece.incoming {
            let picture = self
                .streams
                .get_mut(1)
                .ok_or(ExportError::InvalidTrackLayout)?
                .next()?;
            layer.transition = Some(Box::new(Transition {
                incoming: picture,
                transform: incoming.source.transform_at(time),
                colour: None,
                progress: progress(piece, self.drawn, frame_rate)?,
                kind: incoming.kind,
                settings: incoming.settings,
            }));
        }
        self.drawn += 1;
        Ok(Some(layer))
    }
}

/// How far through `piece`'s transition its frame `drawn` is. Like the
/// export graph, which draws a transition's own frames from its start and
/// then moves them onto the output grid, this counts whole frames from the
/// start even when the transition starts between two frames.
#[allow(clippy::cast_possible_truncation)]
fn progress(piece: &Piece, drawn: i128, frame_rate: RationalTime) -> Result<f32, ExportError> {
    let into = super::title_frames::frame_time(drawn, frame_rate)?;
    let length = piece.end.checked_sub(piece.start)?;
    Ok((into.as_seconds_f64() / length.as_seconds_f64()).clamp(0.0, 1.0) as f32)
}

const fn prism_compositor_mode(mode: prism_project::ClipBlendMode) -> prism_gpu::BlendMode {
    use prism_gpu::BlendMode;
    use prism_project::ClipBlendMode;
    match mode {
        ClipBlendMode::Normal => BlendMode::Normal,
        ClipBlendMode::Multiply => BlendMode::Multiply,
        ClipBlendMode::Screen => BlendMode::Screen,
        ClipBlendMode::Overlay => BlendMode::Overlay,
        ClipBlendMode::Add => BlendMode::Additive,
    }
}

/// A title or caption and the time it shows, `[start, end)`: a still
/// picture, or an animated title drawn at each frame.
struct Overlay {
    start: RationalTime,
    end: RationalTime,
    look: Look,
}

enum Look {
    Still(Picture),
    /// Drawn at each frame as the export graph's title clip is, again only
    /// when its animation state changes.
    Animated(Box<Animated>),
}

struct Animated {
    title: prism_project::Title,
    style: prism_project::TitleStyle,
    drawn: Option<(prism_project::TitleAnimationState, Picture)>,
}

impl Overlay {
    /// The picture at `time`, a frame inside its window.
    fn picture_at(
        &mut self,
        time: RationalTime,
        (width, height): (u32, u32),
    ) -> Result<Picture, ExportError> {
        match &mut self.look {
            Look::Still(picture) => Ok(picture.clone()),
            Look::Animated(animated) => {
                let Animated {
                    title,
                    style,
                    drawn,
                } = animated.as_mut();
                let state = style.animation.state_at(title.start, title.duration, time);
                if let Some((previous, picture)) = drawn.as_ref()
                    && *previous == state
                {
                    return Ok(picture.clone());
                }
                let picture = draw_title(title, style, time, (width, height))?;
                *drawn = Some((state, picture.clone()));
                Ok(picture)
            }
        }
    }
}

/// `title` drawn at `time` on a transparent frame, as the export's title
/// layers are.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn draw_title(
    title: &prism_project::Title,
    style: &prism_project::TitleStyle,
    time: RationalTime,
    (width, height): (u32, u32),
) -> Result<Picture, ExportError> {
    let size = |value: u32| usize::try_from(value).map_err(|_| ExportError::InvalidVideoSettings);
    let mut frame = prism_render::CpuFrame::transparent(size(width)?, size(height)?)
        .map_err(|_| ExportError::InvalidVideoSettings)?;
    prism_render::render_styled_titles(&mut frame, &[(title, style.clone())], time)?;
    let rgba: Vec<u8> = frame
        .pixels
        .iter()
        .flat_map(|pixel| [pixel.red, pixel.green, pixel.blue, pixel.alpha])
        .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    Picture::new(width, height, rgba).ok_or(ExportError::InvalidVideoSettings)
}

/// Every title and caption: still ones drawn once, animated titles left to
/// be drawn at each frame.
fn overlays(
    plan: &SequenceExportPlan,
    (width, height): (u32, u32),
) -> Result<Vec<Overlay>, ExportError> {
    let styled = plan.titles.iter().map(|title| {
        (
            title,
            plan.title_styles
                .get(&title.id)
                .cloned()
                .unwrap_or_default(),
        )
    });
    let captions = plan
        .captions
        .iter()
        .map(|(caption, style)| (caption, style.clone()));
    styled
        .chain(captions)
        .map(|(title, style)| {
            let look = if style.animation.is_animated() {
                Look::Animated(Box::new(Animated {
                    title: title.clone(),
                    style,
                    drawn: None,
                }))
            } else {
                Look::Still(draw_title(title, &style, title.start, (width, height))?)
            };
            Ok(Overlay {
                start: title.start,
                end: title.start.checked_add(title.duration)?,
                look,
            })
        })
        .collect()
}

/// The encoder: raw RGBA frames on its input, with `audio` (the export's
/// mixed sound) and the CPU export's output arguments.
fn encoder(
    ffmpeg: &Path,
    request: &SequenceMp4ExportRequest,
    audio: Option<&Path>,
    output_arguments: Vec<OsString>,
    output: &Path,
) -> Result<Child, ExportError> {
    let rate = format!(
        "{}/{}",
        request.frame_rate.value(),
        request.frame_rate.timescale()
    );
    let mut command = Command::new(ffmpeg);
    command
        .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-s", &format!("{}x{}", request.width, request.height)])
        .args(["-framerate", &rate, "-i", "-"]);
    if let Some(audio) = audio {
        command
            .args([
                "-f",
                "f32le",
                "-ar",
                &prism_audio::MIX_SAMPLE_RATE.to_string(),
            ])
            .args(["-ch_layout", "stereo", "-i"])
            .arg(audio);
    }
    // As the export graph ends: the picture converted to 4:2:0. In the
    // graph each track is converted at its overlay and keeps its decoded
    // chroma siting, which for 4:2:0 H.264 and HEVC is left; raw frames
    // from a pipe have none, and are subsampled centred unless told.
    command.args([
        "-filter_complex",
        "[0:v:0]setparams=chroma_location=left,format=yuv420p[outv]",
        "-map",
        "[outv]",
    ]);
    if audio.is_some() {
        command.args(["-map", "1:a:0"]);
    }
    command
        .args(["-r", &rate])
        .args(output_arguments)
        .arg("-y")
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    Ok(command.spawn()?)
}

/// What the GPU export needs beyond the plan.
pub(super) struct Job<'a> {
    pub(super) ffmpeg: &'a Path,
    pub(super) request: &'a SequenceMp4ExportRequest,
    pub(super) audio: Option<&'a Path>,
    /// Encoder, audio and container arguments, as the CPU export writes them.
    pub(super) output_arguments: Vec<OsString>,
    pub(super) output: &'a Path,
    pub(super) cancellation: Option<&'a ExportCancellation>,
}

/// Draws and encodes every frame of `plan`, returning how the frames were
/// drawn.
pub(super) fn run(
    job: &Job<'_>,
    plan: &SequenceExportPlan,
    (pieces, mut renderer): (Vec<Vec<Piece>>, FrameRenderer),
    progress: &dyn Fn(u8),
) -> Result<PictureRenderer, ExportError> {
    let request = job.request;
    let mut overlays = overlays(plan, (request.width, request.height))?;
    let mut lanes: Vec<Lane> = pieces
        .into_iter()
        .map(|pieces| Lane {
            pieces,
            current: None,
            drawn: 0,
            streams: Vec::new(),
        })
        .collect();
    let mut encoder = encoder(
        job.ffmpeg,
        request,
        job.audio,
        job.output_arguments.clone(),
        job.output,
    )?;
    let errors = encoder
        .stderr
        .take()
        .map(|mut stderr| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = stderr.read_to_string(&mut text);
                text
            })
        })
        .ok_or(ExportError::InvalidOutput("encoder diagnostics"))?;
    let mut grades =
        super::gpu_grades::Grades::new(job.ffmpeg, plan, (request.width, request.height))?;
    let drawn = draw_frames(
        job,
        plan,
        (&mut lanes, &mut overlays, &mut grades),
        &mut renderer,
        &mut encoder,
        progress,
    );
    drop(lanes);
    // A closed pipe means the encoder stopped by itself; its own message
    // says why.
    let encoder_stopped = matches!(
        &drawn,
        Err(ExportError::Io(error)) if error.kind() == std::io::ErrorKind::BrokenPipe
    );
    if drawn.is_err() && !encoder_stopped {
        let _ = encoder.kill();
    }
    drop(encoder.stdin.take());
    let status = encoder.wait()?;
    let stderr = errors.join().unwrap_or_default();
    if encoder_stopped {
        return Err(ExportError::Encoder {
            status: status.code().unwrap_or(-1),
            stderr,
        });
    }
    let backend = drawn?;
    if !status.success() {
        return Err(ExportError::Encoder {
            status: status.code().unwrap_or(-1),
            stderr,
        });
    }
    Ok(match (backend, renderer.fallback()) {
        (Backend::Gpu, _) => PictureRenderer::Gpu,
        (Backend::Cpu, reason) => {
            PictureRenderer::GpuOnCpu(reason.unwrap_or("no GPU is available").to_owned())
        }
    })
}

/// Draws each frame and writes it to the encoder; returns the backend of
/// the last frame drawn.
fn draw_frames(
    job: &Job<'_>,
    plan: &SequenceExportPlan,
    (lanes, overlays, grades): (&mut [Lane], &mut [Overlay], &mut super::gpu_grades::Grades),
    renderer: &mut FrameRenderer,
    encoder: &mut Child,
    progress: &dyn Fn(u8),
) -> Result<Backend, ExportError> {
    let request = job.request;
    let (first, count) =
        super::title_frames::frames_inside(RationalTime::ZERO, plan.duration, request.frame_rate)?;
    let input = encoder
        .stdin
        .as_mut()
        .ok_or(ExportError::InvalidOutput("encoder input"))?;
    let mut backend = Backend::Gpu;
    for index in first..first + count {
        if job
            .cancellation
            .is_some_and(ExportCancellation::is_cancelled)
        {
            return Err(ExportError::Cancelled);
        }
        let time = super::title_frames::frame_time(index, request.frame_rate)?;
        let ahead = i128::try_from(super::gpu_grades::ahead()).unwrap_or(2);
        let coming = (index..(index + ahead).min(first + count))
            .map(|later| super::title_frames::frame_time(later, request.frame_rate))
            .collect::<Result<Vec<_>, _>>()?;
        grades.prepare(&coming);
        let mut layers = Vec::with_capacity(lanes.len() + overlays.len());
        let mut adjustments = Vec::new();
        for (track, lane) in lanes.iter_mut().enumerate() {
            if let Some(layer) = lane.layer(job.ffmpeg, (time, request.frame_rate))? {
                layers.push(layer);
            }
            if let Some((table, opacity, mask)) = grades.grade(track, time)? {
                adjustments.push(Adjustment {
                    beneath: layers.len(),
                    table,
                    opacity,
                    mask,
                });
            }
        }
        for overlay in overlays
            .iter_mut()
            .filter(|overlay| overlay.start <= time && time < overlay.end)
        {
            layers.push(Layer::new(
                overlay.picture_at(time, (request.width, request.height))?,
                ClipTransform::default(),
                prism_gpu::BlendMode::Normal,
            ));
        }
        let frame = FramePlan {
            adjustments,
            width: request.width,
            height: request.height,
            layers,
        };
        let (rgba, drawn_on) = renderer
            .render(&frame)
            .map_err(|error| ExportError::Encoder {
                status: -1,
                stderr: error.to_string(),
            })?;
        backend = drawn_on;
        input.write_all(&rgba)?;
        if count > 0 {
            let done = (index - first + 1) * 80 / count;
            progress(10 + u8::try_from(done).unwrap_or(80));
        }
    }
    Ok(backend)
}
