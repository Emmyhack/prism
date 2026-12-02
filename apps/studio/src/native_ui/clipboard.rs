//! Studio timeline clipboard (Task 7): copy, cut and paste of the selected
//! clip and its linked partners. The payload lives only in memory; it is
//! never saved with the project.

use super::link_edits::{insert_split_ids, insert_split_link_ids, overwrite_split_ids};
use super::runtime::NativeExportRuntime;
use super::{Command, PrismStudio};
use prism_commands::{ClipRef, ClipboardPayload, LinkedClipId, PasteMode, SplitLinkId, copy_clips};
use prism_core::{ClipId, LinkId, TrackId};
use prism_project::{Project, Sequence};
use prism_timeline::RationalTime;

#[cfg(test)]
/// The selected clip, addressed by track, in the first sequence.
fn selected(project: &Project, index: i32) -> Result<(&Sequence, ClipRef), String> {
    let sequence = project
        .sequences
        .values()
        .next()
        .ok_or("Open a sequence first")?;
    let index = usize::try_from(index).map_err(|_| "Select a timeline clip first")?;
    let (track_id, clip_id) = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track.id, clip.id)))
        .nth(index)
        .ok_or("Selected clip is no longer available")?;
    Ok((sequence, ClipRef { track_id, clip_id }))
}

#[cfg(test)]
/// Copies the selected clip and its linked partners.
pub(super) fn copy_selected(project: &Project, index: i32) -> Result<ClipboardPayload, String> {
    let (_, clip) = selected(project, index)?;
    copy_refs(project, &[clip])
}

/// Copies `clips` (a selection) and their linked partners.
pub(super) fn copy_refs(project: &Project, clips: &[ClipRef]) -> Result<ClipboardPayload, String> {
    let sequence = project
        .sequences
        .values()
        .next()
        .ok_or("Open a sequence first")?;
    copy_clips(project, sequence.id, clips).map_err(|error| error.to_string())
}

#[cfg(test)]
/// The commands that cut the selected clip and its partners after copying.
pub(super) fn cut_commands(project: &Project, index: i32) -> Result<Vec<Command>, String> {
    let (sequence, clip) = selected(project, index)?;
    Ok(vec![Command::DeleteClips {
        sequence_id: sequence.id,
        clips: vec![clip],
    }])
}

/// Target tracks for every payload clip. The base is the topmost targeted
/// track when any track is targeted, else the first track from which every
/// offset lands on an unlocked track of the copied kind.
fn paste_targets(
    sequence: &Sequence,
    payload: &ClipboardPayload,
    targets: &[TrackId],
) -> Result<(TrackId, Vec<TrackId>), String> {
    // With targets, paste starts at the topmost targeted track only.
    let bases: Vec<usize> = match targets.first() {
        Some(top) => sequence
            .tracks
            .iter()
            .position(|track| track.id == *top)
            .into_iter()
            .collect(),
        None => (0..sequence.tracks.len()).collect(),
    };
    bases
        .into_iter()
        .find_map(|base| {
            let targets = payload
                .clips
                .iter()
                .map(|clip| {
                    let track = sequence.tracks.get(base.checked_add(clip.track_offset)?)?;
                    (track.kind == clip.track_kind && !track.locked).then_some(track.id)
                })
                .collect::<Option<Vec<_>>>()?;
            Some((sequence.tracks[base].id, targets))
        })
        .ok_or_else(|| {
            if targets.is_empty() {
                "No unlocked tracks match the copied clips' track layout".to_owned()
            } else {
                "The copied clips' track layout does not fit from the topmost targeted track"
                    .to_owned()
            }
        })
}

/// The paste command for `payload` at `time`, with fresh IDs for every
/// pasted clip and link and for every clip the paste splits.
pub(super) fn paste_command(
    project: &Project,
    payload: &ClipboardPayload,
    time: RationalTime,
    mode: PasteMode,
    targets: &[TrackId],
) -> Result<Command, String> {
    let sequence = project
        .sequences
        .values()
        .next()
        .ok_or("Open a sequence first")?;
    let (base_track_id, targets) = paste_targets(sequence, payload, targets)?;
    let extent = payload
        .clips
        .iter()
        .filter_map(|clip| {
            super::clip_speed::timeline_length(clip.source_duration, clip.speed)
                .ok()
                .and_then(|length| clip.offset.checked_add(length).ok())
        })
        .max()
        .ok_or("The clipboard is empty")?;
    let end = time
        .checked_add(extent)
        .map_err(|error| error.to_string())?;
    let (split_ids, split_link_ids) = match mode {
        PasteMode::Insert => {
            let split_ids = insert_split_ids(project, sequence, time, &targets);
            let links = insert_split_link_ids(project, sequence, time, &split_ids);
            (split_ids, links)
        }
        PasteMode::Overwrite => (
            overwrite_split_ids(sequence, &targets, time, end),
            Vec::new(),
        ),
    };
    Ok(Command::PasteClips {
        sequence_id: sequence.id,
        payload: payload.clone(),
        time,
        base_track_id,
        mode,
        clip_ids: payload
            .clips
            .iter()
            .map(|clip| LinkedClipId {
                clip_id: clip.source_id,
                new_clip_id: ClipId::new(),
            })
            .collect(),
        link_ids: payload
            .links
            .iter()
            .map(|link| SplitLinkId {
                link_id: link.source_id,
                new_link_id: LinkId::new(),
            })
            .collect(),
        split_ids,
        split_link_ids,
    })
}

