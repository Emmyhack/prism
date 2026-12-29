//! Text-based editing in the running workspace: cutting words, fillers and
//! pauses cuts the sequence and its captions in one undoable step.

use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::toolkit::Model;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_stream_media_into_project,
};
use prism_core::CaptionId;
use prism_project::{Caption, CaptionWord, Project};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn ms(value: i64) -> RationalTime {
    RationalTime::new(value, 1000).unwrap_or(RationalTime::ZERO)
}

/// "So um we start" over 0-2 s, then "Next part" from 3.2 s after a pause.
fn captions() -> Vec<Caption> {
    let word = |offset, duration, text: &str| CaptionWord {
        offset: ms(offset),
        duration: ms(duration),
        text: text.to_owned(),
    };
    vec![
        Caption {
            id: CaptionId::new(),
            start: ms(0),
            duration: ms(2000),
            text: "So um we start".to_owned(),
            words: vec![
                word(0, 300, "So"),
                word(400, 300, "um"),
                word(800, 400, "we"),
                word(1300, 600, "start"),
            ],
            style: None,
            speaker: None,
        },
        Caption {
            id: CaptionId::new(),
            start: ms(3200),
            duration: ms(800),
            text: "Next part".to_owned(),
            words: vec![word(0, 300, "Next"), word(400, 300, "part")],
            style: None,
            speaker: None,
        },
    ]
}

/// (sequence length, caption starts, caption texts) in seconds.
fn state(runtime: &NativeExportRuntime) -> (f64, Vec<f64>, Vec<String>) {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return (0.0, Vec::new(), Vec::new());
    };
    let Some(sequence) = project.active_sequence() else {
        return (0.0, Vec::new(), Vec::new());
    };
    let captions = project.captions(sequence.id);
    (
        sequence
            .duration()
            .map_or(0.0, RationalTime::as_seconds_f64),
        captions
            .iter()
            .map(|caption| caption.start.as_seconds_f64())
            .collect(),
        captions
            .iter()
            .map(|caption| caption.text.clone())
            .collect(),
    )
}

fn run(ui: &PrismStudio, command: &str) {
    ui.set_feedback("".into());
    ui.invoke_command_invoked(command.into());
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.04
}

#[test]
fn words_fillers_and_pauses_cut_the_sequence_and_its_captions() -> TestResult {
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Text editing");
    insert_stream_media_into_project(
        &mut project,
        &fixture,
        RationalTime::from_integer(5),
        true,
        true,
        None,
    )?;
    let sequence_id = *project.active_sequence_key().ok_or("no sequence")?;
    project.set_captions(sequence_id, captions());
    let path = std::env::temp_dir().join(format!(
        "prism-transcript-ui-{}-{}.prism",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    bind_editor_callbacks(&ui, &runtime);
    assert_eq!(ui.get_transcript_words().row_count(), 6);
    let (length, _, _) = state(&runtime);
    assert!(near(length, 5.0));

    // Nothing selected: Delete explains.
    run(&ui, "transcript.delete");
    assert!(
        ui.get_feedback().contains("Select words"),
        "{}",
        ui.get_feedback()
    );

    // Delete "um": the sequence and the later caption move 0.3 s back.
    ui.set_transcript_from(1);
    ui.set_transcript_to(1);
    run(&ui, "transcript.delete");
    let (length, starts, texts) = state(&runtime);
    assert!(near(length, 4.7), "{length} {}", ui.get_feedback());
    assert_eq!(texts, ["So we start", "Next part"]);
    assert!(near(starts[1], 2.9), "{starts:?}");
    assert_eq!(ui.get_transcript_words().row_count(), 5);
    assert_eq!(ui.get_transcript_from(), -1, "the selection clears");
    runtime.apply_history(&ui, false)?;
    assert!(near(state(&runtime).0, 5.0), "one undo restores it");
    assert_eq!(state(&runtime).2[0], "So um we start");

    // Remove Fillers does the same for every "um".
    run(&ui, "transcript.fillers");
    assert_eq!(ui.get_feedback().as_str(), "Removed 1 filler word");
    assert_eq!(state(&runtime).2[0], "So we start");
    runtime.apply_history(&ui, false)?;

    // Remove Pauses cuts the 1.3 s silence down to 0.5 s.
    run(&ui, "transcript.pauses");
    assert_eq!(ui.get_feedback().as_str(), "Removed 1 pause");
    let (length, starts, _) = state(&runtime);
    assert!(
        near(length, 4.2) && near(starts[1], 2.4),
        "{length} {starts:?}"
    );
    runtime.apply_history(&ui, false)?;

    // Lift "we start": the time stays, the words go.
    ui.set_transcript_from(3);
    ui.set_transcript_to(2);
    run(&ui, "transcript.lift");
    let (length, starts, texts) = state(&runtime);
    assert!(near(length, 5.0) && near(starts[1], 3.2));
    assert_eq!(texts, ["So um", "Next part"]);
    runtime.apply_history(&ui, false)?;

    // Mark sets sequence In and Out to the words.
    ui.set_transcript_from(4);
    ui.set_transcript_to(5);
    run(&ui, "transcript.mark");
    let marked = (runtime.sequence_in.get(), runtime.sequence_out.get());
    let (Some(start), Some(end)) = marked else {
        return Err("no marks".into());
    };
    assert!(near(start.as_seconds_f64(), 3.2) && near(end.as_seconds_f64(), 3.9));
    let _ = std::fs::remove_file(path);
    Ok(())
}
