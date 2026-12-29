//! Replace Edit (`docs/QUESTIONS.md`, "Replace Edit (#696)"): a timeline
//! clip plays other media while keeping its place, length, speed, effects,
//! keyframes, fades and links. From the Source monitor (from source In, or
//! matching its frame to the playhead) or by Alt/Option-dropping a Project
//! item onto the clip.

use super::link_edits::linked_peers;
use super::{NativeExportRuntime, PrismStudio, media_stream_summary, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_core::MediaAssetId;
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;

/// What the replaced clip's first frame comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReplaceFrom {
    /// This source time plays at the clip's start.
    Start(RationalTime),
    /// This source time plays at this sequence time.
    Match {
        source: RationalTime,
        at: RationalTime,
    },
}

/// The commands that point the clip at `index` (timeline order), and its
/// linked partners, at `media_id`.
pub(super) fn replace_commands(
    project: &Project,
    index: i32,
    media_id: MediaAssetId,
    from: ReplaceFrom,
) -> Result<Vec<Command>, String> {
    let time = |result: Result<RationalTime, prism_timeline::TimeError>| {
        result.map_err(|error| error.to_string())
    };
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let chosen = selection::clip_at(project, index).ok_or("Select a clip to replace first")?;
    let clip = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == chosen.clip_id)
        .ok_or("That clip is no longer in the sequence")?;
    if !project.media.contains_key(&media_id) {
        return Err("That media is no longer in the project".to_owned());
    }
    // The source time at the clip's start.
    let start = match from {
        ReplaceFrom::Start(source) => source,
        ReplaceFrom::Match { source, at } => {
            let end = time(clip.timeline_end())?;
            if at < clip.timeline_start || at >= end {
                return Err("Put the playhead over the clip to match its frame".to_owned());
            }
            time(source.checked_sub(time(
                clip.source_span(time(at.checked_sub(clip.timeline_start))?),
            )?))?
        }
    };
    let (video, audio, _) = media_stream_summary(project, media_id);
    let mut members = vec![(chosen.track_id, clip)];
    members.extend(linked_peers(project, sequence, clip.id));
    let mut commands = Vec::new();
    for (track_id, member) in members {
        let kind = sequence
            .tracks
            .iter()
            .find(|track| track.id == track_id)
            .map(|track| track.kind)
            .ok_or("A track is missing")?;
        match kind {
            TrackKind::Video if !video => {
                return Err("The new media has no picture for the video clip".to_owned());
            }
            TrackKind::Audio if !audio => {
                return Err("The new media has no sound for the linked audio clip".to_owned());
            }
            _ => {}
        }
        // A partner placed earlier or later than the clip stays in step
        // with it in the new media.
        let offset = time(member.timeline_start.checked_sub(clip.timeline_start))?;
        let source_start = time(start.checked_add(time(clip.source_span(offset))?))?;
        if source_start.is_negative() {
            return Err("Not enough media before the matched frame".to_owned());
        }
        commands.push(Command::SetClipSource {
            sequence_id: sequence.id,
            track_id,
            clip_id: member.id,
            media_id,
            source_start,
        });
        // A held frame pointed into the old media.
        if project.clip_hold(member.id).is_some() {
            commands.push(Command::SetClipHold {
                sequence_id: sequence.id,
                track_id,
                clip_id: member.id,
                hold: None,
            });
        }
    }
    Ok(commands)
}

impl NativeExportRuntime {
    /// Runs `clip.replace_source` and `clip.replace_source_match` with the
    /// Source monitor's media.
    pub(super) fn replace_from_source(
        &self,
        ui: &PrismStudio,
        matched: bool,
    ) -> Result<(), String> {
        if !ui.get_source_ready() {
            return Err("Open the replacement in the Source monitor first".to_owned());
        }
        let media = self.selected_media_id(ui)?;
        let from = if matched {
            ReplaceFrom::Match {
                source: self.source_position.get(),
                at: self.playhead.get(),
            }
        } else {
            ReplaceFrom::Start(self.source_in.get())
        };
        self.replace_clip(ui, ui.get_selected_clip_index(), media, from)
    }

    /// Replaces the clip at `index` with `media` (Alt/Option-drop: from its
    /// start).
    pub(super) fn replace_clip(
        &self,
        ui: &PrismStudio,
        index: i32,
        media: MediaAssetId,
        from: ReplaceFrom,
    ) -> Result<(), String> {
        super::one_side::sync(ui);
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            replace_commands(project, index, media, from)?
        };
        self.commit_commands(ui, commands, "Replace clip")?;
        ui.set_feedback("Replaced the clip's media, keeping its timing and effects".into());
        Ok(())
    }
}
