//! Studio timeline multiselection (Task 7 contract item 9).
//!
//! The selection is Studio state: a set of clip IDs kept in the
//! `selected-clips` UI property (comma-separated canonical UUIDs). The
//! primary `selected-clip-index` still drives the inspector. Group edits go
//! through the engine's `MoveClips` and `DeleteClips`, which add linked
//! partners and validate the final layout.
//!
//! Clicking a grouped clip selects its whole group (`docs/QUESTIONS.md`,
//! "Clip groups"), so every selection edit acts on the group; Alt-click
//! selects the one clip.

use super::PrismStudio;
use super::runtime::NativeExportRuntime;
use super::toolkit::Model;
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipRef, Command};
use prism_core::ClipId;
use prism_project::Project;
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

fn key(clip_id: ClipId) -> String {
    clip_id.as_uuid().to_string()
}

fn parse(text: &str) -> BTreeSet<String> {
    text.split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

fn format(ids: &BTreeSet<String>) -> String {
    ids.iter().cloned().collect::<Vec<_>>().join(",")
}

/// The selected clips: the multiselection with the primary selected clip.
pub(super) fn selected_ids(project: &Project, ui: &PrismStudio) -> BTreeSet<ClipId> {
    let chosen = parse(&ui.get_selected_clips());
    let mut ids: BTreeSet<ClipId> = clips(project)
        .into_iter()
        .filter(|clip| chosen.contains(&key(clip.clip_id)))
        .map(|clip| clip.clip_id)
        .collect();
    if let Some(primary) = clip_at(project, ui.get_selected_clip_index()) {
        ids.insert(primary.clip_id);
    }
    ids
}

/// Every clip of the first sequence in timeline-model order.
fn clips(project: &Project) -> Vec<ClipRef> {
    project
        .active_sequence()
        .into_iter()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| {
            track.clips.iter().map(move |clip| ClipRef {
                track_id: track.id,
                clip_id: clip.id,
            })
        })
        .collect()
}

pub(super) fn clip_at(project: &Project, index: i32) -> Option<ClipRef> {
    clips(project).get(usize::try_from(index).ok()?).copied()
}

/// From the start of the first selected clip to the end of the last: the
/// multiselection, or else the primary selected clip.
pub(super) fn selected_span(
    project: &Project,
    ui: &PrismStudio,
) -> Option<(RationalTime, RationalTime)> {
    let selected = parse(&ui.get_selected_clips());
    let primary = clip_at(project, ui.get_selected_clip_index()).map(|clip| clip.clip_id);
    let mut span: Option<(RationalTime, RationalTime)> = None;
    for clip in project
        .active_sequence()?
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .filter(|clip| {
            if selected.is_empty() {
                Some(clip.id) == primary
            } else {
                selected.contains(&key(clip.id))
            }
        })
    {
        let (start, end) = (clip.timeline_start, clip.timeline_end().ok()?);
        span = Some(span.map_or((start, end), |(from, to)| (from.min(start), to.max(end))));
    }
    span
}

/// Whether `clip_id` is in the selection, for building timeline rows.
pub(super) fn is_selected(ui: &PrismStudio, clip_id: ClipId) -> bool {
    parse(&ui.get_selected_clips()).contains(&key(clip_id))
}

/// Updates each timeline row's `selected` flag from `selected-clips`.
pub(super) fn refresh(ui: &PrismStudio, project: Option<&Project>) {
    let Some(project) = project else {
        return;
    };
    let selected = parse(&ui.get_selected_clips());
    let rows = ui.get_timeline_clips();
    for (index, clip) in clips(project).into_iter().enumerate() {
        if let Some(mut row) = rows.row_data(index) {
            let flag = selected.contains(&key(clip.clip_id));
            if row.selected != flag {
                row.selected = flag;
                rows.set_row_data(index, row);
            }
        }
    }
}

/// `clip_id` and, unless the click asked for one clip, the other clips of
/// its group.
fn with_group(ui: &PrismStudio, project: &Project, clip_id: ClipId) -> BTreeSet<String> {
    match project.group_of_clip(clip_id) {
        Some(group) if !ui.get_select_single_clip() => {
            group.clips.iter().copied().map(key).collect()
        }
        _ => BTreeSet::from([key(clip_id)]),
    }
}

