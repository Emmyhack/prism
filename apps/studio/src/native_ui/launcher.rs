use super::*;

#[allow(clippy::too_many_lines)]
pub(super) fn launcher_actions(ui: &PrismStudio) -> Vec<CommandItem> {
    let project = ui.get_has_project();
    let sequence = ui.get_clip_count() > 0;
    let clip = ui.get_selected_clip_index() >= 0 && !ui.get_inspector_locked();
    let entries = [
        (
            "project.new",
            "New project…",
            "Start a local Prism project",
            "",
            true,
        ),
        (
            "project.open",
            "Open project…",
            "Open an existing .prism file",
            "Ctrl/⌘ O",
            true,
        ),
        (
            "project.import_media",
            "Import footage…",
            "Browse files and add media",
            "Ctrl/⌘ I",
            true,
        ),
        (
            "project.save_as",
            "Save project as…",
            "Create a new project file and continue editing the copy",
            "Ctrl/⌘ Shift S",
            project,
        ),
        (
            "project.save",
            "Save project",
            "Save the current project",
            "Ctrl/⌘ S",
            project,
        ),
        (
            "edit.undo",
            "Undo last edit",
            "Restore the preceding saved state",
            "Ctrl/⌘ Z",
            ui.get_can_undo(),
        ),
        (
            "edit.redo",
            "Redo edit",
            "Reapply the last undone transaction",
            "Ctrl/⌘ Shift Z",
            ui.get_can_redo(),
        ),
        (
            "playback.play_pause",
            "Play / pause sequence",
            "Control sequence playback",
            "Space",
            sequence,
        ),
        (
            "timeline.add_edit",
            "Add Edit",
            "Cut crossing clips on targeted tracks, or the selected clip",
            "Ctrl/⌘ K",
            clip || !ui.get_track_targets().is_empty(),
        ),
        (
            "timeline.trim_mode",
            "Trim Edit",
            "Open or close Trim mode at the edit nearest the playhead",
            "Shift T",
            sequence,
        ),
        (
            "timeline.split",
            "Split selected clip",
            "Cut the selected clip at the playhead",
            "",
            clip,
        ),
        (
            "timeline.split_all",
            "Add edit to all unlocked tracks",
            "Cut crossing clips together, including muted and hidden tracks",
            "Ctrl/⌘ Shift K",
            sequence,
        ),
        (
            "source.match_program_frame",
            "Match Program frame in Source",
            "Locate the original frame beneath the playhead",
            if ui.get_keyboard_preset() == "Premiere" {
                "F"
            } else {
                ""
            },
            sequence,
        ),
        (
            "timeline.trim_av",
            "Change aligned A/V source range",
            "Apply Source In and Duration to both matching clips",
            "",
            ui.get_can_edit_av(),
        ),
        (
            "timeline.move_av",
            "Move aligned audio and video",
            "Move both matching clips to the time entered in aligned A/V controls",
            "",
            ui.get_can_edit_av(),
        ),
        (
            "timeline.split_av",
            "Split aligned audio and video",
            "Cut both matching clips at the playhead in one undo step",
            "",
            ui.get_can_edit_av(),
        ),
        (
            "timeline.delete_av",
            "Delete aligned audio and video",
            "Remove both matching clips and leave their gaps",
            "",
            ui.get_can_edit_av(),
        ),
        (
            "timeline.duplicate",
            "Duplicate clip to track end",
            "Append a copy of the selected source range",
            "",
            clip,
        ),
        (
            "timeline.copy",
            "Copy clips",
            "Copy the selected clip and its linked partners",
            "Ctrl / Cmd C",
            clip,
        ),
        (
            "timeline.cut",
            "Cut clips",
            "Copy the selection, then delete it leaving a gap",
            "Ctrl / Cmd X",
            clip,
        ),
        (
            "timeline.paste",
            "Paste clips",
            "Overwrite the copied clips at the playhead",
            "Ctrl / Cmd V",
            project,
        ),
        (
            "timeline.paste_insert",
            "Paste insert clips",
            "Insert the copied clips at the playhead and shift later material",
            "Ctrl / Cmd Shift V",
            project,
        ),
        (
            "timeline.delete",
            "Delete selected clip",
            "Remove the clip and leave its gap",
            "Delete",
            clip,
        ),
        (
            "timeline.ripple_delete",
            "Ripple delete selected clip",
            "Remove the clip and close time on its track",
            if ui.get_keyboard_preset() == "Premiere" {
                "Shift Delete"
            } else {
                "Backspace"
            },
            clip,
        ),
        (
            "timeline.add_marker",
            "Add timeline marker",
            "Annotate the current playhead position",
            "M",
            sequence,
        ),
        (
            "view.markers",
            "Show markers",
            "Browse, rename, and navigate timeline markers",
            "",
            true,
        ),
        (
            "playback.previous_edit",
            "Go to previous edit",
            "Jump to the preceding edit on the targeted tracks, or any track when none is targeted",
            "↑",
            sequence,
        ),
        (
            "playback.next_edit",
            "Go to next edit",
            "Jump to the following edit on the targeted tracks, or any track when none is targeted",
            "↓",
            sequence,
        ),
        (
            "playback.previous_edit_any",
            "Go to previous edit on any track",
            "Jump to the preceding edit on any shown track",
            "Shift ↑",
            sequence,
        ),
        (
            "playback.next_edit_any",
            "Go to next edit on any track",
            "Jump to the following edit on any shown track",
            "Shift ↓",
            sequence,
        ),
        (
            "playback.previous_marker",
            "Go to previous marker",
            "Jump to the sequence marker before the playhead",
            "Ctrl/⌘ Shift M",
            sequence,
        ),
        (
            "playback.next_marker",
            "Go to next marker",
            "Jump to the sequence marker after the playhead",
            "Shift M",
            sequence,
        ),
        (
            "playback.start",
            "Go to sequence start",
            "Move the playhead to the beginning",
            "Home",
            sequence,
        ),
        (
            "playback.end",
            "Go to sequence end",
            "Move the playhead to the end",
            "End",
            sequence,
        ),
        (
            "timeline.fit",
            "Fit sequence in timeline",
            "Show the entire sequence",
            if ui.get_keyboard_preset() == "Premiere" {
                "Backslash"
            } else {
                "F"
            },
            project,
        ),
        (
            "timeline.toggle_linked_selection",
            "Linked Selection",
            "Turn off to move, trim and delete one side of linked picture and sound; Alt-click does it for one click",
            "",
            ui.get_has_project(),
        ),
        (
            "timeline.toggle_snap",
            "Toggle timeline snapping",
            "Switch frame-grid snapping on or off",
            "S",
            true,
        ),
        (
            "playback.toggle_audio_scrub",
            "Toggle audio scrubbing",
            "Hear the sound while dragging the playhead or stepping frames",
            "Shift S",
            true,
        ),
        (
            "clip.reverse",
            "Reverse clip",
            "Play the selected clip and its linked sound backwards (renders once per file); again to undo",
            "",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "clip.reverse_cancel",
            "Cancel reverse",
            "Stop the reversed render in progress",
            "",
            true,
        ),
        (
            "clip.hold.add",
            "Add frame hold",
            "Cut the chosen video clip at the playhead and hold that frame to its end",
            "",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "clip.hold.insert",
            "Insert frame hold segment",
            "Insert a 2 s hold of the playhead frame, rippling later material",
            "",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "clip.add_marker",
            "Add clip marker",
            "Mark the selected clip's source at the playhead; it shows wherever that footage is used",
            "",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "edit.paste_attributes",
            "Paste attributes",
            "Copy the copied clip's motion, keyframes, speed or fades onto the selection",
            "Ctrl/⌘ Alt V",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "clip.link",
            "Link selected clips",
            "Picture and sound on different tracks then move, trim and delete together",
            "Ctrl/⌘ L",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "clip.enable",
            "Enable or disable selected clips",
            "Leave clips on the timeline but out of the picture and the mix, or bring them back",
            "Shift E",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "clip.group",
            "Group selected clips",
            "Clips on any tracks then select, move and delete together; Alt-click picks one",
            "Ctrl/⌘ G",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "clip.ungroup",
            "Ungroup selected clips",
            "Each clip then selects on its own",
            "Ctrl/⌘ Shift G",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "clip.unlink",
            "Unlink selected clips",
            "Each clip then edits on its own; Ctrl/⌘ L toggles",
            "",
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "source.match_frame",
            "Match selected clip in Source",
            "Show its frame at the playhead, or its source In when outside the clip",
            if ui.get_keyboard_preset() == "Premiere" {
                ""
            } else {
                "Shift F"
            },
            ui.get_selected_clip_index() >= 0,
        ),
        (
            "source.clear_marks",
            "Use full source clip",
            "Clear source In/Out marks without changing the timeline",
            "",
            ui.get_source_ready(),
        ),
        (
            "source.insert",
            "Insert marked source at playhead",
            "Use the targeted (else first) video/audio tracks and shift unlocked tracks",
            if ui.get_keyboard_preset() == "Premiere" {
                ","
            } else {
                ""
            },
            ui.get_source_ready(),
        ),
        (
            "source.overwrite",
            "Overwrite with marked source at playhead",
            "Replace on the targeted (else first) video/audio tracks, keeping later timing",
            if ui.get_keyboard_preset() == "Premiere" {
                "."
            } else {
                ""
            },
            ui.get_source_ready(),
        ),
        (
            "source.append",
            "Append marked source range",
            "Add the source In/Out range to the sequence",
            if ui.get_keyboard_preset() == "Premiere" {
                ""
            } else {
                ","
            },
            ui.get_source_ready(),
        ),
        (
            "media.find_timeline",
            "Find source in timeline",
            "Cycle through clips that use the selected source",
            "",
            ui.get_selected_media_uses() > 0,
        ),
        (
            "media.analyse",
            "Analyse media",
            "Find words, looks and sound in the project's media on this computer",
            "",
            ui.get_media_cards().row_count() > 0,
        ),
        (
            "media.transcribe",
            "Transcribe source",
            "Recognise the selected media's speech on this computer, to edit it by its words",
            "",
            ui.get_selected_media_index() >= 0,
        ),
        (
            "media.find_similar",
            "Find similar visuals",
            "List media that looks like the selected media",
            "",
            ui.get_selected_media_index() >= 0,
        ),
        (
            "media.relink_source",
            "Relink selected source…",
            "Repair the location of source media",
            "",
            ui.get_selected_media_index() >= 0,
        ),
        (
            "media.interpret",
            "Interpret Footage",
            "Read the selected source's fields as progressive, upper or lower field first",
            "",
            ui.get_has_project(),
        ),
        (
            "media.conform",
            "Conform frame rate",
            "Copy variable-frame-rate media at a constant rate and use the copy",
            "",
            ui.get_selected_media_index() >= 0,
        ),
        (
            "media.conform_sequence",
            "Conform to sequence rate",
            "Copy the selected media at the sequence's frame rate and use the copy",
            "",
            ui.get_selected_media_index() >= 0,
        ),
        (
            "media.import_sequence",
            "Import image sequence…",
            "Import a numbered run of pictures as one clip at the sequence's frame rate",
            "",
            ui.get_has_project(),
        ),
        (
            "project.manager",
            "Project Manager…",
            "Copy the project with the media it uses into one folder, whole or trimmed",
            "",
            ui.get_has_project(),
        ),
        (
            "media.import_sequence_cancel",
            "Cancel image sequence import",
            "Stop the image sequence import in progress",
            "",
            true,
        ),
        (
            "media.card_ingest",
            "Ingest camera card…",
            "Copy the Media Browser's camera card to a folder, check every file, then import it",
            "",
            ui.get_has_project(),
        ),
        (
            "media.card_cancel",
            "Cancel camera card import",
            "Stop the camera card import or ingest in progress",
            "",
            true,
        ),
        (
            "multicam.new",
            "New multicam source…",
            "Line up 2 to 9 camera files by timecode, In points or sound as one switchable source",
            "",
            ui.get_has_project(),
        ),
        (
            "view.gpu_rendering",
            "GPU rendering",
            "Play every track, stacked on the graphics card; off plays the top clip, decoded on the CPU",
            "",
            true,
        ),
        (
            "view.hardware_decode",
            "Hardware decoding",
            "Decode video on the graphics card's video decoder where FFmpeg offers one; off decodes in software",
            "",
            true,
        ),
        (
            "sequence.render",
            "Render In to Out",
            "Draw the marked range (or the whole sequence) once so it plays back smoothly",
            "",
            ui.get_has_project(),
        ),
        (
            "timeline.expand_tracks",
            "Expand tracks",
            "Make every track one step taller; drag a track header's bottom edge for one track",
            "Shift =",
            ui.get_has_project(),
        ),
        (
            "timeline.shrink_tracks",
            "Shrink tracks",
            "Make every track one step shorter",
            "Shift -",
            ui.get_has_project(),
        ),
        (
            "timeline.rename_track",
            "Rename track",
            "Name the selected track; the name shows beside V1 or A1 in its header and the mixer",
            "",
            ui.get_selected_track_index() >= 0,
        ),
        (
            "sequence.delete_empty_tracks",
            "Delete empty tracks",
            "Remove every unlocked track with no clips, keeping one video and one audio track",
            "",
            ui.get_has_project(),
        ),
        (
            "sequence.make_subsequence",
            "Make subsequence",
            "A new sequence from the marked range, or the selected clips, with everything in it",
            "Shift U",
            ui.get_has_project(),
        ),
        (
            "sequence.render_selection",
            "Render Selection",
            "Draw the selected clips' stretch of the sequence once so it plays back smoothly",
            "",
            ui.get_has_project(),
        ),
        (
            "sequence.delete_renders",
            "Delete render files",
            "Remove the frames Render In to Out kept for this project",
            "",
            ui.get_has_project(),
        ),
        (
            "sequence.drop_frame",
            "Drop-Frame Timecode",
            "Count 29.97 and 59.94 fps sequences in drop-frame timecode (HH:MM:SS;FF)",
            "",
            ui.get_has_project() && ui.get_sequence_drop_frame_allowed(),
        ),
        (
            "multicam.toggle_grid",
            "Multicam angles in Program",
            "Show every angle of the multicam clip under the playhead beside the Program picture",
            "",
            true,
        ),
        (
            "multicam.cancel",
            "Cancel lining up multicam angles",
            "Stop lining up a new multicam source's angles",
            "",
            true,
        ),
        (
            "media.conform_cancel",
            "Cancel conform",
            "Stop the frame rate conform in progress",
            "",
            true,
        ),
        (
            "view.source",
            "Show source controls",
            "Inspect source range, relinking, and proxies",
            "",
            true,
        ),
        (
            "view.properties",
            "Show clip properties",
            "Edit selected clip timing",
            "",
            true,
        ),
        (
            "edit.preferences",
            "Preferences",
            "Language, contrast, playback, export, auto save and keyboard settings in one window",
            "Ctrl/Cmd+,",
            true,
        ),
        (
            "view.shortcuts",
            "Show keyboard shortcuts",
            "Choose a preset and inspect available or reserved mappings",
            "",
            true,
        ),
        (
            "view.history",
            "Show edit history",
            "Inspect undoable session actions",
            "",
            true,
        ),
        (
            "project.export_timeline",
            "Export timeline",
            "Write the open sequence as OpenTimelineIO, FCPXML or an EDL",
            "",
            true,
        ),
        (
            "project.import_timeline",
            "Import timeline",
            "Add an OpenTimelineIO or FCPXML timeline as a new sequence",
            "",
            true,
        ),
        (
            "project.new_adjustment_layer",
            "New adjustment layer",
            "Add a layer whose effects change the tracks beneath it, at the playhead",
            "",
            true,
        ),
        (
            "view.scopes",
            "Show color scopes",
            "Inspect the decoded Program frame histogram, waveform and chroma",
            "",
            true,
        ),
        (
            "view.jobs",
            "Show background jobs",
            "Autosave, thumbnails, proxies, cache, and export",
            "",
            true,
        ),
        (
            "view.export",
            "Open export settings",
            "Choose 1080p or 4K output and a destination",
            "",
            true,
        ),
        (
            "view.save_layout",
            "Save workspace layout",
            "Remember this project's panels, sizes and media sorting",
            "",
            project,
        ),
        (
            "view.reset",
            "Reset workspace layout",
            "Restore Editing, the inspector, and timeline fit",
            "",
            true,
        ),
        (
            "tool.V",
            "Selection / move tool",
            "Select clips, drag to move, or scrub the ruler",
            "V",
            true,
        ),
        (
            "tool.C",
            "Razor tool",
            "Split a clip at the clicked frame",
            "C",
            true,
        ),
        (
            "tool.P",
            "Pen tool",
            "Draw an editable path mask on the selected clip in Program",
            "P",
            true,
        ),
        (
            "tool.Z",
            "Zoom tool",
            "Click in the timeline to zoom in around that point",
            "Z",
            true,
        ),
        (
            "tool.T",
            "Trim tool",
            "Drag the nearest clip edge",
            if ui.get_keyboard_preset() == "Premiere" {
                ""
            } else {
                "T"
            },
            true,
        ),
        (
            "tool.A",
            "Track Select Forward tool",
            "Select a clip and everything after it on every track",
            if ui.get_keyboard_preset() == "Premiere" {
                "A"
            } else {
                ""
            },
            true,
        ),
        (
            "tool.H",
            "Hand tool",
            "Drag the timeline to pan it",
            if ui.get_keyboard_preset() == "Premiere" {
                "H"
            } else {
                ""
            },
            true,
        ),
        (
            "tool.B",
            "Ripple Edit tool",
            "Drag an edit to trim and shift everything after it",
            if ui.get_keyboard_preset() == "Premiere" {
                "B"
            } else {
                ""
            },
            true,
        ),
        (
            "tool.Y",
            "Slip tool",
            "Change source frames without moving the clip",
            "Y",
            true,
        ),
        (
            "tool.U",
            "Slide tool",
            "Reposition a clip and adjust both neighbors",
            "U",
            true,
        ),
        (
            "tool.R",
            "Rolling edit tool",
            "Move a boundary between adjacent clips",
            if ui.get_keyboard_preset() == "Premiere" {
                "N"
            } else {
                "R"
            },
            true,
        ),
    ];
    entries
        .into_iter()
        .map(|(id, label, detail, shortcut, enabled)| CommandItem {
            id: id.into(),
            label: crate::i18n::tr(label).as_ref().into(),
            detail: crate::i18n::tr(if enabled {
                detail
            } else {
                match id {
                    "edit.undo" => "Nothing to undo in this session",
                    "edit.redo" => "Nothing to redo in this session",
                    "project.save" => "Open or create a project first",
                    "source.append" => "Select an available source and mark its range",
                    "playback.play_pause" | "timeline.add_marker" => {
                        "Add clips to a sequence first"
                    }
                    _ => "Select an unlocked timeline clip first",
                }
            })
            .as_ref()
            .into(),
            shortcut: shortcut.into(),
            enabled,
        })
        .collect()
}

