//! Timeline rubber bands (#698) and track volume lanes (#700): opacity and
//! volume set from the line, keyframes added, moved, re-valued and deleted,
//! each one undoable step, and the lines dragged, Ctrl/⌘-clicked and
//! Alt/Option-clicked in a real window.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::rubber_band::{BandKey, BandScale, BandTarget};
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
};
use prism_project::{AnimatedProperty, Project};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// A 10 s linked clip at 0 s: picture is clip 0, sound clip 1.
fn fixture(name: &str) -> TestResult<(PrismStudio, Rc<NativeExportRuntime>)> {
    set_active(None);
    let folder =
        std::env::temp_dir().join(format!("prism-rubber-band-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Rubber band");
    insert_media_into_project(
        &mut project,
        &folder.join("interview.mp4"),
        RationalTime::from_integer(10),
        true,
    )?;
    let path = folder.join("band.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    Ok((ui, runtime))
}

fn opacity(runtime: &NativeExportRuntime) -> TestResult<f32> {
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .ok_or("sequence")?;
    Ok(sequence
        .tracks
        .first()
        .and_then(|track| track.clips.first())
        .ok_or("clip")?
        .transform
        .opacity)
}

fn keys(
    runtime: &NativeExportRuntime,
    target: BandTarget,
    property: AnimatedProperty,
) -> Vec<BandKey> {
    runtime
        .band(target, property, (0.0, 1.0), 2)
        .map(|band| band.keys)
        .unwrap_or_default()
}

/// A1's display row: below the one video track.
const A1: BandTarget = BandTarget::Track(1);

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn band_edits_are_undoable_keyframe_and_level_changes() -> TestResult {
    let (ui, runtime) = fixture("edits")?;
    let (video, audio) = (BandTarget::Clip(0), BandTarget::Clip(1));
    let depth = runtime.undo.borrow().len();

    // No keyframes: the line sets the clip's opacity, and the volume as one
    // keyframe at the start, which holds.
    runtime.set_band_level(&ui, video, AnimatedProperty::Opacity, 0.5)?;
    assert!(close(opacity(&runtime)?, 0.5));
    runtime.set_band_level(&ui, audio, AnimatedProperty::AudioGain, 0.5)?;
    let gain = keys(&runtime, audio, AnimatedProperty::AudioGain);
    assert_eq!(gain.len(), 1);
    assert_eq!(gain[0].time, RationalTime::ZERO);
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one step each");
    let band = runtime
        .band(audio, AnimatedProperty::AudioGain, (0.0, 1.0), 3)
        .ok_or("band")?;
    assert!(band.samples.iter().all(|value| close(*value, 0.5)), "held");

    // Ctrl/⌘-click adds a keyframe at the line's value, to the frame.
    runtime.add_band_key(&ui, video, AnimatedProperty::Opacity, 0.5)?;
    let added = keys(&runtime, video, AnimatedProperty::Opacity);
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].time, RationalTime::from_integer(5));
    assert!(close(added[0].value, 0.5));
    assert!(
        runtime
            .add_band_key(&ui, video, AnimatedProperty::Opacity, 0.5)
            .is_err(),
        "one keyframe per time"
    );

    // A second keyframe, then the segment between them is raised together.
    runtime.add_band_key(&ui, video, AnimatedProperty::Opacity, 0.9)?;
    let pair = keys(&runtime, video, AnimatedProperty::Opacity);
    runtime.set_band_keys(
        &ui,
        video,
        AnimatedProperty::Opacity,
        &[(pair[0].time, 0.8), (pair[1].time, 0.8)],
    )?;
    let raised = keys(&runtime, video, AnimatedProperty::Opacity);
    assert!(raised.iter().all(|key| close(key.value, 0.8)), "{raised:?}");

    // A keyframe moves in time and value in one step; the curve follows.
    let before = runtime.undo.borrow().len();
    runtime.move_band_key(
        &ui,
        video,
        AnimatedProperty::Opacity,
        raised[0].time,
        0.2,
        0.2,
    )?;
    let moved = keys(&runtime, video, AnimatedProperty::Opacity);
    assert_eq!(moved[0].time, RationalTime::from_integer(2));
    assert!(close(moved[0].value, 0.2));
    assert_eq!(runtime.undo.borrow().len(), before + 1);
    let curve = runtime
        .band(video, AnimatedProperty::Opacity, (0.0, 1.0), 11)
        .ok_or("band")?;
    assert!(curve.samples[2] < curve.samples[6], "{:?}", curve.samples);

    // Alt/Option-click deletes one.
    runtime.delete_band_key(&ui, video, AnimatedProperty::Opacity, moved[0].time)?;
    assert_eq!(keys(&runtime, video, AnimatedProperty::Opacity).len(), 1);
    Ok(())
}

