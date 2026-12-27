//! The Effects browser and the effect stack in Effect Controls. Runs inside
//! the offscreen workspace test on its V1 clip.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use prism_project::{VideoEffect, VideoEffectKind};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The first V1 clip's effect stack.
fn stack(runtime: &NativeExportRuntime) -> Vec<VideoEffect> {
    let project = runtime.project.borrow();
    project
        .as_ref()
        .and_then(|project| {
            let clip = project.sequences.values().next()?.tracks[0].clips.first()?;
            Some(project.clip_effects(clip.id).to_vec())
        })
        .unwrap_or_default()
}

fn names(runtime: &NativeExportRuntime) -> Vec<&'static str> {
    stack(runtime)
        .iter()
        .map(|effect| effect.kind.name())
        .collect()
}

fn run(ui: &PrismStudio, command: &str) {
    ui.set_feedback("".into());
    ui.invoke_command_invoked(command.into());
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Effects".into());
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(0);
    ui.invoke_clip_selected(0);

    // Search narrows the browser; Apply adds to the end of the stack.
    ui.invoke_effect_search("gaussian".into());
    assert_eq!(ui.get_effect_catalog().row_count(), 1);
    ui.invoke_effect_search("".into());
    assert_eq!(
        ui.get_effect_catalog().row_count(),
        prism_project::VIDEO_EFFECTS.len() + prism_project::AUDIO_EFFECTS.len(),
        "every video and audio effect"
    );
    run(ui, "effect.apply.1");
    // A drop targets its clip even with no selection.
    ui.set_selected_clip_index(-1);
    run(ui, "effect.drop.0.3");
    ui.invoke_clip_selected(0);
    assert_eq!(
        names(runtime),
        ["Gaussian Blur", "Black & White"],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one step each");
    assert_eq!(
        ui.get_clip_effects().row_count(),
        2,
        "Effect Controls lists them"
    );
    draw(window, "EFFECTS");

    // Edit a setting; out-of-range and non-numbers are refused.
    ui.invoke_effect_edit(0, 0, "25".into());
    assert_eq!(
        stack(runtime)[0].kind,
        VideoEffectKind::GaussianBlur { radius: 25.0 },
        "{}",
        ui.get_feedback()
    );
    ui.invoke_effect_edit(0, 0, "500".into());
    assert_eq!(ui.get_feedback(), "Radius must be from 0 to 100");
    ui.invoke_effect_edit(0, 0, "lots".into());
    assert!(ui.get_feedback().contains("not a number"));
    assert_eq!(
        ui.get_clip_effects()
            .row_data(0)
            .and_then(|row| row.params.row_data(0))
            .map(|param| param.value.to_string()),
        Some("25".to_owned()),
        "the field shows the stored value again"
    );

    // Bypass, reorder, reset and remove.
    run(ui, "effect.toggle.1");
    assert!(!stack(runtime)[1].enabled, "{}", ui.get_feedback());
    run(ui, "effect.up.1");
    assert_eq!(names(runtime), ["Black & White", "Gaussian Blur"]);
    run(ui, "effect.reset.1");
    assert_eq!(
        stack(runtime)[1].kind,
        VideoEffectKind::GaussianBlur { radius: 10.0 }
    );
    run(ui, "effect.remove.0");
    assert_eq!(names(runtime), ["Gaussian Blur"]);

    chroma_key(ui, runtime, window)?;
    effect_keyframes(ui, runtime);
    super::keyframe_graph_tests::exercise(ui, runtime, window)?;

    let before_preset = runtime.undo.borrow().len();
    let before_stack = stack(runtime);
    ui.set_selected_clip_index(-1);
    runtime.handle("effect.preset.drop.0.contrast_mono", ui)?;
    assert_eq!(runtime.undo.borrow().len(), before_preset + 1);
    assert!(names(runtime).ends_with(&["Black & White", "Basic Colour"]));
    runtime.apply_history(ui, false)?;
    assert_eq!(stack(runtime), before_stack);

    // With no clip selected, nothing is applied (audio clips are refused by
    // the engine; see prism-commands effect tests).
    ui.set_selected_clip_index(-1);
    ui.set_selected_clips(String::new().into());
    let before = runtime.undo.borrow().len();
    run(ui, "effect.apply.0");
    assert!(
        ui.get_feedback().contains("Select"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), before);

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert!(stack(runtime).is_empty());
    ui.set_selected_clip_index(-1);
    ui.set_browser_tab("Media".into());
    Ok(())
}

/// Chroma Key's eyedropper sets its key colour as one undoable step, and
/// Show Matte toggles a view setting without touching history.
fn chroma_key(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &TestWindow) -> TestResult {
    let index = prism_project::VIDEO_EFFECTS
        .iter()
        .position(|kind| matches!(kind, VideoEffectKind::ChromaKey { .. }))
        .ok_or("Chroma Key is in the catalogue")?;
    ui.set_selected_clip_index(0);
    ui.invoke_clip_selected(0);
    run(ui, &format!("effect.apply.{index}"));
    let at = stack(runtime).len() - 1;
    assert_eq!(names(runtime)[at], "Chroma Key", "{}", ui.get_feedback());
    let row = ui.get_clip_effects().row_data(at).ok_or("listed")?;
    assert_eq!(
        row.params.row_data(3).map(|param| param.label.to_string()),
        Some("Similarity".to_owned())
    );
    let depth = runtime.undo.borrow().len();
    runtime.set_effect_key(ui, at, [240.0, 0.8, 0.5])?;
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one step");
    assert!(matches!(
        stack(runtime)[at].kind,
        VideoEffectKind::ChromaKey { key, spill }
            if (key.hue - 240.0).abs() < 1e-4 && (key.saturation - 0.8).abs() < 1e-4 && (spill - 0.5).abs() < 1e-6
    ));
    assert!(!ui.get_show_matte());
    draw(window, "EFFECTS");
    assert!(
        window.probe().show_matte.is_some(),
        "Effect Controls offers Show Matte under the key"
    );
    runtime.handle("view.matte", ui)?;
    assert!(ui.get_show_matte());
    runtime.handle("view.matte", ui)?;
    assert!(!ui.get_show_matte());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "a view setting only"
    );
    run(ui, &format!("effect.remove.{at}"));
    Ok(())
}

