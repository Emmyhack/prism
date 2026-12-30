use super::*;

#[cfg(test)]
pub(super) fn insert_video_into_project(
    project: &mut Project,
    path: &Path,
    duration: RationalTime,
) -> Result<UndoRecord, String> {
    insert_media_into_project(project, path, duration, false)
}

#[cfg(test)]
pub(super) fn insert_media_into_project(
    project: &mut Project,
    path: &Path,
    duration: RationalTime,
    has_audio: bool,
) -> Result<UndoRecord, String> {
    insert_stream_media_into_project(project, path, duration, true, has_audio, None)
}

#[allow(clippy::too_many_lines)]
pub(super) fn insert_stream_media_into_project(
    project: &mut Project,
    path: &Path,
    duration: RationalTime,
    has_video: bool,
    has_audio: bool,
    source_frame_rate: Option<RationalTime>,
) -> Result<UndoRecord, String> {
    if !has_video && !has_audio {
        return Err("media must contain a supported video or audio stream".to_owned());
    }
    let media_id = MediaAssetId::new();
    let primary_kind = if has_video {
        TrackKind::Video
    } else {
        TrackKind::Audio
    };
    let (sequence_id, track_id, timeline_start, mut commands) =
        if let Some((sequence_id, sequence)) = project.active_sequence_entry() {
            let sequence_id = *sequence_id;
            if let Some(track) = sequence
                .tracks
                .iter()
                .find(|track| track.kind == primary_kind && !track.locked)
            {
                let timeline_start = sequence.duration().unwrap_or(RationalTime::ZERO);
                (sequence_id, track.id, timeline_start, Vec::new())
            } else {
                let track_id = TrackId::new();
                (
                    sequence_id,
                    track_id,
                    sequence.duration().unwrap_or(RationalTime::ZERO),
                    vec![Command::CreateTrack {
                        sequence_id,
                        id: track_id,
                        kind: primary_kind,
                    }],
                )
            }
        } else {
            let sequence_id = SequenceId::new();
            let track_id = TrackId::new();
            let name = path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("Sequence 01")
                .to_owned();
            let mut commands = vec![Command::CreateSequence {
                id: sequence_id,
                name,
            }];
            if let Some(frame_rate) = source_frame_rate {
                commands.push(Command::SetSequenceFrameRate {
                    sequence_id,
                    frame_rate,
                });
                // NTSC footage gets the broadcast default: drop-frame.
                if prism_timeline::Timecode::allows_drop_frame(frame_rate) {
                    commands.push(Command::SetSequenceTimecode {
                        sequence_id,
                        drop_frame: true,
                    });
                }
            }
            commands.push(Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: primary_kind,
            });
            (sequence_id, track_id, RationalTime::ZERO, commands)
        };
    commands.insert(
        0,
        Command::ImportMedia {
            id: media_id,
            source_path: path.to_string_lossy().into_owned(),
        },
    );
    let primary_clip = ClipId::new();
    commands.push(Command::InsertClip {
        sequence_id,
        track_id,
        id: primary_clip,
        media_id,
        timeline_start,
        source_start: RationalTime::ZERO,
        source_duration: duration,
    });
    if has_video && has_audio {
        let audio_track_id = project
            .sequences
            .get(&sequence_id)
            .and_then(|sequence| {
                sequence
                    .tracks
                    .iter()
                    .find(|track| track.kind == TrackKind::Audio && !track.locked)
            })
            .map_or_else(
                || {
                    let id = TrackId::new();
                    commands.push(Command::CreateTrack {
                        sequence_id,
                        id,
                        kind: TrackKind::Audio,
                    });
                    id
                },
                |track| track.id,
            );
        let audio_clip = ClipId::new();
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: audio_track_id,
            id: audio_clip,
            media_id,
            timeline_start,
            source_start: RationalTime::ZERO,
            source_duration: duration,
        });
        // Picture and sound of one file edit together, as when appended.
        commands.push(Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![primary_clip, audio_clip],
        });
    }
    // The file's XMP sidecar fills in its logging fields (#734).
    let commands = super::xmp_sidecar::with_sidecar_logs(commands);
    CommandEngine::execute_transaction(project, "Import media", commands)
        .map(|outcome| outcome.undo)
        .map_err(|error| error.to_string())
}

