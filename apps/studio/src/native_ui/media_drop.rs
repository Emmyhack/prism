//! Dragging media from the Project panel onto the timeline.

use super::{
    NativeExportRuntime, PrismStudio, media_stream_summary, source_edit_commands, track_layout,
};
use prism_timeline::RationalTime;

impl NativeExportRuntime {
    /// Overwrites media `index` onto the timeline where it was dropped:
    /// `ratio` is the share of the sequence under the pointer and `row` the
    /// track row on screen. Uses the marked range when the media is already in
    /// the Source monitor with marks, otherwise the whole clip.
    pub(super) fn drop_media(
        &self,
        ui: &PrismStudio,
        index: i32,
        ratio: f32,
        row: i32,
    ) -> Result<(), String> {
        if !ratio.is_finite() {
            return Err("Drop the media on a track".to_owned());
        }
        let frame = self.frame_duration();
        let (commands, start, length) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Import media first")?;
            let sequence = project
                .sequences
                .values()
                .next()
                .ok_or("Import media to create a sequence first")?;
            let media_index = usize::try_from(index).map_err(|_| "Choose media to drag")?;
            let asset = project
                .media
                .values()
                .nth(media_index)
                .ok_or("That media is no longer in the project")?;
            if !std::path::Path::new(&asset.source_path).is_file() {
                return Err("This media is offline: relink it before using it".to_owned());
            }
            let marked = ui.get_selected_media_index() == index
                && ui.get_source_ready()
                && self.source_out.get() > self.source_in.get();
            let (source_start, source_duration) = if marked {
                let duration = self
                    .source_out
                    .get()
                    .checked_sub(self.source_in.get())
                    .map_err(|error| error.to_string())?;
                (self.source_in.get(), duration)
            } else {
                let (_, _, duration) = media_stream_summary(project, asset.id);
                let duration = duration
                    .filter(|duration| duration.is_positive())
                    .ok_or("Prism could not read this media's length")?;
                (RationalTime::ZERO, duration)
            };
            let sequence_length = sequence.duration().unwrap_or(RationalTime::ZERO);
            #[allow(clippy::cast_possible_truncation)]
            let frames = (sequence_length.as_seconds_f64() * f64::from(ratio.max(0.0))
                / frame.as_seconds_f64())
            .round() as i64;
            let start = frame
                .checked_mul_i64(frames)
                .map_err(|error| error.to_string())?;
            // The track under the pointer is the destination for its kind.
            let placements = track_layout::placements(&sequence.tracks);
            let targets: Vec<_> = usize::try_from(row)
                .ok()
                .and_then(|row| placements.iter().position(|placed| placed.row == row))
                .and_then(|track| sequence.tracks.get(track))
                .filter(|track| !track.locked)
                .map(|track| track.id)
                .into_iter()
                .collect();
            let commands = source_edit_commands(
                project,
                asset.id,
                source_start,
                source_duration,
                start,
                true,
                &targets,
            )?;
            (commands, start, source_duration)
        };
        self.commit_commands(ui, commands, "Drop media on timeline")?;
        ui.set_selected_clip_index(-1);
        self.update_inspector(ui);
        self.seek_time(
            ui,
            start
                .checked_add(length)
                .map_err(|error| error.to_string())?,
        );
        ui.set_feedback(
            format!(
                "Placed {} at {}",
                ui.get_drag_label(),
                self.display_timecode(start)
            )
            .into(),
        );
        Ok(())
    }
}