pub(super) fn filter_launcher(ui: &PrismStudio) {
    let terms = ui
        .get_palette_query()
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let items = launcher_actions(ui)
        .into_iter()
        .filter(|item| {
            let searchable = format!("{} {}", item.label, item.detail).to_lowercase();
            terms.iter().all(|term| searchable.contains(term))
        })
        .collect::<Vec<_>>();
    ui.set_command_items(super::toolkit::list(items));
}

/// The caption tracks, by index, an export writes and embeds: None for
/// every track, or those not unchecked in the Export workspace
/// (`docs/QUESTIONS.md`, "Caption tracks on export").
pub(super) fn export_caption_tracks(
    project: &prism_project::Project,
    sequence_id: prism_core::SequenceId,
    ui: &PrismStudio,
) -> Option<Vec<usize>> {
    let skipped: Vec<String> = ui
        .export_caption_skipped()
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let tracks = project.caption_tracks(sequence_id).tracks;
    let included: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| !skipped.contains(&track.name.to_lowercase()))
        .map(|(index, _)| index)
        .collect();
    (included.len() < tracks.len()).then_some(included)
}

pub(super) fn launch_default_export(
    controller: &mut ExportController,
    worker: &mut Option<ExportWorker>,
    project: &Project,
    output: PathBuf,
    settings: (ExportPreset, prism_export::SequenceExportOptions),
) -> Result<(), String> {
    let target = project
        .active_sequence()
        .filter(|sequence| super::active_sequence::has_output(sequence))
        .map(|sequence| sequence.id);
    let Some(sequence_id) = target else {
        controller.start().map_err(|error| error.to_string())?;
        controller
            .fail("the sequence has nothing to export")
            .map_err(|error| error.to_string())?;
        return Ok(());
    };
    launch_sequence_export(controller, worker, project, sequence_id, output, settings)
}

