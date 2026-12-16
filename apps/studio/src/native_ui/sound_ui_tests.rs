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

/// Reduce Noise, Reduce Sibilance and Enhance Speech, turned on after
/// Rumble and Clarity.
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
    run(ui, "sound.on.enhance");
    assert_eq!(
        effects()[4].kind,
        AudioEffectKind::EnhanceSpeech { amount: 50.0 }
    );
    run(ui, "sound.set.enhance.7");
    assert_eq!(
        effects()[4].kind,
        AudioEffectKind::EnhanceSpeech { amount: 70.0 }
    );
    assert!((controls(ui)[5] - 7.0).abs() < 1e-4);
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
    assert_eq!(controls(ui), [5.0, -1.0, -1.0, -1.0, -1.0, -1.0]);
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
            "De-esser",
            "Enhance Speech"
        ],
        "the controls are ordinary effects"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 9);

    // Clearing the type keeps the effects.
    run(ui, "sound.type.none");
    assert_eq!(state(runtime).0, None);
    assert_eq!(state(runtime).1.len(), 5);
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(state(runtime), (None, Vec::new()));
    Ok(())
}

/// Match Loudness applies a finished measurement as clip gain in one step.
/// A preset sets every type's target; Broadcast restores the defaults.
fn presets(ui: &PrismStudio, runtime: &NativeExportRuntime) {
    use super::match_loudness::{DEFAULT_TARGETS, PRESETS};
    let bits = |targets: [f32; 5]| targets.map(f32::to_bits);
    assert!(
        runtime
            .match_command("sound.match_preset.loud", ui)
            .is_err()
    );
    run(ui, "sound.match_preset.web");
    assert_eq!(bits(ui.sound_match_targets()), bits(PRESETS[1].2));
    assert_eq!(bits(ui.sound_match_targets())[1], (-16.0_f32).to_bits());
    assert_eq!(ui.sound_match_text().as_str(), "Web targets");
    run(ui, "sound.match_preset.broadcast");
    assert_eq!(bits(ui.sound_match_targets()), bits(DEFAULT_TARGETS));
}

/// The LUFS field edits only the target of the Sound panel's type, and the
/// targets are kept with the project view.
fn set_target(ui: &PrismStudio, target: f32) -> TestResult {
    use super::match_loudness::{DEFAULT_TARGETS, slot};
    use prism_project::AudioClipType;
    let mut expected = ui.sound_match_targets();
    expected[slot(AudioClipType::from_name(ui.get_sound_type().as_str()))] = target;
    run(ui, &format!("sound.match_lufs.{target}"));
    assert!((ui.sound_match_lufs() - target).abs() < f32::EPSILON);
    let targets = ui.sound_match_targets();
    assert!(
        targets
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < f32::EPSILON)
    );
    let saved = crate::native_ui::capture_view(ui);
    saved.validate()?;
    ui.set_sound_match_targets(DEFAULT_TARGETS);
    crate::native_ui::apply_view(ui, &saved);
    assert!((ui.sound_match_lufs() - target).abs() < f32::EPSILON);
    Ok(())
}

/// A measurement of an older revision is not applied; undoes one step.
fn stale_is_refused(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    sequence: prism_core::SequenceId,
    clip: prism_commands::ClipRef,
) -> TestResult {
    let stale = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        super::match_loudness::MatchJob::finished(
            Ok(vec![(clip, Some(-30.0))]),
            project,
            sequence,
            vec![(clip, -20.0)],
        )
    };
    runtime.apply_history(ui, false)?;
    *runtime.match_job.borrow_mut() = Some(stale);
    runtime.poll_match(ui);
    assert_eq!(
        ui.sound_match_text().as_str(),
        "The clips changed; match again"
    );
    Ok(())
}

