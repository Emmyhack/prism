use super::{
    BROWSER_THUMBNAIL_VARIANT, Command, MediaArtifactKind, MediaArtifactWorker, MediaCatalogEntry,
    MediaItemKind, PROXY_AVAILABLE, PreviewWorker, ProxyGeneration, ProxySourceFingerprint,
    TrackId, TrackKind, fingerprint, insert_video_into_project, next_proxy_version,
};
use prism_cache::CacheLayout;
use prism_project::Project;
use prism_timeline::RationalTime;

#[test]
#[allow(clippy::float_cmp, clippy::too_many_lines)]
fn native_workspace_renders_and_edits_are_persisted() -> Result<(), Box<dyn std::error::Error>> {
    use super::egui_ui::test_window::TestWindow;
    use super::toolkit::Model;
    use super::{
        NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
        display_timecode,
    };
    use std::rc::Rc;

    let ui = PrismStudio::new()?;
    ui.on_media_matches(|name, query| name.to_lowercase().contains(&query.to_lowercase()));
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("A different perspective");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(2, 1)?)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "prism-ui-test-{}-{nonce}.prism",
        std::process::id()
    ));
    prism_persistence::save_atomic(&project, &path)?;
    let autosave_path = prism_persistence::save_autosave(&project, &path)?;
    let autosave_revision = project.revision();
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    // The fixture is placed as a 2 s clip although the file is 1 s long; the
    // geometry below relies on that, so tell the source-length check the same.
    runtime.source_lengths.borrow_mut().insert(
        fixture.display().to_string(),
        Some(RationalTime::new(2, 1)?),
    );
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    assert!(ui.invoke_edit_shortcut("n".into(), false, false, false));
    assert_eq!(ui.get_active_tool(), "R");
    ui.set_active_tool("V".into());
    assert!(ui.invoke_edit_shortcut("r".into(), false, false, false));
    assert_eq!(ui.get_active_tool(), "X", "R is the Rate Stretch tool");
    ui.set_keyboard_preset("Prism".into());
    assert!(ui.invoke_edit_shortcut("r".into(), false, false, false));
    assert_eq!(ui.get_active_tool(), "R");
    ui.set_keyboard_preset("Premiere".into());
    ui.set_active_tool("V".into());
    assert!(ui.invoke_edit_shortcut("=".into(), false, false, false));
    assert_eq!(ui.get_timeline_zoom(), 2.0);
    assert!(ui.invoke_edit_shortcut("\\".into(), false, false, false));
    assert_eq!(ui.get_timeline_zoom(), 1.0);

    runtime.reset_view(&ui);
    assert_eq!(ui.get_media_task_status(), "DECODING");
    assert_eq!(ui.get_media_task_pending(), 1);
    assert_eq!(ui.get_recovery_count(), 1);
    assert_eq!(ui.get_recovery_path(), autosave_path.display().to_string());
    assert_eq!(ui.get_recovery_revision(), autosave_revision.to_string());
    // Exercise actual keyboard dispatch: open, type, navigate, run, restore focus.
    {
        use egui::{Key, Modifiers};
        window.key(Key::P, Modifiers::COMMAND | Modifiers::SHIFT)?;
        assert!(ui.get_palette_open());
        window.type_text("marker")?;
        assert_eq!(ui.get_palette_query(), "marker");
        window.key(Key::ArrowDown, Modifiers::NONE)?;
        assert_eq!(ui.get_palette_index(), 1);
        window.key(Key::Tab, Modifiers::NONE)?;
        window.key(Key::Enter, Modifiers::NONE)?;
        assert!(!ui.get_palette_open());
        assert_eq!(ui.get_browser_tab(), "Markers");
        window.key(Key::S, Modifiers::NONE)?;
        assert!(!ui.get_snap_enabled());
        window.key(Key::S, Modifiers::NONE)?;
    }
    assert!(ui.get_snap_enabled());
    runtime.handle("timeline.toggle_snap", &ui)?;
    assert!(!ui.get_snap_enabled());
    runtime.handle("timeline.toggle_snap", &ui)?;
    runtime.add_marker(&ui)?;
    let marker_revision = runtime
        .project
        .borrow()
        .as_ref()
        .map(Project::revision)
        .ok_or("missing project")?;
    let autosave_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ui.get_autosave_status() != format!("SAVED R{marker_revision}")
        && std::time::Instant::now() < autosave_deadline
    {
        runtime.poll(&ui);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        ui.get_autosave_status(),
        format!("SAVED R{marker_revision}")
    );
    assert_eq!(
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.values().next())
            .map(|sequence| sequence.markers.len()),
        Some(1)
    );
    assert_eq!(ui.get_timeline_markers().row_count(), 1);
    ui.set_selected_marker_index(0);
    runtime.delete_marker(&ui)?;
    assert_eq!(ui.get_timeline_markers().row_count(), 0);
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_markers().row_count(), 1);
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_markers().row_count(), 0);
    assert_eq!(ui.get_tracks().row_count(), 1);
    assert_eq!(ui.get_timeline_clips().row_count(), 1);
    assert_eq!(ui.get_duration_label(), "00:00:02:00");
    assert!(ui.invoke_media_matches("Interview.MP4".into(), "interview".into()));
    assert!(!ui.invoke_media_matches("Interview.MP4".into(), "music".into()));

    ui.set_selected_clip_index(0);
    runtime.seek_time(&ui, RationalTime::new(1, 1)?);
    ui.invoke_track_action(0, "lock".into());
    assert!(
        ui.get_tracks()
            .row_data(0)
            .is_some_and(|track| track.locked)
    );
    assert!(runtime.edit_clip("timeline.split", &ui).is_err());
    assert_eq!(
        prism_persistence::load(&path)?
            .sequences
            .values()
            .next()
            .map(|s| s.tracks[0].clips.len()),
        Some(1)
    );
    // A locked track cannot be targeted; once unlocked, the T toggle marks
    // it without touching the project or its history.
    ui.invoke_track_action(0, "target".into());
    assert!(ui.get_track_targets().is_empty());
    ui.invoke_track_action(0, "lock".into());
    let revision = runtime.project.borrow().as_ref().map(Project::revision);
    ui.invoke_track_action(0, "target".into());
    assert!(
        ui.get_tracks()
            .row_data(0)
            .is_some_and(|track| track.targeted)
    );
    assert_eq!(
        runtime.project.borrow().as_ref().map(Project::revision),
        revision
    );
    ui.invoke_track_action(0, "target".into());
    assert!(ui.get_track_targets().is_empty());
    ui.invoke_command_invoked("timeline.split".into());
    assert_eq!(ui.get_timeline_clips().row_count(), 2);
    // A plain click selects one clip; a modifier click adds the other, and
    // both rows show as selected. Clicking it again removes it.
    ui.invoke_clip_selected(0);
    ui.invoke_clip_extend_selected(1);
    let selected = |index| {
        ui.get_timeline_clips()
            .row_data(index)
            .is_some_and(|clip| clip.selected)
    };
    assert!(selected(0) && selected(1));
    assert_eq!(
        ui.get_selected_clip_index(),
        1,
        "the added clip becomes primary"
    );
    ui.invoke_clip_extend_selected(1);
    assert!(selected(0) && !selected(1));
    let saved = prism_persistence::load(&path)?;
    let sequence = saved.sequences.values().next().ok_or("missing sequence")?;
    assert_eq!(
        sequence.tracks[0].clips[1].source_start,
        RationalTime::new(1, 1)?
    );
    assert_eq!(
        sequence.tracks[0].clips[1].timeline_start,
        RationalTime::new(1, 1)?
    );
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    assert!(ui.get_selected_has_next());
    runtime.toggle_dissolve(&ui)?;
    assert_eq!(ui.get_timeline_transitions().row_count(), 1);
    assert!(ui.get_selected_has_transition());
    assert!(ui.get_can_export());
    assert!(ui.get_export_preflight().contains("Ready"));
    runtime.toggle_dissolve(&ui)?;
    assert_eq!(ui.get_timeline_transitions().row_count(), 0);
    assert!(ui.get_can_export());
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_transitions().row_count(), 1);
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_transitions().row_count(), 0);

    if std::env::var_os("PRISM_TEST_FFMPEG").is_some() {
        runtime.seek_time(&ui, RationalTime::new(1, 2)?);
        ui.set_selected_media("av-ntsc-48k.mp4".into());
        runtime.select_media(&ui, 0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while (!ui.get_has_program_frame()
            || !ui.get_has_source_frame()
            || !runtime
                .cards
                .borrow()
                .first()
                .is_some_and(|card| card.has_frame))
            && std::time::Instant::now() < deadline
        {
            runtime.poll(&ui);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            ui.get_has_program_frame(),
            "Program preview did not decode: {}",
            ui.get_feedback()
        );
        assert_eq!(ui.get_program_luma_scope().row_count(), 32);
        assert_eq!(ui.get_program_luma_waveform().row_count(), 64);
        assert_eq!(ui.get_program_rgb_parade().row_count(), 3 * 64);
        assert_eq!(ui.get_program_vectorscope().row_count(), 256);
        assert!(
            ui.get_has_source_frame(),
            "Source preview did not decode: {}",
            ui.get_feedback()
        );
    }
    let media_deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while ui.get_media_task_pending() > 0 && std::time::Instant::now() < media_deadline {
        runtime.poll(&ui);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(ui.get_media_task_pending(), 0);
    assert!(matches!(
        ui.get_media_task_status().as_str(),
        "COMPLETE" | "COMPLETE WITH ERRORS"
    ));

    assert_eq!(ui.get_media_cards().row_count(), 1);
    ui.set_search("no match".into());
    ui.invoke_filter_changed();
    assert_eq!(ui.get_media_cards().row_count(), 0);
    ui.set_search("AV-NTSC".into());
    ui.invoke_filter_changed();
    assert_eq!(
        ui.get_media_cards().row_data(0).map(|card| card.index),
        Some(0)
    );
    ui.set_search("".into());
    ui.invoke_filter_changed();
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    assert!(!ui.get_inspector_name().is_empty());
    assert!(ui.get_can_undo());
    assert_eq!(ui.get_history_items().row_count(), 5);

    // Render all four workspaces and the minimum supported desktop size.
    // Optional PPM artifacts support visual review without a live desktop session.
    for (width, height) in [(1440, 900), (1100, 720)] {
        window.set_size(width, height);
        for workspace in [
            "HOME",
            "IMPORT",
            "EDIT",
            "EXPORT",
            "HISTORY",
            "JOBS",
            "MIXER",
            "ASSEMBLY",
            "COLLAPSED",
            "ZOOM",
            "SOURCE",
            "PRECISION",
            "PAIRED",
            "SCOPES",
            "WAVEFORM",
            "VECTOR",
            "MARKERS",
            "COMMANDS",
            "COMMANDS_EMPTY",
            "SHORTCUTS",
            "EXPORT4K",
        ] {
            ui.set_palette_open(matches!(workspace, "COMMANDS" | "COMMANDS_EMPTY"));
            ui.set_palette_query(
                if workspace == "COMMANDS_EMPTY" {
                    "no such action 123"
                } else {
                    "marker"
                }
                .into(),
            );
            ui.invoke_palette_filter();
            ui.set_palette_index(0);
            ui.set_inspector_section(
                if workspace == "SOURCE" {
                    "Source"
                } else {
                    "Clip"
                }
                .into(),
            );
            ui.set_precision_open(workspace == "PRECISION");
            ui.set_paired_tools_open(workspace == "PAIRED");
            ui.set_program_scope_mode(match workspace {
                "WAVEFORM" => 1,
                "VECTOR" => 2,
                _ => 0,
            });
            ui.set_browser_tab(
                match workspace {
                    "MARKERS" => "Markers",
                    "HISTORY" => "History",
                    "JOBS" => "Jobs",
                    _ => "Media",
                }
                .into(),
            );
            ui.set_export_preset_index(i32::from(workspace == "EXPORT4K"));
            ui.set_layout_preset(
                if workspace == "ASSEMBLY" {
                    "Assembly"
                } else {
                    "Editing"
                }
                .into(),
            );
            ui.set_inspector_open(workspace != "COLLAPSED");
            ui.set_inspector_tab(
                match workspace {
                    "SHORTCUTS" => "Shortcuts",
                    "MIXER" => "Mixer",
                    "SCOPES" | "WAVEFORM" | "VECTOR" => "Scopes",
                    _ => "Properties",
                }
                .into(),
            );
            ui.set_timeline_zoom(if workspace == "ZOOM" { 2.0 } else { 1.0 });
            ui.set_timeline_offset(if workspace == "ZOOM" { 0.25 } else { 0.0 });
            runtime.update_ruler(&ui);
            ui.set_active_workspace(
                match workspace {
                    "HOME" | "IMPORT" | "EXPORT" => workspace,
                    "EXPORT4K" => "EXPORT",
                    _ => "EDIT",
                }
                .into(),
            );
            // With PRISM_UI_SNAPSHOTS set, `draw` saves `<workspace>-<width>.ppm`.
            let image = window.draw(workspace)?;
            assert!(
                image
                    .pixels
                    .iter()
                    .any(|pixel| pixel.r() > 80 || pixel.g() > 80 || pixel.b() > 80)
            );
        }
    }
    // Launcher filtering, context eligibility, and execution use the real callbacks.
    ui.set_palette_query("split selected".into());
    ui.invoke_palette_filter();
    assert_eq!(ui.get_command_items().row_count(), 1);
    ui.set_inspector_locked(true);
    ui.invoke_palette_filter();
    assert!(
        !ui.get_command_items()
            .row_data(0)
            .is_some_and(|item| item.enabled)
    );
    let revision = runtime.project.borrow().as_ref().map(Project::revision);
    ui.invoke_palette_run("timeline.split".into());
    assert_eq!(
        runtime.project.borrow().as_ref().map(Project::revision),
        revision
    );
    ui.set_inspector_locked(false);
    // "trim tool" also finds Ripple Edit ("trim and shift"); the nearest-edge
    // wording is the Trim tool's alone.
    ui.set_palette_query("trim tool".into());
    ui.invoke_palette_filter();
    assert_eq!(ui.get_command_items().row_count(), 2);
    ui.set_palette_query("trim tool nearest".into());
    ui.invoke_palette_filter();
    assert_eq!(ui.get_command_items().row_count(), 1);
    ui.set_palette_open(true);
    ui.invoke_palette_run("tool.T".into());
    assert_eq!(ui.get_active_tool(), "T");
    assert!(!ui.get_palette_open());
    ui.invoke_palette_run("tool.V".into());
    ui.invoke_palette_run("view.source".into());
    assert_eq!(ui.get_inspector_section(), "Source");
    assert_eq!(ui.get_inspector_tab(), "Properties");
    ui.invoke_palette_run("view.markers".into());
    assert_eq!(ui.get_browser_tab(), "Markers");
    ui.set_palette_query("no matching action 987".into());
    ui.invoke_palette_filter();
    assert_eq!(ui.get_command_items().row_count(), 0);

    // Rename is one undoable transaction that preserves marker identity/time.
    let initial_markers = ui.get_timeline_markers().row_count();
    runtime.add_marker(&ui)?;
    let marker_index = ui.get_timeline_markers().row_count() - 1;
    let marker_before = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|p| p.sequences.values().next())
        .and_then(|s| s.markers.get(marker_index))
        .cloned()
        .ok_or("marker missing")?;
    ui.set_selected_marker_index(i32::try_from(marker_index)?);
    ui.set_marker_label("Opening beat".into());
    ui.invoke_command_invoked("timeline.rename_marker".into());
    let saved_markers = prism_persistence::load(&path)?;
    let renamed = saved_markers
        .sequences
        .values()
        .next()
        .and_then(|s| s.markers.iter().find(|m| m.id == marker_before.id))
        .ok_or("renamed marker missing")?;
    assert_eq!(renamed.label, "Opening beat");
    assert_eq!(renamed.time, marker_before.time);
    ui.set_marker_label("   ".into());
    assert!(runtime.rename_marker(&ui).is_err());
    runtime.apply_history(&ui, false)?;
    assert_eq!(
        ui.get_timeline_markers()
            .row_data(marker_index)
            .map(|m| m.label.to_string()),
        Some(marker_before.label)
    );
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_markers().row_count(), initial_markers);

    ui.set_selected_clip_index(1);
    ui.invoke_command_invoked("timeline.delete".into());
    assert_eq!(ui.get_timeline_clips().row_count(), 1);
    runtime.seek_ratio(&ui, 1.0);
    assert!(!ui.get_has_program_frame()); // Half-open clip interval at sequence end.
    assert_eq!(ui.get_timecode(), "00:00:01:00");
    assert_eq!(display_timecode(RationalTime::new(3661, 1)?), "01:01:01:00");
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(ui.get_timeline_clips().row_count(), 2);
    ui.invoke_command_invoked("edit.redo".into());
    assert_eq!(ui.get_timeline_clips().row_count(), 1);
    assert!(ui.get_can_undo());
    let undo_count = runtime.undo.borrow().len();
    *runtime.project_path.borrow_mut() = Some(path.join("cannot-save-here.prism"));
    assert!(runtime.apply_history(&ui, false).is_err());
    assert_eq!(runtime.undo.borrow().len(), undo_count);
    assert_eq!(ui.get_timeline_clips().row_count(), 1);
    *runtime.project_path.borrow_mut() = Some(path.clone());

    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    ui.set_clip_start("0".into());
    ui.set_clip_source_in("0".into());
    ui.set_clip_duration("0.5".into());
    runtime.apply_timing(&ui)?;
    assert_eq!(ui.get_duration_label(), "00:00:00:15");
    assert!(!ui.get_can_redo());
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_duration_label(), "00:00:01:00");

    // Visual transforms are validated, persisted, and participate in history.
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    assert_eq!(ui.get_clip_transform_scale_x(), "1");
    ui.set_clip_transform_position_x("24".into());
    ui.set_clip_transform_position_y("-12".into());
    ui.set_clip_transform_scale_x("0.75".into());
    ui.set_clip_transform_scale_y("0.8".into());
    ui.set_clip_transform_rotation("12".into());
    ui.set_clip_transform_anchor_x("0.4".into());
    ui.set_clip_transform_anchor_y("0.6".into());
    ui.set_clip_transform_opacity("0.65".into());
    ui.set_clip_transform_crop_left("0.1".into());
    ui.set_clip_transform_crop_top("0.05".into());
    ui.set_clip_transform_crop_right("0.15".into());
    ui.set_clip_transform_crop_bottom("0.1".into());
    runtime.apply_transform(&ui, false)?;
    let transformed = prism_persistence::load(&path)?
        .sequences
        .values()
        .next()
        .and_then(|sequence| sequence.tracks[0].clips.first())
        .map(|clip| clip.transform)
        .ok_or("persisted transformed clip missing")?;
    assert_eq!(transformed.position_x, 24.0);
    assert_eq!(transformed.position_y, -12.0);
    assert_eq!(transformed.scale_x, 0.75);
    assert_eq!(transformed.scale_y, 0.8);
    assert_eq!(transformed.rotation_degrees, 12.0);
    assert_eq!(transformed.anchor_x, 0.4);
    assert_eq!(transformed.anchor_y, 0.6);
    assert_eq!(transformed.opacity, 0.65);
    assert_eq!(transformed.crop_left, 0.1);
    assert_eq!(transformed.crop_top, 0.05);
    assert_eq!(transformed.crop_right, 0.15);
    assert_eq!(transformed.crop_bottom, 0.1);
    exercise_transform_section_resets(&ui, &runtime, &path, transformed)?;
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    ui.set_clip_transform_scale_x("1.5".into());
    runtime.handle("timeline.scale_proportionally", &ui)?;
    assert_eq!(ui.get_clip_transform_scale_x(), "1.5");
    assert_eq!(ui.get_clip_transform_scale_y(), "1.6");
    assert_eq!(ui.get_clip_transform_opacity(), "0.65");
    runtime.apply_history(&ui, false)?;

    runtime.apply_history(&ui, false)?;
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    assert_eq!(ui.get_clip_transform_scale_x(), "1");
    runtime.apply_history(&ui, true)?;
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    assert_eq!(ui.get_clip_transform_position_x(), "24");
    ui.set_keyframe_property("opacity".into());
    ui.set_keyframe_time("0".into());
    ui.set_keyframe_value("0".into());
    ui.set_keyframe_interpolation("easeIn".into());
    runtime.edit_keyframe(&ui, false)?;
    ui.set_keyframe_time("0.75".into());
    ui.set_keyframe_value("1".into());
    ui.set_keyframe_interpolation("linear".into());
    runtime.edit_keyframe(&ui, false)?;
    let keyed = prism_persistence::load(&path)?;
    let keyed_clip = &keyed.sequences.values().next().ok_or("sequence")?.tracks[0].clips[0];
    assert!(
        (keyed.evaluate_clip_property(
            keyed_clip,
            prism_project::AnimatedProperty::Opacity,
            RationalTime::new(3, 8)?,
        ) - 0.25)
            .abs()
            < 1e-6
    );
    runtime.apply_history(&ui, false)?;
    assert_eq!(
        prism_persistence::load(&path)?
            .clip_keyframes(keyed_clip.id)
            .len(),
        1
    );
    runtime.apply_history(&ui, true)?;
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    runtime.apply_transform(&ui, true)?;
    assert_eq!(
        prism_persistence::load(&path)?
            .sequences
            .values()
            .next()
            .and_then(|sequence| sequence.tracks[0].clips.first())
            .map(|clip| clip.transform),
        Some(prism_project::ClipTransform::default())
    );
    let revision_before_invalid_transform = runtime
        .project
        .borrow()
        .as_ref()
        .map(Project::revision)
        .ok_or("missing project")?;
    ui.set_clip_transform_scale_x("0".into());
    assert!(runtime.apply_transform(&ui, false).is_err());
    ui.set_clip_transform_scale_x("not-a-number".into());
    assert!(runtime.apply_transform(&ui, false).is_err());
    assert_eq!(
        runtime.project.borrow().as_ref().map(Project::revision),
        Some(revision_before_invalid_transform)
    );

    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    runtime.adjust_clip_frame(&ui, "timeline.move_right")?;
    assert_eq!(ui.get_clip_start(), "1/30");
    runtime.apply_history(&ui, false)?;
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    runtime.adjust_clip_frame(&ui, "timeline.trim_out_left")?;
    assert_eq!(ui.get_clip_duration(), "29/30");
    runtime.apply_history(&ui, false)?;
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    runtime.drag_clip(
        &ui,
        0,
        super::Drag {
            delta_ratio: 1.0 / 30.0,
            edge: "slip",
            lane_px: 0.0,
        },
    )?;
    assert_eq!(ui.get_clip_source_in(), "1/30");
    runtime.apply_history(&ui, false)?;
    assert!(
        runtime
            .precision_edit_frame(&ui, "timeline.roll_out_right")
            .is_err()
    );

    runtime.drag_clip(
        &ui,
        0,
        super::Drag {
            delta_ratio: 1.0 / 30.0,
            edge: "move",
            lane_px: 0.0,
        },
    )?;
    assert_eq!(ui.get_clip_start(), "1/30");
    runtime.apply_history(&ui, false)?;
    runtime.drag_clip(
        &ui,
        0,
        super::Drag {
            delta_ratio: -1.0 / 30.0,
            edge: "out",
            lane_px: 0.0,
        },
    )?;
    assert_eq!(ui.get_clip_duration(), "29/30");
    runtime.apply_history(&ui, false)?;
    // With a known lane width, a drag landing within 8 px of the playhead
    // snaps exactly onto it; the frame grid alone would give 1/2.
    let duration = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next()?.duration().ok())
        .ok_or("missing sequence")?;
    runtime.seek_time(&ui, RationalTime::new(31, 60)?);
    #[allow(clippy::cast_possible_truncation)]
    let drag = super::Drag {
        delta_ratio: (0.512 / duration.as_seconds_f64()) as f32,
        edge: "move",
        lane_px: 800.0,
    };
    runtime.drag_clip(&ui, 0, drag)?;
    assert_eq!(ui.get_clip_start(), "31/60");
    runtime.apply_history(&ui, false)?;

    runtime.seek_time(&ui, RationalTime::ZERO);
    runtime.handle("playback.play_pause", &ui)?;
    assert!(ui.get_playing());
    let decoding_generation = runtime.program_preview.generation.get();
    ui.set_has_program_frame(true);
    runtime.seek_time(&ui, RationalTime::new(1, 20)?);
    assert!(ui.get_has_program_frame());
    assert_eq!(
        runtime.program_preview.generation.get(),
        decoding_generation
    );
    // The audio master clock (a simulated device in tests) drives the
    // playhead once audio flows.
    assert!(runtime.mix_playback.borrow().is_some());
    let origin = runtime.playback_origin.get();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        runtime.poll(&ui);
        if runtime.playhead.get() > origin && !ui.get_playback_buffering() {
            break;
        }
        if std::time::Instant::now() > deadline {
            return Err("the audio clock never moved the playhead".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let paused_position = runtime.playhead.get();
    runtime.handle("playback.play_pause", &ui)?;
    assert!(!ui.get_playing());
    assert!(!runtime.playing.get());
    assert!(runtime.playback_started.get().is_none());
    assert!(runtime.mix_playback.borrow().is_none(), "pause stops audio");
    assert_eq!(runtime.playhead.get(), paused_position);

    exercise_program_loop(&ui, &runtime)?;

    // A clock that never starts stops playback after five seconds.
    let detached = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("missing project")?;
        super::mix_playback::MixPlayback::detached(
            project,
            &mut runtime.audio_sources.borrow_mut(),
        )?
    };
    *runtime.mix_playback.borrow_mut() = Some(detached);
    runtime.playing.set(true);
    ui.set_playing(true);
    runtime.playback_started.set(Some(
        std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(6))
            .ok_or("playback start instant underflow")?,
    ));
    runtime.poll(&ui);
    assert!(!runtime.playing.get());
    assert!(!ui.get_playback_buffering());
    assert!(runtime.mix_playback.borrow().is_none());
    assert!(ui.get_feedback().contains("clock unavailable"));

    // A preview watchdog timeout also stops playback and its audio.
    runtime.playing.set(true);
    ui.set_playing(true);
    runtime
        .playback_started
        .set(Some(std::time::Instant::now()));
    runtime.start_audio_playback(&ui)?;
    runtime
        .program_preview
        .generation
        .set(runtime.program_preview.generation.get().wrapping_add(1));
    runtime.program_preview.pending.borrow_mut().take();
    runtime.program_preview.busy.set(true);
    runtime.program_preview.requested_at.set(Some(
        std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(6))
            .ok_or("preview request instant underflow")?,
    ));
    runtime.poll(&ui);
    assert!(ui.get_preview_status().contains("timed out"));
    assert!(!runtime.playing.get());
    assert!(!runtime.program_preview.busy.get());
    assert!(runtime.program_preview.requested_at.get().is_none());
    assert!(runtime.mix_playback.borrow().is_none());
    // With PRISM_UI_SNAPSHOTS set, also capture the Mixer while audio plays.
    let mixer_snapshot = || -> Result<(), Box<dyn std::error::Error>> {
        if std::env::var_os("PRISM_UI_SNAPSHOTS").is_none() {
            return Ok(());
        }
        window.set_size(1440, 900);
        ui.set_active_workspace("EDIT".into());
        ui.set_inspector_open(true);
        ui.set_inspector_tab("Mixer".into());
        window.draw("MIXER_PLAYING")?;
        Ok(())
    };
    super::mixer_tests::exercise(&ui, &runtime, &mixer_snapshot, &window)?;
    let inspector = (ui.get_inspector_open(), ui.get_inspector_tab());
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Clip Mixer".into());
    window.draw("CLIP_MIXER")?;
    ui.set_inspector_open(inspector.0);
    ui.set_inspector_tab(inspector.1);
    super::familiarity_tests::exercise(&ui, &runtime, &window)?;
    exercise_project_bins(&ui, &runtime, &window, &path)?;
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Selection Properties".into());
    runtime.add_title(&ui)?;
    assert_eq!(ui.get_inspector_tab(), "Selection Properties");
    assert_eq!(ui.get_inspector_section(), "Title");
    window.draw("TITLE_PROPERTIES")?;
    ui.set_inspector_tab("Properties".into());
    assert_eq!(ui.get_inspector_section(), "Title");
    assert_eq!(ui.get_selected_title_index(), 0);
    ui.set_title_text("Edited in Studio".into());
    ui.set_title_font_size("72".into());
    ui.set_title_font_weight("Regular".into());
    ui.set_title_alignment("Right".into());
    ui.set_title_fill("#33CCFFFF".into());
    ui.set_title_stroke_enabled(true);
    ui.set_title_stroke_color("#102030FF".into());
    ui.set_title_stroke_width("3".into());
    ui.set_title_background_enabled(true);
    ui.set_title_background("#00000080".into());
    ui.set_title_start("1/2".into());
    ui.set_title_duration("5/2".into());
    runtime.apply_title(&ui)?;
    let titled = prism_persistence::load(&path)?;
    let title = &titled
        .sequences
        .values()
        .next()
        .ok_or("missing sequence")?
        .titles[0];
    assert_eq!(title.text, "Edited in Studio");
    assert_eq!(title.start, RationalTime::new(1, 2)?);
    assert_eq!(title.duration, RationalTime::new(5, 2)?);
    assert_eq!(title.font_size, 72.0);
    assert!(title.stroke.is_some());
    assert!(title.background.is_some());
    runtime.apply_history(&ui, false)?;
    let undone = prism_persistence::load(&path)?;
    assert_eq!(
        undone
            .sequences
            .values()
            .next()
            .ok_or("missing sequence")?
            .titles[0]
            .text,
        "Title 1"
    );
    runtime.apply_history(&ui, true)?;
    assert_eq!(ui.get_title_text(), "Edited in Studio");
    exercise_graphics_panel(&ui, &runtime, &window)?;
    runtime.delete_title(&ui)?;
    assert_eq!(ui.get_title_count(), 0);
    assert_eq!(ui.get_selected_title_index(), -1);
    runtime.apply_history(&ui, false)?;
    ui.set_selected_title_index(0);
    runtime.update_title_inspector(&ui);
    assert_eq!(ui.get_title_text(), "Edited in Studio");
    let sequence_position = runtime.playhead.get();
    runtime.source_duration.set(RationalTime::new(1, 1)?);
    runtime.source_in.set(RationalTime::new(1, 4)?);
    runtime.source_out.set(RationalTime::new(1, 2)?);
    ui.set_source_ready(true);
    ui.set_selected_media_index(0);
    runtime.handle("source.go_in", &ui)?;
    assert_eq!(runtime.source_position.get(), RationalTime::new(1, 4)?);
    runtime.handle("source.go_out", &ui)?;
    assert_eq!(
        runtime.source_position.get(),
        RationalTime::new(1, 2)?.checked_sub(runtime.frame_duration())?,
    );
    let inspector_open = ui.get_inspector_open();
    ui.set_inspector_open(false);
    let source_position = runtime.source_position.get();
    assert!(ui.invoke_edit_shortcut("Right".into(), false, false, false));
    assert_eq!(
        runtime.source_position.get(),
        source_position.checked_add(runtime.frame_duration())?
    );
    assert!(ui.invoke_edit_shortcut("Left".into(), false, false, false));
    assert_eq!(runtime.source_position.get(), source_position);
    runtime.seek_source_time(&ui, RationalTime::ZERO);
    runtime.handle("source.step_backward", &ui)?;
    assert_eq!(runtime.source_position.get(), RationalTime::ZERO);
    runtime.seek_source(&ui, 1.0);
    let last_source_frame = runtime.source_position.get();
    runtime.handle("source.step_forward", &ui)?;
    assert_eq!(runtime.source_position.get(), last_source_frame);
    ui.set_inspector_open(inspector_open);
    runtime.seek_source(&ui, 0.4);
    assert_eq!(runtime.playhead.get(), sequence_position);
    runtime.append_source(&ui)?;
    assert_eq!(ui.get_timeline_clips().row_count(), 2);
    ui.set_selected_clip_index(0);
    runtime.edit_clip("timeline.ripple_delete", &ui)?;
    assert_eq!(ui.get_timeline_clips().row_count(), 1);
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_clips().row_count(), 2);
    ui.set_selected_clip_index(0);
    runtime.drag_clip(
        &ui,
        0,
        super::Drag {
            delta_ratio: 1.0 / 30.0,
            edge: "roll_out",
            lane_px: 0.0,
        },
    )?;
    runtime.apply_history(&ui, false)?;
    runtime.append_source(&ui)?;
    assert_eq!(ui.get_timeline_clips().row_count(), 3);
    ui.set_selected_clip_index(1);
    runtime.drag_clip(
        &ui,
        1,
        super::Drag {
            delta_ratio: 1.0 / 30.0,
            edge: "slide",
            lane_px: 0.0,
        },
    )?;
    runtime.apply_history(&ui, false)?;
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_clips().row_count(), 2);
    let saved = prism_persistence::load(&path)?;
    let sequence = saved.sequences.values().next().ok_or("missing sequence")?;
    assert_eq!(
        sequence.tracks[0].clips[1].source_start,
        RationalTime::new(1, 4)?
    );
    assert_eq!(
        sequence.tracks[0].clips[1].source_duration,
        RationalTime::new(1, 4)?
    );
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_clips().row_count(), 1);

    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    runtime.duplicate_clip(&ui)?;
    assert_eq!(ui.get_timeline_clips().row_count(), 2);
    let duplicated = prism_persistence::load(&path)?;
    let duplicated_track = &duplicated
        .sequences
        .values()
        .next()
        .ok_or("missing sequence")?
        .tracks[0];
    assert_eq!(
        duplicated_track.clips[1].source_start,
        duplicated_track.clips[0].source_start
    );
    assert_eq!(
        duplicated_track.clips[1].source_duration,
        duplicated_track.clips[0].source_duration
    );
    assert_eq!(
        duplicated_track.clips[1].timeline_start,
        duplicated_track.clips[0]
            .timeline_start
            .checked_add(duplicated_track.clips[0].source_duration)?
    );
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_timeline_clips().row_count(), 1);

    let replacement = std::env::temp_dir().join(format!(
        "prism-relink-test-{}-{nonce}.mp4",
        std::process::id()
    ));
    std::fs::copy(&fixture, &replacement)?;
    ui.set_selected_media_index(0);
    runtime.relink_source_to(&ui, &replacement)?;
    assert_eq!(ui.get_source_detail(), replacement.display().to_string());
    assert_eq!(
        prism_persistence::load(&path)?
            .media
            .values()
            .next()
            .map(|asset| asset.source_path.as_str()),
        replacement.to_str()
    );
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_source_detail(), fixture.display().to_string());

    let media_id = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.media.keys().next().copied())
        .ok_or("missing media")?;
    let proxy_path =
        std::env::temp_dir().join(format!("prism-ui-proxy-test-{}.mp4", std::process::id()));
    std::fs::write(&proxy_path, b"proxy")?;
    let (proxy_sender, proxy_receiver) = std::sync::mpsc::sync_channel(1);
    proxy_sender.send(Ok(proxy_path.clone()))?;
    let recorded_source = fingerprint(&fixture)?;
    *runtime.proxy_generation.borrow_mut() = Some(ProxyGeneration {
        receiver: proxy_receiver,
        cancelled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        media_id,
        source_fingerprint: ProxySourceFingerprint {
            sha256: recorded_source.sha256,
            byte_length: recorded_source.byte_length,
        },
    });
    ui.set_proxy_generating(true);
    runtime.poll(&ui);
    assert_eq!(ui.get_selected_proxy(), proxy_path.display().to_string());
    assert_eq!(ui.get_proxy_status(), PROXY_AVAILABLE);
    assert!(ui.get_proxy_active());
    assert!(!ui.get_proxy_generating());
    runtime.clear_proxy(&ui)?;
    assert_eq!(ui.get_selected_proxy(), "");
    assert!(!ui.get_proxy_active());
    let sequence_id = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next())
        .map(|sequence| sequence.id)
        .ok_or("missing sequence")?;
    let audio_track_id = TrackId::new();
    runtime.commit(
        &ui,
        Command::CreateTrack {
            sequence_id,
            id: audio_track_id,
            kind: TrackKind::Audio,
        },
        "Create test audio track",
    )?;
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    runtime.change_track(&ui, 0, "down")?;
    assert_eq!(ui.get_selected_track_index(), 1);
    assert_eq!(
        prism_persistence::load(&path)?
            .sequences
            .values()
            .next()
            .and_then(|sequence| sequence.tracks.first())
            .map(|track| track.id),
        Some(audio_track_id)
    );
    runtime.apply_history(&ui, false)?;
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_tracks().row_count(), 1);
    let cache_root = path.with_extension("prism-cache");
    let cache_layout = CacheLayout::new(&cache_root);
    let cache_started = std::time::Instant::now();
    while runtime
        .media_artifacts
        .borrow()
        .as_ref()
        .is_some_and(|worker| worker.pending_writes() > 0)
        && cache_started.elapsed() < std::time::Duration::from_secs(2)
    {
        runtime.poll(&ui);
        std::thread::yield_now();
    }
    runtime.poll(&ui);
    assert!(cache_layout.inventory()?.artifact_count >= 1);
    runtime.update_cache_state(&ui);
    assert_eq!(ui.get_cache_status(), "READY");
    assert!(!ui.get_cache_detail().starts_with("0 artifacts"));
    runtime.clean_cache(&ui)?;
    assert!(ui.get_cache_cleaning());
    let cleanup_started = std::time::Instant::now();
    while ui.get_cache_cleaning() && cleanup_started.elapsed() < std::time::Duration::from_secs(2) {
        runtime.poll(&ui);
        std::thread::yield_now();
    }
    assert!(!ui.get_cache_cleaning());
    assert_eq!(ui.get_cache_detail(), "0 artifacts · 0 B");
    runtime.update_autosave_preferences(&ui, true)?;
    assert!(!ui.get_autosave_enabled());
    assert_eq!(ui.get_autosave_status(), "DISABLED");
    runtime.update_autosave_preferences(&ui, false)?;
    assert_eq!(ui.get_autosave_retention(), 10);
    runtime.update_autosave_preferences(&ui, true)?;
    assert!(ui.get_autosave_enabled());
    let mut av = Project::new("Export checks");
    super::insert_media_into_project(&mut av, &fixture, RationalTime::new(1, 1)?, true)?;
    // A preset that does not match the sequence's frame size is refused.
    ui.set_export_preset_index(2);
    super::update_export_summary(&ui, &av);
    assert!(!ui.get_can_export());
    assert!(
        ui.get_export_preflight()
            .contains("Choose the 1080p preset"),
        "{}",
        ui.get_export_preflight()
    );
    ui.set_export_preset_index(0);
    super::update_export_summary(&ui, &av);
    assert!(ui.get_can_export());
    assert!(ui.get_export_audio_summary().contains("AAC"));
    let mut layered = av.clone();
    let sequence = layered.sequences.values_mut().next().unwrap();
    let mut extra = sequence
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Video)
        .unwrap()
        .clone();
    extra.id = TrackId::new();
    for clip in &mut extra.clips {
        clip.id = prism_core::ClipId::new();
    }
    sequence.tracks.push(extra);
    super::update_export_summary(&ui, &layered);
    assert!(ui.get_can_export());
    assert!(ui.get_export_video_summary().contains("2 active tracks"));
    {
        let sequence = av
            .sequences
            .values_mut()
            .next()
            .ok_or("sequence unavailable")?;
        let audio = sequence
            .tracks
            .iter_mut()
            .find(|t| t.kind == TrackKind::Audio)
            .ok_or("audio unavailable")?;
        audio.clips[0].source_duration = RationalTime::new(1, 2)?;
    }
    super::update_export_summary(&ui, &av);
    assert!(ui.get_can_export());
    assert!(ui.get_export_audio_summary().contains("1 active tracks"));
    {
        let sequence = av
            .sequences
            .values_mut()
            .next()
            .ok_or("sequence unavailable")?;
        for track in &mut sequence.tracks {
            if track.kind == TrackKind::Audio {
                track.muted = true;
            }
        }
    }
    super::update_export_summary(&ui, &av);
    assert!(ui.get_can_export());
    assert!(ui.get_export_audio_summary().contains("video-only"));
    {
        let sequence = av
            .sequences
            .values_mut()
            .next()
            .ok_or("sequence unavailable")?;
        for track in &mut sequence.tracks {
            if track.kind == TrackKind::Video {
                track.visible = false;
            }
        }
    }
    super::update_export_summary(&ui, &av);
    assert!(!ui.get_can_export());
    let match_revision = runtime.project.borrow().as_ref().map(Project::revision);
    ui.set_selected_clip_index(0);
    let expected_match = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| super::matched_source(project, 0, runtime.playhead.get()))
        .ok_or("Missing match")?;
    runtime.handle("source.match_frame", &ui)?;
    assert_eq!(runtime.source_position.get(), expected_match.1);
    assert_eq!(
        ui.get_selected_media_index(),
        i32::try_from(expected_match.0)?
    );
    assert_eq!(ui.get_inspector_section(), "Source");
    assert_eq!(
        runtime.project.borrow().as_ref().map(Project::revision),
        match_revision
    );
    ui.set_selected_clip_index(-1);
    assert!(runtime.handle("source.match_frame", &ui).is_err());
    // Navigation reveals off-screen playheads, and Fit restores the complete view.
    ui.set_timeline_zoom(8.0);
    ui.set_timeline_offset(0.0);
    runtime.handle("playback.end", &ui)?;
    assert_eq!(ui.get_playhead_ratio(), 1.0);
    assert_eq!(ui.get_timeline_offset(), 0.875);
    runtime.handle("playback.start", &ui)?;
    assert_eq!(ui.get_playhead_ratio(), 0.0);
    assert_eq!(ui.get_timeline_offset(), 0.0);
    runtime.handle("timeline.fit", &ui)?;
    assert_eq!(ui.get_timeline_zoom(), 1.0);
    assert_eq!(ui.get_timeline_offset(), 0.0);
    // Source range controls describe exact duration and never edit the sequence.
    let before_range = runtime.project.borrow().as_ref().map(Project::revision);
    runtime.source_duration.set(RationalTime::new(4, 1)?);
    runtime.source_in.set(RationalTime::new(1, 1)?);
    runtime.source_out.set(RationalTime::new(3, 1)?);
    runtime.update_source_labels(&ui);
    assert_eq!(ui.get_source_in_ratio(), 0.25);
    assert_eq!(ui.get_source_out_ratio(), 0.75);
    assert_eq!(ui.get_source_range_label(), "00:00:02:00");
    ui.set_source_ready(true);
    runtime.handle("source.clear_marks", &ui)?;
    assert_eq!(runtime.source_in.get(), RationalTime::ZERO);
    assert_eq!(runtime.source_out.get(), RationalTime::new(4, 1)?);
    assert_eq!(ui.get_source_range_label(), "00:00:04:00");
    assert_eq!(ui.get_source_in_ratio(), 0.0);
    assert_eq!(ui.get_source_out_ratio(), 1.0);
    assert_eq!(
        runtime.project.borrow().as_ref().map(Project::revision),
        before_range
    );
    ui.set_source_ready(false);
    assert!(runtime.handle("source.clear_marks", &ui).is_err());
    runtime.source_duration.set(RationalTime::ZERO);
    runtime.source_in.set(RationalTime::ZERO);
    runtime.source_out.set(RationalTime::ZERO);
    runtime.update_source_labels(&ui);
    assert_eq!(ui.get_source_out_ratio(), 0.0);
    exercise_reverse_match(&ui, &runtime)?;
    // Media lookup follows source IDs and does not create an editing transaction.
    let lookup_revision = runtime.project.borrow().as_ref().map(Project::revision);
    ui.set_selected_media_index(0);
    ui.set_selected_clip_index(-1);
    runtime.find_media_in_timeline(&ui)?;
    let first_found = ui.get_selected_clip_index();
    assert!(first_found >= 0);
    assert_eq!(ui.get_inspector_section(), "Clip");
    runtime.find_media_in_timeline(&ui)?;
    assert!(ui.get_selected_clip_index() >= 0);
    assert_eq!(
        runtime.project.borrow().as_ref().map(Project::revision),
        lookup_revision
    );
    ui.set_search("".into());
    ui.set_media_filter(1);
    runtime.filter_cards(&ui);
    assert!(ui.get_media_cards().row_count() > 0);
    assert!(ui.get_media_cards().iter().all(|card| card.uses > 0));
    ui.set_media_filter(2);
    runtime.filter_cards(&ui);
    assert!(ui.get_media_cards().iter().all(|card| card.uses == 0));
    ui.set_media_filter(3);
    runtime.filter_cards(&ui);
    assert!(ui.get_media_cards().iter().all(|card| card.offline));
    ui.set_media_filter(0);
    runtime.filter_cards(&ui);
    // View persistence must not mutate editing history or source identities.
    let edit_revision = runtime.project.borrow().as_ref().map(Project::revision);
    ui.set_layout_preset("Assembly".into());
    ui.set_inspector_section("Source".into());
    ui.set_media_sort(2);
    runtime.handle("view.scopes", &ui)?;
    ui.set_media_filter(2);
    ui.set_program_scope_mode(2);
    ui.set_show_monitor_scope(true);
    let media_id = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.media.keys().next())
        .ok_or("missing media for Freeform layout")?
        .as_uuid()
        .to_string();
    {
        let mut layout = runtime.project_panel.borrow_mut();
        layout.view = crate::view_preferences::ProjectMediaView::Freeform;
        layout.thumbnail_size = crate::view_preferences::ThumbnailSize::Large;
        layout.media_columns = crate::view_preferences::MediaColumns::File;
        layout
            .freeform
            .entry("/".into())
            .or_default()
            .insert(media_id.clone(), [24.0, 80.0]);
        layout
            .freeform
            .entry(String::new())
            .or_default()
            .insert(media_id, [8.0, 16.0]);
    }
    let project_panel = runtime.project_panel.borrow().clone();
    runtime.save_view(&ui)?;
    runtime.handle("view.reset", &ui)?;
    assert_eq!(
        *runtime.project_panel.borrow(),
        crate::view_preferences::ProjectPanelLayout::default()
    );
    assert_eq!(ui.get_layout_preset(), "Editing");
    runtime.restore_view(&ui);
    assert_eq!(*runtime.project_panel.borrow(), project_panel);
    assert_eq!(ui.get_layout_preset(), "Assembly");
    assert_eq!(ui.get_inspector_section(), "Source");
    assert_eq!(ui.get_media_sort(), 2);
    assert_eq!(ui.get_inspector_tab(), "Scopes");
    assert_eq!(ui.get_program_scope_mode(), 2);
    assert!(ui.get_show_monitor_scope());
    assert_eq!(ui.get_media_filter(), 2);
    ui.set_media_filter(0);
    assert_eq!(
        runtime.project.borrow().as_ref().map(Project::revision),
        edit_revision
    );
    let saved_cards = runtime.cards.borrow().clone();
    let mut sorted_cards = Vec::new();
    for (name, index) in [("Beta", 0), ("Alpha", 8), ("Gamma", 3)] {
        let mut card = saved_cards[0].clone();
        card.name = name.into();
        card.index = index;
        sorted_cards.push(card);
    }
    *runtime.cards.borrow_mut() = sorted_cards;
    ui.set_search("".into());
    ui.set_media_sort(1);
    runtime.filter_cards(&ui);
    assert_eq!(
        ui.get_media_cards().row_data(0).map(|card| card.index),
        Some(8)
    );
    ui.set_media_sort(2);
    runtime.filter_cards(&ui);
    assert_eq!(
        ui.get_media_cards().row_data(0).map(|card| card.index),
        Some(3)
    );
    ui.set_search("bEtA".into());
    runtime.filter_cards(&ui);
    assert_eq!(ui.get_media_cards().row_count(), 1);
    assert_eq!(
        ui.get_media_cards().row_data(0).map(|card| card.index),
        Some(0)
    );
    *runtime.cards.borrow_mut() = saved_cards;
    std::fs::write(path.with_extension("workspace.json"), br#"{"version":999}"#)?;
    runtime.restore_view(&ui);
    assert_eq!(ui.get_layout_preset(), "Editing");
    assert!(ui.get_feedback().contains("Could not restore"));
    std::fs::remove_file(path.with_extension("workspace.json"))?;
    // Save As protects the original and directs subsequent edits to the copy.
    let original_revision = prism_persistence::load(&path)?.revision();
    let copy_path = path.with_extension("copy.prism");
    let undo_count = runtime.undo.borrow().len();
    runtime.save_as_to(&ui, &copy_path)?;
    assert_eq!(runtime.project_path.borrow().as_ref(), Some(&copy_path));
    assert_eq!(runtime.undo.borrow().len(), undo_count);
    assert!(runtime.save_as_to(&ui, &path).is_err());
    assert_eq!(runtime.project_path.borrow().as_ref(), Some(&copy_path));
    runtime.handle("timeline.add_marker", &ui)?;
    assert!(prism_persistence::load(&copy_path)?.revision() > original_revision);
    assert_eq!(
        prism_persistence::load(&path)?.revision(),
        original_revision
    );
    super::familiarity_tests::recent_projects(&ui, &runtime, &window, &path, &copy_path)?;
    runtime.autosave_scheduler.borrow_mut().take();
    for candidate in prism_persistence::list_autosaves(&copy_path)? {
        std::fs::remove_file(candidate.path)?;
    }
    std::fs::remove_file(&copy_path)?;
    let copy_preferences = copy_path.with_extension("autosave.json");
    if copy_preferences.exists() {
        std::fs::remove_file(copy_preferences)?;
    }
    let copy_cache = copy_path.with_extension("prism-cache");
    if copy_cache.exists() {
        std::fs::remove_dir_all(copy_cache)?;
    }
    runtime.autosave_scheduler.borrow_mut().take();
    for candidate in prism_persistence::list_autosaves(&path)? {
        std::fs::remove_file(candidate.path)?;
    }
    std::fs::remove_file(proxy_path)?;
    std::fs::remove_file(replacement)?;
    std::fs::remove_file(&path)?;
    std::fs::remove_file(path.with_extension("autosave.json"))?;
    std::fs::remove_dir_all(cache_root)?;
    drop(runtime);
    super::journey_tests::run_journey(&ui)?;
    super::journey_more_tests::podcast(&ui)?;
    super::journey_more_tests::montage(&ui)?;
    super::journey_social_tests::tutorial(&ui)?;
    super::journey_social_tests::vertical_short(&ui)?;
    Ok(())
}

