//! Studio command builders that respect persisted link groups.
//!
//! The engine applies move, delete, ripple delete, trims, split and duplicate
//! of a linked clip to its whole group, so Studio sends one command for the
//! group and supplies every identifier the engine needs. Unlinked clips edit
//! on their own. Clip › Link and Unlink create and dissolve groups.

use super::{NativeExportRuntime, PrismStudio, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipRef, Command, LinkedClipId, SplitLinkId};
use prism_core::{ClipId, LinkId, TrackId};
use prism_project::{Clip, Project, Sequence};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

fn end(clip: &Clip) -> Option<RationalTime> {
    clip.timeline_end().ok()
}

fn straddles(clip: &Clip, time: RationalTime) -> bool {
    clip.timeline_start < time && end(clip).is_some_and(|end| end > time)
}

/// Other members of `clip_id`'s link group with their tracks, in track order.
pub(super) fn linked_peers<'a>(
    project: &Project,
    sequence: &'a Sequence,
    clip_id: ClipId,
) -> Vec<(TrackId, &'a Clip)> {
    // Editing one side of a link (#636): no partners come along.
    if super::one_side::active() {
        return Vec::new();
    }
    let Some(link) = project.link_of_clip(clip_id) else {
        return Vec::new();
    };
    sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track.id, clip)))
        .filter(|(_, clip)| clip.id != clip_id && link.clips.contains(&clip.id))
        .collect()
}

/// One `SplitClip` for `clip` that also splits every linked member strictly
/// containing `position`, with a new group for the right-hand side when it
/// keeps two or more clips.
pub(super) fn split_command(
    project: &Project,
    sequence: &Sequence,
    track_id: TrackId,
    clip: &Clip,
    position: RationalTime,
) -> Command {
    let peers = linked_peers(project, sequence, clip.id);
    let linked_ids: Vec<LinkedClipId> = peers
        .iter()
        .filter(|(_, peer)| straddles(peer, position))
        .map(|(_, peer)| LinkedClipId {
            clip_id: peer.id,
            new_clip_id: ClipId::new(),
        })
        .collect();
    let after = peers
        .iter()
        .filter(|(_, peer)| peer.timeline_start >= position)
        .count();
    let right_side = 1 + linked_ids.len() + after;
    Command::SplitClip {
        sequence_id: sequence.id,
        track_id,
        clip_id: clip.id,
        right_clip_id: ClipId::new(),
        timeline_position: position,
        new_link_id: (!peers.is_empty() && right_side >= 2).then(LinkId::new),
        linked_ids,
    }
}

/// One `DuplicateClip` for `clip`; a linked clip duplicates its whole group
/// at the same offset into a new group.
pub(super) fn duplicate_command(
    project: &Project,
    sequence: &Sequence,
    track_id: TrackId,
    clip: &Clip,
    timeline_start: RationalTime,
) -> Command {
    let peers = linked_peers(project, sequence, clip.id);
    Command::DuplicateClip {
        sequence_id: sequence.id,
        track_id,
        clip_id: clip.id,
        new_clip_id: ClipId::new(),
        timeline_start,
        new_link_id: (!peers.is_empty()).then(LinkId::new),
        linked_ids: peers
            .iter()
            .map(|(_, peer)| LinkedClipId {
                clip_id: peer.id,
                new_clip_id: ClipId::new(),
            })
            .collect(),
    }
}

/// Fresh right-half IDs for every clip that strictly contains `time` on the
/// tracks an insert onto `destinations` shifts (the engine's ripple rule:
/// the destinations plus unlocked, sync-locked tracks), as `InsertEdit`
/// requires.
pub(super) fn insert_split_ids(
    project: &Project,
    sequence: &Sequence,
    time: RationalTime,
    destinations: &[TrackId],
) -> Vec<LinkedClipId> {
    let tracks = prism_commands::ripple_tracks(
        project,
        sequence.id,
        &destinations.iter().copied().collect(),
    );
    sequence
        .tracks
        .iter()
        .filter(|track| tracks.contains(&track.id))
        .flat_map(|track| &track.clips)
        .filter(|clip| straddles(clip, time))
        .map(|clip| LinkedClipId {
            clip_id: clip.id,
            new_clip_id: ClipId::new(),
        })
        .collect()
}

/// Fresh right-hand group IDs for every link group an insert at `time` splits
/// and whose right-hand side keeps two or more clips.
pub(super) fn insert_split_link_ids(
    project: &Project,
    sequence: &Sequence,
    time: RationalTime,
    split_ids: &[LinkedClipId],
) -> Vec<SplitLinkId> {
    let split: BTreeSet<ClipId> = split_ids.iter().map(|entry| entry.clip_id).collect();
    let affected: BTreeSet<LinkId> = split
        .iter()
        .filter_map(|clip_id| project.link_of_clip(*clip_id).map(|link| link.id))
        .collect();
    affected
        .into_iter()
        .filter(|link_id| {
            let Some(link) = project.clip_link(*link_id) else {
                return false;
            };
            let right = sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .filter(|clip| link.clips.contains(&clip.id))
                .filter(|clip| clip.timeline_start >= time || split.contains(&clip.id))
                .count();
            right >= 2
        })
        .map(|link_id| SplitLinkId {
            link_id,
            new_link_id: LinkId::new(),
        })
        .collect()
}

