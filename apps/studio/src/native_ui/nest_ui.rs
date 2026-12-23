//! Nested sequences in Studio (`docs/QUESTIONS.md`, "Nested sequences",
//! step 3): placing one sequence inside the open one, opening a nested
//! sequence from its clip, and showing nests in the Project panel.

use super::active_sequence::{ActiveSequence as _, set_active, tabs};
use super::egui_state::MediaCard;
use super::{NativeExportRuntime, PrismStudio, selection, source_edit_commands, targeting};
use prism_commands::{Command, CommandEngine};
use prism_core::{MediaAssetId, SequenceId};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;

/// A nest's streams for source edits: always a picture (an export of a
/// sequence without video is black), sound when the sequence has audio
/// clips, and the sequence's length. `None` for ordinary media.
pub(super) fn streams(
    project: &Project,
    media_id: MediaAssetId,
) -> Option<(bool, bool, Option<RationalTime>)> {
    // An adjustment layer is a picture of any length and no sound.
    if project.is_adjustment_media(media_id) {
        return Some((true, false, None));
    }
    let inner = project.media.get(&media_id)?.nested_sequence()?;
    let sequence = project.sequences.get(&inner)?;
    let audio = sequence
        .tracks
        .iter()
        .any(|track| track.kind == TrackKind::Audio && !track.clips.is_empty());
    Some((true, audio, sequence.duration().ok()))
}

/// Names nests in the Project panel after their sequence, and adjustment
/// layers as such, and shows them as online: they have no file of their own.
pub(super) fn dress_cards(project: &Project, cards: &mut [MediaCard]) {
    for card in cards {
        if card
            .asset_id
            .is_some_and(|id| project.is_adjustment_media(id))
        {
            card.name = ADJUSTMENT_LAYER.into();
            card.offline = false;
            card.file_size = ADJUSTMENT_LAYER.into();
            card.status = "Applies its effects to the tracks beneath".into();
            continue;
        }
        let Some(inner) = card
            .asset_id
            .and_then(|id| project.media.get(&id))
            .and_then(prism_project::MediaAsset::nested_sequence)
        else {
            continue;
        };
        let name = project
            .sequences
            .get(&inner)
            .map_or("Missing sequence", |sequence| sequence.name.as_str());
        card.name = format!("Sequence: {name}").into();
        card.offline = false;
        card.file_size = "Nested sequence".into();
        card.status = "Nested sequence · plays in export".into();
    }
}

/// What the Program monitor says over a nested sequence, which it does not
/// draw yet.
pub(super) const PROGRAM_STATUS: &str =
    "Nested sequence: shown in export; Open Nested Sequence to view it here";

/// What adjustment layers are called in the Project panel and on clips.
pub(super) const ADJUSTMENT_LAYER: &str = "Adjustment Layer";

/// The name of the sequence `asset` nests, or "Adjustment Layer" for an
/// adjustment layer, for clip labels.
pub(super) fn sequence_name<'a>(
    project: &'a Project,
    asset: &prism_project::MediaAsset,
) -> Option<&'a str> {
    if asset.is_adjustment_layer() {
        return Some(ADJUSTMENT_LAYER);
    }
    let inner = asset.nested_sequence()?;
    project
        .sequences
        .get(&inner)
        .map(|sequence| sequence.name.as_str())
}

/// Whether `path` names a nested sequence rather than a file.
pub(super) fn is_nest_path(path: &str) -> bool {
    path.starts_with(prism_project::NESTED_SEQUENCE_SCHEME)
}

/// Whether `path` names an adjustment layer rather than a file.
pub(super) fn is_adjustment_path(path: &str) -> bool {
    path.starts_with(prism_project::ADJUSTMENT_LAYER_SCHEME)
}

impl NativeExportRuntime {
    /// After an edit: rebuilds the Project panel's cards when media came or
    /// went (nesting a sequence adds media; undo removes it), otherwise
    /// refilters them.
    pub(super) fn refresh_cards(&self, ui: &PrismStudio, media_changed: bool) {
        if media_changed {
            self.reset_thumbnails(ui);
        } else {
            self.filter_cards(ui);
        }
    }

    /// Runs `sequence.nest.<tab>` and `clip.open_nest`.
    pub(super) fn nest_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        if command == "clip.open_nest" {
            return self.open_nest(ui);
        }
        let tab = command
            .strip_prefix("sequence.nest.")
            .and_then(|tab| tab.parse::<usize>().ok())
            .ok_or("This command is not available")?;
        self.place_nest(tab, ui)
    }

    /// Overwrites the whole of sequence `tab` into the open sequence at the
    /// playhead, on the targeted tracks, nesting it first if it is not yet.
    fn place_nest(&self, tab: usize, ui: &PrismStudio) -> Result<(), String> {
        let (commands, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let open = *project
                .active_sequence_key()
                .ok_or("Open a sequence first")?;
            let (inner, name) = tabs(project).get(tab).cloned().ok_or("No such sequence")?;
            if inner == open || project.sequence_contains(inner, open) {
                return Err(format!(
                    "{name} already shows this sequence, so it cannot go inside it"
                ));
            }
            let length = project
                .sequences
                .get(&inner)
                .and_then(|sequence| sequence.duration().ok())
                .filter(|length| length.is_positive())
                .ok_or_else(|| format!("{name} is empty"))?;
            let (staged, mut commands, nest) = with_nest(project, inner)?;
            let targets = staged
                .active_sequence()
                .map(|sequence| targeting::targeted_tracks(sequence, &ui.get_track_targets()))
                .unwrap_or_default();
            commands.extend(source_edit_commands(
                &staged,
                nest,
                RationalTime::ZERO,
                length,
                self.playhead.get(),
                true.into(),
                &targets,
            )?);
            (commands, name)
        };
        self.commit_commands(ui, commands, &format!("Insert {name}"))
    }

    /// Opens the sequence that the selected clip nests.
    fn open_nest(&self, ui: &PrismStudio) -> Result<(), String> {
        let inner = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let clip = selection::clip_at(project, ui.get_selected_clip_index())
                .ok_or("Select a nested sequence clip first")?;
            project
                .active_sequence()
                .into_iter()
                .flat_map(|sequence| &sequence.tracks)
                .flat_map(|track| &track.clips)
                .find(|candidate| candidate.id == clip.clip_id)
                .and_then(|clip| project.media.get(&clip.media_id))
                .and_then(prism_project::MediaAsset::nested_sequence)
                .ok_or("The selected clip is not a nested sequence")?
        };
        set_active(Some(inner));
        self.show_open_sequence(ui);
        Ok(())
    }
}

/// The project with `inner` nested (a copy, when it was not yet), the
/// commands that nest it, and the nest's media ID.
fn with_nest(
    project: &Project,
    inner: SequenceId,
) -> Result<(Project, Vec<Command>, MediaAssetId), String> {
    if let Some(nest) = project.nest_of_sequence(inner) {
        return Ok((project.clone(), Vec::new(), nest));
    }
    let nest = MediaAssetId::new();
    let command = || Command::NestSequence {
        id: nest,
        sequence_id: inner,
    };
    let mut staged = project.clone();
    CommandEngine::execute(&mut staged, command()).map_err(|error| error.to_string())?;
    Ok((staged, vec![command()], nest))
}

#[cfg(test)]
#[path = "nest_ui_tests.rs"]
mod tests;
