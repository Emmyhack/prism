//! Out-of-sync indicators on linked clips (#646).
//!
//! Every member of a link that plays the same media has an anchor: the
//! sequence time where its source time zero falls,
//! `timeline_start − source_start / speed`. A picture clip and a sound
//! clip of the same media whose anchors differ play out of step. Each one
//! shows a red badge with the difference in sequence frames, measured from
//! the first member of the other kind ("+5" on the picture means it is 5
//! frames later than its sound).
//!
//! Right-click › Move into Sync moves the clip by the difference. Slip
//! into Sync keeps it in place and changes its source start instead.

use super::active_sequence::ActiveSequence as _;
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_commands::Command;
use prism_core::ClipId;
use prism_project::{Clip, Project, Sequence, TrackKind};
use prism_timeline::{RationalTime, RoundingMode};
use std::collections::BTreeMap;

/// Where `clip`'s source time zero falls in the sequence.
fn anchor(clip: &Clip) -> Option<RationalTime> {
    let source = clip
        .source_start
        .checked_mul_ratio(prism_project::NORMAL_SPEED, clip.speed)
        .ok()?;
    clip.timeline_start.checked_sub(source).ok()
}

/// How far each out-of-sync clip of the sequence is from its partner of
/// the other kind: clip → (signed offset, the partner's anchor).
pub(super) fn offsets(
    project: &Project,
    sequence: &Sequence,
) -> BTreeMap<ClipId, (RationalTime, RationalTime)> {
    let mut found = BTreeMap::new();
    let members: BTreeMap<ClipId, (TrackKind, &Clip)> = sequence
        .tracks
        .iter()
        .flat_map(|track| {
            track
                .clips
                .iter()
                .map(move |clip| (clip.id, (track.kind, clip)))
        })
        .collect();
    for link in project.clip_links() {
        let clips: Vec<(TrackKind, &Clip)> = link
            .clips
            .iter()
            .filter_map(|id| members.get(id).copied())
            .collect();
        for (kind, clip) in &clips {
            let partner = clips
                .iter()
                .find(|(other, peer)| other != kind && peer.media_id == clip.media_id);
            let (Some((_, partner)), Some(own)) = (partner, anchor(clip)) else {
                continue;
            };
            let Some(theirs) = anchor(partner) else {
                continue;
            };
            if let Ok(offset) = own.checked_sub(theirs)
                && !offset.is_zero()
            {
                found.insert(clip.id, (offset, theirs));
            }
        }
    }
    found
}

/// `offset` in whole sequence frames, signed, such as "+5" or "−2"; "±0"
/// is never shown, so a sub-frame difference reads "<1".
pub(super) fn label(offset: RationalTime, frame_rate: RationalTime) -> String {
    let frames = offset
        .checked_mul_ratio(frame_rate, prism_project::NORMAL_SPEED)
        .and_then(|frames| frames.to_ticks(1, RoundingMode::NearestTiesAway))
        .unwrap_or(0);
    match frames {
        0 => "<1".to_owned(),
        frames if frames > 0 => format!("+{frames}"),
        frames => format!("\u{2212}{}", frames.unsigned_abs()),
    }
}

/// The badge text for every out-of-sync clip of the active sequence.
pub(super) fn badges(project: &Project) -> BTreeMap<ClipId, String> {
    let Some(sequence) = project.active_sequence() else {
        return BTreeMap::new();
    };
    let rate = project
        .sequence_frame_rate(sequence.id)
        .unwrap_or(RationalTime::from_integer(30));
    offsets(project, sequence)
        .into_iter()
        .map(|(clip, (offset, _))| (clip, label(offset, rate)))
        .collect()
}

/// The command that puts the clip at `index` back in step, by moving it
/// (`slip` false) or by changing its source start (`slip` true).
fn sync_command(project: &Project, index: i32, slip: bool) -> Result<Command, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let target = selection::clip_at(project, index).ok_or("Select a clip first")?;
    let (offset, theirs) = offsets(project, sequence)
        .get(&target.clip_id)
        .copied()
        .ok_or("That clip is in sync")?;
    let clip = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == target.clip_id)
        .ok_or("Select a clip first")?;
    if slip {
        // The same place on the timeline, playing source from the
        // partner's anchor: source_start = (timeline_start − anchor) × speed.
        let source_start = clip
            .timeline_start
            .checked_sub(theirs)
            .and_then(|span| span.checked_mul_ratio(clip.speed, prism_project::NORMAL_SPEED))
            .map_err(|_| "The clip cannot be slipped that far")?;
        if !source_start.is_non_negative() {
            return Err("The clip's media does not start early enough to slip into sync; use Move into Sync".to_owned());
        }
        Ok(Command::SetClipSource {
            sequence_id: sequence.id,
            track_id: target.track_id,
            clip_id: clip.id,
            media_id: clip.media_id,
            source_start,
        })
    } else {
        let timeline_start = clip
            .timeline_start
            .checked_sub(offset)
            .map_err(|_| "The clip cannot be moved that far")?;
        if !timeline_start.is_non_negative() {
            return Err("Moving the clip into sync would put it before the sequence start; use Slip into Sync".to_owned());
        }
        Ok(Command::MoveClipToTrack {
            sequence_id: sequence.id,
            clip_id: clip.id,
            from_track_id: target.track_id,
            to_track_id: target.track_id,
            timeline_start,
        })
    }
}

