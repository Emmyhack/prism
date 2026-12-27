//! Transitions at a cut: the video Cross Dissolve, Dip to Black, Dip to
//! White, Dip to Colour, Wipe, Push, Slide, Iris Round, Iris Box and Clock
//! Wipe, and the audio crossfades (Constant Power, Constant Gain and
//! Exponential Fade).

use super::*;
use prism_project::{Clip, TransitionAlignment, TransitionDirection, TransitionSettings};

/// The name a transition kind has in menus and on the timeline.
pub(super) const fn transition_title(kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::Dissolve => "Cross Dissolve",
        TransitionKind::DipToBlack => "Dip to Black",
        TransitionKind::DipToWhite => "Dip to White",
        TransitionKind::Wipe => "Wipe",
        TransitionKind::Push => "Push",
        TransitionKind::Slide => "Slide",
        TransitionKind::DipToColour => "Dip to Colour",
        TransitionKind::IrisRound => "Iris Round",
        TransitionKind::IrisBox => "Iris Box",
        TransitionKind::ClockWipe => "Clock Wipe",
        TransitionKind::ConstantPower => "Constant Power",
        TransitionKind::ConstantGain => "Constant Gain",
        TransitionKind::ExponentialFade => "Exponential Fade",
    }
}

/// The command that sets the selected cut's video transition to `kind` with
/// `settings` (`docs/QUESTIONS.md`, "Wipe, push and slide transitions" and
/// "Iris and clock wipes").
pub(super) fn restyle_command(kind: TransitionKind, settings: TransitionSettings) -> String {
    let [red, green, blue] = settings.colour;
    format!(
        "timeline.restyle_transition.{}.{}.{}.{red:02x}{green:02x}{blue:02x}",
        kind.name(),
        settings.direction.name(),
        settings.softness
    )
}

/// The kind and settings named by a [`restyle_command`].
pub(super) fn parse_restyle_command(command: &str) -> Option<(TransitionKind, TransitionSettings)> {
    let mut parts = command
        .strip_prefix("timeline.restyle_transition.")?
        .split('.');
    let kind = TransitionKind::from_name(parts.next()?)?;
    let direction = TransitionDirection::from_name(parts.next()?)?;
    let softness = parts.next()?.parse().ok()?;
    let hex = parts.next()?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    let colour = [channel(0)?, channel(2)?, channel(4)?];
    parts.next().is_none().then_some((
        kind,
        TransitionSettings {
            direction,
            softness,
            colour,
        },
    ))
}

/// The settings a transition keeps when it becomes `to`: the direction from
/// one moving kind to another, the softness from one soft-edged kind to
/// another, and the colour while it stays a Dip to Colour.
pub(super) fn carried(
    from: TransitionKind,
    settings: TransitionSettings,
    to: TransitionKind,
) -> TransitionSettings {
    TransitionSettings {
        direction: if to.moves() && from.moves() {
            settings.direction
        } else {
            TransitionDirection::default()
        },
        softness: if to.soft_edged() && from.soft_edged() {
            settings.softness
        } else {
            0
        },
        colour: if to == TransitionKind::DipToColour && from == TransitionKind::DipToColour {
            settings.colour
        } else {
            [0; 3]
        },
    }
}

/// What toggling a cut does.
struct CutEdit {
    operations: Vec<Command>,
    label: String,
    /// Feedback when a side of the cut has no spare media.
    note: Option<&'static str>,
}

