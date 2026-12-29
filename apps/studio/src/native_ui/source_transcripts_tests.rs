//! Source transcripts (#718): a finished transcription of a Project item is
//! kept with the media as one undoable step and saved; in the Text panel's
//! Source view a click and a Shift+click mark the words as the source In
//! and Out, and Insert edits exactly those words into the sequence.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::transcription_ui::{TranscriptTarget, TranscriptionJob};
use crate::native_ui::{NativeExportRuntime, PrismStudio, bind_editor_callbacks};
use prism_core::CaptionId;
use prism_export::ExportError;
use prism_project::{Caption, CaptionWord, Project};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn ms(value: i64) -> TestResult<RationalTime> {
    Ok(RationalTime::new(value, 1000)?)
}

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

/// "We shipped it today" from 2 s, word by word: 2.0, 2.5, 3.0, 3.5 s,
/// each 0.4 s long.
fn spoken() -> TestResult<Vec<Caption>> {
    let words = ["We", "shipped", "it", "today"]
        .iter()
        .zip(0..)
        .map(|(text, index)| {
            Ok(CaptionWord {
                offset: ms(500 * index)?,
                duration: ms(400)?,
                text: (*text).to_owned(),
            })
        })
        .collect::<TestResult<Vec<_>>>()?;
    Ok(vec![Caption {
        id: CaptionId::new(),
        start: s(2),
        duration: ms(1900)?,
        text: "We shipped it today".to_owned(),
        words,
        style: None,
        speaker: None,
    }])
}

/// A 10 s linked interview placed whole at 0 s, chosen in the Source
/// monitor, and the playhead at its end.
fn fixture() -> TestResult<(PrismStudio, Rc<NativeExportRuntime>, std::path::PathBuf)> {
    set_active(None);
    let folder =
        std::env::temp_dir().join(format!("prism-source-transcript-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Source transcript");
    let media = folder.join("interview.mp4");
    insert_media_into_project(&mut project, &media, s(10), true)?;
    let path = folder.join("transcript.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    bind_editor_callbacks(&ui, &runtime);
    runtime
        .source_lengths
        .borrow_mut()
        .insert(media.to_string_lossy().into_owned(), Some(s(10)));
    ui.set_selected_media_index(0);
    ui.set_source_ready(true);
    runtime.source_duration.set(s(10));
    runtime.seek_time(&ui, s(10));
    Ok((ui, runtime, path))
}

/// Finishes a source transcription of `media_id` with `result`.
fn finish(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    media_id: prism_core::MediaAssetId,
    result: Result<Vec<Caption>, ExportError>,
) -> TestResult {
    let project_id = runtime
        .project
        .borrow()
        .as_ref()
        .map(|project| project.id)
        .ok_or("project")?;
    *runtime.transcription.borrow_mut() = Some(TranscriptionJob::finished_for(
        result,
        project_id,
        TranscriptTarget::Media(media_id),
        false,
    ));
    runtime.poll_transcription(ui);
    Ok(())
}

#[test]
fn a_source_transcript_marks_words_to_insert() -> TestResult {
    let (ui, runtime, path) = fixture()?;
    let media_id = *runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.media.keys().next())
        .ok_or("media")?;

    // Before a transcript, the Source view offers Transcribe Source.
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Text".into());
    ui.set_text_view(2);
    window.draw("SOURCE_TRANSCRIPT_EMPTY")?;
    assert!(window.probe().transcribe_source.is_some());
    assert!(window.probe().source_words.is_empty());

    // A finished transcription is kept with the media in one step, saved.
    let depth = runtime.undo.borrow().len();
    finish(&ui, &runtime, media_id, Ok(spoken()?))?;
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "{}",
        ui.get_feedback()
    );
    assert!(
        ui.get_feedback().contains("4 words"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.source_transcript(&ui).len(), 4);
    let kept = runtime
        .project
        .borrow()
        .as_ref()
        .map(|project| project.media_transcript(media_id).to_vec())
        .unwrap_or_default();
    assert_eq!(kept[0].words, spoken()?[0].words);
    assert_eq!(
        prism_persistence::load(&path)?.media_transcript(media_id),
        kept
    );

    // Silence keeps the transcript and says so.
    finish(&ui, &runtime, media_id, Ok(Vec::new()))?;
    assert!(
        ui.get_feedback().starts_with("No speech"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.source_transcript(&ui).len(), 4);
    finish(
        &ui,
        &runtime,
        media_id,
        Err(ExportError::Transcription("whisper failed".to_owned())),
    )?;
    assert!(ui.get_feedback().contains("whisper failed"));

    // In the Source view, "shipped" then Shift+"today" marks 2.5 s to 3.9 s.
    window.draw("SOURCE_TRANSCRIPT")?;
    let words = window.probe().source_words.clone();
    assert_eq!(words.len(), 4, "the Source view is not drawn");
    window.click(words[1].center())?;
    window.draw("SOURCE_TRANSCRIPT")?;
    let words = window.probe().source_words.clone();
    window.click_with(
        words[3].center(),
        egui::PointerButton::Primary,
        egui::Modifiers::SHIFT,
    )?;
    assert_eq!(runtime.source_in.get(), ms(2500)?, "{}", ui.get_feedback());
    assert_eq!(runtime.source_out.get(), ms(3900)?);
    assert_eq!(ui.get_feedback().as_str(), "Marked “shipped it today”");
    window.draw("SOURCE_TRANSCRIPT_MARKED")?;

    // Insert puts exactly those words at the playhead.
    ui.invoke_command_invoked("source.insert".into());
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .ok_or("sequence")?;
    let inserted: Vec<_> = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .filter(|clip| clip.timeline_start == s(10))
        .map(|clip| (clip.source_start, clip.source_duration))
        .collect();
    assert_eq!(
        inserted,
        vec![(ms(2500)?, ms(1400)?); 2],
        "{}",
        ui.get_feedback()
    );
    Ok(())
}
