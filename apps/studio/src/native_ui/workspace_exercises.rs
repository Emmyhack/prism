//! Journey steps the workspace test runs: Graphics, multiline titles,
//! Program loop, reverse match, Project bins and transform resets.

use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_timeline::RationalTime;

pub(super) fn exercise_graphics_panel(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> Result<(), Box<dyn std::error::Error>> {
    let before = runtime.playhead.get();
    runtime.seek_time(ui, RationalTime::ZERO);
    runtime.duplicate_graphic(ui)?;
    assert_eq!(ui.get_title_count(), 2);
    assert_eq!(ui.get_selected_title_index(), 0);
    assert_eq!(ui.get_title_text(), "Edited in Studio");
    assert_eq!(ui.get_title_font_size(), "72");
    let browser = ui.get_browser_tab();
    ui.set_browser_tab("Graphics".into());
    window.draw("GRAPHICS")?;
    runtime.handle("graphics.template_name", ui)?;
    assert_eq!(ui.get_title_count(), 3);
    assert_eq!(ui.get_title_text(), "Name\nRole");
    assert_eq!(ui.get_title_alignment(), "Left");
    assert!(ui.get_title_background_enabled());
    edit_multiline_title(ui, runtime, window)?;
    runtime.handle("graphics.template_location", ui)?;
    assert_eq!(ui.get_title_count(), 4);
    assert_eq!(ui.get_title_text(), "Location");
    assert_eq!(ui.get_title_alignment(), "Right");
    runtime.apply_history(ui, false)?;
    runtime.apply_history(ui, false)?;
    runtime.apply_history(ui, false)?;
    assert_eq!(ui.get_title_count(), 2);

    ui.set_browser_tab(browser);
    runtime.apply_history(ui, false)?;
    assert_eq!(ui.get_title_count(), 1);
    runtime.show_graphic(ui, 0);
    assert_eq!(ui.get_title_text(), "Edited in Studio");
    runtime.seek_time(ui, before);
    Ok(())
}

pub(super) fn edit_multiline_title(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> Result<(), Box<dyn std::error::Error>> {
    use egui::{Key, Modifiers};

    window.draw("MULTILINE_TITLE")?;
    let field = window
        .probe()
        .title_text_editor
        .ok_or("missing title text editor")?;
    window.click(field.center())?;
    window.key(Key::A, Modifiers::COMMAND)?;
    window.type_text("Name")?;
    window.key(Key::Enter, Modifiers::NONE)?;
    window.type_text("Team")?;
    assert_eq!(ui.get_title_text(), "Name\nTeam");
    runtime.apply_title(ui)?;
    assert!(
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence())
            .is_some_and(|sequence| sequence
                .titles
                .iter()
                .any(|title| title.text == "Name\nTeam"))
    );
    Ok(())
}

pub(super) fn exercise_program_loop(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
) -> Result<(), Box<dyn std::error::Error>> {
    let before = runtime.playhead.get();
    let start = RationalTime::new(1, 4)?;
    let end = RationalTime::new(3, 4)?;
    let old_in = runtime.sequence_in.replace(Some(start));
    let old_out = runtime.sequence_out.replace(Some(end));
    runtime.seek_time(ui, RationalTime::ZERO);

    runtime.handle("playback.loop", ui)?;
    assert!(ui.get_program_loop());
    runtime.handle("playback.play_pause", ui)?;
    assert_eq!(runtime.playhead.get(), start);
    assert_eq!(runtime.playback_origin.get(), start);
    let generation = runtime.program_preview.generation.get();
    runtime.advance_program_playback(ui, end);
    assert!(ui.get_playing());
    assert_eq!(runtime.playhead.get(), start);
    assert_eq!(runtime.playback_origin.get(), start);
    assert!(runtime.mix_playback.borrow().is_some());
    assert!(runtime.program_preview.generation.get() > generation);

    runtime.handle("playback.loop", ui)?;
    runtime.advance_program_playback(ui, end);
    assert_eq!(runtime.playhead.get(), end);
    runtime.stop_playback(ui);
    runtime.sequence_in.set(old_in);
    runtime.sequence_out.set(old_out);
    runtime.seek_time(ui, before);
    Ok(())
}

pub(super) fn exercise_reverse_match(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
) -> Result<(), Box<dyn std::error::Error>> {
    let (media, source, timeline) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("missing project")?;
        let sequence = project.active_sequence().ok_or("missing sequence")?;
        let clip = sequence
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|clip| project.clip_hold(clip.id).is_none())
            .ok_or("missing unheld clip")?;
        let media = project
            .media
            .keys()
            .position(|id| *id == clip.media_id)
            .ok_or("missing source")?;
        (
            i32::try_from(media)?,
            clip.source_start,
            clip.timeline_start,
        )
    };
    ui.set_selected_media_index(media);
    ui.set_selected_clip_index(-1);
    ui.set_source_ready(true);
    runtime.source_position.set(source);
    let depth = runtime.undo.borrow().len();
    runtime.handle("source.reverse_match_frame", ui)?;
    assert_eq!(runtime.playhead.get(), timeline);
    assert!(ui.get_selected_clip_index() >= 0);
    assert_eq!(runtime.source_position.get(), source);
    assert_eq!(runtime.undo.borrow().len(), depth);
    // A duplicate sequence uses the same frame: matching again cycles from
    // the open sequence's uses into the copy's, opening it.
    let original = super::active_sequence::active();
    let original_name = ui.get_sequence_name().to_string();
    runtime.seek_time(ui, prism_timeline::RationalTime::ZERO);
    runtime.handle("sequence.duplicate", ui)?;
    let copy = super::active_sequence::active();
    assert_ne!(copy, original);
    super::active_sequence::set_active(original);
    runtime.show_open_sequence(ui);
    ui.set_selected_media_index(media);
    ui.set_source_ready(true);
    runtime.source_position.set(source);
    let mut opened_copy = false;
    for _ in 0..8 {
        runtime.handle("source.reverse_match_frame", ui)?;
        if super::active_sequence::active() == copy {
            opened_copy = true;
            break;
        }
    }
    assert!(opened_copy, "{}", ui.get_feedback());
    let copy_name = format!("in {original_name} Copy");
    assert!(
        ui.get_feedback().contains(&copy_name),
        "{}",
        ui.get_feedback()
    );
    assert!(ui.get_selected_clip_index() >= 0);
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    super::active_sequence::set_active(original);
    runtime.show_open_sequence(ui);
    ui.set_selected_media_index(media);
    ui.set_source_ready(true);
    runtime.handle("source.reverse_match_frame", ui)?;
    assert_eq!(runtime.playhead.get(), timeline);
    runtime
        .source_position
        .set(prism_timeline::RationalTime::from_integer(1_000_000));
    assert!(runtime.handle("source.reverse_match_frame", ui).is_err());
    assert_eq!(runtime.playhead.get(), timeline);
    Ok(())
}