pub(in crate::native_ui) fn match_loudness(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    clip_id: ClipId,
) -> TestResult {
    use super::match_loudness::{DEFAULT_TARGETS, MatchJob};
    use crate::native_ui::active_sequence::ActiveSequence as _;
    use prism_project::AnimatedProperty;
    let (sequence, clip) = {
        let project = runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .ok_or("no sequence")?;
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.clips.iter().any(|clip| clip.id == clip_id))
            .ok_or("the clip is not in the sequence")?;
        (
            sequence.id,
            prism_commands::ClipRef {
                track_id: track.id,
                clip_id,
            },
        )
    };
    let gains = || -> Vec<f32> {
        runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| {
                project
                    .clip_keyframes(clip.clip_id)
                    .iter()
                    .filter(|key| key.property == AnimatedProperty::AudioGain)
                    .map(|key| key.value)
                    .collect()
            })
            .unwrap_or_default()
    };
    let finish = |lufs: Option<f64>, target: f32| -> TestResult {
        let job = {
            let project = runtime.project.borrow();
            let project = project.as_ref().ok_or("no project")?;
            MatchJob::finished(
                Ok(vec![(clip, lufs)]),
                project,
                sequence,
                vec![(clip, target)],
            )
        };
        *runtime.match_job.borrow_mut() = Some(job);
        runtime.poll_match(ui);
        assert!(runtime.match_job.borrow().is_none());
        Ok(())
    };
    assert!(gains().is_empty(), "the clip starts without gain keys");
    assert!(runtime.match_command("sound.match_lufs.-2", ui).is_err());
    presets(ui, runtime);
    set_target(ui, -20.0)?;
    let depth = runtime.undo.borrow().len();

    // 10 dB quiet: one gain of 3.16 at the clip start, one undoable step.
    finish(Some(-30.0), -20.0)?;
    assert_eq!(
        ui.sound_match_text().as_str(),
        "Matched 1 clip to -20.0 LUFS"
    );
    let gain = gains();
    assert_eq!(gain.len(), 1);
    assert!((gain[0] - 3.162_278).abs() < 1e-4, "{gain:?}");
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    // Matching again scales the existing key: 6 dB loud halves it.
    finish(Some(-14.0), -20.0)?;
    assert!((gains()[0] - 1.584_893).abs() < 1e-4, "{:?}", gains());
    // Far too quiet stops at +12 dB; silence is left alone.
    finish(Some(-60.0), -20.0)?;
    assert!((gains()[0] - 4.0).abs() < 1e-6);
    assert!(
        ui.sound_match_text()
            .contains("stopped at the +12 dB gain limit")
    );
    finish(None, -20.0)?;
    assert_eq!(
        ui.sound_match_text().as_str(),
        "Nothing to match; 1 silent clip left alone"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 3);
    stale_is_refused(ui, runtime, sequence, clip)?;
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert!(gains().is_empty());
    ui.set_sound_match_targets(DEFAULT_TARGETS);
    Ok(())
}

/// The clip `clip_id` in the active sequence.
fn clip_ref(
    runtime: &NativeExportRuntime,
    clip_id: ClipId,
) -> Result<(prism_core::SequenceId, prism_commands::ClipRef), Box<dyn std::error::Error>> {
    use crate::native_ui::active_sequence::ActiveSequence as _;
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .ok_or("no sequence")?;
    let track = sequence
        .tracks
        .iter()
        .find(|track| track.clips.iter().any(|clip| clip.id == clip_id))
        .ok_or("the clip is not in the sequence")?;
    Ok((
        sequence.id,
        prism_commands::ClipRef {
            track_id: track.id,
            clip_id,
        },
    ))
}

/// Find Hum leaves a keyframed Hum Removal and a full stack alone.
fn skips_keyframed_and_full(
    runtime: &NativeExportRuntime,
    sequence: prism_core::SequenceId,
    clip: prism_commands::ClipRef,
    count: usize,
) -> TestResult {
    use super::find_hum::{Skipped, hum_command};
    let clip_id = clip.clip_id;
    let hum = |frequency_hz: f32, harmonics: u32| prism_audio::Hum {
        frequency_hz,
        harmonics,
        prominence_db: 30.0,
    };
    let project = runtime.project.borrow();
    let mut project = project.as_ref().ok_or("no project")?.clone();
    // A keyframed frequency is the editor's; a full stack has no room.
    let index = u8::try_from(count - 1)?;
    project.set_clip_keyframes(
        clip_id,
        vec![prism_project::PropertyKeyframe {
            property: prism_project::AnimatedProperty::Effect {
                effect: index,
                setting: 0,
            },
            time: prism_timeline::RationalTime::new(0, 1)?,
            value: 50.0,
            interpolation: prism_project::KeyframeInterpolation::Linear,
        }],
    );
    assert_eq!(
        hum_command(&project, sequence, clip, hum(50.0, 2)).err(),
        Some(Skipped::Keyframed)
    );
    let compressor = AudioEffect::new(AudioEffectKind::Compressor {
        threshold_db: -20.0,
        ratio: 2.0,
        makeup_db: 0.0,
    });
    project.set_clip_audio_effects(
        clip_id,
        vec![compressor; prism_project::MAX_CLIP_AUDIO_EFFECTS],
    );
    assert_eq!(
        hum_command(&project, sequence, clip, hum(50.0, 2)).err(),
        Some(Skipped::Full)
    );
    Ok(())
}

