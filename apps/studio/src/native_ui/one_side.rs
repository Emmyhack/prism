//! Editing one side of a link (#636): with Linked Selection off, or after
//! an Alt/Option-click, clip edits apply to the selected clips alone.
//!
//! Studio's edit builders stop adding linked partners
//! ([`active`] makes `link_edits::linked_peers` and the aligned picture and
//! sound lookup find none), and [`wrap`] turns the edit into one undoable
//! step that unlinks the selected clips' link groups, makes the edit and
//! links the members that remain under the same link IDs. The clips stay
//! linked, so a plain click edits them together again
//! (`docs/QUESTIONS.md`, "Linked Selection (#636)").

use super::{PrismStudio, selection};
use prism_commands::Command;
use prism_core::{ClipId, LinkId};
use prism_project::Project;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Whether clip edits apply to one side of a link: Linked Selection is off,
/// or the last clip click held Alt/Option.
pub(super) fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// Brings [`active`] up to date with the toggle and the last click.
pub(super) fn sync(ui: &PrismStudio) {
    ACTIVE.with(|cell| cell.set(!ui.get_linked_selection() || ui.get_select_single_clip()));
}

/// Edits that the engine applies to a clip's whole link group.
fn expands_links(command: &Command) -> bool {
    match command {
        Command::SplitClip { linked_ids, .. } | Command::DuplicateClip { linked_ids, .. } => {
            linked_ids.is_empty()
        }
        Command::MoveClip { .. }
        | Command::MoveClips { .. }
        | Command::MoveClipToTrack { .. }
        | Command::TrimClip { .. }
        | Command::RippleTrim { .. }
        | Command::RippleTrimClips { .. }
        | Command::SlipClip { .. }
        | Command::SlideEdit { .. }
        | Command::RollEdit { .. }
        | Command::DeleteClip { .. }
        | Command::DeleteClips { .. }
        | Command::RippleDelete { .. }
        | Command::RippleDeleteClips { .. }
        | Command::SetClipSpeed { .. } => true,
        _ => false,
    }
}

/// Edits that keep their own link, group or range bookkeeping, which an
/// unlink first would break: these stay linked.
fn keeps_links(command: &Command) -> bool {
    matches!(
        command,
        Command::LinkClips { .. }
            | Command::UnlinkClips { .. }
            | Command::GroupClips { .. }
            | Command::UngroupClips { .. }
            | Command::InsertEdit { .. }
            | Command::OverwriteEdit { .. }
            | Command::LiftRange { .. }
            | Command::ExtractRange { .. }
            | Command::PasteClips { .. }
    )
}

/// The clips `command` deletes.
fn deleted_clips(command: &Command) -> Vec<ClipId> {
    match command {
        Command::DeleteClip { clip_id, .. } | Command::RippleDelete { clip_id, .. } => {
            vec![*clip_id]
        }
        Command::DeleteClips { clips, .. } | Command::RippleDeleteClips { clips, .. } => {
            clips.iter().map(|clip| clip.clip_id).collect()
        }
        _ => Vec::new(),
    }
}

/// `commands` as one step that edits `selected` without their linked
/// partners: unlink their groups, edit, then link the members that remain.
/// Unchanged when there is nothing to unlink.
pub(super) fn wrap(
    project: &Project,
    selected: &BTreeSet<ClipId>,
    commands: Vec<Command>,
) -> Vec<Command> {
    if !commands.iter().any(expands_links) || commands.iter().any(keeps_links) {
        return commands;
    }
    let links: BTreeMap<LinkId, _> = selected
        .iter()
        .filter_map(|clip_id| project.link_of_clip(*clip_id))
        .map(|link| (link.id, link.clone()))
        .collect();
    if links.is_empty() {
        return commands;
    }
    let unlink: Vec<Command> = links
        .values()
        .map(|link| Command::UnlinkClips {
            sequence_id: link.sequence_id,
            link_id: link.id,
        })
        .collect();
    // Moves, trims, splits and speed changes keep every clip's ID; only
    // deletes remove members.
    let deleted: BTreeSet<ClipId> = commands.iter().flat_map(deleted_clips).collect();
    let relink: Vec<Command> = links
        .values()
        .filter_map(|link| {
            let remaining: Vec<ClipId> = link
                .clips
                .iter()
                .filter(|clip_id| !deleted.contains(clip_id))
                .copied()
                .collect();
            (remaining.len() >= 2).then_some(Command::LinkClips {
                sequence_id: link.sequence_id,
                link_id: link.id,
                clip_ids: remaining,
            })
        })
        .collect();
    unlink.into_iter().chain(commands).chain(relink).collect()
}

