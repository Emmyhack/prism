//! Audio mix control commands (Task 8): track gain, pan and solo, clip fades
//! and sequence master gain.
//!
//! Track controls and master gain are mix settings, so they stay editable on
//! locked tracks, like mute. Fades edit a clip, so a locked track rejects
//! them. Every control applies to audio tracks only.

use super::operations::find_track_mut;
use super::{CommandError, Event};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{ClipFades, Ducking, Project, TrackKind, is_valid_gain};
use prism_timeline::RationalTime;

/// An audio mix control change, wrapped by [`super::Command::Audio`].
#[derive(Clone, Copy, Debug)]
pub enum AudioCommand {
    /// Sets an audio track's linear gain (0 to 4).
    SetTrackGain {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Audio track to update.
        track_id: TrackId,
        /// New linear gain.
        gain: f32,
    },
    /// Sets an audio track's stereo pan (-1 left to 1 right).
    SetTrackPan {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Audio track to update.
        track_id: TrackId,
        /// New pan position.
        pan: f32,
    },
    /// Updates a track's stereo width and polarity.
    SetTrackEffects {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Audio track to update.
        track_id: TrackId,
        /// Stereo width from 0 (mono) to 2 (double width).
        stereo_width: f32,
        /// Inverts both channels when true.
        invert_polarity: bool,
    },
    /// Sets or bypasses an audio track's peak limiter.
    SetTrackLimiter {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Audio track to update.
        track_id: TrackId,
        /// Ceiling from -40 to 0 dBFS, or None to bypass.
        ceiling_db: Option<f32>,
    },
    /// Marks an audio track as voice, or sets how it ducks under voice.
    SetTrackDucking {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Audio track to update.
        track_id: TrackId,
        /// Whether the track carries speech other tracks duck under.
        voice: bool,
        /// Ducking settings, or None for no ducking. Not with `voice`.
        ducking: Option<Ducking>,
    },
    /// Solos or unsolos an audio track.
    SetTrackSolo {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Audio track to update.
        track_id: TrackId,
        /// New solo state.
        solo: bool,
    },
    /// Sets the linear fades at an audio clip's start and end.
    SetClipFades {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Unlocked audio track holding the clip.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// Fade-in length; non-negative.
        fade_in: RationalTime,
        /// Fade-out length; non-negative, and the sum fits the clip.
        fade_out: RationalTime,
    },
    /// Sets a sequence's linear master gain (0 to 4).
    SetMasterGain {
        /// Sequence to update.
        sequence_id: SequenceId,
        /// New linear gain.
        gain: f32,
    },
    /// Creates a named project submix bus (IDs 1 through 8; master is implicit).
    CreateSubmix {
        /// Sequence providing the command context.
        sequence_id: SequenceId,
        /// Unused bus number, from 1 to 8.
        submix_id: u8,
    },
    /// Routes an audio track to a submix, or back to master.
    SetTrackSubmix {
        /// Sequence containing the track.
        sequence_id: SequenceId,
        /// Audio track to route.
        track_id: TrackId,
        /// Bus number, or `None` for the master bus.
        submix_id: Option<u8>,
    },
    /// Sets a submix fader and pan.
    SetSubmixControls {
        /// Sequence providing the command context.
        sequence_id: SequenceId,
        /// Bus to change.
        submix_id: u8,
        /// Linear gain from 0 to 4.
        gain: f32,
        /// Stereo pan from -1 to 1.
        pan: f32,
    },
}

/// The outcome of an [`AudioCommand`], wrapped by [`Event::AudioChanged`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AudioEvent {
    /// A track's mix controls changed; read them with `track_audio`.
    TrackAudioChanged {
        /// Updated track.
        track_id: TrackId,
    },
    /// A clip's fades changed.
    ClipFadesChanged {
        /// Updated clip.
        clip_id: ClipId,
        /// New fade-in length.
        fade_in: RationalTime,
        /// New fade-out length.
        fade_out: RationalTime,
    },
    /// A sequence's master gain changed; read it with `master_gain`.
    MasterGainChanged {
        /// Updated sequence.
        sequence_id: SequenceId,
    },
    /// A submix bus was created or its controls changed.
    SubmixChanged {
        /// Updated bus.
        submix_id: u8,
    },
    /// A track was routed to another bus.
    TrackSubmixChanged {
        /// Updated track.
        track_id: TrackId,
    },
}