/// A plain click: the selection becomes just the clip at `index`, with its
/// group.
pub(super) fn select_only(ui: &PrismStudio, project: Option<&Project>, index: i32) {
    let selected = project
        .and_then(|project| Some(with_group(ui, project, clip_at(project, index)?.clip_id)))
        .unwrap_or_default();
    ui.set_selected_clips(format(&selected).into());
    refresh(ui, project);
}

/// A Shift/Ctrl/Cmd click: adds or removes the clip at `index`. Returns
/// whether the clip is selected afterwards.
pub(super) fn toggle(ui: &PrismStudio, project: Option<&Project>, index: i32) -> bool {
    let Some(clip) = project.and_then(|project| clip_at(project, index)) else {
        return false;
    };
    let mut selected = parse(&ui.get_selected_clips());
    let added = !selected.contains(&key(clip.clip_id));
    let members = project.map_or_else(BTreeSet::new, |project| {
        with_group(ui, project, clip.clip_id)
    });
    if added {
        selected.extend(members);
    } else {
        selected.retain(|id| !members.contains(id));
    }
    ui.set_selected_clips(format(&selected).into());
    refresh(ui, project);
    added
}

/// Track Select Forward: selects clip `index` and every clip starting at or
/// after it, on every track. Returns how many clips are selected.
pub(super) fn select_forward(ui: &PrismStudio, project: Option<&Project>, index: i32) -> usize {
    let Some(project) = project else {
        return 0;
    };
    let Some(sequence) = project.active_sequence() else {
        return 0;
    };
    let Some(start) = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .nth(usize::try_from(index).unwrap_or(usize::MAX))
        .map(|clip| clip.timeline_start)
    else {
        return 0;
    };
    let selected: BTreeSet<String> = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .filter(|clip| clip.timeline_start >= start)
        .map(|clip| key(clip.id))
        .collect();
    let count = selected.len();
    ui.set_selected_clips(format(&selected).into());
    refresh(ui, Some(project));
    count
}

/// The timeline-model indices of the drawn clips that a marquee touches.
/// The box spans timeline ratios `left..right` and screen rows
/// `top..bottom`, where row `r` covers `r..r + 1`; both may be given in
/// either order.
pub(super) fn indices_in_box(
    ui: &PrismStudio,
    (left, right): (f32, f32),
    (top, bottom): (f32, f32),
) -> Vec<usize> {
    let (left, right) = (left.min(right), left.max(right));
    let (top, bottom) = (top.min(bottom), top.max(bottom));
    let tracks = ui.get_tracks();
    ui.get_timeline_clips()
        .iter()
        .enumerate()
        .filter(|(_, clip)| {
            let Some(track) = usize::try_from(clip.row)
                .ok()
                .and_then(|row| tracks.row_data(row))
            else {
                return false;
            };
            let row = f64::from(track.display_row);
            clip.start_ratio < right
                && clip.start_ratio + clip.width_ratio > left
                && row < f64::from(bottom)
                && row + 1.0 > f64::from(top)
        })
        .map(|(index, _)| index)
        .collect()
}

/// A marquee drag: selects the clips at `indices`, or with `extend` adds
/// them to the selection. Returns the selection's size.
pub(super) fn select_indices(
    ui: &PrismStudio,
    project: Option<&Project>,
    indices: &[usize],
    extend: bool,
) -> usize {
    let Some(project) = project else {
        return 0;
    };
    let all = clips(project);
    let mut selected = if extend {
        parse(&ui.get_selected_clips())
    } else {
        BTreeSet::new()
    };
    for clip in indices.iter().filter_map(|index| all.get(*index)) {
        selected.extend(with_group(ui, project, clip.clip_id));
    }
    let count = selected.len();
    ui.set_selected_clips(format(&selected).into());
    refresh(ui, Some(project));
    count
}

