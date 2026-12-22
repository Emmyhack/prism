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
use prism_project::{TrackKind, TransitionKind};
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

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    assert_eq!(kinds(runtime), before);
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
