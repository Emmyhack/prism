//! Transcribe in Studio. Runs inside the offscreen workspace test. The
//! recogniser itself is tested in `prism-export` (`tests/transcription.rs`);
//! this checks what Studio does with its result.

use super::transcription_ui::TranscriptionJob;
use super::{NativeExportRuntime, PrismStudio};
use prism_core::{CaptionId, ProjectId};
use prism_export::ExportError;
use prism_project::Caption;
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn caption_texts(runtime: &NativeExportRuntime) -> Vec<String> {
    let project = runtime.project.borrow();
    project
        .as_ref()
        .and_then(|project| {
            let id = project.sequences.keys().next()?;
            Some(
                project
                    .captions(*id)
                    .iter()
                    .map(|c| c.text.clone())
                    .collect(),
            )
        })
        .unwrap_or_default()
}

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let (project, sequence) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        (
            project.id,
            *project.sequences.keys().next().ok_or("no sequence")?,
        )
    };
    let before = caption_texts(runtime);
    let depth = runtime.undo.borrow().len();

    // Without a model (none is chosen in tests) nothing starts.
    ui.invoke_command_invoked("caption.transcribe".into());
    assert!(runtime.transcription.borrow().is_none());
    assert!(
        runtime
            .set_speech_model(ui, std::path::Path::new("/no/such/model.bin"))
            .is_err()
    );

    let finish = |result| {
        *runtime.transcription.borrow_mut() =
            Some(TranscriptionJob::finished(result, project, sequence));
        runtime.poll_transcription(ui);
    };
    let spoken = vec![Caption {
        id: CaptionId::new(),
        start: RationalTime::new(1, 2)?,
        duration: RationalTime::from_integer(1),
        text: "Hello from the transcript".to_owned(),
    }];

    // A result replaces the captions as one undoable step.
    finish(Ok(spoken.clone()));
    assert!(runtime.transcription.borrow().is_none());
    assert_eq!(caption_texts(runtime), vec!["Hello from the transcript"]);
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    assert!(ui.get_feedback().starts_with("Transcribed 1 captions"));
    runtime.apply_history(ui, false)?;
    assert_eq!(caption_texts(runtime), before);
    runtime.redo.borrow_mut().clear();

    // Nothing heard, a cancelled run, a failure, or another project: no edit.
    finish(Ok(Vec::new()));
    assert_eq!(
        ui.get_feedback().as_str(),
        "No speech was found in the sequence"
    );
    finish(Err(ExportError::Cancelled));
    finish(Err(ExportError::Transcription(
        "model is broken".to_owned(),
    )));
    assert_eq!(
        ui.get_feedback().as_str(),
        "Could not transcribe: model is broken"
    );
    *runtime.transcription.borrow_mut() = Some(TranscriptionJob::finished(
        Ok(spoken),
        ProjectId::new(),
        sequence,
    ));
    runtime.poll_transcription(ui);
    assert_eq!(
        ui.get_feedback().as_str(),
        "The project changed; transcribe again"
    );
    assert_eq!(caption_texts(runtime), before);
    assert_eq!(runtime.undo.borrow().len(), depth);
    Ok(())
}
