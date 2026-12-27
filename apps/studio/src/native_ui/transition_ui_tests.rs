//! Transitions in Studio: audio crossfades and video dips applied from the
//! Effects browser, swapped and removed by command, drawn on the timeline
//! and undone. Runs inside the offscreen workspace test on two adjacent
//! clips of a new audio track, then of a new video track.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use prism_commands::Command;
use prism_core::{ClipId, TrackId};
use prism_project::{TrackKind, TransitionDirection, TransitionKind, TransitionSettings};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The kinds of the active sequence's transitions.
fn kinds(runtime: &NativeExportRuntime) -> Vec<TransitionKind> {
    runtime
        .project
        .borrow()
        .as_ref()
        .map_or_else(Vec::new, |project| {
            project
                .sequences
                .values()
                .next()
                .map(|sequence| sequence.transitions.iter().map(|t| t.kind).collect())
                .unwrap_or_default()
        })
}

/// Adds a track of `kind` holding two adjacent half-second clips taken from
/// the middle of the first media, so both sides of the cut have spare media.
fn two_clips(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    kind: TrackKind,
) -> TestResult<ClipId> {
    let (sequence_id, media_id) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        let sequence = project.sequences.values().next().ok_or("no sequence")?;
        let media = project.media.keys().next().ok_or("no media")?;
        (sequence.id, *media)
    };
    let track_id = TrackId::new();
    let first = ClipId::new();
    let half = RationalTime::new(1, 4)?;
    let mut commands = vec![Command::CreateTrack {
        sequence_id,
        id: track_id,
        kind,
    }];
    for (id, start) in [(first, RationalTime::ZERO), (ClipId::new(), half)] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: start,
            source_start: half.checked_add(start)?,
            source_duration: half,
        });
    }
    runtime.commit_commands(ui, commands, "Add clips")?;
    Ok(first)
}

/// The flat timeline index of `clip`.
fn index_of(runtime: &NativeExportRuntime, clip: ClipId) -> Option<i32> {
    let project = runtime.project.borrow();
    let sequence = project.as_ref()?.sequences.values().next()?;
    let index = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter())
        .position(|item| item.id == clip)?;
    i32::try_from(index).ok()
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let before = kinds(runtime);
    let first = two_clips(ui, runtime, TrackKind::Audio)?;
    let index = index_of(runtime, first).ok_or("the audio clip is missing")?;
    ui.set_selected_clips(String::new().into());
    ui.invoke_clip_selected(index);
    assert!(ui.get_selected_is_audio() && ui.get_selected_has_next());
    assert!(
        runtime
            .toggle_transition(ui, Some(TransitionKind::Dissolve))
            .is_err(),
        "dissolves stay on video"
    );

    // The Effects browser's Audio Transitions apply a crossfade at the cut.
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Effects".into());
    draw(window, "CROSSFADE_BROWSER");
    let tab = window
        .probe()
        .video_transitions_tab
        .ok_or("missing transitions tab")?;
    window.click(tab.center())?;
    // The list scrolls; searching brings the row into view.
    ui.set_effect_query("Constant Gain".into());
    draw(window, "CROSSFADE_BROWSER");
    let apply = window
        .probe()
        .crossfade_apply
        .iter()
        .find(|(kind, _)| *kind == TransitionKind::ConstantGain)
        .map(|(_, rect)| rect.center())
        .ok_or("missing Constant Gain row")?;
    window.click(apply)?;
    assert_eq!(
        kinds(runtime)[before.len()..],
        [TransitionKind::ConstantGain],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(ui.get_selected_transition().as_str(), "constant_gain");
    assert!(
        ui.get_timeline_transitions()
            .iter()
            .any(|item| item.title.as_str() == "Constant Gain")
    );
    draw(window, "CROSSFADE_TIMELINE");

    // Another kind replaces it in one step; the same kind removes it.
    runtime.handle("timeline.crossfade.exponential_fade", ui)?;
    assert_eq!(
        kinds(runtime)[before.len()..],
        [TransitionKind::ExponentialFade]
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 3);
    runtime.handle("timeline.crossfade.exponential_fade", ui)?;
    assert_eq!(kinds(runtime), before);
    // The default transition on an audio cut is Constant Power.
    runtime.handle("timeline.toggle_dissolve", ui)?;
    assert_eq!(
        kinds(runtime)[before.len()..],
        [TransitionKind::ConstantPower]
    );
    let crossfades = kinds(runtime);
    dips(ui, runtime, window, &crossfades)?;
    moves(ui, runtime, window, &crossfades)?;
    shapes(ui, runtime, window, &crossfades)?;

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    assert_eq!(kinds(runtime), before);
    ui.set_effect_query("".into());
    ui.set_browser_tab("Media".into());
    Ok(())
}