fn audio_track_mut(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
) -> Result<&mut prism_project::Track, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    if track.kind != TrackKind::Audio {
        return Err(CommandError::InvalidAudio(
            "audio controls apply to audio tracks",
        ));
    }
    Ok(track)
}

fn set_track_effects(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    stereo_width: f32,
    invert_polarity: bool,
) -> Result<AudioEvent, CommandError> {
    audio_track_mut(project, sequence_id, track_id)?;
    if !(0.0..=2.0).contains(&stereo_width) {
        return Err(CommandError::InvalidAudio(
            "stereo width must be from 0% to 200%",
        ));
    }
    let controls = project.track_audio(track_id);
    project.set_track_audio(
        track_id,
        prism_project::TrackAudio {
            stereo_width,
            invert_polarity,
            ..controls
        },
    );
    Ok(AudioEvent::TrackAudioChanged { track_id })
}

fn set_track_limiter(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    ceiling_db: Option<f32>,
) -> Result<AudioEvent, CommandError> {
    audio_track_mut(project, sequence_id, track_id)?;
    if ceiling_db.is_some_and(|db| !(-40.0..=0.0).contains(&db)) {
        return Err(CommandError::InvalidAudio(
            "limiter ceiling must be from -40 to 0 dBFS",
        ));
    }
    let controls = project.track_audio(track_id);
    project.set_track_audio(
        track_id,
        prism_project::TrackAudio {
            limiter_db: ceiling_db,
            ..controls
        },
    );
    Ok(AudioEvent::TrackAudioChanged { track_id })
}

fn set_track_ducking(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    voice: bool,
    ducking: Option<Ducking>,
) -> Result<AudioEvent, CommandError> {
    audio_track_mut(project, sequence_id, track_id)?;
    if voice && ducking.is_some() {
        return Err(CommandError::InvalidAudio(
            "a voice track cannot duck under voice",
        ));
    }
    if ducking.is_some_and(|ducking| !ducking.is_valid()) {
        return Err(CommandError::InvalidAudio(
            "ducking needs depth 1 to 40 dB, threshold -70 to -10 dBFS and fade 10 to 2000 ms",
        ));
    }
    let controls = project.track_audio(track_id);
    project.set_track_audio(
        track_id,
        prism_project::TrackAudio {
            voice,
            ducking,
            ..controls
        },
    );
    Ok(AudioEvent::TrackAudioChanged { track_id })
}

fn set_master_gain(
    project: &mut Project,
    sequence_id: SequenceId,
    gain: f32,
) -> Result<AudioEvent, CommandError> {
    if !project.sequences.contains_key(&sequence_id) {
        return Err(CommandError::SequenceNotFound);
    }
    if !is_valid_gain(gain) {
        return Err(CommandError::InvalidAudio("gain must be from 0 to 4"));
    }
    project.set_master_gain(sequence_id, gain);
    Ok(AudioEvent::MasterGainChanged { sequence_id })
}