impl NativeExportRuntime {
    /// Handles `timeline.copy`, `timeline.cut`, `timeline.paste` (overwrite)
    /// and `timeline.paste_insert`.
    pub(super) fn clipboard_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let index = ui.get_selected_clip_index();
        match command {
            "timeline.copy" | "timeline.cut" => {
                let (payload, cut) = {
                    let project = self.project.borrow();
                    let project = project.as_ref().ok_or("Open a project first")?;
                    let refs =
                        super::selection::group_or_clip(project, &ui.get_selected_clips(), index)?;
                    let payload = copy_refs(project, &refs)?;
                    let cut = (command == "timeline.cut")
                        .then(|| {
                            project.sequences.values().next().map(|sequence| {
                                vec![Command::DeleteClips {
                                    sequence_id: sequence.id,
                                    clips: refs.clone(),
                                }]
                            })
                        })
                        .flatten();
                    (payload, cut)
                };
                let count = payload.clips.len();
                *self.clipboard.borrow_mut() = Some(payload);
                if let Some(commands) = cut {
                    self.commit_commands(ui, commands, "Cut clips")?;
                    ui.set_selected_clip_index(-1);
                    ui.set_selected_clips("".into());
                    self.update_inspector(ui);
                }
                let verb = if command == "timeline.cut" {
                    "Cut"
                } else {
                    "Copied"
                };
                ui.set_feedback(format!("{verb} {count} clip(s)").into());
                Ok(())
            }
            "timeline.paste" | "timeline.paste_insert" => {
                let mode = if command == "timeline.paste" {
                    PasteMode::Overwrite
                } else {
                    PasteMode::Insert
                };
                let command = {
                    let clipboard = self.clipboard.borrow();
                    let payload = clipboard.as_ref().ok_or("Copy or cut clips first")?;
                    let project = self.project.borrow();
                    let project = project.as_ref().ok_or("Open a project first")?;
                    let targets = project
                        .sequences
                        .values()
                        .next()
                        .map(|sequence| {
                            super::targeting::targeted_tracks(sequence, &ui.get_track_targets())
                        })
                        .unwrap_or_default();
                    paste_command(project, payload, self.playhead.get(), mode, &targets)?
                };
                let label = match mode {
                    PasteMode::Overwrite => "Paste clips",
                    PasteMode::Insert => "Paste insert clips",
                };
                self.commit_commands(ui, vec![command], label)
            }
            _ => Err("Unknown clipboard command".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{copy_selected, cut_commands, paste_command};
    use prism_commands::{CommandEngine, PasteMode};
    use prism_project::Project;
    use prism_timeline::RationalTime;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    /// An imported unlinked A/V pair at 0-3 s and a linked pair appended by
    /// Studio at 3-6 s (selection index 1).
    fn project() -> Result<Project, Box<dyn std::error::Error>> {
        let mut project = Project::new("Clipboard");
        super::super::insert_stream_media_into_project(
            &mut project,
            std::path::Path::new("interview.mp4"),
            s(3),
            true,
            true,
            None,
        )?;
        let media_id = *project.media.keys().next().ok_or("missing media")?;
        let append =
            super::super::append_source_commands(&project, media_id, RationalTime::ZERO, s(3))?;
        CommandEngine::execute_transaction(&mut project, "Append", append)?;
        Ok(project)
    }

    fn starts(project: &Project) -> Vec<Vec<RationalTime>> {
        project
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .map(|track| track.clips.iter().map(|clip| clip.timeline_start).collect())
            .collect()
    }

    #[test]
    fn copy_then_paste_overwrite_places_a_linked_pair() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project()?;
        let payload = copy_selected(&project, 1)?;
        assert_eq!(payload.clips.len(), 2, "the linked partner is copied");
        let paste = paste_command(&project, &payload, s(7), PasteMode::Overwrite, &[])?;
        CommandEngine::execute_transaction(&mut project, "Paste", vec![paste])?;
        assert_eq!(
            starts(&project),
            vec![vec![s(0), s(3), s(7)], vec![s(0), s(3), s(7)]]
        );
        assert_eq!(project.clip_links().count(), 3, "import, append and paste");
        Ok(())
    }

    #[test]
    fn cut_then_paste_insert_splits_and_ripples() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project()?;
        let payload = copy_selected(&project, 1)?;
        // Insert into the middle of the linked pair: it splits and ripples.
        let paste = paste_command(&project, &payload, s(4), PasteMode::Insert, &[])?;
        CommandEngine::execute_transaction(&mut project, "Paste insert", vec![paste])?;
        let after_paste = vec![s(0), s(3), s(4), s(7)];
        assert_eq!(starts(&project), vec![after_paste.clone(), after_paste]);
        // Cutting the pasted video (index 2) takes its linked audio too.
        let cut = cut_commands(&project, 2)?;
        CommandEngine::execute_transaction(&mut project, "Cut", cut)?;
        let after_cut = vec![s(0), s(3), s(7)];
        assert_eq!(starts(&project), vec![after_cut.clone(), after_cut]);
        Ok(())
    }

    #[test]
    fn paste_rejects_a_layout_without_matching_tracks() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project()?;
        let payload = copy_selected(&project, 1)?;
        assert_eq!(payload.clips.len(), 2, "video plus linked audio");
        let sequence = project
            .sequences
            .values_mut()
            .next()
            .ok_or("missing sequence")?;
        for track in &mut sequence.tracks {
            track.locked |= track.kind == prism_project::TrackKind::Audio;
        }
        let error = paste_command(&project, &payload, s(7), PasteMode::Overwrite, &[])
            .err()
            .ok_or("paste onto a locked audio track should fail")?;
        assert!(error.contains("No unlocked tracks"));
        Ok(())
    }
}
