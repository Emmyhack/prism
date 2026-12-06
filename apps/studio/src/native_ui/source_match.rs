//! Reverse Match Frame maps the current Source time to occurrences in the sequence.

use super::{NativeExportRuntime, PrismStudio, selection};
use prism_project::{Clip, NORMAL_SPEED};
use prism_timeline::RationalTime;

fn timeline_at_source(
    clip: &Clip,
    hold: Option<RationalTime>,
    source: RationalTime,
) -> Option<RationalTime> {
    if let Some(hold) = hold {
        return (source == hold).then_some(clip.timeline_start);
    }
    let offset = source.checked_sub(clip.source_start).ok()?;
    if offset < RationalTime::ZERO || offset >= clip.source_duration {
        return None;
    }
    clip.timeline_start
        .checked_add(offset.checked_mul_ratio(NORMAL_SPEED, clip.speed).ok()?)
        .ok()
}

impl NativeExportRuntime {
    pub(super) fn reverse_match_frame(&self, ui: &PrismStudio) -> Result<(), String> {
        if !ui.get_source_ready() {
            return Err("Select an available source first".to_owned());
        }
        let (index, time, occurrence, total) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let media_index = usize::try_from(ui.get_selected_media_index())
                .map_err(|_| "Select source footage first")?;
            let asset = project
                .media
                .keys()
                .nth(media_index)
                .ok_or("Source media unavailable")?;
            let sequence = project
                .sequences
                .values()
                .next()
                .ok_or("No sequence available")?;
            let source = self.source_position.get();
            let mut matches: Vec<_> = sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .enumerate()
                .filter(|(_, clip)| clip.media_id == *asset)
                .filter_map(|(index, clip)| {
                    let time = timeline_at_source(clip, project.clip_hold(clip.id), source)?;
                    Some((time, i32::try_from(index).ok()?))
                })
                .collect();
            matches.sort_unstable();
            if matches.is_empty() {
                return Err("This source frame is not used in the active sequence".to_owned());
            }
            let occurrence = matches
                .iter()
                .position(|&(_, index)| index == ui.get_selected_clip_index())
                .map_or(0, |index| (index + 1) % matches.len());
            let (time, index) = matches[occurrence];
            (index, time, occurrence + 1, matches.len())
        };
        self.stop_playback(ui);
        self.stop_source_playback(ui);
        ui.set_selected_clip_index(index);
        selection::select_only(ui, self.project.borrow().as_ref(), index);
        self.update_inspector(ui);
        self.seek_time(ui, time);
        ui.set_active_workspace("EDIT".into());
        ui.set_focused_panel("timeline".into());
        ui.set_feedback(
            format!("Matched source frame · occurrence {occurrence} of {total}").into(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_match_handles_speed_trim_and_held_frames() {
        let seconds = RationalTime::from_integer;
        let clip = Clip {
            id: prism_core::ClipId::new(),
            media_id: prism_core::MediaAssetId::new(),
            timeline_start: seconds(10),
            source_start: seconds(2),
            source_duration: seconds(4),
            transform: prism_project::ClipTransform::default(),
            speed: seconds(2),
        };
        assert_eq!(
            timeline_at_source(&clip, None, seconds(4)),
            Some(seconds(11))
        );
        assert_eq!(timeline_at_source(&clip, None, seconds(1)), None);
        assert_eq!(timeline_at_source(&clip, None, seconds(6)), None);
        assert_eq!(
            timeline_at_source(&clip, Some(seconds(5)), seconds(5)),
            Some(seconds(10))
        );
        assert_eq!(
            timeline_at_source(&clip, Some(seconds(5)), seconds(4)),
            None
        );
    }
}
