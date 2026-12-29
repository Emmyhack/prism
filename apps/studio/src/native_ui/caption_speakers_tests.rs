//! Speakers (#720): a transcription labelled with speakers is shown with a
//! name where each turn begins; a speaker is renamed throughout and the
//! selected words' captions given another speaker, each one undoable step;
//! Identify Speakers is a remembered setting, on by default.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::toolkit::Model as _;
use crate::native_ui::transcription_ui::{TranscriptTarget, TranscriptionJob, saved_speakers};
use crate::native_ui::{NativeExportRuntime, PrismStudio, bind_editor_callbacks};
use prism_core::CaptionId;
use prism_project::{Caption, Project};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn said(start: i64, text: &str, speaker: &str) -> Caption {
    Caption {
        id: CaptionId::new(),
        start: RationalTime::from_integer(start),
        duration: RationalTime::from_integer(1),
        text: text.to_owned(),
        words: Vec::new(),
        style: None,
        speaker: Some(speaker.to_owned()),
    }
}

fn speakers(runtime: &NativeExportRuntime) -> Vec<Option<String>> {
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| {
            let sequence = project.active_sequence()?;
            Some(
                project
                    .captions(sequence.id)
                    .iter()
                    .map(|caption| caption.speaker.clone())
                    .collect(),
            )
        })
        .unwrap_or_default()
}

#[test]
fn speakers_are_shown_renamed_and_reassigned() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-speakers-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Speakers");
    insert_media_into_project(
        &mut project,
        &folder.join("talk.mp4"),
        RationalTime::from_integer(10),
        true,
    )?;
    let path = folder.join("speakers.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    bind_editor_callbacks(&ui, &runtime);
    let (project_id, sequence) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("project")?;
        (
            project.id,
            *project.active_sequence_key().ok_or("sequence")?,
        )
    };

    // A transcription heard two voices: Speaker 1, 2, then 1 again.
    *runtime.transcription.borrow_mut() = Some(TranscriptionJob::finished_for(
        Ok(vec![
            said(1, "Welcome back", "Speaker 1"),
            said(3, "Glad to be here", "Speaker 2"),
            said(5, "Tell us more", "Speaker 1"),
            said(7, "Of course", "Speaker 1"),
        ]),
        project_id,
        TranscriptTarget::Sequence(sequence),
        false,
    ));
    runtime.poll_transcription(&ui);
    let one = Some("Speaker 1".to_owned());
    let two = Some("Speaker 2".to_owned());
    assert_eq!(
        speakers(&runtime),
        vec![one.clone(), two.clone(), one.clone(), one.clone()]
    );
    assert_eq!(runtime.caption_speakers(), ["Speaker 1", "Speaker 2"]);

    // The Transcript view names each turn once: 1, 2, 1.
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Text".into());
    ui.set_text_view(1);
    window.draw("SPEAKERS")?;
    let names: Vec<String> = window
        .probe()
        .speaker_labels
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(names, ["Speaker 1", "Speaker 2", "Speaker 1"]);

    // Renaming a speaker changes every caption of theirs in one step.
    let depth = runtime.undo.borrow().len();
    runtime.rename_speaker(&ui, "Speaker 1", "Ada")?;
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    let ada = Some("Ada".to_owned());
    assert_eq!(
        speakers(&runtime),
        vec![ada.clone(), two.clone(), ada.clone(), ada.clone()]
    );
    assert!(runtime.rename_speaker(&ui, "Ada", "  ").is_err());
    assert!(runtime.rename_speaker(&ui, "Nobody", "Ben").is_err());

    // The last caption's words are given Speaker 2.
    let words = ui.get_transcript_words().row_count();
    let last = i32::try_from(words)? - 1;
    ui.set_transcript_from(last);
    ui.set_transcript_to(last - 1);
    runtime.set_selection_speaker(&ui, "Speaker 2")?;
    assert_eq!(speakers(&runtime), vec![ada.clone(), two.clone(), ada, two]);
    assert_eq!(ui.get_feedback().as_str(), "1 caption spoken by Speaker 2");

    // Saved with the project, and undone in steps.
    runtime.handle("project.save", &ui)?;
    let reloaded = prism_persistence::load(&path)?;
    assert_eq!(
        reloaded.captions(sequence)[3].speaker.as_deref(),
        Some("Speaker 2")
    );
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(speakers(&runtime)[3].as_deref(), Some("Ada"));

    // Identify Speakers is on by default and remembered when turned off.
    let store = folder.join("speech-language.txt");
    assert!(saved_speakers(Some(&store)), "on when nothing is stored");
    *runtime.speech_language_store.borrow_mut() = Some(store.clone());
    assert!(runtime.speech_speakers.get());
    runtime.handle("caption.identify_speakers", &ui)?;
    assert!(!runtime.speech_speakers.get());
    assert!(!saved_speakers(Some(&store)));
    runtime.handle("caption.identify_speakers", &ui)?;
    assert!(saved_speakers(Some(&store)));
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