#[test]
fn proxy_versions_never_overwrite_existing_media() -> Result<(), Box<dyn std::error::Error>> {
    let directory =
        std::env::temp_dir().join(format!("prism-proxy-version-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let base = directory.join("interview.proxy.mp4");
    let version_two = directory.join("interview.proxy.v2.mp4");
    std::fs::write(&base, b"original proxy")?;
    std::fs::write(&version_two, b"second proxy")?;
    assert_eq!(
        next_proxy_version(&base)?,
        directory.join("interview.proxy.v3.mp4")
    );
    assert_eq!(
        next_proxy_version(&version_two)?,
        directory.join("interview.proxy.v3.mp4")
    );
    std::fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
fn inspector_timing_parser_is_exact_and_rejects_invalid_values()
-> Result<(), Box<dyn std::error::Error>> {
    use super::parse_timing;
    assert_eq!(parse_timing("1.25")?, RationalTime::new(5, 4)?);
    assert_eq!(
        parse_timing(" 1001/30000 ")?,
        RationalTime::new(1001, 30000)?
    );
    assert_eq!(parse_timing(".5")?, RationalTime::new(1, 2)?);
    for input in [
        "-1",
        "-0.5",
        "NaN",
        "inf",
        "1/0",
        "0.1234567",
        "1..2",
        "9223372036854775807.9",
        "",
    ] {
        assert!(parse_timing(input).is_err(), "accepted {input}");
    }
    Ok(())
}

#[test]
fn title_inspector_color_parser_is_exact_and_rejects_invalid_values()
-> Result<(), Box<dyn std::error::Error>> {
    use super::{format_title_color, parse_positive_title_float, parse_title_color};
    let color = parse_title_color("#33CCFF80")?;
    assert_eq!(format_title_color(color), "#33CCFF80");
    assert_eq!(
        format_title_color(parse_title_color("ffffffff")?),
        "#FFFFFFFF"
    );
    for input in ["#FFF", "#GG0000FF", "#001122", "", "#0011223344"] {
        assert!(parse_title_color(input).is_err(), "accepted {input}");
    }
    assert!((parse_positive_title_float("64", "Size")? - 64.0).abs() < f32::EPSILON);
    for input in ["0", "-1", "NaN", "inf", ""] {
        assert!(
            parse_positive_title_float(input, "Size").is_err(),
            "accepted {input}"
        );
    }
    Ok(())
}
#[test]
fn export_preset_selection_uses_the_typed_encoder_settings()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(super::export_preset(0)?.settings().0, 1920);
    assert_eq!(super::export_preset(1)?.settings().0, 3840);
    assert_eq!(super::export_preset(1)?.settings().3, 35_000);
    assert_eq!(super::export_preset(2)?.settings().1, 1920);
    assert_eq!(super::export_preset(3)?.settings().0, 1080);
    assert!(super::export_preset(-1).is_err());
    assert!(super::export_preset(4).is_err());
    Ok(())
}

#[test]
fn thumbnail_preview_reuses_cache_before_decoding_source() -> Result<(), Box<dyn std::error::Error>>
{
    let root =
        std::env::temp_dir().join(format!("prism-studio-thumbnail-hit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let source = root.join("not-a-video.mov");
    std::fs::write(&source, b"fingerprinted but intentionally not a video")?;
    let cache_root = root.join("cache");
    let fingerprint = fingerprint(&source)?;
    let entry = MediaCatalogEntry {
        path: source.clone(),
        kind: MediaItemKind::Video,
        metadata: None,
        fingerprint: Some(fingerprint),
        offline: false,
        diagnostic: None,
    };
    let artifacts = MediaArtifactWorker::spawn(&cache_root, 1);
    let frame = prism_media::DecodedVideoFrame {
        width: 1,
        height: 1,
        rgba: vec![12, 34, 56, 255],
    };
    artifacts.schedule_thumbnail_variant(&entry, &frame, 1, 1, BROWSER_THUMBNAIL_VARIANT)?;
    artifacts
        .result_timeout(std::time::Duration::from_secs(1))?
        .result?;

    let preview = PreviewWorker::with_thumbnails(true);
    preview.request_thumbnail(source.clone(), Some(cache_root.clone()));
    let started = std::time::Instant::now();
    let result = loop {
        if let Some(result) = preview.poll_decoded() {
            break result;
        }
        if started.elapsed() >= std::time::Duration::from_secs(1) {
            return Err("cached thumbnail timed out".into());
        }
        std::thread::yield_now();
    }?;
    assert_eq!(result.0, frame);
    assert!(result.3);

    let key = MediaArtifactWorker::thumbnail_variant_key(&entry, BROWSER_THUMBNAIL_VARIANT);
    let layout = CacheLayout::new(&cache_root);
    let artifact_path = layout
        .lookup(key, MediaArtifactKind::Thumbnail.extension())?
        .ok_or("cached thumbnail missing")?;
    std::fs::write(artifact_path, b"corrupt thumbnail")?;
    preview.request_thumbnail(source, Some(cache_root));
    let started = std::time::Instant::now();
    let corrupt_result = loop {
        if let Some(result) = preview.poll_decoded() {
            break result;
        }
        if started.elapsed() >= std::time::Duration::from_secs(1) {
            return Err("corrupt thumbnail repair timed out".into());
        }
        std::thread::yield_now();
    };
    assert!(corrupt_result.is_err());
    assert_eq!(
        layout.lookup(key, MediaArtifactKind::Thumbnail.extension())?,
        None
    );
    std::fs::remove_dir_all(root)?;
    Ok(())
}

fn exercise_graphics_panel(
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

fn edit_multiline_title(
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
            .and_then(|project| project.sequences.values().next())
            .is_some_and(|sequence| sequence
                .titles
                .iter()
                .any(|title| title.text == "Name\nTeam"))
    );
    Ok(())
}

fn exercise_program_loop(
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

fn exercise_reverse_match(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
) -> Result<(), Box<dyn std::error::Error>> {
    let (media, source, timeline) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("missing project")?;
        let sequence = project
            .sequences
            .values()
            .next()
            .ok_or("missing sequence")?;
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
    runtime
        .source_position
        .set(prism_timeline::RationalTime::from_integer(1_000_000));
    assert!(runtime.handle("source.reverse_match_frame", ui).is_err());
    assert_eq!(runtime.playhead.get(), timeline);
    Ok(())
}

fn exercise_project_bins(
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

fn exercise_transform_section_resets(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    path: &std::path::Path,
    original: prism_project::ClipTransform,
) -> Result<(), Box<dyn std::error::Error>> {
    let stored = || -> Result<_, Box<dyn std::error::Error>> {
        Ok(prism_persistence::load(path)?
            .sequences
            .values()
            .next()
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