/// The Colour panel edits the clip's Basic Colour, Curves and Colour Wheels
/// effects, adding each on first use, one undoable step per change.
pub(super) fn colour(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    ui.set_active_workspace("EDIT".into());
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Colour".into());
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(0);
    ui.invoke_clip_selected(0);
    assert!(ui.get_colour_clip(), "a video clip is selected");
    assert_eq!(
        ui.get_colour_wheels().iter().collect::<Vec<f32>>(),
        [0.0; 9]
    );

    run(ui, "colour.set.wheels.0=240,1=0.3");
    assert_eq!(names(runtime), ["Colour Wheels"], "{}", ui.get_feedback());
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one step");
    assert_eq!(
        ui.get_colour_wheels().iter().take(2).collect::<Vec<f32>>(),
        [240.0, 0.3]
    );
    // The same section edits the same effect rather than adding another.
    run(ui, "colour.set.wheels.5=0.1");
    run(ui, "colour.set.curves.2=0.6");
    run(ui, "colour.set.basic.0=0.5");
    assert_eq!(names(runtime), ["Colour Wheels", "Curves", "Basic Colour"]);
    assert_eq!(runtime.undo.borrow().len(), depth + 4);
    assert!(matches!(
        stack(runtime)[1].kind,
        VideoEffectKind::Curves { curves } if (curves[0][2] - 0.6).abs() < 1e-6
    ));
    // Out of range is refused and changes nothing.
    run(ui, "colour.set.wheels.1=2");
    assert_eq!(ui.get_feedback(), "Shadows amount must be from 0 to 1");
    assert_eq!(runtime.undo.borrow().len(), depth + 4);
    draw(window, "COLOUR");
    run(ui, "colour.reset.wheels");
    assert_eq!(
        ui.get_colour_wheels().iter().collect::<Vec<f32>>(),
        [0.0; 9]
    );
    assert_eq!(names(runtime).len(), 3, "reset keeps the effect, neutral");
    // Effect Controls shows the wheels' values as ordinary settings.
    assert_eq!(
        ui.get_clip_effects()
            .row_data(0)
            .and_then(|row| row.params.row_data(5))
            .map(|param| param.label.to_string()),
        Some("Highlights amount".to_owned())
    );

    lut(ui, runtime)?;

    ui.set_selected_clip_index(-1);
    ui.invoke_clip_selected(-1);
    assert!(!ui.get_colour_clip());
    run(ui, "colour.set.basic.0=1");
    assert!(
        ui.get_feedback().contains("Select"),
        "{}",
        ui.get_feedback()
    );

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert!(stack(runtime).is_empty());
    ui.set_inspector_tab("Properties".into());
    Ok(())
}

