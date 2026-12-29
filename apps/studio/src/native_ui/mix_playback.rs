//! Program playback through the shared mix (Task 8 contract items 7 and 8).
//!
//! Playing starts a [`PlaybackSession`] on the system audio device (or a
//! simulated device when none is usable, and always in tests). Its audio
//! master clock drives the playhead, so picture follows what is audible,
//! including for sequences without audio, which play a silent mix. Edits
//! made while playing send a new plan that crossfades in instead of
//! restarting playback.
//!
//! Studio's chunk cache lives only for the session, so sources are keyed by
//! a SHA-256 digest of their path, size and modification time rather than of
//! their full contents, which would stall the UI for large media. A changed
//! file gets a new key.

use super::PrismStudio;
use super::runtime::NativeExportRuntime;
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_audio_output::{
    AudioMasterClock, CpalOutput, PlaybackPlan, PlaybackSession, SessionConfig, SimulatedDevice,
};
use prism_core::MediaAssetId;
use prism_media::{FfmpegReferenceDecoder, FfprobeInspector, StreamKind};
use prism_playback::{
    AudioSource, AudioSourceKey, FfmpegChunkDecoder, audible_tracks, build_mix_plan,
};
use prism_project::Project;
use prism_timeline::RationalTime;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// How long the device may go without a callback before playback stops.
const STALL: Duration = Duration::from_secs(2);

/// What drives the session's consumer; held only so it stops on drop.
enum Output {
    Device {
        _stream: CpalOutput,
    },
    Simulated {
        _device: SimulatedDevice,
    },
    #[cfg(test)]
    Detached {
        _consumer: prism_audio_output::OutputConsumer,
    },
}

/// A running Program playback. Field order matters: the device stops
/// before the session's output thread is joined.
pub(super) struct MixPlayback {
    _output: Output,
    session: PlaybackSession,
    clock: AudioMasterClock,
    start_frame: i64,
    last_callbacks: std::cell::Cell<(u64, Instant)>,
    /// Shown once when the system device could not be used.
    pub(super) notice: Option<String>,
}

fn frame_of(time: RationalTime) -> i64 {
    time.to_ticks(48_000, prism_timeline::RoundingMode::NearestTiesAway)
        .unwrap_or(0)
}

impl MixPlayback {
    /// Starts playing `project`'s first sequence from `playhead`.
    pub(super) fn start(
        project: &Project,
        playhead: RationalTime,
        sources: &mut SourceTable,
        tools: (&Path, &Path),
    ) -> Result<Self, String> {
        let (plan, plan_notice) = playback_plan(project, sources, tools.1)?;
        let start_frame = frame_of(playhead);
        let decoder = FfmpegChunkDecoder::new(
            FfmpegReferenceDecoder::new(tools.0),
            Duration::from_secs(30),
        );
        let (session, consumer) =
            PlaybackSession::start(start_frame, plan, decoder, SessionConfig::default());
        let clock = session.clock();
        let simulated = |consumer| {
            let clock = clock.clone();
            Output::Simulated {
                _device: SimulatedDevice::start(consumer, 512, 0, move || clock.now_nanos()),
            }
        };
        let forced = cfg!(test)
            || std::env::var_os("PRISM_AUDIO_OUTPUT").is_some_and(|value| value == "simulated");
        let (output, notice) = if forced {
            (simulated(consumer), plan_notice)
        } else {
            match CpalOutput::start(consumer, clock.clone()) {
                Ok(device) => (Output::Device { _stream: device }, plan_notice),
                Err(error) => (
                    simulated(session.consumer(SessionConfig::default().max_device_block_frames)),
                    Some(format!("{error} · playing without sound")),
                ),
            }
        };
        session.play();
        Ok(Self {
            _output: output,
            session,
            clock,
            start_frame,
            last_callbacks: std::cell::Cell::new((0, Instant::now())),
            notice,
        })
    }

    /// A session whose device never runs, so its clock never starts.
    #[cfg(test)]
    pub(super) fn detached(project: &Project, sources: &mut SourceTable) -> Result<Self, String> {
        let (plan, _) = playback_plan(project, sources, &super::media_tool("ffprobe"))?;
        let decoder = FfmpegChunkDecoder::new(
            FfmpegReferenceDecoder::new(super::media_tool("ffmpeg")),
            Duration::from_secs(30),
        );
        let (session, consumer) =
            PlaybackSession::start(0, plan, decoder, SessionConfig::default());
        session.play();
        Ok(Self {
            _output: Output::Detached {
                _consumer: consumer,
            },
            clock: session.clock(),
            session,
            start_frame: 0,
            last_callbacks: std::cell::Cell::new((0, Instant::now())),
            notice: None,
        })
    }