#[allow(clippy::cast_possible_truncation, clippy::too_many_lines)]
pub(super) fn apply_project_summary(ui: &PrismStudio, project: &Project, project_path: &Path) {
    // Interpret Footage (#652): preview reads fields as the project says.
    prism_media::set_field_order_overrides(prism_export::field_orders(project));
    prism_media::set_pixel_aspect_overrides(prism_export::pixel_aspects(project));
    let summary = prism_studio::project_summary(project);
    ui.set_has_project(true);
    ui.set_project_name(summary.name.into());
    ui.set_project_path(project_path.display().to_string().into());
    ui.set_media_count(i32::try_from(summary.media_count).unwrap_or(i32::MAX));
    // The open sequence's clips: the Timeline, menus and hints follow it.
    let clip_count = project.active_sequence().map_or(0, |sequence| {
        sequence.tracks.iter().map(|track| track.clips.len()).sum()
    });
    ui.set_clip_count(i32::try_from(clip_count).unwrap_or(i32::MAX));
    let tabs = super::active_sequence::tabs(project);
    let open = project.active_sequence_key();
    ui.set_sequence_tab(
        tabs.iter()
            .position(|(id, _)| Some(id) == open)
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(0),
    );
    ui.set_sequence_tab_names(super::toolkit::list(
        tabs.into_iter().map(|(_, name)| name.into()).collect(),
    ));
    let media_items = project
        .media
        .values()
        .map(|asset| {
            Path::new(&asset.source_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(&asset.source_path)
                .into()
        })
        .collect::<Vec<super::toolkit::SharedString>>();
    ui.set_media_items(super::toolkit::list(media_items));
    let linked = project
        .clip_links()
        .flat_map(|link| link.clips.iter().copied())
        .collect::<BTreeSet<_>>();
    let linked = &linked;
    // Out-of-sync linked clips (#646): clip → "+5".
    let out_of_sync = super::sync_badges::badges(project);
    let out_of_sync = &out_of_sync;
    let timeline_items = project
        .active_sequence()
        .map(|sequence| {
            let total_seconds = sequence
                .duration()
                .map(|duration| duration.as_seconds_f64().max(0.001))
                .unwrap_or(1.0);
            let mut source_ends = BTreeMap::<MediaAssetId, f64>::new();
            for clip in sequence
                .tracks
                .iter()
                .filter(|track| track.kind == TrackKind::Audio)
                .flat_map(|track| &track.clips)
            {
                if let Ok(source_end) = clip.source_start.checked_add(clip.source_duration) {
                    source_ends
                        .entry(clip.media_id)
                        .and_modify(|current| *current = current.max(source_end.as_seconds_f64()))
                        .or_insert_with(|| source_end.as_seconds_f64());
                }
            }
            let source_ends = &source_ends;
            sequence
                .tracks
                .iter()
                .enumerate()
                .flat_map(|(row, track)| {
                    track.clips.iter().map(move |clip| {
                        let name = project
                            .media
                            .get(&clip.media_id)
                            .and_then(|asset| {
                                super::nest_ui::sequence_name(project, asset)
                                    .or_else(|| Path::new(&asset.source_path).file_name()?.to_str())
                            })
                            .unwrap_or("Offline Media");
                        let duration = clip
                            .timeline_duration()
                            .unwrap_or(clip.source_duration)
                            .as_seconds_f64();
                        let fades = project.clip_fades(clip.id);
                        let fade_ratios = [fades.fade_in, fades.fade_out].map(|fade| {
                            if duration > 0.0 {
                                (fade.as_seconds_f64() / duration).clamp(0.0, 1.0) as f32
                            } else {
                                0.0
                            }
                        });
                        TimelineClipItem {
                            fade_ratios,
                            linked: linked.contains(&clip.id),
                            grouped: project.group_of_clip(clip.id).is_some(),
                            disabled: !project.clip_enabled(clip.id),
                            out_of_sync: out_of_sync
                                .get(&clip.id)
                                .map(String::as_str)
                                .unwrap_or_default()
                                .into(),
                            name: name.into(),
                            source_path: project
                                .media
                                .get(&clip.media_id)
                                .map_or("", |asset| asset.source_path.as_str())
                                .into(),
                            start_ratio: (clip.timeline_start.as_seconds_f64() / total_seconds)
                                as f32,
                            width_ratio: (duration / total_seconds) as f32,
                            row: i32::try_from(row).unwrap_or(3),
                            audio: track.kind == TrackKind::Audio,
                            waveform_start_ratio: source_ends
                                .get(&clip.media_id)
                                .map_or(0.0, |end| {
                                    (clip.source_start.as_seconds_f64() / end.max(0.001)) as f32
                                }),
                            waveform_width_ratio: source_ends.get(&clip.media_id).map_or(
                                0.0,
                                |end| {
                                    (clip.source_duration.as_seconds_f64() / end.max(0.001)) as f32
                                },
                            ),
                            waveform: super::toolkit::list(Vec::<f32>::new()),
                            keyframes: super::timeline_keyframes::clip_keyframes(project, clip),
                            selected: selection::is_selected(ui, clip.id),
                            markers: super::toolkit::list(super::clip_markers::clip_marker_flags(
                                project, clip,
                            )),
                        }
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    ui.set_timeline_clips(super::toolkit::list(timeline_items));
    let sequence = project.active_sequence();
    let transition_items = sequence
        .map(|sequence| {
            let total_seconds = sequence
                .duration()
                .map(|duration| duration.as_seconds_f64().max(0.001))
                .unwrap_or(1.0);
            sequence
                .transitions
                .iter()
                .filter_map(|transition| {
                    sequence.tracks.iter().enumerate().find_map(|(row, track)| {
                        track
                            .clips
                            .iter()
                            .find(|clip| clip.id == transition.outgoing_clip)
                            .and_then(|clip| {
                                clip.timeline_end()
                                    .ok()
                                    .map(|boundary| TimelineTransitionItem {
                                        ratio: (boundary.as_seconds_f64() / total_seconds) as f32,
                                        width_ratio: (transition.duration.as_seconds_f64()
                                            / total_seconds)
                                            as f32,
                                        row: i32::try_from(row).unwrap_or(3),
                                        title: super::transition_ui::transition_title(
                                            transition.kind,
                                        )
                                        .into(),
                                    })
                            })
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    ui.set_timeline_transitions(super::toolkit::list(transition_items));
    let tracks = sequence
        .map(|s| {
            s.tracks
                .iter()
                .zip(super::track_layout::placements(&s.tracks))
                .map(|(track, placement)| TrackItem {
                    name: placement.name.into(),
                    title: project.track_name(track.id).unwrap_or("").into(),
                    display_row: i32::try_from(placement.row).unwrap_or(i32::MAX),
                    audio: track.kind == TrackKind::Audio,
                    locked: track.locked,
                    muted: track.muted,
                    visible: track.visible,
                    targeted: targeting::is_targeted(ui, track.id, track.locked),
                    source_patched: ui.source_patches().contains(&Some(track.id)),
                    solo: super::mixer::track_solo(project, track.id),
                    sync_locked: project.is_sync_locked(track.id),
                    level: 0.0,
                    hold: 0.0,
                    height: super::track_heights::height_of(&ui.get_track_heights(), track.id),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    ui.set_tracks(super::toolkit::list(tracks));
    ui.set_video_track_count(
        sequence
            .map(|s| super::track_layout::video_count(&s.tracks))
            .and_then(|count| i32::try_from(count).ok())
            .unwrap_or(0),
    );
    super::mixer::apply_mixer(ui, project);
    ui.set_sequence_name(sequence.map_or("Main sequence", |s| s.name.as_str()).into());
    let timecode = sequence
        .and_then(|sequence| project.sequence_timecode(sequence.id))
        .unwrap_or_default();
    let duration = sequence
        .and_then(|s| s.duration().ok())
        .unwrap_or(RationalTime::ZERO);
    let marker_items = sequence
        .map(|sequence| {
            sequence
                .markers
                .iter()
                .map(|marker| TimelineMarkerItem {
                    comment: project.marker_comment(marker.id).into(),
                    duration: super::preview::timing_text(project.marker_duration(marker.id)),
                    range: super::clip_markers::marker_range(
                        project.marker_duration(marker.id),
                        duration.as_seconds_f64(),
                    ),
                    color: super::marker_colors_ui::marker_rgb(project.marker_color(marker.id)),
                    timecode: display_timecode_in(marker.time, timecode).into(),
                    label: marker.label.clone().into(),
                    ratio: if duration.is_positive() {
                        (marker.time.as_seconds_f64() / duration.as_seconds_f64()) as f32
                    } else {
                        0.0
                    },
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    ui.set_timeline_markers(super::toolkit::list(marker_items));
    ui.set_text_items(super::toolkit::list(super::text_panel::text_items(
        project, timecode, duration,
    )));
    ui.set_transcript_words(super::toolkit::list(
        super::transcript_edit::transcript_items(project, duration),
    ));
    ui.set_selected_marker_index(-1);
    ui.set_clip_markers(super::toolkit::list(
        super::clip_markers::clip_marker_items(project, timecode, duration),
    ));
    ui.set_selected_clip_marker_index(-1);
    ui.set_captions(super::toolkit::list(
        sequence
            .map(|sequence| {
                super::captions_ui::caption_items(project, sequence.id, timecode, duration)
            })
            .unwrap_or_default(),
    ));
    ui.set_caption_lanes(
        sequence
            .map(|sequence| {
                super::captions_ui::other_caption_lanes(project, sequence.id, timecode, duration)
            })
            .unwrap_or_default(),
    );
    ui.set_caption_tracks(sequence.map_or_else(
        || (Vec::new(), 0),
        |sequence| project.caption_track_names(sequence.id),
    ));
    ui.set_caption_track_shown_with(
        sequence.and_then(|sequence| project.caption_track_shown_with(sequence.id)),
    );
    ui.set_caption_track_language(sequence.and_then(|sequence| {
        let tracks = project.caption_tracks(sequence.id);
        tracks.tracks.get(tracks.active)?.language.clone()
    }));
    ui.set_selected_caption(-1);
    ui.set_duration_label(display_timecode_in(duration, timecode).into());
    super::gap_selection::refresh(ui, project);
    update_export_summary(ui, project);
    let labels = (0..6)
        .map(|index| {
            duration
                .checked_mul_i64(index)
                .and_then(|t| t.checked_div_i64(5))
                .map_or_else(
                    |_| "--:--:--:--".to_owned(),
                    |time| display_timecode_in(time, timecode),
                )
                .into()
        })
        .collect::<Vec<super::toolkit::SharedString>>();
    ui.set_ruler_labels(super::toolkit::list(labels));
    ui.set_project_summary(
        format!(
            "{} media · {} · {} · {} · revision {}",
            summary.media_count,
            counted(summary.sequence_count, "sequence"),
            counted(summary.track_count, "track"),
            counted(summary.clip_count, "clip"),
            summary.revision
        )
        .into(),
    );
}

/// `count` and `noun`, plural unless one.
fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

pub(super) fn load_project_into_ui(
    ui: &PrismStudio,
    project_path: Option<PathBuf>,
) -> Result<Option<Project>, prism_persistence::PersistenceError> {
    let Some(project_path) = project_path else {
        return Ok(None);
    };
    let project = prism_persistence::load(&project_path)?;
    apply_project_summary(ui, &project, &project_path);
    ui.set_export_output(
        project_path
            .with_extension("export.mp4")
            .display()
            .to_string()
            .into(),
    );
    Ok(Some(project))
}

pub(super) fn refresh_shortcuts(ui: &PrismStudio) {
    let query = ui.get_shortcut_query().to_lowercase();
    let premiere = ui.get_keyboard_preset() == "Premiere";
    let items = crate::edit_shortcuts::bindings(premiere)
        .into_iter()
        .filter(|binding| {
            query.is_empty()
                || binding.name.to_lowercase().contains(&query)
                || binding.detail.to_lowercase().contains(&query)
                || binding.key.to_lowercase().contains(&query)
        })
        .map(|binding| {
            let mut modifiers = Vec::new();
            if binding.primary {
                modifiers.push("Ctrl/Cmd");
            }
            if binding.shift {
                modifiers.push("Shift");
            }
            modifiers.push(binding.key);
            ShortcutItem {
                // A custom change can leave a binding without keys (#642).
                keys: if binding.key.is_empty() {
                    "—".into()
                } else {
                    modifiers.join("+").into()
                },
                name: binding.name.into(),
                detail: binding.detail.into(),
                available: !matches!(binding.target, crate::edit_shortcuts::Target::Missing(_)),
                id: binding.default_keys().id().into(),
                custom: binding.custom,
            }
        })
        .collect::<Vec<_>>();
    ui.set_shortcut_items(super::toolkit::list(items));
}

#[allow(clippy::too_many_lines)]
pub(super) fn bind_editor_callbacks(ui: &PrismStudio, runtime: &Rc<NativeExportRuntime>) {
    let weak_ui = ui.as_weak();
    let weak = ui.as_weak();
    ui.on_shortcuts_changed(move || {
        if let Some(ui) = weak.upgrade() {
            refresh_shortcuts(&ui);
        }
    });
    let weak = ui.as_weak();
    let shortcut_runtime = Rc::clone(runtime);
    ui.on_edit_shortcut(move |key, primary, shift, alt| {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        let premiere = ui.get_keyboard_preset() == "Premiere";
        let Some(target) =
            crate::edit_shortcuts::resolve(key.as_str(), primary, shift, alt, premiere)
        else {
            return false;
        };
        match target {
            crate::edit_shortcuts::Target::Tool(tool) => {
                ui.set_active_tool(tool.into());
            }
            crate::edit_shortcuts::Target::Command(command) => {
                let panel = ui.get_focused_panel();
                let source_focus = panel == "upper" && !ui.get_inspector_open();
                let sequence_focus = matches!(panel.as_str(), "program" | "timeline");
                let command = match command {
                    "playback.play_pause" if source_focus => "source.play_pause",
                    "playback.step_backward" if source_focus => "source.step_backward",
                    "playback.step_forward" if source_focus => "source.step_forward",
                    // I and O mark the sequence when Program or the Timeline has focus.
                    "source.mark_in" if sequence_focus => "sequence.mark_in",
                    "source.mark_out" if sequence_focus => "sequence.mark_out",
                    other => other,
                };
                if let Err(error) = shortcut_runtime.handle(command, &ui) {
                    ui.set_feedback(error.into());
                }
            }
            crate::edit_shortcuts::Target::Missing(detail) => {
                ui.set_feedback(format!("Shortcut reserved · {detail} is not built yet").into());
            }
        }
        true
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_source_seek(move |ratio| {
        if let Some(ui) = weak.upgrade() {
            handler.seek_source(&ui, ratio);
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_view_changed(move || {
        if let Some(ui) = weak.upgrade() {
            handler.update_ruler(&ui);
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_filter_changed(move || {
        if let Some(ui) = weak.upgrade() {
            handler.filter_cards(&ui);
        }
    });
    let weak = ui.as_weak();
    ui.on_palette_filter(move || {
        if let Some(ui) = weak.upgrade() {
            filter_launcher(&ui);
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_palette_run(move |id| {
        if let Some(ui) = weak.upgrade() {
            let eligible = launcher_actions(&ui)
                .iter()
                .any(|item| item.id == id && item.enabled);
            if !eligible {
                ui.set_feedback("This action needs a project or an unlocked clip selection".into());
                return;
            }
            ui.set_palette_open(false);
            if id.starts_with("timeline.")
                || id.starts_with("source.")
                || id.starts_with("playback.")
            {
                ui.set_active_workspace("EDIT".into());
            }
            if let Err(error) = handler.handle(id.as_str(), &ui) {
                ui.set_feedback(error.into());
            }
        }
    });
    ui.on_media_matches(|name, query| name.to_lowercase().contains(&query.to_lowercase()));
    let command_runtime = Rc::clone(runtime);
    ui.on_command_invoked(move |id| {
        if let Some(ui) = weak_ui.upgrade() {
            match command_runtime.handle(id.as_str(), &ui) {
                Err(error) => ui.set_feedback(error.into()),
                Ok(()) if id.starts_with("export.") => {
                    apply_export_status(&ui, command_runtime.controller.borrow().status().as_ref());
                }
                Ok(()) => {}
            }
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_open_recent(move |index| {
        if let Some(ui) = weak.upgrade()
            && let Err(error) = handler.open_recent(&ui, index)
        {
            ui.set_feedback(error.into());
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_media_selected(move |index| {
        if let Some(ui) = weak.upgrade() {
            handler.select_media(&ui, index);
            handler.request_metadata(&ui);
            ui.set_inspector_section("Source".into());
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_clip_selected(move |index| {
        if let Some(ui) = weak.upgrade() {
            selection::select_only(&ui, handler.project.borrow().as_ref(), index);
            handler.select_clip(&ui, index);
            ui.set_inspector_section("Clip".into());
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_clip_select_forward(move |index| {
        if let Some(ui) = weak.upgrade() {
            let count = selection::select_forward(&ui, handler.project.borrow().as_ref(), index);
            handler.select_clip(&ui, index);
            ui.set_feedback(format!("Selected {count} clips from here to the end").into());
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_timeline_marquee(move |left, right, top, bottom, extend| {
        if let Some(ui) = weak.upgrade() {
            let indices = selection::indices_in_box(&ui, (left, right), (top, bottom));
            let count =
                selection::select_indices(&ui, handler.project.borrow().as_ref(), &indices, extend);
            match indices.first().and_then(|index| i32::try_from(*index).ok()) {
                Some(first) => {
                    handler.select_clip(&ui, first);
                    ui.set_inspector_section("Clip".into());
                }
                None if !extend => {
                    ui.set_selected_clip_index(-1);
                    handler.update_inspector(&ui);
                }
                None => {}
            }
            ui.set_feedback(
                match count {
                    0 => "No clips selected".to_owned(),
                    1 => "Selected 1 clip".to_owned(),
                    count => format!("Selected {count} clips"),
                }
                .into(),
            );
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_clip_extend_selected(move |index| {
        if let Some(ui) = weak.upgrade() {
            let added = selection::toggle(&ui, handler.project.borrow().as_ref(), index);
            if added {
                handler.select_clip(&ui, index);
                ui.set_inspector_section("Clip".into());
            }
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_timeline_gap_clicked(move |ratio, row| {
        if let Some(ui) = weak.upgrade() {
            handler.select_gap(&ui, ratio, row);
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_media_dropped(move |index, ratio, row| {
        if let Some(ui) = weak.upgrade()
            && let Err(error) = handler.drop_media(&ui, index, ratio, row)
        {
            ui.set_feedback(error.into());
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_clip_moved_to_row(move |index, delta, rows, lane_px| {
        if let Some(ui) = weak.upgrade() {
            let moved = handler
                .drag_delta(&ui, index, "move", delta, lane_px)
                .and_then(|delta| handler.move_clip_rows(&ui, index, rows, delta));
            if let Err(error) = moved {
                ui.set_feedback(error.into());
            }
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_clip_adjusted(move |index, delta, edge, lane_px| {
        if let Some(ui) = weak.upgrade()
            && let Err(error) = handler.drag_clip(
                &ui,
                index,
                Drag {
                    delta_ratio: delta,
                    edge: edge.as_str(),
                    lane_px,
                },
            )
        {
            ui.set_feedback(error.into());
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_seek(move |ratio| {
        if let Some(ui) = weak.upgrade() {
            handler.seek_ratio(&ui, ratio);
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_scrub(move |ratio| {
        if let Some(ui) = weak.upgrade() {
            handler.scrub_ratio(&ui, ratio);
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_track_action(move |index, action| {
        if let Some(ui) = weak.upgrade()
            && let Err(error) = handler.change_track(&ui, index, action.as_str())
        {
            ui.set_feedback(error.into());
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_mixer_action(move |row, action, value| {
        if let Some(ui) = weak.upgrade()
            && let Err(error) = handler.mixer_action(&ui, row, action.as_str(), value.as_str())
        {
            ui.set_feedback(error.into());
        }
    });
    let weak = ui.as_weak();
    ui.on_effect_search(move |query| {
        if let Some(ui) = weak.upgrade() {
            NativeExportRuntime::search_effects(&ui, query.as_str());
        }
    });
    let weak = ui.as_weak();
    let handler = Rc::clone(runtime);
    ui.on_effect_edit(move |index, setting, value| {
        if let Some(ui) = weak.upgrade()
            && let Err(error) = handler.edit_effect(&ui, index, setting, value.as_str())
        {
            ui.set_feedback(error.into());
        }
    });
    super::plugins_ui::start_scan();
    NativeExportRuntime::search_effects(ui, "");
    refresh_shortcuts(ui);
}

/// Opens the main editor window and runs the native event loop.
///
/// # Errors
///
/// Returns a platform error if a window cannot be created or the native event
/// loop cannot run.
pub fn launch(project_path: Option<PathBuf>) -> Result<(), NativeUiError> {
    let ui = PrismStudio::new()?;
    update_media_runtime_status(&ui);
    let runtime_project_path = project_path.clone();
    let loaded_project = load_project_into_ui(&ui, project_path)?;
    let export_runtime = Rc::new(NativeExportRuntime::new(
        loaded_project,
        runtime_project_path,
    ));
    let gpu = crate::gpu_setting::load(crate::gpu_setting::default_store().as_deref());
    export_runtime.gpu_rendering.set(gpu.playback);
    export_runtime.hardware_decode.set(gpu.hardware_decode);
    super::program_gpu::apply_hardware_decode(gpu.hardware_decode);
    export_runtime
        .audio_scrubbing
        .set(crate::playback_setting::load(
            crate::playback_setting::default_store().as_deref(),
        ));
    ui.set_export_render_on_gpu(gpu.export);
    if export_runtime.project.borrow().is_some() {
        export_runtime.reset_view(&ui);
    }
    export_runtime.refresh_recent(&ui);
    export_runtime.refresh_saved_workspaces(&ui);
    export_runtime.refresh_own_presets(&ui);
    if export_runtime.project.borrow().is_some()
        && let Some(path) = export_runtime.project_path.borrow().as_deref()
    {
        export_runtime.remember_project(&ui, path);
    }
    bind_editor_callbacks(&ui, &export_runtime);
    if crate::crash_reports::default_folder()
        .and_then(|folder| crate::crash_reports::take_unseen(&folder))
        .is_some()
    {
        ui.set_feedback(
            crate::i18n::tr(
                "Prism closed unexpectedly last time. Help › Crash Reports… shows the report",
            )
            .into_owned()
            .into(),
        );
    }
    run_event_loop(ui, export_runtime)
}

/// Runs the egui front end (`docs/decisions/ADR-015-egui.md`).
fn run_event_loop(ui: PrismStudio, runtime: Rc<NativeExportRuntime>) -> Result<(), NativeUiError> {
    super::egui_ui::run(ui, runtime)?;
    Ok(())
}