/// The selected clips that still exist, in timeline order.
pub(super) fn selected_refs(project: &Project, text: &str) -> Vec<ClipRef> {
    let selected = parse(text);
    clips(project)
        .into_iter()
        .filter(|clip| selected.contains(&key(clip.clip_id)))
        .collect()
}

/// The group a clip edit at `index` applies to: the whole selection when it
/// holds two or more clips including that one, else `None`.
pub(super) fn group(project: &Project, text: &str, index: i32) -> Option<Vec<ClipRef>> {
    let clip = clip_at(project, index)?;
    let refs = selected_refs(project, text);
    (refs.len() >= 2 && refs.contains(&clip)).then_some(refs)
}

/// The clips a clipboard copy or cut takes: the group, else the clip itself.
pub(super) fn group_or_clip(
    project: &Project,
    text: &str,
    index: i32,
) -> Result<Vec<ClipRef>, String> {
    if let Some(refs) = group(project, text, index) {
        return Ok(refs);
    }
    clip_at(project, index)
        .map(|clip| vec![clip])
        .ok_or_else(|| "Select a timeline clip first".to_owned())
}

/// The command that deletes a group: `DeleteClips`, or `RippleDeleteClips`
/// for a ripple delete.
pub(super) fn delete_group(
    project: &Project,
    refs: Vec<ClipRef>,
    ripple: bool,
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    if ripple {
        // One step: each clip closes its own gap on its own track, so clips
        // cut at the same times on several tracks (two speakers) stay in
        // sync, and other sync-locked tracks close the same range.
        return Ok(vec![Command::RippleDeleteClips {
            sequence_id: sequence.id,
            clips: refs,
        }]);
    }
    Ok(vec![Command::DeleteClips {
        sequence_id: sequence.id,
        clips: refs,
    }])
}

/// `MoveClips` moving the group so the dragged clip starts at `target`.
pub(super) fn move_group(
    project: &Project,
    refs: Vec<ClipRef>,
    dragged: ClipId,
    target: RationalTime,
) -> Result<Command, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let start = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == dragged)
        .map(|clip| clip.timeline_start)
        .ok_or("Selected clip is no longer available")?;
    let delta = target
        .checked_sub(start)
        .map_err(|error| error.to_string())?;
    Ok(Command::MoveClips {
        sequence_id: sequence.id,
        clips: refs,
        delta,
    })
}

/// `SetClipTransform` for every video clip in `refs`; audio clips are
/// skipped. Fails when the selection holds no video clip.
pub(super) fn transform_commands(
    project: &Project,
    refs: &[ClipRef],
    transform: impl Fn(prism_project::ClipTransform) -> prism_project::ClipTransform,
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let commands: Vec<Command> = refs
        .iter()
        .filter_map(|reference| {
            let track = sequence.tracks.iter().find(|track| {
                track.id == reference.track_id && track.kind == prism_project::TrackKind::Video
            })?;
            let clip = track
                .clips
                .iter()
                .find(|clip| clip.id == reference.clip_id)?;
            Some(Command::SetClipTransform {
                sequence_id: sequence.id,
                track_id: track.id,
                clip_id: clip.id,
                transform: transform(clip.transform),
            })
        })
        .collect();
    if commands.is_empty() {
        return Err("Visual transforms require a video clip".to_owned());
    }
    Ok(commands)
}

impl NativeExportRuntime {
    /// The multiselection the primary selected clip belongs to, if any.
    pub(super) fn selection_group(&self, ui: &PrismStudio) -> Option<Vec<ClipRef>> {
        let project = self.project.borrow();
        group(
            project.as_ref()?,
            &ui.get_selected_clips(),
            ui.get_selected_clip_index(),
        )
    }