pub(super) fn exercise_project_bins(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
    output: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    use super::toolkit::Model;
    let search = ui.get_search();
    let filter = ui.get_media_filter();
    let browser = ui.get_browser_tab();
    ui.set_search("".into());
    ui.set_media_filter(0);
    ui.set_browser_tab("Media".into());
    runtime.show_bin(ui, None);
    let before = ui.get_media_cards().row_count();
    assert!(before > 0);
    runtime.new_bin(ui, None, "Interview")?;
    runtime.new_bin(ui, Some("Interview"), "Take 1")?;
    assert_eq!(runtime.named_bins(), ["Interview", "Interview/Take 1"]);
    assert_eq!(ui.get_media_cards().row_count(), 0);
    assert!(runtime.new_bin(ui, None, "bad/slash").is_err());
    runtime.move_media_to_bin(ui, 0, Some("Interview/Take 1".to_owned()))?;
    assert_eq!(ui.get_media_cards().row_count(), 1);
    window.draw("PROJECT_BINS")?;
    let reloaded = prism_persistence::load(output)?;
    let media = *reloaded
        .media
        .keys()
        .next()
        .ok_or("missing imported media")?;
    assert_eq!(reloaded.media_bin(media), Some("Interview/Take 1"));
    assert!(reloaded.media_bins().folders.contains("Interview"));

    let media_key = media.as_uuid().to_string();
    runtime
        .project_panel
        .borrow_mut()
        .freeform
        .entry("Interview/Take 1".into())
        .or_default()
        .insert(media_key.clone(), [32.0, 48.0]);
    let position = |path: &str| {
        runtime
            .project_panel
            .borrow()
            .freeform
            .get(path)
            .and_then(|bin| bin.get(&media_key))
            .copied()
    };
    runtime.rename_bin(ui, "Interview", "Sessions")?;
    assert_eq!(position("Sessions/Take 1"), Some([32.0, 48.0]));
    assert_eq!(position("Interview/Take 1"), None);
    runtime.apply_history(ui, false)?;
    assert_eq!(position("Interview/Take 1"), Some([32.0, 48.0]));
    runtime.apply_history(ui, true)?;
    assert_eq!(position("Sessions/Take 1"), Some([32.0, 48.0]));
    assert_eq!(runtime.named_bins(), ["Sessions", "Sessions/Take 1"]);
    assert_eq!(
        prism_persistence::load(output)?.media_bin(media),
        Some("Sessions/Take 1")
    );
    runtime.remove_bin(ui, "Sessions/Take 1")?;
    assert_eq!(
        prism_persistence::load(output)?.media_bin(media),
        Some("Sessions")
    );
    runtime.remove_bin(ui, "Sessions")?;
    let reloaded = prism_persistence::load(output)?;
    assert_eq!(reloaded.media_bin(media), None);
    assert!(reloaded.media.contains_key(&media));
    for _ in 0..3 {
        runtime.apply_history(ui, false)?;
    }
    assert_eq!(
        prism_persistence::load(output)?.media_bin(media),
        Some("Interview/Take 1")
    );

    runtime.show_bin(ui, Some(String::new()));
    assert_eq!(ui.get_media_cards().row_count(), before - 1);
    runtime.show_bin(ui, Some("Interview/Take 1".to_owned()));
    runtime.apply_history(ui, false)?;
    assert_eq!(ui.get_media_cards().row_count(), 0);
    runtime.apply_history(ui, false)?;
    assert!(runtime.active_media_bin.borrow().is_none());
    runtime.apply_history(ui, false)?;
    assert!(runtime.named_bins().is_empty());
    ui.set_search(search);
    ui.set_media_filter(filter);
    ui.set_browser_tab(browser);
    runtime.show_bin(ui, None);
    Ok(())
}

