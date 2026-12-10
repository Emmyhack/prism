//! The Sound panel's runtime: typing the selected audio clip and its
//! controls, each one undoable step. Runs inside the Mixer test with an
//! audio clip selected and no audio effects on it.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::toolkit::Model;
use prism_core::ClipId;
use prism_project::{AudioClipType, AudioEffect, AudioEffectKind};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn run(ui: &PrismStudio, command: &str) {
    ui.set_feedback("".into());
    ui.invoke_command_invoked(command.into());
}

/// Reduce Noise and Reduce Sibilance, turned on after Rumble and Clarity.
fn cleanup_controls(ui: &PrismStudio, effects: impl Fn() -> Vec<AudioEffect>) {
    let controls = |ui: &PrismStudio| ui.get_sound_controls().iter().collect::<Vec<f32>>();
    run(ui, "sound.on.noise");
    assert_eq!(
        effects()[2].kind,
        AudioEffectKind::NoiseReduction {
            reduction_db: 15.0,
            sensitivity_db: 6.0
        }
    );
    assert!((controls(ui)[3] - 5.0).abs() < 1e-4);
    run(ui, "sound.on.sibilance");
    assert_eq!(
        effects()[3].kind,
        AudioEffectKind::DeEsser {
            frequency_hz: 6000.0,
            threshold_db: -35.0,
            reduction_db: 6.0
        }
    );
    assert!((controls(ui)[4] - 5.0).abs() < 1e-4);
}

pub(in crate::native_ui) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    clip_id: ClipId,
) -> TestResult {
    let state = |runtime: &NativeExportRuntime| -> (Option<AudioClipType>, Vec<AudioEffect>) {
        runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| {
                (
                    project.clip_audio_type(clip_id),
                    project.clip_audio_effects(clip_id).to_vec(),
                )
            })
            .unwrap_or_default()
    };
    let controls = |ui: &PrismStudio| ui.get_sound_controls().iter().collect::<Vec<f32>>();
    let depth = runtime.undo.borrow().len();
    // Undo in the test before this one may have cleared the selection.
    let index = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| {
            project
                .sequences
                .values()
                .next()?
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .position(|clip| clip.id == clip_id)
        })
        .ok_or("the audio clip is not on the timeline")?;
    ui.set_selected_clip_index(i32::try_from(index)?);
    runtime.update_inspector(ui);
    assert!(ui.get_sound_clip());
    assert_eq!(ui.get_sound_type().as_str(), "");

    run(ui, "sound.type.dialogue");
    assert_eq!(state(runtime).0, Some(AudioClipType::Dialogue));
    assert_eq!(ui.get_sound_type().as_str(), "dialogue");
    run(ui, "sound.type.dialogue");
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "no step for the same type"
    );

    run(ui, "sound.on.rumble");
    assert_eq!(
        state(runtime).1[0].kind,
        AudioEffectKind::HighPass { cutoff_hz: 130.0 }
    );
    assert_eq!(controls(ui), [5.0, -1.0, -1.0, -1.0, -1.0]);
    run(ui, "sound.set.rumble.10");
    assert_eq!(
        state(runtime).1[0].kind,
        AudioEffectKind::HighPass { cutoff_hz: 200.0 }
    );
    run(ui, "sound.set.rumble.11");
    assert_eq!(ui.get_feedback().as_str(), "Amount must be from 0 to 10");
    run(ui, "sound.on.clarity");
    assert_eq!(state(runtime).1.len(), 2);
    cleanup_controls(ui, || state(runtime).1);
    run(ui, "sound.off.rumble");
    assert!(!state(runtime).1[0].enabled, "off bypasses");
    assert!(controls(ui)[0] < 0.0, "off shows as off");
    assert_eq!(
        ui.get_clip_effects()
            .iter()
            .map(|item| item.name.to_string())
            .collect::<Vec<_>>(),
        [
            "High-Pass Filter",
            "Equalizer",
            "Noise Reduction",
            "De-esser"
        ],
        "the controls are ordinary effects"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 7);

    // Clearing the type keeps the effects.
    run(ui, "sound.type.none");
    assert_eq!(state(runtime).0, None);
    assert_eq!(state(runtime).1.len(), 4);
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(state(runtime), (None, Vec::new()));
    Ok(())
}