    /// Plays on from `playhead` at `rate` timeline frames per output frame,
    /// for a J/L shuttle (negative is backward).
    pub(super) fn shuttle(&self, playhead: RationalTime, rate: i64) {
        self.session.seek_at_rate(frame_of(playhead), rate);
    }

    /// Plays `frames` of sound from `at` at `rate`, then falls silent: a
    /// scrub burst.
    pub(super) fn burst(&self, at: RationalTime, rate: i64, frames: usize) {
        self.session.burst(frame_of(at), rate, frames);
    }

    /// Where the sound is now, or `None` before the first audio of the
    /// session has played.
    pub(super) fn position(&self) -> Option<RationalTime> {
        let sample = self.clock.sample();
        let position = self.clock.position_frames();
        if !sample.advancing && position == self.start_frame {
            return None;
        }
        RationalTime::new(position.max(0), 48_000).ok()
    }

    /// Time played since the start, or `None` while the first audio is
    /// still buffering.
    pub(super) fn elapsed(&self) -> Option<RationalTime> {
        let sample = self.clock.sample();
        let position = self.clock.position_frames();
        if !sample.advancing && position <= self.start_frame {
            return None;
        }
        RationalTime::new((position - self.start_frame).max(0), 48_000).ok()
    }

    /// The latest track and master levels of the playing mix.
    pub(super) fn meters(&self) -> prism_audio_output::MeterSnapshot {
        self.session.meters().snapshot()
    }

    /// Starts the loudness readings again.
    pub(super) fn reset_loudness(&self) {
        self.session.reset_loudness();
    }

    /// Whether the device has stopped calling back while playing.
    pub(super) fn stalled(&self) -> bool {
        let callbacks = self.clock.callbacks();
        let (seen, since) = self.last_callbacks.get();
        if callbacks != seen {
            self.last_callbacks.set((callbacks, Instant::now()));
            return false;
        }
        since.elapsed() > STALL
    }

    /// Sends the edited project's plan; it crossfades in.
    pub(super) fn update(
        &self,
        project: &Project,
        sources: &mut SourceTable,
        ffprobe: &Path,
    ) -> Result<(), String> {
        let (plan, notice) = playback_plan(project, sources, ffprobe)?;
        self.session.set_plan(plan);
        notice.map_or(Ok(()), Err)
    }
}

/// Resolved audio sources, reused while their files are unchanged.
#[derive(Default)]
pub(super) struct SourceTable {
    entries: BTreeMap<PathBuf, (u64, Option<SystemTime>, Option<AudioSource>)>,
}

impl SourceTable {
    /// The audio source for `path`, or `None` for media without audio.
    fn resolve(&mut self, path: &Path, ffprobe: &Path) -> Result<Option<AudioSource>, String> {
        let metadata = std::fs::metadata(path)
            .map_err(|error| format!("Audio source {} is unavailable: {error}", path.display()))?;
        let (size, modified) = (metadata.len(), metadata.modified().ok());
        if let Some((cached_size, cached_modified, source)) = self.entries.get(path)
            && *cached_size == size
            && *cached_modified == modified
        {
            return Ok(source.clone());
        }
        let channels = FfprobeInspector::new(ffprobe)
            .inspect(path)
            .map_err(|error| format!("Could not inspect audio in {}: {error}", path.display()))?
            .streams
            .iter()
            .find_map(|stream| match &stream.kind {
                StreamKind::Audio(audio) => Some(audio.channels.unwrap_or(2)),
                _ => None,
            });
        let source = channels.map(|channels| {
            let nanos = modified
                .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map_or(0, |time| time.as_nanos());
            let digest = Sha256::digest(format!("{}\0{size}\0{nanos}", path.display()));
            AudioSource {
                path: path.to_path_buf(),
                key: AudioSourceKey {
                    sha256: digest
                        .iter()
                        .fold(String::with_capacity(64), |mut hex, byte| {
                            let _ = write!(hex, "{byte:02x}");
                            hex
                        }),
                    byte_length: size,
                    audio_ordinal: 0,
                    speed: prism_timeline::RationalTime::from_integer(1),
                    maintain_pitch: true,
                },
                channels,
            }
        });
        self.entries
            .insert(path.to_path_buf(), (size, modified, source.clone()));
        Ok(source)
    }
}

