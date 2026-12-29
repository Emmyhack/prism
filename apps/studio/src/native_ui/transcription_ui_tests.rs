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
            Some(TranscriptionJob::finished(result, project, sequence, false));
        runtime.poll_transcription(ui);
    };
    let spoken = vec![Caption {
        id: CaptionId::new(),
        start: RationalTime::new(1, 2)?,
        duration: RationalTime::from_integer(1),
        text: "Hello from the transcript".to_owned(),
        words: Vec::new(),
        style: None,
        speaker: None,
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
        Ok(spoken.clone()),
        ProjectId::new(),
        sequence,
        false,
    ));
    runtime.poll_transcription(ui);
    assert_eq!(
        ui.get_feedback().as_str(),
        "The project changed; transcribe again"
    );
    assert_eq!(caption_texts(runtime), before);
    assert_eq!(runtime.undo.borrow().len(), depth);
    language(ui, runtime)?;
    translation(ui, runtime, (project, sequence), &spoken)
}

/// Translate to English is a remembered toggle; an English-only model is
/// refused, and a translated result is one undoable step named for it.
fn translation(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    (project, sequence): (ProjectId, prism_core::SequenceId),
    spoken: &[Caption],
) -> TestResult {
    let before = caption_texts(runtime);
    let depth = runtime.undo.borrow().len();
    assert!(!runtime.speech_translate.get());
    runtime.handle("caption.translate_english", ui)?;
    assert!(runtime.speech_translate.get());
    assert_eq!(
        ui.get_feedback().as_str(),
        "Transcribe will translate the speech into English"
    );
    let folder =
        std::env::temp_dir().join(format!("prism-translate-{}", CaptionId::new().as_uuid()));
    std::fs::create_dir_all(&folder)?;
    let english = folder.join("ggml-base.en.bin");
    std::fs::write(&english, b"not really a model")?;
    runtime.set_speech_model(ui, &english)?;
    let refused = runtime.handle("caption.transcribe", ui);
    assert!(
        refused.is_err_and(|error| error.contains("cannot translate")),
        "an English-only model cannot translate"
    );
    assert!(runtime.transcription.borrow().is_none());
    *runtime.speech_model.borrow_mut() = None;

    *runtime.transcription.borrow_mut() = Some(TranscriptionJob::finished(
        Ok(spoken.to_vec()),
        project,
        sequence,
        true,
    ));
    runtime.poll_transcription(ui);
    assert_eq!(caption_texts(runtime), vec!["Hello from the transcript"]);
    assert!(
        ui.get_feedback()
            .starts_with("Translated into English: 1 captions"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    runtime.apply_history(ui, false)?;
    runtime.redo.borrow_mut().clear();
    assert_eq!(caption_texts(runtime), before);

    // The toggle is saved beside the language and read back.
    let store = folder.join("speech-language.txt");
    *runtime.speech_language_store.borrow_mut() = Some(store.clone());
    runtime.handle("caption.language.es", ui)?;
    assert_eq!(std::fs::read_to_string(&store)?, "es\ntranslate");
    assert!(super::transcription_ui::saved_translation(Some(&store)));
    assert_eq!(super::transcription_ui::saved_language(Some(&store)), "es");
    runtime.handle("caption.translate_english", ui)?;
    assert!(!super::transcription_ui::saved_translation(Some(&store)));
    assert_eq!(
        ui.get_feedback().as_str(),
        "Transcribe will keep the spoken language"
    );
    runtime.handle("caption.language.auto", ui)?;
    *runtime.speech_language_store.borrow_mut() = None;
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

/// The language is chosen from a fixed list, and an English-only model is
/// refused for any other language before anything starts.
fn language(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    assert_eq!(runtime.speech_language.borrow().as_str(), "auto");
    assert!(runtime.handle("caption.language.xx", ui).is_err());
    runtime.handle("caption.language.fr", ui)?;
    assert_eq!(runtime.speech_language.borrow().as_str(), "fr");
    assert_eq!(
        ui.get_feedback().as_str(),
        "Transcribe will listen for French"
    );
    let folder = std::env::temp_dir().join(format!("prism-speech-{}", CaptionId::new().as_uuid()));
    std::fs::create_dir_all(&folder)?;
    let english = folder.join("ggml-tiny.en.bin");
    std::fs::write(&english, b"not really a model")?;
    runtime.set_speech_model(ui, &english)?;
    let refused = runtime.handle("caption.transcribe", ui);
    assert!(
        refused.is_err_and(|error| error.contains("only knows English")),
        "an English-only model for French"
    );
    assert!(runtime.transcription.borrow().is_none());
    runtime.handle("caption.language.auto", ui)?;
    assert_eq!(
        ui.get_feedback().as_str(),
        "Transcribe will detect the language"
    );
    *runtime.speech_model.borrow_mut() = None;
    // A saved choice comes back; anything else reads as automatic.
    let store = folder.join("speech-language.txt");
    std::fs::write(&store, "de\n")?;
    assert_eq!(super::transcription_ui::saved_language(Some(&store)), "de");
    std::fs::write(&store, "klingon")?;
    assert_eq!(
        super::transcription_ui::saved_language(Some(&store)),
        "auto"
    );
    assert_eq!(super::transcription_ui::saved_language(None), "auto");
    std::fs::remove_dir_all(folder)?;
    Ok(())
}
