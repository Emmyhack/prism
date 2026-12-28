//! Playing the Source monitor with sound, so In and Out can be found by ear.
//!
//! The source's audio plays through the same mix engine as Program playback
//! (a one-clip, audio-only sequence of the source file), and its clock drives
//! the Source picture, decoded continuously like Program playback. Silent
//! sources follow the wall clock. Source and Program playback stop each other.

use super::mix_playback::MixPlayback;
use super::{NativeExportRuntime, PrismStudio, media_stream_summary};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{ClipTransform, MediaAsset, Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::path::PathBuf;
use std::time::Instant;

/// A Source monitor that is playing.
pub(super) struct SourcePlayback {
    audio: Option<MixPlayback>,
    started: Instant,
    origin: RationalTime,
    path: Option<PathBuf>,
}

impl NativeExportRuntime {
    /// Plays or stops the Source monitor.
    pub(super) fn toggle_source_playback(&self, ui: &PrismStudio) -> Result<(), String> {
        if self.source_playback.borrow().is_some() {
            self.stop_source_playback(ui);
            return Ok(());
        }
        if !ui.get_source_ready() {
            return Err("Choose source footage in the Project panel first".to_owned());
        }
        self.stop_playback(ui);
        let (in_point, end) = self.source_range();
        let mut origin = self.source_position.get();
        if origin < in_point
            || origin
                .checked_add(self.frame_duration())
                .is_ok_and(|next| next >= end)
        {
            origin = in_point;
        }
        let (asset, has_video, has_audio) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let asset = project
                .media
                .values()
                .nth(
                    usize::try_from(ui.get_selected_media_index())
                        .map_err(|_| "Choose source footage first")?,
                )
                .cloned()
                .ok_or("Choose source footage first")?;
            let (video, audio, _) = media_stream_summary(project, asset.id);
            (asset, video, audio)
        };
        let audio = if has_audio {
            let sound = self.source_sound(&asset)?;
            self.stop_scrub_audio();
            let playback = MixPlayback::start(
                &sound,
                origin,
                &mut self.audio_sources.borrow_mut(),
                (&super::media_tool("ffmpeg"), &super::media_tool("ffprobe")),
            )?;
            if let Some(notice) = &playback.notice {
                ui.set_feedback(notice.clone().into());
            }
            Some(playback)
        } else {
            None
        };
        let path = has_video.then(|| {
            PathBuf::from(if self.use_proxy.get() && self.proxy_is_available(&asset) {
                asset.proxy_path.as_deref().unwrap_or(&asset.source_path)
            } else {
                &asset.source_path
            })
        });
        *self.source_playback.borrow_mut() = Some(SourcePlayback {
            audio,
            started: Instant::now(),
            origin,
            path,
        });
        ui.set_dropped_source_frames(0);
        ui.set_source_playing(true);
        Ok(())
    }

    /// A one-clip project of `asset`'s sound, for Source playback's mix,
    /// heard at the rate set in Interpret Footage (#668).
    fn source_sound(&self, asset: &MediaAsset) -> Result<Project, String> {
        let mut sound = Project::new("Source");
        let (sequence_id, track_id) = (SequenceId::new(), TrackId::new());
        CommandEngine::execute_transaction(
            &mut sound,
            "Source playback",
            vec![
                Command::ImportMedia {
                    id: asset.id,
                    source_path: asset.source_path.clone(),
                },
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Source".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id,
                    id: track_id,
                    kind: TrackKind::Audio,
                },
                Command::InsertClip {
                    sequence_id,
                    track_id,
                    id: ClipId::new(),
                    media_id: asset.id,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: self.source_duration.get(),
                },
                // Heard at the rate set in Interpret Footage (#668).
                Command::SetMediaFrameRate {
                    media_id: asset.id,
                    frame_rate: self
                        .project
                        .borrow()
                        .as_ref()
                        .and_then(|project| project.media_frame_rate(asset.id)),
                },
            ],
        )
        .map_err(|error| error.to_string())?;
        Ok(sound)
    }

    /// Stops Source playback, leaving the picture on the last frame shown.
    pub(super) fn stop_source_playback(&self, ui: &PrismStudio) {
        if self.source_playback.borrow_mut().take().is_some() {
            self.source_preview.invalidate();
            ui.set_source_playing(false);
        }
    }

    /// Advances a playing Source monitor; called from the poll loop.
    pub(super) fn poll_source_playback(&self, ui: &PrismStudio) {
        let state = self.source_playback.borrow().as_ref().map(|playback| {
            let elapsed = match &playback.audio {
                Some(audio) => audio.elapsed(),
                None => RationalTime::new(
                    i64::try_from(playback.started.elapsed().as_millis()).unwrap_or(i64::MAX),
                    1000,
                )
                .ok(),
            };
            (elapsed, playback.origin, playback.path.clone())
        });
        let Some((elapsed, origin, path)) = state else {
            return;
        };
        let Some(elapsed) = elapsed else {
            return; // Audio still buffering.
        };
        let (_, end) = self.source_range();
        let Ok(position) = origin.checked_add(elapsed) else {
            return;
        };
        if position >= end {
            self.stop_source_playback(ui);
            self.source_position.set(
                end.checked_sub(self.frame_duration())
                    .unwrap_or(RationalTime::ZERO)
                    .max(RationalTime::ZERO),
            );
            self.update_source_labels(ui);
            return;
        }
        self.source_position.set(position);
        self.update_source_labels(ui);
        if let Some(path) = path {
            let canvas = SequenceCanvas::new(1920, 1080)
                .map(|canvas| ui.get_source_playback_resolution().canvas(canvas));
            if let Ok(canvas) = canvas {
                // Stepping through the file at the rate it is read at (#668).
                let file_rate = super::preview::source_frame_rate(
                    self.frame_rate(),
                    self.selected_file_speed(ui),
                );
                self.source_preview.request_playback(
                    path,
                    self.selected_file_time(ui, position),
                    file_rate,
                    ClipTransform::default(),
                    position,
                    Vec::new(),
                    canvas,
                );
            }
        }
    }

    /// Where Source playback starts and stops: the marked In and Out, or the
    /// whole clip.
    fn source_range(&self) -> (RationalTime, RationalTime) {
        let (in_point, out_point) = (self.source_in.get(), self.source_out.get());
        if out_point > in_point {
            (in_point, out_point)
        } else {
            (RationalTime::ZERO, self.source_duration.get())
        }
    }
}