pub(super) fn exercise_transform_section_resets(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    path: &std::path::Path,
    original: prism_project::ClipTransform,
) -> Result<(), Box<dyn std::error::Error>> {
    let stored = || -> Result<_, Box<dyn std::error::Error>> {
        Ok(prism_persistence::load(path)?
            .active_sequence()
            .and_then(|sequence| sequence.tracks[0].clips.first())
            .ok_or("missing video clip")?
            .transform)
    };
    let defaults = prism_project::ClipTransform::default();
    for (command, expected) in [
        (
            "timeline.reset_motion",
            prism_project::ClipTransform {
                opacity: original.opacity,
                crop_left: original.crop_left,
                crop_top: original.crop_top,
                crop_right: original.crop_right,
                crop_bottom: original.crop_bottom,
                ..defaults
            },
        ),
        (
            "timeline.reset_opacity",
            prism_project::ClipTransform {
                opacity: defaults.opacity,
                ..original
            },
        ),
        (
            "timeline.reset_crop",
            prism_project::ClipTransform {
                crop_left: defaults.crop_left,
                crop_top: defaults.crop_top,
                crop_right: defaults.crop_right,
                crop_bottom: defaults.crop_bottom,
                ..original
            },
        ),
    ] {
        ui.set_selected_clip_index(0);
        runtime.handle(command, ui)?;
        assert_eq!(stored()?, expected, "{command}");
        runtime.apply_history(ui, false)?;
        assert_eq!(stored()?, original);
    }
    Ok(())
}
