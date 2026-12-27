//! Track heights (`docs/QUESTIONS.md`, "Track heights (#631)"): each
//! track's height in the Timeline, a view setting saved with the project's
//! workspace like track targets. Dragging a header's bottom edge sets one
//! track; Expand Tracks and Shrink Tracks step every track.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::toolkit::Model as _;
use prism_core::TrackId;
use std::collections::BTreeMap;

/// A track's height when none is set, in points.
pub(crate) const DEFAULT_HEIGHT: f32 = 40.0;
/// The smallest and largest heights a track takes.
pub(crate) const HEIGHTS: std::ops::RangeInclusive<f32> = 28.0..=160.0;
/// The heights Expand Tracks and Shrink Tracks step through.
const STEPS: [f32; 5] = [28.0, 40.0, 64.0, 96.0, 160.0];

/// The next step above `height` (`grow`) or below it, kept in range.
pub(super) fn step(height: f32, grow: bool) -> f32 {
    if grow {
        STEPS
            .iter()
            .copied()
            .find(|step| *step > height + 0.5)
            .unwrap_or(*HEIGHTS.end())
    } else {
        STEPS
            .iter()
            .rev()
            .copied()
            .find(|step| *step < height - 0.5)
            .unwrap_or(*HEIGHTS.start())
    }
}

/// The key a track's height is kept under: its canonical UUID, as track
/// targets are.
pub(crate) fn key(track_id: TrackId) -> String {
    track_id.as_uuid().to_string()
}

/// Track `track_id`'s height in `heights`.
pub(crate) fn height_of(heights: &BTreeMap<String, f32>, track_id: TrackId) -> f32 {
    heights
        .get(&key(track_id))
        .copied()
        .filter(|height| HEIGHTS.contains(height))
        .unwrap_or(DEFAULT_HEIGHT)
}

impl NativeExportRuntime {
    /// Sets track `index`'s height, kept in range, and redraws its row.
    pub(crate) fn set_track_height(&self, ui: &PrismStudio, index: usize, height: f32) {
        let Some(track_id) = self.track_id_at(index) else {
            return;
        };
        let height = height.clamp(*HEIGHTS.start(), *HEIGHTS.end());
        let mut heights = ui.get_track_heights();
        if (height - DEFAULT_HEIGHT).abs() < 0.5 {
            heights.remove(&key(track_id));
        } else {
            heights.insert(key(track_id), height);
        }
        ui.set_track_heights(heights);
        let tracks = ui.get_tracks();
        if let Some(item) = tracks.row_data(index) {
            tracks.set_row_data(index, super::TrackItem { height, ..item });
        }
    }

    /// Expand Tracks (`grow`) or Shrink Tracks: every track of the open
    /// sequence one step taller or shorter.
    pub(super) fn step_track_heights(&self, ui: &PrismStudio, grow: bool) -> Result<(), String> {
        let tracks = ui.get_tracks();
        if tracks.row_count() == 0 {
            return Err("Open a sequence with tracks first".to_owned());
        }
        for index in 0..tracks.row_count() {
            let current = tracks
                .row_data(index)
                .map_or(DEFAULT_HEIGHT, |item| item.height);
            self.set_track_height(ui, index, step(current, grow));
        }
        ui.set_feedback(
            if grow {
                "Tracks expanded"
            } else {
                "Tracks shrunk"
            }
            .into(),
        );
        Ok(())
    }

