//! The Captions panel in Studio. Runs inside the offscreen workspace test.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio, program_preview_target};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// (start seconds, length seconds, text) of each caption.
fn captions(runtime: &NativeExportRuntime) -> Vec<(f64, f64, String)> {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return Vec::new();
    };
    project
        .sequences
        .keys()
        .next()
        .map(|id| {
            project
                .captions(*id)
                .iter()
                .map(|caption| {
                    (
                        caption.start.as_seconds_f64(),
                        caption.duration.as_seconds_f64(),
                        caption.text.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let folder = std::env::temp_dir().join(format!("prism-captions-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Captions".into());

    // Add at the playhead, then edit it.
    ui.invoke_seek(0.0);
    ui.invoke_command_invoked("caption.add".into());
    assert_eq!(captions(runtime).len(), 1, "{}", ui.get_feedback());
    assert_eq!(ui.get_captions().row_count(), 1);
    ui.set_selected_caption(0);
    ui.set_caption_text("Hello there".into());
    ui.set_caption_start("0".into());
    ui.set_caption_duration("1/2".into());
    ui.invoke_command_invoked("caption.apply".into());
    assert_eq!(
        captions(runtime),
        [(0.0, 0.5, "Hello there".to_owned())],
        "{}",
        ui.get_feedback()
    );
    edit_caption_line_break(ui, runtime, window)?;

    // A second caption cannot start inside the first.
    ui.invoke_seek(0.1);
    ui.invoke_command_invoked("caption.add".into());
    assert!(
        ui.get_feedback().contains("already showing"),
        "{}",
        ui.get_feedback()
    );

    verify_caption_visibility(runtime)?;
    super::caption_style_tests::exercise(ui, runtime, window)?;

    // Export to SRT and WebVTT; a second export to the same file is refused.
    let sequence_id = *runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.keys().next())
        .ok_or("no sequence")?;
    let exported = folder.join("captions.srt");
    runtime.handle("caption.toggle_program", ui)?;
    assert!(!ui.show_program_captions());
    runtime.export_captions_to(ui, sequence_id, &exported)?;
    assert_eq!(
        std::fs::read_to_string(&exported)?,
        "1\n00:00:00,000 --> 00:00:00,500\nHello there\nSecond line\n\n"
    );
    assert!(
        runtime
            .export_captions_to(ui, sequence_id, &exported)
            .is_err()
    );
    let web = folder.join("captions.vtt");
    runtime.export_captions_to(ui, sequence_id, &web)?;
    assert_eq!(
        std::fs::read_to_string(&web)?,
        "WEBVTT\n\n1\n00:00:00.000 --> 00:00:00.500\nHello there\nSecond line\n\n"
    );
    runtime.handle("caption.toggle_program", ui)?;

    let transcript = folder.join("transcript.vtt");
    std::fs::write(
        &transcript,
        "WEBVTT\n\n00:00.100 --> 00:00.400\n<v Ada>Transcript\nSecond line\n",
    )?;
    let before = runtime.undo.borrow().len();
    ui.set_selected_text(0);
    ui.set_text_edit("Stale caption draft".into());
    runtime.import_captions_from(ui, sequence_id, &transcript)?;
    assert_eq!(ui.get_selected_text(), -1);
    assert!(ui.get_text_edit().is_empty());
    assert_eq!(runtime.undo.borrow().len(), before + 1);
    // The voice tag becomes the caption's speaker (#720).
    assert_eq!(captions(runtime)[0].2, "Transcript\nSecond line");
    assert_eq!(runtime.caption_speakers(), ["Ada"]);
    runtime.apply_history(ui, false)?;
    assert_eq!(captions(runtime)[0].2, "Hello there\nSecond line");

    // Importing an SRT file replaces the captions in one step.
    let imported = folder.join("import.srt");
    std::fs::write(
        &imported,
        "1\n00:00:00,100 --> 00:00:00,400\nOne\n\n2\n00:00:00,500 --> 00:00:00,900\nTwo\nlines\n",
    )?;
    let before = runtime.undo.borrow().len();
    runtime.import_captions_from(ui, sequence_id, &imported)?;
    assert_eq!(ui.get_feedback(), "Imported 2 captions, replacing 1");
    assert_eq!(runtime.undo.borrow().len(), before + 1);
    let texts: Vec<String> = captions(runtime).into_iter().map(|c| c.2).collect();
    assert_eq!(texts, ["One", "Two\nlines"]);
    assert_eq!(
        ui.get_captions()
            .row_data(1)
            .map(|row| row.text.to_string()),
        Some("Two / lines".to_owned())
    );
    navigate_imported_captions(ui, runtime, window)?;
    split_imported_caption(ui, runtime)?;

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert!(captions(runtime).is_empty());
    ui.set_browser_tab("Media".into());
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

fn edit_caption_line_break(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    assert_eq!(ui.get_selected_caption(), 0);
    draw(window, "CAPTIONS");
    let probe = window.probe();
    let editor = probe
        .caption_text_editor
        .ok_or("missing caption text editor")?;
    window.click(egui::pos2(editor.left() + 12.0, editor.top() + 8.0))?;
    window.key(egui::Key::End, egui::Modifiers::NONE)?;
    window.key(egui::Key::Enter, egui::Modifiers::NONE)?;
    window.type_text("Second line")?;
    assert_eq!(ui.get_caption_text(), "Hello there\nSecond line");
    assert_eq!(captions(runtime)[0].2, "Hello there");
    window.click(
        probe
            .caption_apply
            .ok_or("missing caption Apply button")?
            .center(),
    )?;
    assert_eq!(captions(runtime)[0].2, "Hello there\nSecond line");
    assert_eq!(ui.get_selected_caption(), 0);
    Ok(())
}

fn verify_caption_visibility(runtime: &NativeExportRuntime) -> TestResult {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    let sequence = project.sequences.values().next().ok_or("no sequence")?;
    let at = |style| {
        program_preview_target(
            project,
            sequence,
            RationalTime::new(1, 4).ok()?,
            super::playback_resolution::PlaybackResolution::Full,
            style,
            |asset| std::path::PathBuf::from(&asset.source_path),
        )?
        .titles
        .into_iter()
        .find(|(title, _)| title.text == "Hello there\nSecond line")
        .map(|(title, _)| title.font_size)
    };
    assert!(at(None).is_none());
    let small = at(Some(prism_export::CaptionStyle {
        size: 0.04,
        ..Default::default()
    }))
    .ok_or("missing small caption")?;
    let large = at(Some(prism_export::CaptionStyle {
        size: 0.07,
        ..Default::default()
    }))
    .ok_or("missing large caption")?;
    assert!(large >= small);
    Ok(())
}

fn navigate_imported_captions(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    draw(window, "IMPORTED_CAPTIONS");
    let row = window
        .probe()
        .caption_rows
        .get(1)
        .copied()
        .ok_or("missing imported caption row")?;
    window.click(row.center())?;
    assert_eq!(ui.get_caption_text(), "Two\nlines");
    let previous = window
        .probe()
        .caption_previous
        .ok_or("missing Previous caption button")?;
    window.click(previous.center())?;
    assert_eq!(ui.get_selected_caption(), 0);
    assert_eq!(ui.get_caption_text(), "One");
    assert_eq!(runtime.playhead.get(), RationalTime::new(1, 10)?);
    Ok(())
}

fn split_imported_caption(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let original = captions(runtime);
    let undo_depth = runtime.undo.borrow().len();
    assert!(
        runtime.merge_caption_with_next(ui, 0).is_err(),
        "a gap separates the captions"
    );
    runtime.seek_time(ui, RationalTime::new(1, 2)?);
    assert!(runtime.split_caption_at_playhead(ui, 1).is_err());
    assert_eq!(runtime.undo.borrow().len(), undo_depth);
    runtime.seek_time(ui, RationalTime::new(7, 10)?);
    runtime.split_caption_at_playhead(ui, 1)?;
    assert_eq!(runtime.undo.borrow().len(), undo_depth + 1);
    assert_eq!(ui.get_selected_caption(), 2);
    assert_eq!(ui.get_caption_text(), "Two\nlines");
    assert_eq!(
        &captions(runtime)[1..],
        &[
            (0.5, 0.2, "Two\nlines".to_owned()),
            (0.7, 0.2, "Two\nlines".to_owned())
        ],
    );
    let split = captions(runtime);
    runtime.merge_caption_with_next(ui, 1)?;
    assert_eq!(captions(runtime), original);
    assert_eq!(ui.get_selected_caption(), 1);
    assert_eq!(runtime.undo.borrow().len(), undo_depth + 2);
    runtime.apply_history(ui, false)?;
    assert_eq!(captions(runtime), split);
    runtime.apply_history(ui, false)?;
    assert_eq!(captions(runtime), original);
    Ok(())
}