#[test]
fn track_volume_lane_edits_the_tracks_automation() -> TestResult {
    let (ui, runtime) = fixture("track")?;
    let gain = AnimatedProperty::AudioGain;
    let points = |runtime: &NativeExportRuntime| -> Vec<(RationalTime, f32)> {
        let project = runtime.project.borrow();
        let Some(project) = project.as_ref() else {
            return Vec::new();
        };
        let Some(track) = project
            .active_sequence()
            .and_then(|sequence| sequence.tracks.get(1))
        else {
            return Vec::new();
        };
        project
            .track_gain_keyframes(track.id)
            .iter()
            .map(|point| (point.time, point.value))
            .collect()
    };
    assert!(
        runtime
            .band(BandTarget::Track(0), gain, (0.0, 1.0), 2)
            .is_none(),
        "video tracks have no volume lane"
    );
    let band = runtime.band(A1, gain, (0.0, 1.0), 3).ok_or("band")?;
    assert!(band.keys.is_empty());
    assert!(
        band.samples.iter().all(|value| close(*value, 1.0)),
        "the fader"
    );
    let depth = runtime.undo.borrow().len();

    // With no points the line writes one at the start, which holds.
    runtime.set_band_level(&ui, A1, gain, 0.5)?;
    assert_eq!(points(&runtime), vec![(RationalTime::ZERO, 0.5)]);
    let band = runtime.band(A1, gain, (0.0, 1.0), 3).ok_or("band")?;
    assert!(band.samples.iter().all(|value| close(*value, 0.5)), "held");

    // Add at 5 s, move it to 8 s and silence, then delete the first.
    runtime.add_band_key(&ui, A1, gain, 0.5)?;
    assert_eq!(points(&runtime).len(), 2);
    assert_eq!(points(&runtime)[1], (RationalTime::from_integer(5), 0.5));
    runtime.move_band_key(&ui, A1, gain, RationalTime::from_integer(5), 0.8, 0.0)?;
    assert_eq!(points(&runtime)[1], (RationalTime::from_integer(8), 0.0));
    let band = runtime.band(A1, gain, (0.0, 1.0), 11).ok_or("band")?;
    assert!(
        band.samples[4] < 0.5 && band.samples[4] > 0.0,
        "{:?}",
        band.samples
    );
    runtime.set_band_keys(&ui, A1, gain, &[(RationalTime::ZERO, 0.25)])?;
    assert!(close(points(&runtime)[0].1, 0.25));
    runtime.delete_band_key(&ui, A1, gain, RationalTime::ZERO)?;
    assert_eq!(points(&runtime), vec![(RationalTime::from_integer(8), 0.0)]);
    assert_eq!(runtime.undo.borrow().len(), depth + 5, "one step each");
    Ok(())
}

#[test]
fn the_line_drags_and_ctrl_clicks_in_a_window() -> TestResult {
    let (ui, runtime) = fixture("window")?;
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_snap_enabled(false);
    window.draw("RUBBER_BAND")?;
    let clip = window
        .probe()
        .clips
        .first()
        .copied()
        .flatten()
        .ok_or("clip")?;
    window.click(clip.center())?;
    assert_eq!(ui.get_selected_clip_index(), 0);
    assert_eq!(ui.get_keyframe_property().as_str(), "opacity");
    window.draw("RUBBER_BAND_SELECTED")?;

    // The band sits inside the clip, 4 points from the top and bottom;
    // full opacity is its top. Dragging it halfway down halves it.
    let clip = window
        .probe()
        .clips
        .first()
        .copied()
        .flatten()
        .ok_or("clip")?;
    let area = clip.shrink2(egui::vec2(0.0, 4.0));
    let x = clip.left() + clip.width() * 0.3;
    window.drag(
        egui::pos2(x, area.top()),
        egui::pos2(x, area.top() + area.height() * 0.5),
    )?;
    let level = opacity(&runtime)?;
    assert!(
        close(level, BandScale::opacity().value_at(0.5)),
        "{level} · {}",
        ui.get_feedback()
    );
    assert_eq!(ui.get_selected_clip_index(), 0, "the clip did not move");

    // Ctrl/⌘-click on the line adds a keyframe at that level.
    window.draw("RUBBER_BAND_HALF")?;
    let y = area.bottom() - BandScale::opacity().height(level) * area.height();
    window.click_with(
        egui::pos2(clip.left() + clip.width() * 0.6, y),
        egui::PointerButton::Primary,
        egui::Modifiers::COMMAND,
    )?;
    let added = keys(&runtime, BandTarget::Clip(0), AnimatedProperty::Opacity);
    assert_eq!(added.len(), 1, "{}", ui.get_feedback());
    assert!(close(added[0].value, level));

    // Alt/Option-click on its diamond deletes it.
    window.draw("RUBBER_BAND_KEY")?;
    let x = clip.left() + added[0].ratio * clip.width();
    window.click_with(
        egui::pos2(x, y),
        egui::PointerButton::Primary,
        egui::Modifiers::ALT,
    )?;
    assert!(
        keys(&runtime, BandTarget::Clip(0), AnimatedProperty::Opacity).is_empty(),
        "{}",
        ui.get_feedback()
    );
    Ok(())
}