    fn track_id_at(&self, index: usize) -> Option<TrackId> {
        let project = self.project.borrow();
        Some(project.as_ref()?.active_sequence()?.tracks.get(index)?.id)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn heights_step_through_the_sizes_and_stay_in_range() {
        assert!((step(40.0, true) - 64.0).abs() < f32::EPSILON);
        assert!((step(40.0, false) - 28.0).abs() < f32::EPSILON);
        assert!(
            (step(50.0, true) - 64.0).abs() < f32::EPSILON,
            "a dragged height"
        );
        assert!((step(50.0, false) - 40.0).abs() < f32::EPSILON);
        assert!((step(160.0, true) - 160.0).abs() < f32::EPSILON);
        assert!((step(28.0, false) - 28.0).abs() < f32::EPSILON);
        let (tall, odd, plain) = (TrackId::new(), TrackId::new(), TrackId::new());
        let heights = BTreeMap::from([(key(tall), 96.0), (key(odd), 500.0)]);
        assert!((height_of(&heights, tall) - 96.0).abs() < f32::EPSILON);
        assert!(
            (height_of(&heights, odd) - DEFAULT_HEIGHT).abs() < f32::EPSILON,
            "out of range"
        );
        assert!((height_of(&heights, plain) - DEFAULT_HEIGHT).abs() < f32::EPSILON);
    }

    /// Runs inside the offscreen workspace test: drag V1's header edge down
    /// to make it taller and see its clip and the rows below follow; Shift+=
    /// and Shift+- step every track; the saved view keeps the heights.
    pub(in crate::native_ui) fn exercise(
        ui: &PrismStudio,
        runtime: &NativeExportRuntime,
        window: &crate::native_ui::egui_ui::test_window::TestWindow,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::native_ui::familiarity_tests::{draw, track_named};
        window.set_size(1440, 900);
        ui.set_active_workspace("EDIT".into());
        draw(window, "TRACK_HEIGHTS");
        let v1 = track_named(ui, "V1")?;
        let header = |window: &crate::native_ui::egui_ui::test_window::TestWindow| {
            window.probe().track_headers.get(v1).copied().flatten()
        };
        let before = header(window).ok_or("V1's header is not drawn")?;
        let clip = ui
            .get_timeline_clips()
            .iter()
            .position(|item| usize::try_from(item.row).is_ok_and(|row| row == v1))
            .ok_or("no clip on V1")?;
        let clip_before = window
            .probe()
            .clips
            .get(clip)
            .copied()
            .flatten()
            .ok_or("no clip")?;
        let grip = window
            .probe()
            .track_height_grips
            .get(v1)
            .copied()
            .flatten()
            .ok_or("V1 has no height grip")?;
        window.drag(grip.center(), grip.center() + egui::vec2(0.0, 40.0))?;
        draw(window, "TRACK_TALLER");
        let after = header(window).ok_or("V1's header is gone")?;
        let grown = after.height() - before.height();
        assert!((grown - 40.0).abs() < 2.0, "V1 grew by {grown}");
        let clip_after = window
            .probe()
            .clips
            .get(clip)
            .copied()
            .flatten()
            .ok_or("no clip")?;
        assert!(
            clip_after.height() > clip_before.height() + 30.0,
            "the clip follows: {clip_before:?} then {clip_after:?}"
        );
        let saved = runtime.capture_project_view(ui).track_heights;
        assert_eq!(saved.len(), 1, "{saved:?}");

        // Shift+= steps every track up from its height: V1 to 96, others to 64.
        window.key(egui::Key::Equals, egui::Modifiers::SHIFT)?;
        draw(window, "TRACKS_EXPANDED");
        let heights: Vec<f32> = ui.get_tracks().iter().map(|item| item.height).collect();
        assert!(
            heights.iter().all(|height| *height >= 64.0),
            "{heights:?} · {}",
            ui.get_feedback()
        );
        assert!((heights[v1] - 96.0).abs() < f32::EPSILON, "{heights:?}");
        // Shift+- twice: V1 96 → 64 → 40, the others 64 → 40 → 28.
        window.key(egui::Key::Minus, egui::Modifiers::SHIFT)?;
        window.key(egui::Key::Minus, egui::Modifiers::SHIFT)?;
        draw(window, "TRACKS_SHRUNK");
        let heights: Vec<f32> = ui.get_tracks().iter().map(|item| item.height).collect();
        assert!(
            (heights[v1] - DEFAULT_HEIGHT).abs() < f32::EPSILON,
            "{heights:?}"
        );
        // Plain = and - still zoom the Timeline; Minus did nothing before
        // #632.
        let zoom = ui.get_timeline_zoom();
        window.key(egui::Key::Equals, egui::Modifiers::NONE)?;
        let zoomed = ui.get_timeline_zoom();
        assert!(zoomed > zoom, "= zooms in: {zoom} then {zoomed}");
        window.key(egui::Key::Minus, egui::Modifiers::NONE)?;
        assert!(ui.get_timeline_zoom() < zoomed, "- zooms out");
        // Back to the default everywhere, which saves nothing.
        for index in 0..heights.len() {
            runtime.set_track_height(ui, index, DEFAULT_HEIGHT);
        }
        assert!(runtime.capture_project_view(ui).track_heights.is_empty());
        draw(window, "TRACK_HEIGHTS");
        assert!((header(window).ok_or("no header")?.height() - before.height()).abs() < 0.5);
        Ok(())
    }
}