    /// Deletes the whole multiselection (with linked partners) atomically.
    pub(super) fn delete_selection(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let refs = self
            .selection_group(ui)
            .ok_or("Select two or more clips first")?;
        let count = refs.len();
        let operation = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            delete_group(project, refs, command == "timeline.ripple_delete")?
        };
        let label = if command == "timeline.ripple_delete" {
            format!("Ripple delete {count} clips")
        } else {
            format!("Delete {count} clips")
        };
        self.commit_commands(ui, operation, &label)?;
        ui.set_selected_clip_index(-1);
        ui.set_selected_clips("".into());
        self.update_inspector(ui);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{delete_group, group, group_or_clip, key, move_group};
    use crate::native_ui::active_sequence::ActiveSequence as _;
    use prism_commands::CommandEngine;
    use prism_project::Project;
    use prism_timeline::RationalTime;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    /// Unlinked pair at 0-3 s (indexes 0 and 2) and a linked pair at 3-6 s
    /// (indexes 1 and 3).
    fn project() -> Result<Project, Box<dyn std::error::Error>> {
        let mut project = Project::new("Selection");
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

    fn text(project: &Project, indexes: &[usize]) -> String {
        let clips = super::clips(project);
        indexes
            .iter()
            .map(|index| key(clips[*index].clip_id))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn video_starts(project: &Project) -> Vec<RationalTime> {
        project.active_sequence().map_or_else(Vec::new, |sequence| {
            sequence.tracks[0]
                .clips
                .iter()
                .map(|clip| clip.timeline_start)
                .collect()
        })
    }

    #[test]
    fn groups_need_two_clips_including_the_edited_one() -> Result<(), Box<dyn std::error::Error>> {
        let project = project()?;
        assert!(group(&project, &text(&project, &[0]), 0).is_none());
        assert!(group(&project, &text(&project, &[0, 1]), 3).is_none());
        assert_eq!(
            group(&project, &text(&project, &[0, 1]), 1).map(|g| g.len()),
            Some(2)
        );
        assert_eq!(group_or_clip(&project, "", 2)?.len(), 1);
        Ok(())
    }

    #[test]
    fn group_transform_applies_to_selected_video_clips_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project()?;
        // Indexes 0 and 1 are the two video clips, 2 and 3 their audio.
        let refs = group(&project, &text(&project, &[0, 1, 2]), 0).ok_or("missing group")?;
        let transform = prism_project::ClipTransform {
            scale_x: 0.5,
            scale_y: 0.5,
            ..prism_project::ClipTransform::default()
        };
        let commands = super::transform_commands(&project, &refs, |_| transform)?;
        assert_eq!(commands.len(), 2, "the audio clip is skipped");
        CommandEngine::execute_transaction(&mut project, "Transform selection", commands)?;
        let sequence = project.active_sequence().ok_or("missing sequence")?;
        assert!(
            sequence.tracks[0]
                .clips
                .iter()
                .all(|clip| clip.transform == transform)
        );
        let audio_only = group(&project, &text(&project, &[2, 3]), 2).ok_or("missing group")?;
        assert!(super::transform_commands(&project, &audio_only, |_| transform).is_err());
        Ok(())
    }

    #[test]
    fn group_move_delete_and_ripple_apply_to_the_selection_and_partners()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project()?;
        // Both video clips: moving the second one to 4 s moves both by 1 s,
        // and the linked audio of the second follows.
        let refs = group(&project, &text(&project, &[0, 1]), 1).ok_or("missing group")?;
        let dragged = refs[1].clip_id;
        let command = move_group(&project, refs, dragged, s(4))?;
        CommandEngine::execute_transaction(&mut project, "Move selection", vec![command])?;
        assert_eq!(video_starts(&project), vec![s(1), s(4)]);

        let refs = group(&project, &text(&project, &[0, 1]), 0).ok_or("missing group")?;
        // Ripple delete closes each selected clip's gap on its own track, in
        // one engine command for the whole selection.
        let mut rippled = project.clone();
        let commands = delete_group(&rippled, refs.clone(), true)?;
        assert!(matches!(
            commands.as_slice(),
            [prism_commands::Command::RippleDeleteClips { clips, .. }] if clips.len() == refs.len()
        ));
        CommandEngine::execute_transaction(&mut rippled, "Ripple delete selection", commands)?;
        assert!(video_starts(&rippled).is_empty());
        let commands = delete_group(&project, refs, false)?;
        CommandEngine::execute_transaction(&mut project, "Delete selection", commands)?;
        assert!(video_starts(&project).is_empty());
        Ok(())
    }
}