pub(super) fn apply(project: &mut Project, command: AudioCommand) -> Result<Event, CommandError> {
    let event = match command {
        AudioCommand::SetTrackGain {
            sequence_id,
            track_id,
            gain,
        } => {
            audio_track_mut(project, sequence_id, track_id)?;
            if !is_valid_gain(gain) {
                return Err(CommandError::InvalidAudio("gain must be from 0 to 4"));
            }
            let controls = project.track_audio(track_id);
            project.set_track_audio(track_id, prism_project::TrackAudio { gain, ..controls });
            AudioEvent::TrackAudioChanged { track_id }
        }
        AudioCommand::SetTrackPan {
            sequence_id,
            track_id,
            pan,
        } => {
            audio_track_mut(project, sequence_id, track_id)?;
            if !(pan.is_finite() && (-1.0..=1.0).contains(&pan)) {
                return Err(CommandError::InvalidAudio("pan must be from -1 to 1"));
            }
            let controls = project.track_audio(track_id);
            project.set_track_audio(track_id, prism_project::TrackAudio { pan, ..controls });
            AudioEvent::TrackAudioChanged { track_id }
        }
        AudioCommand::SetTrackEffects {
            sequence_id,
            track_id,
            stereo_width,
            invert_polarity,
        } => set_track_effects(
            project,
            sequence_id,
            track_id,
            stereo_width,
            invert_polarity,
        )?,
        AudioCommand::SetTrackLimiter {
            sequence_id,
            track_id,
            ceiling_db,
        } => set_track_limiter(project, sequence_id, track_id, ceiling_db)?,
        AudioCommand::SetTrackDucking {
            sequence_id,
            track_id,
            voice,
            ducking,
        } => set_track_ducking(project, sequence_id, track_id, voice, ducking)?,
        AudioCommand::SetTrackSolo {
            sequence_id,
            track_id,
            solo,
        } => {
            audio_track_mut(project, sequence_id, track_id)?;
            let controls = project.track_audio(track_id);
            project.set_track_audio(track_id, prism_project::TrackAudio { solo, ..controls });
            AudioEvent::TrackAudioChanged { track_id }
        }
        AudioCommand::SetClipFades {
            sequence_id,
            track_id,
            clip_id,
            fade_in,
            fade_out,
        } => {
            let track = audio_track_mut(project, sequence_id, track_id)?;
            if track.locked {
                return Err(CommandError::TrackLocked);
            }
            let duration = track
                .clips
                .iter()
                .find(|clip| clip.id == clip_id)
                .ok_or(CommandError::ClipNotFound)?
                .timeline_duration()
                .map_err(|error| CommandError::Commit(error.to_string()))?;
            let fades = ClipFades { fade_in, fade_out };
            if !fades.fits(duration) {
                return Err(CommandError::InvalidAudio(
                    "fades must be non-negative and fit inside the clip",
                ));
            }
            project.set_clip_fades(clip_id, fades);
            AudioEvent::ClipFadesChanged {
                clip_id,
                fade_in,
                fade_out,
            }
        }
        AudioCommand::SetMasterGain { sequence_id, gain } => {
            set_master_gain(project, sequence_id, gain)?
        }
        AudioCommand::CreateSubmix {
            sequence_id,
            submix_id,
        } => {
            if !project.sequences.contains_key(&sequence_id) {
                return Err(CommandError::SequenceNotFound);
            }
            if !(1..=8).contains(&submix_id) || project.audio().submixes.contains_key(&submix_id) {
                return Err(CommandError::InvalidAudio(
                    "submix ID must be unused and from 1 to 8",
                ));
            }
            project.set_audio_submix(
                submix_id,
                Some(prism_project::AudioSubmix {
                    name: format!("Submix {submix_id}"),
                    ..prism_project::AudioSubmix::default()
                }),
            );
            AudioEvent::SubmixChanged { submix_id }
        }
        AudioCommand::SetTrackSubmix {
            sequence_id,
            track_id,
            submix_id,
        } => {
            audio_track_mut(project, sequence_id, track_id)?;
            if submix_id.is_some_and(|id| !project.audio().submixes.contains_key(&id)) {
                return Err(CommandError::InvalidAudio("choose an existing submix"));
            }
            project.set_track_submix(track_id, submix_id);
            AudioEvent::TrackSubmixChanged { track_id }
        }
        AudioCommand::SetSubmixControls {
            sequence_id,
            submix_id,
            gain,
            pan,
        } => {
            if !project.sequences.contains_key(&sequence_id) {
                return Err(CommandError::SequenceNotFound);
            }
            let Some(mut bus) = project.audio().submixes.get(&submix_id).cloned() else {
                return Err(CommandError::InvalidAudio("submix is unavailable"));
            };
            if !is_valid_gain(gain) || !pan.is_finite() || !(-1.0..=1.0).contains(&pan) {
                return Err(CommandError::InvalidAudio(
                    "submix gain or pan is out of range",
                ));
            }
            bus.gain = gain;
            bus.pan = pan;
            project.set_audio_submix(submix_id, Some(bus));
            AudioEvent::SubmixChanged { submix_id }
        }
    };
    Ok(Event::AudioChanged(event))
}