/// Fresh trailing-part IDs for every clip on `targets` that spans the whole
/// range [`start`, `end`), as `OverwriteEdit` requires.
pub(super) fn overwrite_split_ids(
    sequence: &Sequence,
    targets: &[TrackId],
    start: RationalTime,
    end_time: RationalTime,
) -> Vec<LinkedClipId> {
    sequence
        .tracks
        .iter()
        .filter(|track| targets.contains(&track.id))
        .flat_map(|track| &track.clips)
        .filter(|clip| clip.timeline_start < start && end(clip).is_some_and(|end| end > end_time))
        .map(|clip| LinkedClipId {
            clip_id: clip.id,
            new_clip_id: ClipId::new(),
        })
        .collect()
}

/// The link groups any of `refs` belongs to.
fn groups_of(project: &Project, refs: &[ClipRef]) -> BTreeSet<LinkId> {
    refs.iter()
        .filter_map(|clip| project.link_of_clip(clip.clip_id))
        .map(|link| link.id)
        .collect()
}

/// Clip › Link: one group of the selected clips (or the clip at `index`),
/// absorbing any groups they already belong to so no partner is dropped.
/// Every member must be on its own track.
pub(super) fn link_commands(
    project: &Project,
    selected: &str,
    index: i32,
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let refs = selection::group_or_clip(project, selected, index)?;
    let groups = groups_of(project, &refs);
    let mut members: BTreeSet<ClipId> = refs.iter().map(|clip| clip.clip_id).collect();
    for link in groups.iter().filter_map(|id| project.clip_link(*id)) {
        members.extend(link.clips.iter().copied());
    }
    if members.len() < 2 {
        return Err("Select two or more clips on different tracks to link".to_owned());
    }
    if groups.len() == 1
        && project
            .clip_link(*groups.iter().next().ok_or("link")?)
            .is_some_and(|link| link.clips == members)
    {
        return Err("Those clips are already linked".to_owned());
    }
    for track in &sequence.tracks {
        let count = track
            .clips
            .iter()
            .filter(|clip| members.contains(&clip.id))
            .count();
        if count == 0 {
            continue;
        }
        if track.locked {
            return Err("Unlock the track before linking its clip".to_owned());
        }
        if count > 1 {
            return Err("Linked clips must each be on a different track".to_owned());
        }
    }
    let mut commands: Vec<Command> = groups
        .into_iter()
        .map(|link_id| Command::UnlinkClips {
            sequence_id: sequence.id,
            link_id,
        })
        .collect();
    commands.push(Command::LinkClips {
        sequence_id: sequence.id,
        link_id: LinkId::new(),
        clip_ids: members.into_iter().collect(),
    });
    Ok(commands)
}

/// Clip › Unlink: dissolves every group the selected clips (or the clip at
/// `index`) belong to; the clips stay where they are.
pub(super) fn unlink_commands(
    project: &Project,
    selected: &str,
    index: i32,
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let refs = selection::group_or_clip(project, selected, index)?;
    let groups = groups_of(project, &refs);
    if groups.is_empty() {
        return Err("The selected clips are not linked".to_owned());
    }
    Ok(groups
        .into_iter()
        .map(|link_id| Command::UnlinkClips {
            sequence_id: sequence.id,
            link_id,
        })
        .collect())
}

impl NativeExportRuntime {
    /// Clip › Link (`link`), Clip › Unlink, or with `None` whichever undoes
    /// the clip's current state (Ctrl/Cmd+L).
    pub(super) fn set_linked(&self, ui: &PrismStudio, link: Option<bool>) -> Result<(), String> {
        let index = ui.get_selected_clip_index();
        let selected = ui.get_selected_clips();
        let (commands, linking) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let linking = link.unwrap_or_else(|| {
                selection::group_or_clip(project, &selected, index)
                    .map(|refs| groups_of(project, &refs).is_empty())
                    .unwrap_or(true)
            });
            let commands = if linking {
                link_commands(project, &selected, index)?
            } else {
                unlink_commands(project, &selected, index)?
            };
            (commands, linking)
        };
        let label = if linking {
            "Link clips"
        } else {
            "Unlink clips"
        };
        self.commit_commands(ui, commands, label)?;
        ui.set_feedback(
            if linking {
                "Linked: the clips now move, trim and delete together"
            } else {
                "Unlinked: each clip now edits on its own"
            }
            .into(),
        );
        Ok(())
    }
}