#[test]
fn the_track_volume_lane_drags_in_a_window() -> TestResult {
    let (ui, runtime) = fixture("track-window")?;
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_snap_enabled(false);
    runtime.handle("view.track_volume", &ui)?;
    assert!(runtime.show_track_volume.get());
    window.draw("TRACK_VOLUME")?;
    // The sound clip spans the whole sequence on A1; the lane is a point
    // wider than the clip top and bottom, and its band 4 points inside.
    let sound = window
        .probe()
        .clips
        .get(1)
        .copied()
        .flatten()
        .ok_or("sound clip")?;
    let area = egui::Rect::from_min_max(
        egui::pos2(sound.left(), sound.top() + 3.0),
        egui::pos2(sound.right(), sound.bottom() - 3.0),
    );
    let gain = AnimatedProperty::AudioGain;
    let y = |value: f32| area.bottom() - BandScale::volume().height(value) * area.height();
    let x = sound.left() + sound.width() * 0.3;
    // 0 dB down to the band's middle.
    let target = area.height().mul_add(-0.5, area.bottom());
    window.drag(egui::pos2(x, y(1.0)), egui::pos2(x, target))?;
    let band = runtime.band(A1, gain, (0.0, 1.0), 2).ok_or("band")?;
    assert_eq!(band.keys.len(), 1, "{}", ui.get_feedback());
    assert!(
        close(band.keys[0].value, BandScale::volume().value_at(0.5)),
        "{band:?}"
    );
    assert_eq!(ui.get_selected_clip_index(), -1, "no clip was picked");
    Ok(())
}

#[test]
fn any_property_is_a_band_chosen_from_show_keyframes() -> TestResult {
    let (ui, runtime) = fixture("any")?;
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_snap_enabled(false);

    // Show Keyframes lists the picture's transform, and the sound's volume.
    let names = |index| -> Vec<String> {
        runtime
            .band_choices(index)
            .into_iter()
            .map(|(_, name)| name)
            .collect()
    };
    assert_eq!(
        names(0),
        [
            "Opacity",
            "Position X",
            "Position Y",
            "Scale X",
            "Scale Y",
            "Rotation"
        ]
    );
    assert_eq!(names(1), ["Volume"]);

    // Rotation as the band: -360° at the bottom to 360° at the top, so a
    // drag from the middle a quarter of the way up turns the clip 180°.
    window.draw("RUBBER_BAND_ANY")?;
    let clip = window
        .probe()
        .clips
        .first()
        .copied()
        .flatten()
        .ok_or("clip")?;
    window.click(clip.center())?;
    ui.set_keyframe_property("rotation".into());
    window.draw("RUBBER_BAND_ROTATION")?;
    let area = clip.shrink2(egui::vec2(0.0, 4.0));
    let (x, middle) = (clip.left() + clip.width() * 0.3, area.center().y);
    window.drag(
        egui::pos2(x, middle),
        egui::pos2(x, middle - area.height() * 0.25),
    )?;
    let rotation = {
        let project = runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .ok_or("sequence")?;
        sequence.tracks[0].clips[0].transform.rotation_degrees
    };
    assert!(
        (rotation - 180.0).abs() < 2.0,
        "{rotation} · {}",
        ui.get_feedback()
    );
    assert!(
        ui.get_feedback().starts_with("Rotation"),
        "{}",
        ui.get_feedback()
    );

    // Ctrl/⌘-click keys it; the keyframe is a rotation keyframe.
    window.draw("RUBBER_BAND_ROTATED")?;
    let y = area.bottom() - (rotation + 360.0) / 720.0 * area.height();
    window.click_with(
        egui::pos2(clip.left() + clip.width() * 0.6, y),
        egui::PointerButton::Primary,
        egui::Modifiers::COMMAND,
    )?;
    let added = keys(&runtime, BandTarget::Clip(0), AnimatedProperty::Rotation);
    assert_eq!(added.len(), 1, "{}", ui.get_feedback());
    assert!((added[0].value - rotation).abs() < 0.5);
    Ok(())
}