/// A LUT file is applied, replaced, relinked when moved and removed, each one
/// undoable step; the project lists only LUTs in use.
fn lut(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let folder = std::env::temp_dir().join(format!("prism-lut-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let cube = |name: &str| -> TestResult<std::path::PathBuf> {
        let path = folder.join(name);
        std::fs::write(
            &path,
            "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n",
        )?;
        Ok(path)
    };
    let (film, warm) = (cube("film.cube")?, cube("warm.cube")?);
    let listed = || {
        runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.luts().clone())
            .unwrap_or_default()
    };
    let depth = runtime.undo.borrow().len();
    runtime.use_lut(ui, &film)?;
    assert_eq!(ui.get_colour_lut().as_str(), "film.cube");
    assert!(!ui.get_colour_lut_missing());
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one step");
    // The panel's Intensity slider edits the LUT effect's one setting.
    let index = ui.get_colour_lut_index();
    assert!(index >= 0, "the panel knows where the LUT is");
    assert!((ui.get_colour_lut_intensity() - 1.0).abs() < f32::EPSILON);
    ui.invoke_effect_edit(index, 0, "0.5".into());
    assert!(
        (ui.get_colour_lut_intensity() - 0.5).abs() < f32::EPSILON,
        "{}",
        ui.get_feedback()
    );
    ui.invoke_effect_edit(index, 0, "3".into());
    assert_eq!(ui.get_feedback(), "Intensity must be from 0 to 1");
    run(ui, "edit.undo");
    // Undo clears the selection; select the clip again.
    ui.set_selected_clip_index(0);
    ui.invoke_clip_selected(0);
    assert!((ui.get_colour_lut_intensity() - 1.0).abs() < f32::EPSILON);
    assert_eq!(
        ui.get_clip_effects()
            .iter()
            .last()
            .map(|item| item.name.to_string()),
        Some("LUT · film.cube".to_owned())
    );
    // Choosing another replaces it; the first file is no longer listed.
    runtime.use_lut(ui, &warm)?;
    assert_eq!(
        names(runtime).iter().filter(|name| **name == "LUT").count(),
        1
    );
    assert_eq!(
        listed().values().cloned().collect::<Vec<_>>(),
        [warm.to_string_lossy().into_owned()]
    );
    // Moved away, it shows as missing until relinked.
    let moved = folder.join("moved.cube");
    std::fs::rename(&warm, &moved)?;
    runtime.update_inspector(ui);
    assert!(ui.get_colour_lut_missing());
    runtime.relink_lut(ui, &moved)?;
    assert!(!ui.get_colour_lut_missing());
    assert_eq!(ui.get_colour_lut().as_str(), "moved.cube");
    // A missing LUT is refused.
    assert!(runtime.use_lut(ui, &folder.join("nothing.cube")).is_err());
    ui.invoke_command_invoked("colour.lut.remove".into());
    assert_eq!(ui.get_colour_lut().as_str(), "");
    assert!(listed().is_empty(), "an unused LUT is dropped");
    assert_eq!(runtime.undo.borrow().len(), depth + 4);
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

/// Keyframes on the remaining blur's radius: set, refused out of range,
/// carried when effects move, removed with the effect and back on undo.
fn effect_keyframes(ui: &PrismStudio, runtime: &NativeExportRuntime) {
    // Keyframe the blur's radius: Effect Controls lists it as a property.
    ui.set_keyframe_property("effect.0.0".into());
    ui.set_keyframe_time("0".into());
    ui.set_keyframe_value("40".into());
    run(ui, "timeline.set_keyframe");
    let keyed = |runtime: &NativeExportRuntime| {
        let project = runtime.project.borrow();
        project
            .as_ref()
            .and_then(|project| {
                let clip = project.sequences.values().next()?.tracks[0].clips.first()?;
                Some(
                    project
                        .clip_keyframes(clip.id)
                        .iter()
                        .copied()
                        .filter(|keyframe| {
                            matches!(
                                keyframe.property,
                                prism_project::AnimatedProperty::Effect { .. }
                            )
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default()
    };
    assert_eq!(keyed(runtime).len(), 1, "{}", ui.get_feedback());
    assert_eq!(
        keyed(runtime)[0].property,
        prism_project::AnimatedProperty::Effect {
            effect: 0,
            setting: 0
        }
    );
    ui.set_keyframe_value("500".into());
    run(ui, "timeline.set_keyframe");
    assert_eq!(keyed(runtime).len(), 1, "out of range is refused");
    assert!((keyed(runtime)[0].value - 40.0).abs() < f32::EPSILON);
    // An effect moved in front of the blur pushes its keyframe to position
    // 1; moving it back returns the keyframe to 0; removing the effect in
    // front moves it back too.
    let blur_at =
        |runtime: &NativeExportRuntime| keyed(runtime).first().map(|keyframe| keyframe.property);
    let at = |effect| Some(prism_project::AnimatedProperty::Effect { effect, setting: 0 });
    run(ui, "effect.apply.3");
    run(ui, "effect.up.1");
    assert_eq!(names(runtime), ["Black & White", "Gaussian Blur"]);
    assert_eq!(blur_at(runtime), at(1), "the keyframe moved with the blur");
    run(ui, "effect.down.0");
    assert_eq!(names(runtime), ["Gaussian Blur", "Black & White"]);
    assert_eq!(blur_at(runtime), at(0));
    run(ui, "effect.up.1");
    run(ui, "effect.remove.0");
    assert_eq!(names(runtime), ["Gaussian Blur"]);
    assert_eq!(blur_at(runtime), at(0), "removing the effect in front");
    // Removing the effect removes its keyframes.
    run(ui, "effect.remove.0");
    assert!(keyed(runtime).is_empty());
    run(ui, "edit.undo");
    assert_eq!(names(runtime), ["Gaussian Blur"]);
    assert_eq!(keyed(runtime).len(), 1, "undo brings both back");
    ui.set_keyframe_property("opacity".into());
}

/// Audio effects on the selected audio clip: applied from the browser,
/// listed in Effect Controls, edited, refused out of range, bypassed and
/// removed, each one undoable step; video effects are refused on it.
pub(super) fn audio_effects(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    clip_id: prism_core::ClipId,
) -> TestResult {
    let stack = |runtime: &NativeExportRuntime| {
        runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.clip_audio_effects(clip_id).to_vec())
            .unwrap_or_default()
    };
    let depth = runtime.undo.borrow().len();
    ui.invoke_effect_search("".into());
    run(ui, "effect.apply.0");
    assert!(
        ui.get_feedback().contains("video clips"),
        "{}",
        ui.get_feedback()
    );
    runtime.handle("effect.preset.builtin.dialogue_cleanup", ui)?;
    assert_eq!(stack(runtime).len(), 2, "{}", ui.get_feedback());
    assert_eq!(
        ui.get_clip_effects()
            .iter()
            .map(|item| item.name.to_string())
            .collect::<Vec<_>>(),
        ["High-Pass Filter", "Compressor"]
    );
    ui.invoke_effect_edit(0, 0, "150".into());
    assert_eq!(
        stack(runtime)[0].kind,
        prism_project::AudioEffectKind::HighPass { cutoff_hz: 150.0 }
    );
    ui.invoke_effect_edit(1, 1, "50".into());
    assert_eq!(ui.get_feedback(), "Ratio must be from 1 to 20");
    run(ui, "effect.toggle.1");
    assert!(!stack(runtime)[1].enabled);
    ui.set_keyframe_property("effect.0.0".into());
    ui.set_keyframe_time("0".into());
    ui.set_keyframe_value("400".into());
    run(ui, "timeline.set_keyframe");
    assert!(ui.get_feedback().contains("saved"), "{}", ui.get_feedback());
    let keys = || {
        runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.clip_keyframes(clip_id).to_vec())
            .unwrap_or_default()
    };
    assert_eq!(keys().len(), 1);
    run(ui, "effect.down.0");
    assert_eq!(
        keys()[0].property,
        prism_project::AnimatedProperty::Effect {
            effect: 1,
            setting: 0
        }
    );
    run(ui, "effect.remove.1");
    assert!(keys().is_empty());
    assert_eq!(stack(runtime).len(), 1);
    assert_eq!(runtime.undo.borrow().len(), depth + 6);
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert!(stack(runtime).is_empty());
    Ok(())
}

/// A CLAP plugin from the browser's scan on the selected audio clip: an
/// entry of its own, its parameters in Effect Controls by name and range,
/// edits and reset as one undoable step each, and presets refused.
#[allow(clippy::too_many_lines)]
pub(super) fn plugin_effects(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    clip_id: prism_core::ClipId,
) -> TestResult {
    use prism_project::{AudioEffectKind, PluginParam};
    super::plugins_ui::set_plugins(vec![super::plugins_ui::ScannedPlugin {
        path: "/plugins/Gain.clap".into(),
        info: prism_clap::PluginInfo {
            id: "dev.prism.test-gain".to_owned(),
            name: "Prism Test Gain".to_owned(),
            vendor: "Prism".to_owned(),
            version: "1".to_owned(),
            features: vec!["audio-effect".to_owned()],
            params: vec![prism_clap::ParamInfo {
                id: 0,
                name: "Gain".to_owned(),
                min: -60.0,
                max: 12.0,
                default: 0.0,
                stepped: false,
            }],
        },
    }]);
    let depth = runtime.undo.borrow().len();
    let selected = ui.get_selected_clip_index();
    let row = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("a project")?;
        (0..ui.get_timeline_clips().row_count())
            .find(|&row| {
                i32::try_from(row)
                    .ok()
                    .and_then(|row| super::selection::clip_at(project, row))
                    .is_some_and(|clip| clip.clip_id == clip_id)
            })
            .ok_or("the audio clip on the timeline")?
    };
    ui.set_selected_clip_index(i32::try_from(row)?);
    ui.invoke_effect_search("test gain".into());
    let item = ui
        .get_effect_catalog()
        .row_data(0)
        .ok_or("the plugin is listed")?;
    assert_eq!(item.index, 1000);
    run(ui, &format!("effect.apply.{}", item.index));
    let entry = |runtime: &NativeExportRuntime| {
        let project = runtime.project.borrow();
        let project = project.as_ref()?;
        let AudioEffectKind::Plugin { plugin } = project.clip_audio_effects(clip_id).last()?.kind
        else {
            return None;
        };
        Some((plugin, project.audio_plugin(plugin)?.clone()))
    };
    let (id, plugin) = entry(runtime).ok_or_else(|| ui.get_feedback().to_string())?;
    assert_eq!(plugin.path, "/plugins/Gain.clap");
    assert!(plugin.params.is_empty());
    let last = ui.get_clip_effects().row_count() - 1;
    let row = ui
        .get_clip_effects()
        .row_data(last)
        .ok_or("Effect Controls lists it")?;
    assert_eq!(row.name.as_str(), "Prism Test Gain");
    assert_eq!(
        row.params
            .row_data(0)
            .map(|param| (param.label.to_string(), param.value.to_string())),
        Some(("Gain".to_owned(), "0".to_owned()))
    );
    let index = i32::try_from(last)?;
    ui.invoke_effect_edit(index, 0, "-6".into());
    assert_eq!(
        entry(runtime).map(|(_, plugin)| plugin.params),
        Some(vec![PluginParam { id: 0, value: -6.0 }]),
        "{}",
        ui.get_feedback()
    );
    ui.invoke_effect_edit(index, 0, "40".into());
    assert_eq!(ui.get_feedback(), "Gain must be from -60 to 12");
    run(ui, &format!("effect.reset.{last}"));
    assert_eq!(
        entry(runtime).map(|(same, plugin)| (same, plugin.params)),
        Some((id, Vec::new()))
    );
    let refused = runtime.handle("effect.preset.save", ui);
    assert!(
        refused.is_err_and(|error| error.contains("CLAP")),
        "presets cannot hold plugins"
    );
    // As a track insert from the Mixer: an entry of its own, set by slot.
    let track = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("a project")?;
        super::mixer::audio_tracks(project)
            .first()
            .map(|(_, track)| track.id)
            .ok_or("an audio track")?
    };
    let inserts = |runtime: &NativeExportRuntime| {
        let project = runtime.project.borrow();
        project.as_ref().map_or_else(Vec::new, |project| {
            project
                .track_audio_effects(track)
                .iter()
                .filter_map(|effect| match effect.kind {
                    AudioEffectKind::Plugin { plugin } => project.audio_plugin(plugin).cloned(),
                    _ => None,
                })
                .collect()
        })
    };
    let before = runtime
        .project
        .borrow()
        .as_ref()
        .map_or(0, |project| project.track_audio_effects(track).len());
    ui.invoke_mixer_action(0, "insert-plugin".into(), "0".into());
    assert_eq!(inserts(runtime).len(), 1, "{}", ui.get_feedback());
    ui.invoke_mixer_action(0, "insert-set".into(), format!("{before}.0.-3").into());
    assert_eq!(
        inserts(runtime)[0].params,
        vec![PluginParam { id: 0, value: -3.0 }],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 5,
        "apply, edit, reset, insert, insert setting"
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert!(entry(runtime).is_none());
    super::plugins_ui::set_plugins(Vec::new());
    ui.invoke_effect_search("".into());
    ui.set_selected_clip_index(selected);
    Ok(())
}

/// Your own presets in the Effects browser: one applies from the list and
/// moves up, a vanished file is taken off with a message, and Remove from
/// list forgets one without touching its file.
pub(super) fn own_presets(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    clip_id: prism_core::ClipId,
) -> TestResult {
    use crate::saved_presets::SavedPreset;
    let folder = std::env::temp_dir().join(format!(
        "prism-own-presets-{}",
        prism_core::ClipId::new().as_uuid()
    ));
    std::fs::create_dir_all(&folder)?;
    let room = folder.join("Small room.prism-effects.json");
    std::fs::write(
        &room,
        br#"{"version":2,"effects":[],"audioEffects":[{"type":"reverb","size":0.3}]}"#,
    )?;
    let gone = folder.join("Gone.prism-effects.json");
    ui.set_own_presets(vec![
        SavedPreset::new(&gone, false),
        SavedPreset::new(&room, true),
    ]);
    let depth = runtime.undo.borrow().len();
    runtime.handle("effect.preset.own.1", ui)?;
    let stack = runtime
        .project
        .borrow()
        .as_ref()
        .map(|project| project.clip_audio_effects(clip_id).to_vec())
        .unwrap_or_default();
    assert_eq!(
        stack.last().map(|effect| effect.kind),
        Some(prism_project::AudioEffectKind::Reverb {
            size: 0.3,
            damping: 0.5,
            mix: 20.0
        })
    );
    let names = || {
        ui.own_presets()
            .into_iter()
            .map(|preset| preset.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(), ["Small room", "Gone"], "applied moves up");
    // Dropped on the clip, with nothing selected, it applies there.
    let target = ui.get_selected_clip_index();
    ui.set_selected_clip_index(-1);
    runtime.handle(&format!("effect.preset.owndrop.{target}.0"), ui)?;
    ui.set_selected_clip_index(target);
    let count = runtime
        .project
        .borrow()
        .as_ref()
        .map_or(0, |project| project.clip_audio_effects(clip_id).len());
    assert_eq!(count, stack.len() + 1, "{}", ui.get_feedback());
    assert!(runtime.handle("effect.preset.owndrop.x.0", ui).is_err());
    let refused = runtime.handle("effect.preset.own.1", ui);
    assert!(
        refused.is_err_and(|error| error.contains("no longer there")),
        "a missing file"
    );
    assert_eq!(names(), ["Small room"]);
    runtime.handle("effect.preset.forget.0", ui)?;
    assert!(names().is_empty());
    assert!(room.is_file(), "forgetting keeps the file");
    assert!(runtime.handle("effect.preset.own.0", ui).is_err());
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    std::fs::remove_dir_all(folder)?;
    Ok(())
}