/// Starts the controller's queued job exporting `sequence_id` of `project`.
pub(super) fn launch_sequence_export(
    controller: &mut ExportController,
    worker: &mut Option<ExportWorker>,
    project: &Project,
    sequence_id: prism_core::SequenceId,
    output: PathBuf,
    (preset, options): (ExportPreset, prism_export::SequenceExportOptions),
) -> Result<(), String> {
    controller.start().map_err(|error| error.to_string())?;
    let (width, height, frame_rate, video_bitrate_kbps) = preset.settings();
    *worker = Some(ExportWorker::spawn_sequence(
        media_tool("ffmpeg"),
        media_tool("ffprobe"),
        project.clone(),
        sequence_id,
        SequenceMp4ExportRequest {
            width,
            height,
            frame_rate,
            video_bitrate_kbps,
            audio_bitrate_kbps: preset.audio_bitrate_kbps(),
            output,
        },
        options,
    ));
    Ok(())
}

#[cfg(test)]
mod caption_track_tests {
    use super::export_caption_tracks;
    use crate::native_ui::active_sequence::ActiveSequence as _;
    use crate::native_ui::{PrismStudio, insert_video_into_project};
    use prism_project::Project;
    use prism_timeline::RationalTime;

    #[test]
    fn unchecked_caption_tracks_are_left_out_by_name() -> Result<(), Box<dyn std::error::Error>> {
        let ui = PrismStudio::new()?;
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/media/av-ntsc-48k.mp4");
        let mut project = Project::new("Tracks");
        insert_video_into_project(&mut project, &fixture, RationalTime::new(1, 1)?)?;
        let sequence = project.active_sequence().ok_or("no sequence")?.id;
        project.add_caption_track(sequence, "Draft")?;
        project.add_caption_track(sequence, "Español")?;
        assert_eq!(export_caption_tracks(&project, sequence, &ui), None);
        ui.set_export_caption_skipped(vec!["draft".to_owned(), "Gone".to_owned()]);
        assert_eq!(
            export_caption_tracks(&project, sequence, &ui),
            Some(vec![0, 2]),
            "case is ignored and a track no longer there changes nothing"
        );
        ui.set_export_caption_skipped(vec!["Gone".to_owned()]);
        assert_eq!(export_caption_tracks(&project, sequence, &ui), None);
        Ok(())
    }
}