impl NativeExportRuntime {
    /// Clip › Move into Sync / Slip into Sync for the selected clip.
    pub(super) fn sync_clip(&self, ui: &PrismStudio, slip: bool) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            sync_command(project, ui.get_selected_clip_index(), slip)?
        };
        // Only this clip changes (the commands touch no partners): its
        // partners are the reference.
        let label = if slip {
            "Slip into sync"
        } else {
            "Move into sync"
        };
        self.commit_commands(ui, vec![command], label)
            .map_err(|error| {
                if error.contains("overlap") {
                    "Another clip is in the way; make room, or use Slip into Sync".to_owned()
                } else {
                    error
                }
            })?;
        ui.set_feedback(
            if slip {
                "Slipped into sync with its linked clip"
            } else {
                "Moved into sync with its linked clip"
            }
            .into(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_ui::active_sequence::set_active;
    use crate::native_ui::egui_ui::test_window::{TestWindow, clip_centre};
    use crate::native_ui::project_edit::insert_media_into_project;
    use crate::native_ui::toolkit::Model as _;
    use crate::native_ui::{apply_project_summary, bind_editor_callbacks};
    use prism_commands::CommandEngine;
    use std::rc::Rc;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    #[test]
    fn labels_are_signed_whole_frames() -> TestResult {
        let rate = RationalTime::from_integer(25);
        assert_eq!(label(RationalTime::new(5, 25)?, rate), "+5");
        assert_eq!(label(RationalTime::new(-12, 25)?, rate), "\u{2212}12");
        assert_eq!(label(RationalTime::new(1, 100)?, rate), "<1");
        Ok(())
    }

    /// The badges of the timeline's clips, in timeline order.
    fn shown(ui: &PrismStudio) -> Vec<String> {
        ui.get_timeline_clips()
            .iter()
            .map(|clip| clip.out_of_sync.to_string())
            .collect()
    }

    /// Each clip's (start, source start), in timeline order.
    fn times(runtime: &NativeExportRuntime) -> Vec<(RationalTime, RationalTime)> {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| {
                Some(
                    project
                        .active_sequence()?
                        .tracks
                        .iter()
                        .flat_map(|track| &track.clips)
                        .map(|clip| (clip.timeline_start, clip.source_start))
                        .collect(),
                )
            })
            .unwrap_or_default()
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn out_of_sync_clips_show_a_badge_and_move_or_slip_back() -> TestResult {
        set_active(None);
        let folder = std::env::temp_dir().join(format!("prism-sync-badges-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let mut project = Project::new("Sync");
        insert_media_into_project(
            &mut project,
            &folder.join("talk.mp4"),
            RationalTime::from_integer(2),
            true,
        )?;
        // Knock the sound 10 frames late, as editing one side would.
        let (sequence_id, track_id, clip_id, rate) = {
            let sequence = project.active_sequence().ok_or("sequence")?;
            let track = sequence
                .tracks
                .iter()
                .find(|track| track.kind == TrackKind::Audio && !track.clips.is_empty())
                .ok_or("audio")?;
            let rate = project.sequence_frame_rate(sequence.id).ok_or("rate")?;
            (sequence.id, track.id, track.clips[0].id, rate)
        };
        let ten =
            RationalTime::from_integer(10).checked_mul_ratio(prism_project::NORMAL_SPEED, rate)?;
        CommandEngine::execute(
            &mut project,
            Command::MoveClipToTrack {
                sequence_id,
                clip_id,
                from_track_id: track_id,
                to_track_id: track_id,
                timeline_start: ten,
            },
        )?;
        let path = folder.join("sync.prism");
        prism_persistence::save_atomic(&project, &path)?;
        let ui = PrismStudio::new()?;
        apply_project_summary(&ui, &project, &path);
        let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
        bind_editor_callbacks(&ui, &runtime);
        let window = TestWindow::new(&ui, &runtime)?;
        ui.set_active_workspace("EDIT".into());
        window.draw("OUT_OF_SYNC")?;
        assert_eq!(
            shown(&ui),
            ["\u{2212}10", "+10"],
            "picture early, sound late"
        );

        // The picture cannot slip (its media would start before zero).
        let picture = clip_centre(&window.probe(), 0).ok_or("picture not drawn")?;
        window.right_click(picture)?;
        let slip = window.named("Slip into Sync").ok_or("no Slip into Sync")?;
        window.click(slip)?;
        assert!(
            ui.get_feedback().contains("does not start early enough"),
            "{}",
            ui.get_feedback()
        );
        assert_eq!(times(&runtime)[0], (RationalTime::ZERO, RationalTime::ZERO));

        // Move into Sync moves the picture 10 frames later, alone.
        window.right_click(picture)?;
        let move_it = window.named("Move into Sync").ok_or("no Move into Sync")?;
        window.click(move_it)?;
        assert_eq!(
            times(&runtime),
            [(ten, RationalTime::ZERO), (ten, RationalTime::ZERO)],
            "{}",
            ui.get_feedback()
        );
        assert_eq!(shown(&ui), ["", ""]);
        window.draw("BACK_IN_SYNC")?;
        assert!(
            runtime
                .project
                .borrow()
                .as_ref()
                .is_some_and(|project| project.link_of_clip(clip_id).is_some()),
            "still linked"
        );

        // Undo, then Slip into Sync on the sound: it stays put and plays
        // from 10 frames in.
        ui.invoke_command_invoked("edit.undo".into());
        assert_eq!(shown(&ui), ["\u{2212}10", "+10"]);
        let sound = clip_centre(&window.probe(), 1).ok_or("sound not drawn")?;
        window.right_click(sound)?;
        let slip = window.named("Slip into Sync").ok_or("no Slip into Sync")?;
        window.click(slip)?;
        assert_eq!(
            times(&runtime),
            [(RationalTime::ZERO, RationalTime::ZERO), (ten, ten)],
            "{}",
            ui.get_feedback()
        );
        assert_eq!(shown(&ui), ["", ""]);
        // In sync, the menu offers neither.
        window.right_click(sound)?;
        assert!(window.named("Move into Sync").is_none());
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }
}