/// Dip to Black from the browser's Video Transitions, swapped for Dip to
/// White by command and removed (`docs/QUESTIONS.md`, "Dip transitions").
fn dips(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
    before: &[TransitionKind],
) -> TestResult {
    let first = two_clips(ui, runtime, TrackKind::Video)?;
    let index = index_of(runtime, first).ok_or("the video clip is missing")?;
    ui.set_selected_clips(String::new().into());
    ui.invoke_clip_selected(index);
    assert!(!ui.get_selected_is_audio() && ui.get_selected_has_next());
    ui.set_effect_query("Dip to Black".into());
    draw(window, "DIP_BROWSER");
    let apply = window
        .probe()
        .video_transition_apply
        .iter()
        .find(|(kind, _)| *kind == TransitionKind::DipToBlack)
        .map(|(_, rect)| rect.center())
        .ok_or("missing Dip to Black row")?;
    window.click(apply)?;
    assert_eq!(
        kinds(runtime)[before.len()..],
        [TransitionKind::DipToBlack],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(ui.get_selected_transition().as_str(), "dip_to_black");
    runtime.handle("timeline.transition.dip_to_white", ui)?;
    assert_eq!(kinds(runtime)[before.len()..], [TransitionKind::DipToWhite]);
    assert!(
        ui.get_timeline_transitions()
            .iter()
            .any(|item| item.title.as_str() == "Dip to White")
    );
    draw(window, "DIP_TIMELINE");
    runtime.handle("timeline.transition.dip_to_white", ui)?;
    assert_eq!(kinds(runtime), before);
    assert!(
        runtime
            .toggle_transition(ui, Some(TransitionKind::ConstantPower))
            .is_err(),
        "crossfades stay on audio"
    );
    Ok(())
}

/// The last transition of the active sequence: its ID, kind, duration and
/// settings.
fn last_transition(
    runtime: &NativeExportRuntime,
) -> Option<(
    prism_core::TransitionId,
    TransitionKind,
    RationalTime,
    TransitionSettings,
)> {
    let project = runtime.project.borrow();
    let project = project.as_ref()?;
    let transition = project.sequences.values().next()?.transitions.last()?;
    Some((
        transition.id,
        transition.kind,
        transition.duration,
        project.transition_settings(transition.id),
    ))
}

/// Wipe from the browser, its direction and softness set as Effect Controls
/// sets them, then changed in place to Push (keeping its direction and
/// duration) and Cross Dissolve, and removed (`docs/QUESTIONS.md`, "Wipe,
/// push and slide transitions").
fn moves(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
    before: &[TransitionKind],
) -> TestResult {
    let first = two_clips(ui, runtime, TrackKind::Video)?;
    let index = index_of(runtime, first).ok_or("the video clip is missing")?;
    ui.set_selected_clips(String::new().into());
    ui.invoke_clip_selected(index);
    ui.set_effect_query("Wipe".into());
    draw(window, "WIPE_BROWSER");
    let apply = window
        .probe()
        .video_transition_apply
        .iter()
        .find(|(kind, _)| *kind == TransitionKind::Wipe)
        .map(|(_, rect)| rect.center())
        .ok_or("missing Wipe row")?;
    window.click(apply)?;
    assert_eq!(
        kinds(runtime)[before.len()..],
        [TransitionKind::Wipe],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(
        ui.get_selected_transition_settings(),
        Some(TransitionSettings::default())
    );
    assert!(
        ui.get_timeline_transitions()
            .iter()
            .any(|item| item.title.as_str() == "Wipe")
    );
    let (id, _, duration, _) = last_transition(runtime).ok_or("no transition")?;
    let soft_up = TransitionSettings {
        direction: TransitionDirection::Up,
        softness: 25,
        ..TransitionSettings::default()
    };
    runtime.handle(
        &super::transition_ui::restyle_command(TransitionKind::Wipe, soft_up),
        ui,
    )?;
    assert_eq!(
        last_transition(runtime),
        Some((id, TransitionKind::Wipe, duration, soft_up))
    );
    assert_eq!(ui.get_selected_transition_settings(), Some(soft_up));
    draw(window, "WIPE_CONTROLS");
    assert!(
        runtime
            .handle("timeline.restyle_transition.wipe.up.51.000000", ui)
            .is_err(),
        "softness stops at 50%"
    );
    // Push keeps the direction and duration, and drops the softness.
    runtime.handle("timeline.transition.push", ui)?;
    let up = TransitionSettings {
        direction: TransitionDirection::Up,
        ..TransitionSettings::default()
    };
    assert_eq!(
        last_transition(runtime),
        Some((id, TransitionKind::Push, duration, up))
    );
    runtime.handle("timeline.transition.dissolve", ui)?;
    assert_eq!(
        last_transition(runtime),
        Some((
            id,
            TransitionKind::Dissolve,
            duration,
            TransitionSettings::default()
        ))
    );
    runtime.handle("timeline.transition.dissolve", ui)?;
    assert_eq!(kinds(runtime), before);
    Ok(())
}

/// Iris Round from the browser, softened as Effect Controls does, changed in
/// place to Clock Wipe (keeping its softness) and to Dip to Colour, whose
/// colour is set, then removed (`docs/QUESTIONS.md`, "Iris and clock
/// wipes").
fn shapes(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
    before: &[TransitionKind],
) -> TestResult {
    let first = two_clips(ui, runtime, TrackKind::Video)?;
    let index = index_of(runtime, first).ok_or("the video clip is missing")?;
    ui.set_selected_clips(String::new().into());
    ui.invoke_clip_selected(index);
    ui.set_effect_query("Iris Round".into());
    draw(window, "IRIS_BROWSER");
    let apply = window
        .probe()
        .video_transition_apply
        .iter()
        .find(|(kind, _)| *kind == TransitionKind::IrisRound)
        .map(|(_, rect)| rect.center())
        .ok_or("missing Iris Round row")?;
    window.click(apply)?;
    assert_eq!(
        kinds(runtime)[before.len()..],
        [TransitionKind::IrisRound],
        "{}",
        ui.get_feedback()
    );
    assert!(
        ui.get_timeline_transitions()
            .iter()
            .any(|item| item.title.as_str() == "Iris Round")
    );
    let (id, _, duration, _) = last_transition(runtime).ok_or("no transition")?;
    let soft = TransitionSettings {
        softness: 20,
        ..TransitionSettings::default()
    };
    runtime.handle(
        &super::transition_ui::restyle_command(TransitionKind::IrisRound, soft),
        ui,
    )?;
    assert_eq!(
        last_transition(runtime),
        Some((id, TransitionKind::IrisRound, duration, soft))
    );
    assert!(
        runtime
            .handle(
                &super::transition_ui::restyle_command(
                    TransitionKind::IrisRound,
                    TransitionSettings {
                        direction: TransitionDirection::Up,
                        ..soft
                    }
                ),
                ui
            )
            .is_err(),
        "an iris has no direction"
    );
    // Clock Wipe keeps the softness; Dip to Colour drops it.
    runtime.handle("timeline.transition.clock_wipe", ui)?;
    assert_eq!(
        last_transition(runtime),
        Some((id, TransitionKind::ClockWipe, duration, soft))
    );
    runtime.handle("timeline.transition.dip_to_color", ui)?;
    assert_eq!(
        last_transition(runtime),
        Some((
            id,
            TransitionKind::DipToColour,
            duration,
            TransitionSettings::default()
        ))
    );
    let teal = TransitionSettings {
        colour: [0, 128, 128],
        ..TransitionSettings::default()
    };
    runtime.handle(
        &super::transition_ui::restyle_command(TransitionKind::DipToColour, teal),
        ui,
    )?;
    assert_eq!(ui.get_selected_transition_settings(), Some(teal));
    draw(window, "DIP_COLOUR_CONTROLS");
    assert!(
        window.probe().transition_colour.is_some(),
        "Effect Controls shows the dip's colour"
    );
    runtime.handle("timeline.transition.dissolve", ui)?;
    runtime.handle("timeline.transition.dissolve", ui)?;
    assert_eq!(kinds(runtime), before);
    Ok(())
}