/// Find Hum adds a tuned Hum Removal, retunes it, leaves keyframed and full
/// stacks alone, refuses stale results and undoes as one step each.
pub(in crate::native_ui) fn find_hum(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    clip_id: ClipId,
) -> TestResult {
    use super::find_hum::HumJob;
    use prism_audio::Hum;
    let (sequence, clip) = clip_ref(runtime, clip_id)?;
    let effects = || -> Vec<AudioEffect> {
        runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.clip_audio_effects(clip_id).to_vec())
            .unwrap_or_default()
    };
    let hum = |frequency_hz: f32, harmonics: u32| Hum {
        frequency_hz,
        harmonics,
        prominence_db: 30.0,
    };
    let finish = |found: Option<Hum>| -> TestResult {
        let job = {
            let project = runtime.project.borrow();
            let project = project.as_ref().ok_or("no project")?;
            HumJob::finished(Ok(vec![(clip, found)]), project, sequence)
        };
        *runtime.hum_job.borrow_mut() = Some(job);
        runtime.poll_hum(ui);
        assert!(runtime.hum_job.borrow().is_none());
        Ok(())
    };
    let start = effects();
    let depth = runtime.undo.borrow().len();
    finish(Some(hum(50.02, 3)))?;
    assert_eq!(
        ui.sound_hum_text().as_str(),
        "Removed 50.0 Hz hum from 1 clip"
    );
    let mut expected = start.clone();
    expected.push(AudioEffect::new(AudioEffectKind::HumRemoval {
        frequency_hz: 50.0,
        harmonics: 4.0,
        reduction_db: 30.0,
    }));
    assert_eq!(effects(), expected);
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    // Found again, the same effect is retuned rather than another added.
    finish(Some(hum(59.97, 6)))?;
    assert_eq!(
        effects().last().map(|effect| effect.kind),
        Some(AudioEffectKind::HumRemoval {
            frequency_hz: 59.95,
            harmonics: 6.0,
            reduction_db: 30.0,
        })
    );
    assert_eq!(effects().len(), expected.len());
    finish(None)?;
    assert_eq!(ui.sound_hum_text().as_str(), "No hum to remove");
    assert_eq!(runtime.undo.borrow().len(), depth + 2);
    skips_keyframed_and_full(runtime, sequence, clip, effects().len())?;
    // A result for an older revision is not applied.
    let stale = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        HumJob::finished(Ok(vec![(clip, Some(hum(50.0, 2)))]), project, sequence)
    };
    runtime.apply_history(ui, false)?;
    *runtime.hum_job.borrow_mut() = Some(stale);
    runtime.poll_hum(ui);
    assert_eq!(
        ui.sound_hum_text().as_str(),
        "The clips changed; find hum again"
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(effects(), start);
    ui.set_sound_hum_text("".into());
    Ok(())
}

/// Auto Tag types the clip by what it was heard to hold as one undoable
/// step, changes nothing when it is already that type, reports silence and
/// refuses stale results.
pub(in crate::native_ui) fn auto_tag(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    clip_id: ClipId,
) -> TestResult {
    use super::auto_tag::TagJob;
    use prism_audio::AudioKind;
    let (sequence, clip) = clip_ref(runtime, clip_id)?;
    let kind = || {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.clip_audio_type(clip_id))
    };
    let finish = |heard: Option<AudioKind>| -> TestResult {
        let job = {
            let project = runtime.project.borrow();
            let project = project.as_ref().ok_or("no project")?;
            TagJob::finished(Ok(vec![(clip, heard)]), project, sequence)
        };
        *runtime.tag_job.borrow_mut() = Some(job);
        runtime.poll_auto_tag(ui);
        assert!(runtime.tag_job.borrow().is_none());
        Ok(())
    };
    let (start, depth) = (kind(), runtime.undo.borrow().len());
    finish(Some(AudioKind::Effects))?;
    assert_eq!(ui.sound_tag_text().as_str(), "Tagged 1 clip: 1 SFX");
    assert_eq!(kind(), Some(AudioClipType::Sfx));
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    // Heard the same again, nothing changes and nothing is added to undo.
    finish(Some(AudioKind::Effects))?;
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    finish(None)?;
    assert_eq!(
        ui.sound_tag_text().as_str(),
        "Nothing to tag; 1 clip was too short or silent"
    );
    assert_eq!(kind(), Some(AudioClipType::Sfx));
    // A result for an older revision is not applied.
    let stale = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        TagJob::finished(Ok(vec![(clip, Some(AudioKind::Music))]), project, sequence)
    };
    runtime.apply_history(ui, false)?;
    assert_eq!(kind(), start);
    *runtime.tag_job.borrow_mut() = Some(stale);
    runtime.poll_auto_tag(ui);
    assert_eq!(
        ui.sound_tag_text().as_str(),
        "The clips changed; auto tag again"
    );
    assert_eq!(kind(), start);
    runtime.redo.borrow_mut().clear();
    ui.set_sound_tag_text("".into());
    Ok(())
}