/// The audible mix of the project's first sequence. Sources that are
/// offline or cannot be inspected play as silence; the first such problem
/// is returned as a notice.
pub(super) fn playback_plan(
    project: &Project,
    sources: &mut SourceTable,
    ffprobe: &Path,
) -> Result<(PlaybackPlan, Option<String>), String> {
    // Sources read at an assumed frame rate play as speed (#668).
    // Interpreted sources at file time, disabled clips left out (#682).
    let conformed = project.for_output().map_err(|error| error.to_string())?;
    let project = conformed.as_ref().unwrap_or(project);
    let Some(sequence) = project.active_sequence() else {
        return Ok((PlaybackPlan::silent(), None));
    };
    let mut notice = None;
    let mut resolved: BTreeMap<MediaAssetId, AudioSource> = BTreeMap::new();
    for clip in audible_tracks(project, sequence).flat_map(|track| &track.clips) {
        if resolved.contains_key(&clip.media_id) {
            continue;
        }
        let Some(asset) = project.media.get(&clip.media_id) else {
            continue;
        };
        match sources.resolve(Path::new(&asset.source_path), ffprobe) {
            Ok(Some(source)) => {
                resolved.insert(clip.media_id, source);
            }
            Ok(None) => {}
            Err(error) => {
                notice.get_or_insert(format!("{error} · it plays silent"));
            }
        }
    }
    let (plan, keys) =
        build_mix_plan(project, sequence.id, &resolved).map_err(|error| error.to_string())?;
    let by_key: BTreeMap<&AudioSourceKey, &AudioSource> = resolved
        .values()
        .map(|source| (&source.key, source))
        .collect();
    let sources = keys
        .iter()
        .filter_map(|key| {
            // A re-timed clip's stream reads the same file under its own key.
            by_key
                .get(&key.at_normal_speed())
                .map(|source| AudioSource {
                    key: key.clone(),
                    ..(*source).clone()
                })
        })
        .collect();
    // Plan tracks are the audible tracks in order (see `update_meters`).
    let track_keys = audible_tracks(project, sequence)
        .map(|track| track.id.as_uuid().as_u128())
        .collect();
    Ok((
        PlaybackPlan {
            plan,
            sources,
            track_keys,
        },
        notice,
    ))
}

impl NativeExportRuntime {
    /// Starts shuttle sound from the playhead at `rate`.
    pub(super) fn start_shuttle_audio(&self, rate: i64) -> Result<MixPlayback, String> {
        self.stop_scrub_audio();
        let playback = self.start_mix_session()?;
        playback.shuttle(self.playhead.get(), rate);
        Ok(playback)
    }

    /// Starts a mix session from the playhead, for a shuttle or scrubbing.
    pub(super) fn start_mix_session(&self) -> Result<MixPlayback, String> {
        let project = self.project.borrow();
        let Some(project) = project.as_ref() else {
            return Err("No project is open".to_owned());
        };
        let project = self.with_nest_renders(project);
        MixPlayback::start(
            &project,
            self.playhead.get(),
            &mut self.audio_sources.borrow_mut(),
            (&super::media_tool("ffmpeg"), &super::media_tool("ffprobe")),
        )
    }

    /// Starts Program playback audio from the playhead.
    pub(super) fn start_audio_playback(&self, ui: &PrismStudio) -> Result<(), String> {
        self.stop_audio_preview();
        self.stop_scrub_audio();
        let project = self.project.borrow();
        let Some(project) = project.as_ref() else {
            return Ok(());
        };
        let project = self.with_nest_renders(project);
        let playback = MixPlayback::start(
            &project,
            self.playhead.get(),
            &mut self.audio_sources.borrow_mut(),
            (&super::media_tool("ffmpeg"), &super::media_tool("ffprobe")),
        )?;
        if let Some(notice) = &playback.notice {
            ui.set_feedback(notice.clone().into());
        }
        *self.mix_playback.borrow_mut() = Some(playback);
        Ok(())
    }

    /// Stops Program playback audio.
    pub(super) fn stop_audio_preview(&self) {
        self.mix_playback.borrow_mut().take();
    }

    /// After an edit while playing, crossfades to the edited mix.
    pub(super) fn refresh_playback_mix(&self, ui: &PrismStudio, project: &Project) {
        let playback = self.mix_playback.borrow();
        let Some(playback) = playback.as_ref() else {
            return;
        };
        if let Err(error) = playback.update(
            &self.with_nest_renders(project),
            &mut self.audio_sources.borrow_mut(),
            &super::media_tool("ffprobe"),
        ) {
            ui.set_feedback(format!("Could not update playback audio: {error}").into());
        }
    }
}