impl NativeExportRuntime {
    /// Applies `kind` at the cut after the selected clip, or removes the
    /// transition already there. `None` means the track's default: Cross
    /// Dissolve on video, Constant Power on audio. Choosing a different kind
    /// for a cut that already has one replaces it.
    pub(super) fn toggle_transition(
        &self,
        ui: &PrismStudio,
        kind: Option<TransitionKind>,
    ) -> Result<(), String> {
        let selected = usize::try_from(ui.get_selected_clip_index())
            .map_err(|_| "Select a clip at a cut first".to_owned())?;
        let edit = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or_else(|| "No sequence available".to_owned())?;
            self.cut_edit(project, selected, kind)?
        };
        self.commit_commands(ui, edit.operations, &edit.label)?;
        if let Some(note) = edit.note {
            ui.set_feedback(note.into());
        }
        Ok(())
    }

    /// Sets the video transition at the cut after the selected clip to
    /// `kind` with `settings`, in one undoable step.
    pub(super) fn restyle_transition(
        &self,
        ui: &PrismStudio,
        kind: TransitionKind,
        settings: TransitionSettings,
    ) -> Result<(), String> {
        let selected = usize::try_from(ui.get_selected_clip_index())
            .map_err(|_| "Select a clip at a cut first".to_owned())?;
        let operation = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or_else(|| "No sequence available".to_owned())?;
            let sequence = project
                .active_sequence()
                .ok_or_else(|| "No sequence available".to_owned())?;
            let outgoing = sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .nth(selected)
                .ok_or_else(|| "Selected clip is unavailable".to_owned())?;
            let transition = sequence
                .transitions
                .iter()
                .find(|transition| transition.outgoing_clip == outgoing.id)
                .ok_or_else(|| "The cut after the selected clip has no transition".to_owned())?;
            Command::SetTransitionStyle {
                sequence_id: sequence.id,
                transition_id: transition.id,
                kind,
                settings,
            }
        };
        self.commit_commands(
            ui,
            vec![operation],
            &format!("Change {}", transition_title(kind)),
        )
    }

    fn cut_edit(
        &self,
        project: &Project,
        selected: usize,
        kind: Option<TransitionKind>,
    ) -> Result<CutEdit, String> {
        let sequence = project
            .active_sequence()
            .ok_or_else(|| "No sequence available".to_owned())?;
        let (track, clip_index) = sequence
            .tracks
            .iter()
            .flat_map(|track| (0..track.clips.len()).map(move |index| (track, index)))
            .nth(selected)
            .ok_or_else(|| "Selected clip is unavailable".to_owned())?;
        let audio = track.kind == TrackKind::Audio;
        let chosen = kind.unwrap_or(if audio {
            TransitionKind::ConstantPower
        } else {
            TransitionKind::Dissolve
        });
        if chosen.track_kind() != track.kind {
            return Err(if audio {
                "Dissolves require a video track".to_owned()
            } else {
                "Crossfades require an audio track".to_owned()
            });
        }
        let outgoing = &track.clips[clip_index];
        let incoming = track.clips.get(clip_index + 1).ok_or_else(|| {
            format!(
                "Select a clip with an adjacent {} clip after it",
                if audio { "audio" } else { "video" }
            )
        })?;
        let mut operations = Vec::new();
        if let Some(existing) = sequence.transitions.iter().find(|transition| {
            transition.outgoing_clip == outgoing.id && transition.incoming_clip == incoming.id
        }) {
            if !audio && kind.is_some_and(|kind| kind != existing.kind) {
                // Another video kind: changed in place, keeping the
                // duration, and what settings the new kind shares.
                let settings = carried(
                    existing.kind,
                    project.transition_settings(existing.id),
                    chosen,
                );
                return Ok(CutEdit {
                    operations: vec![Command::SetTransitionStyle {
                        sequence_id: sequence.id,
                        transition_id: existing.id,
                        kind: chosen,
                        settings,
                    }],
                    label: format!("Change to {}", transition_title(chosen)),
                    note: None,
                });
            }
            operations.push(Command::DeleteTransition {
                sequence_id: sequence.id,
                transition_id: existing.id,
            });
            if kind.is_none_or(|kind| kind == existing.kind) {
                return Ok(CutEdit {
                    operations,
                    label: format!("Remove {}", transition_title(existing.kind)),
                    note: None,
                });
            }
        }
        let (duration, alignment, held) = self.fit_cut(project, outgoing, incoming)?;
        let replacing = !operations.is_empty();
        operations.push(Command::AddTransition {
            sequence_id: sequence.id,
            id: TransitionId::new(),
            outgoing_clip: outgoing.id,
            incoming_clip: incoming.id,
            duration,
            alignment,
            kind: chosen,
        });
        let note = held.then_some(if audio {
            "Added a crossfade. The outgoing clip has no media after the cut, so it fades out over silence while the incoming clip fades in"
        } else {
            "Added a dissolve. The outgoing clip has no media after the cut, so its last frame is held while the incoming clip fades in"
        });
        Ok(CutEdit {
            operations,
            label: format!(
                "{} {}",
                if replacing { "Change to" } else { "Add" },
                transition_title(chosen)
            ),
            note,
        })
    }

    /// Half a second (15 frames) at the cut, fitted to both clips and to
    /// the spare media either side of it: before the incoming clip's In and
    /// after the outgoing clip's Out (unlimited for a still or a file that
    /// cannot be read).
    fn fit_cut(
        &self,
        project: &Project,
        outgoing: &Clip,
        incoming: &Clip,
    ) -> Result<(RationalTime, TransitionAlignment, bool), String> {
        let wanted = self
            .frame_duration()
            .checked_mul_i64(15)
            .map_err(|error| error.to_string())?
            .min(
                outgoing
                    .timeline_duration()
                    .map_err(|error| error.to_string())?,
            )
            .min(
                incoming
                    .timeline_duration()
                    .map_err(|error| error.to_string())?,
            );
        let head = super::clip_speed::timeline_length(incoming.source_start, incoming.speed)?;
        let tail = project
            .media
            .get(&outgoing.media_id)
            .and_then(|asset| self.source_length_cached(&asset.source_path))
            .map(|length: RationalTime| {
                outgoing
                    .source_start
                    .checked_add(outgoing.source_duration)
                    .and_then(|end| length.checked_sub(end))
                    .ok()
                    .and_then(|spare| {
                        super::clip_speed::timeline_length(spare, outgoing.speed).ok()
                    })
                    .unwrap_or(RationalTime::ZERO)
                    .max(RationalTime::ZERO)
            });
        super::runtime_edit::fit_dissolve(wanted, head, tail, self.frame_duration())
    }
}