/// The selected clips, or the clip at the selected index, as IDs.
pub(super) fn selected(ui: &PrismStudio, project: &Project) -> BTreeSet<ClipId> {
    let mut ids: BTreeSet<ClipId> = selection::selected_refs(project, &ui.get_selected_clips())
        .into_iter()
        .map(|clip| clip.clip_id)
        .collect();
    ids.extend(selection::clip_at(project, ui.get_selected_clip_index()).map(|clip| clip.clip_id));
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_ui::active_sequence::ActiveSequence as _;
    use prism_commands::{ClipRef, CommandEngine};
    use prism_timeline::RationalTime;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    /// One linked picture-and-sound pair from 0 to 3 s.
    fn project() -> Result<(Project, ClipRef, ClipRef), Box<dyn std::error::Error>> {
        let mut project = Project::new("One side");
        super::super::insert_stream_media_into_project(
            &mut project,
            std::path::Path::new("interview.mp4"),
            s(3),
            true,
            true,
            None,
        )?;
        let sequence = project.active_sequence().ok_or("sequence")?;
        let refs: Vec<ClipRef> = sequence
            .tracks
            .iter()
            .flat_map(|track| {
                track.clips.iter().map(move |clip| ClipRef {
                    track_id: track.id,
                    clip_id: clip.id,
                })
            })
            .collect();
        assert!(project.link_of_clip(refs[0].clip_id).is_some(), "linked");
        Ok((project, refs[0], refs[1]))
    }

    #[test]
    fn a_one_sided_move_keeps_the_link_and_leaves_the_partner()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut project, video, audio) = project()?;
        let sequence_id = *project.active_sequence_key().ok_or("sequence")?;
        let link = project.link_of_clip(video.clip_id).ok_or("link")?.id;
        let moved = vec![Command::MoveClip {
            sequence_id,
            track_id: video.track_id,
            clip_id: video.clip_id,
            timeline_start: s(1),
        }];
        let selected = BTreeSet::from([video.clip_id]);
        let wrapped = wrap(&project, &selected, moved);
        assert_eq!(wrapped.len(), 3, "unlink, move, link");
        CommandEngine::execute_transaction(&mut project, "Move", wrapped)?;
        let start = |project: &Project, at: ClipRef| {
            project.sequences[&sequence_id]
                .tracks
                .iter()
                .find(|track| track.id == at.track_id)
                .and_then(|track| track.clips.iter().find(|clip| clip.id == at.clip_id))
                .map(|clip| clip.timeline_start)
        };
        assert_eq!(start(&project, video), Some(s(1)));
        assert_eq!(
            start(&project, audio),
            Some(RationalTime::ZERO),
            "sound stays"
        );
        assert_eq!(
            project.link_of_clip(audio.clip_id).map(|link| link.id),
            Some(link),
            "still linked under the same ID"
        );

        // Deleting one side leaves the other on its own: no link of one.
        let delete = vec![Command::DeleteClip {
            sequence_id,
            track_id: audio.track_id,
            clip_id: audio.clip_id,
        }];
        let wrapped = wrap(&project, &BTreeSet::from([audio.clip_id]), delete);
        assert_eq!(wrapped.len(), 2, "unlink, delete");
        CommandEngine::execute_transaction(&mut project, "Delete", wrapped)?;
        assert_eq!(start(&project, video), Some(s(1)), "picture stays");
        assert!(project.link_of_clip(video.clip_id).is_none());

        // Without a link, nothing changes.
        let alone = || {
            vec![Command::MoveClip {
                sequence_id,
                track_id: video.track_id,
                clip_id: video.clip_id,
                timeline_start: s(2),
            }]
        };
        let again = wrap(&project, &BTreeSet::from([video.clip_id]), alone());
        assert!(matches!(again.as_slice(), [Command::MoveClip { .. }]));
        Ok(())
    }
}
