// Runtime timeline and polling methods.
use super::*;

impl NativeExportRuntime {
    pub(super) fn update_companion_selection(ui: &PrismStudio, project: Option<&Project>) {
        ui.set_selected_companion_index(
            project
                .and_then(|project| {
                    aligned_av_companion_index(project, ui.get_selected_clip_index())
                })
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or(-1),
        );
    }

    pub(super) fn update_inspector(&self, ui: &PrismStudio) {
        self.update_title_inspector(ui);
        let project = self.project.borrow();
        Self::update_companion_selection(ui, project.as_ref());
        let pair = project
            .as_ref()
            .ok_or_else(|| "Select a timeline clip".to_owned())
            .and_then(|project| {
                aligned_av_commands(
                    project,
                    ui.get_selected_clip_index(),
                    "timeline.delete_av",
                    self.playhead.get(),
                )
            });
        ui.set_can_edit_av(pair.is_ok());
        ui.set_aligned_av_detail(
            match pair {
                Ok(_) => {
                    "Matching source and timing · both clips will be edited together".to_owned()
                }
                Err(reason) => reason,
            }
            .into(),
        );
        let selected = project.as_ref().and_then(|p| {
            let sequence = p.sequences.values().next()?;
            let (row, track, clip) = sequence
                .tracks
                .iter()
                .enumerate()
                .flat_map(|(row, track)| track.clips.iter().map(move |clip| (row, track, clip)))
                .nth(usize::try_from(ui.get_selected_clip_index()).ok()?)?;
            Some((p, sequence, row, track, clip))
        });
        if let Some((project, sequence, row, track, clip)) = selected {
            let path = project
                .media
                .get(&clip.media_id)
                .map_or("Offline media", |m| m.source_path.as_str());
            ui.set_inspector_name(
                Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path)
                    .into(),
            );
            ui.set_inspector_path(path.into());
            ui.set_inspector_track(
                format!(
                    "{}{}",
                    if track.kind == TrackKind::Audio {
                        "A"
                    } else {
                        "V"
                    },
                    row + 1
                )
                .into(),
            );
            ui.set_inspector_locked(track.locked);
            ui.set_selected_is_audio(track.kind == TrackKind::Audio);
            let waveform = self
                .waveforms
                .borrow()
                .get(path)
                .cloned()
                .unwrap_or_default();
            ui.set_selected_waveform(super::toolkit::list(waveform));
            ui.set_selected_track_index(i32::try_from(row).unwrap_or(-1));
            ui.set_clip_start(timing_text(clip.timeline_start));
            ui.set_paired_start(timing_text(clip.timeline_start));
            ui.set_paired_source_in(timing_text(clip.source_start));
            ui.set_paired_duration(timing_text(clip.source_duration));
            ui.set_clip_source_in(timing_text(clip.source_start));
            ui.set_clip_duration(timing_text(clip.source_duration));
            ui.set_clip_speed(super::clip_speed::speed_summary(clip).into());
            set_transform_fields(ui, clip.transform);
            super::colour_ui::show_effects(
                ui,
                (track.kind == TrackKind::Video).then_some((project, clip.id)),
            );
            if track.kind == TrackKind::Audio {
                Self::show_audio_clip(ui, project, clip.id);
            }
            Self::update_keyframe_property(ui, track.kind);
            let next = track
                .clips
                .iter()
                .position(|item| item.id == clip.id)
                .and_then(|index| track.clips.get(index + 1));
            ui.set_selected_has_next(track.kind == TrackKind::Video && next.is_some());
            ui.set_selected_has_transition(next.is_some_and(|next| {
                sequence.transitions.iter().any(|transition| {
                    transition.outgoing_clip == clip.id && transition.incoming_clip == next.id
                })
            }));
        } else {
            Self::clear_clip_inspector(ui);
        }
    }

    /// An audio clip's fades and audio effects.
    fn show_audio_clip(ui: &PrismStudio, project: &prism_project::Project, clip_id: ClipId) {
        Self::show_clip_fades(ui, project, clip_id);
        ui.set_clip_effects(super::toolkit::list(super::audio_effects_ui::effect_items(
            project.clip_audio_effects(clip_id),
        )));
    }

    fn clear_clip_inspector(ui: &PrismStudio) {
        super::colour_ui::show_effects(ui, None);
        ui.set_inspector_name("".into());
        ui.set_inspector_path("".into());
        ui.set_inspector_locked(false);
        ui.set_selected_is_audio(false);
        ui.set_selected_waveform(super::toolkit::list(Vec::<f32>::new()));
        ui.set_selected_track_index(-1);
        ui.set_selected_has_next(false);
        ui.set_selected_has_transition(false);
        set_transform_fields(ui, ClipTransform::default());
    }

    fn update_keyframe_property(ui: &PrismStudio, track_kind: TrackKind) {
        if let Some(AnimatedProperty::Effect { effect, setting }) =
            effect_property(&ui.get_keyframe_property())
        {
            // An effect setting the newly selected clip lacks falls back.
            let exists = ui
                .get_clip_effects()
                .row_data(usize::from(effect))
                .is_some_and(|item| item.params.row_count() > usize::from(setting));
            if !exists {
                let fallback = if track_kind == TrackKind::Audio {
                    "audioGain"
                } else {
                    "opacity"
                };
                ui.set_keyframe_property(fallback.into());
            }
            return;
        }
        if track_kind == TrackKind::Audio {
            ui.set_keyframe_property("audioGain".into());
        } else if ui.get_keyframe_property() == "audioGain" {
            ui.set_keyframe_property("opacity".into());
        }
    }

    pub(super) fn apply_transform(&self, ui: &PrismStudio, reset: bool) -> Result<(), String> {
        let transform = if reset {
            ClipTransform::default()
        } else {
            transform_fields(ui)?
        };
        if !transform.is_valid() {
            return Err("Transform requires finite nonzero scales, anchor/opacity/crop values from 0 to 1, and opposite crop sums below 1".to_owned());
        }
        // A multiselection takes the transform on every selected video clip.
        if let Some(group) = self.selection_group(ui) {
            let commands = {
                let project = self.project.borrow();
                let project = project.as_ref().ok_or("Open a project first")?;
                super::selection::transform_commands(project, &group, |_| transform)?
            };
            let label = format!("Change {} clip transforms", commands.len());
            return self.commit_commands(ui, commands, &label);
        }
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project
                .sequences
                .values()
                .next()
                .ok_or("No sequence available")?;
            let selected = usize::try_from(ui.get_selected_clip_index())
                .map_err(|_| "Select a video clip first")?;
            let (track, clip) = sequence
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
                .nth(selected)
                .ok_or("Selected clip unavailable")?;
            if track.kind != TrackKind::Video {
                return Err("Visual transforms require a video clip".to_owned());
            }
            Command::SetClipTransform {
                sequence_id: sequence.id,
                track_id: track.id,
                clip_id: clip.id,
                transform,
            }
        };
        self.commit_commands(
            ui,
            vec![command],
            if reset {
                "Reset clip transform"
            } else {
                "Change clip transform"
            },
        )
    }

    pub(super) fn scale_proportionally(&self, ui: &PrismStudio) -> Result<(), String> {
        let scale = parse_transform_value(ui.get_clip_transform_scale_x().as_str(), "Scale")?;
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project
                .sequences
                .values()
                .next()
                .ok_or("Open a sequence first")?;
            let selected = usize::try_from(ui.get_selected_clip_index())
                .map_err(|_| "Select a video clip first")?;
            let original = sequence
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
                .nth(selected)
                .filter(|(track, _)| track.kind == TrackKind::Video)
                .map(|(_, clip)| clip.transform.scale_x)
                .ok_or("Select a video clip first")?;
            let factor = scale / original;
            if !factor.is_finite() || factor == 0.0 {
                return Err("Scale must be finite and nonzero".to_owned());
            }
            let clips = super::selection::group_or_clip(
                project,
                &ui.get_selected_clips(),
                ui.get_selected_clip_index(),
            )?;
            super::selection::transform_commands(project, &clips, |transform| ClipTransform {
                scale_x: transform.scale_x * factor,
                scale_y: transform.scale_y * factor,
                ..transform
            })?
        };
        self.commit_commands(ui, commands, "Scale clips proportionally")
    }

    pub(super) fn reset_transform_section(
        &self,
        ui: &PrismStudio,
        section: &str,
    ) -> Result<(), String> {
        let (label, reset): (&str, fn(ClipTransform) -> ClipTransform) = match section {
            "timeline.reset_motion" => ("Reset Motion", |transform| ClipTransform {
                opacity: transform.opacity,
                crop_left: transform.crop_left,
                crop_top: transform.crop_top,
                crop_right: transform.crop_right,
                crop_bottom: transform.crop_bottom,
                ..ClipTransform::default()
            }),
            "timeline.reset_opacity" => ("Reset Opacity", |transform| ClipTransform {
                opacity: ClipTransform::default().opacity,
                ..transform
            }),
            "timeline.reset_crop" => ("Reset Crop", |transform| ClipTransform {
                crop_left: 0.0,
                crop_top: 0.0,
                crop_right: 0.0,
                crop_bottom: 0.0,
                ..transform
            }),
            _ => return Err("Unknown transform section".to_owned()),
        };
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let clips = super::selection::group_or_clip(
                project,
                &ui.get_selected_clips(),
                ui.get_selected_clip_index(),
            )?;
            super::selection::transform_commands(project, &clips, reset)?
        };
        self.commit_commands(ui, commands, label)
    }

    pub(super) fn edit_keyframe(&self, ui: &PrismStudio, delete: bool) -> Result<(), String> {
        let time = parse_timing(ui.get_keyframe_time().as_str())?;
        let property = match ui.get_keyframe_property().as_str() {
            "positionX" => AnimatedProperty::PositionX,
            "positionY" => AnimatedProperty::PositionY,
            "scaleX" => AnimatedProperty::ScaleX,
            "scaleY" => AnimatedProperty::ScaleY,
            "rotation" => AnimatedProperty::Rotation,
            "opacity" => AnimatedProperty::Opacity,
            "audioGain" => AnimatedProperty::AudioGain,
            other => effect_property(other)
                .ok_or_else(|| "Choose a supported keyframe property".to_owned())?,
        };
        let (sequence_id, track_id, clip_id) = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.sequences.values().next())
                .ok_or("No sequence available")?;
            let selected =
                usize::try_from(ui.get_selected_clip_index()).map_err(|_| "Select a clip first")?;
            let (track, clip) = sequence
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
                .nth(selected)
                .ok_or("Selected clip unavailable")?;
            (sequence.id, track.id, clip.id)
        };
        let command = if delete {
            Command::DeleteClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property,
                time,
            }
        } else {
            let value = parse_transform_value(ui.get_keyframe_value().as_str(), "Keyframe value")?;
            let interpolation = match ui.get_keyframe_interpolation().as_str() {
                "hold" => KeyframeInterpolation::Hold,
                "linear" => KeyframeInterpolation::Linear,
                "easeIn" => KeyframeInterpolation::EaseIn,
                "easeOut" => KeyframeInterpolation::EaseOut,
                "easeInOut" => KeyframeInterpolation::EaseInOut,
                _ => return Err("Choose a supported keyframe interpolation".to_owned()),
            };
            Command::SetClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property,
                time,
                value,
                interpolation,
            }
        };
        self.commit(
            ui,
            command,
            if delete {
                "Delete keyframe"
            } else {
                "Set keyframe"
            },
        )
    }

    pub(super) fn apply_timing(&self, ui: &PrismStudio) -> Result<(), String> {
        let start = parse_timing(ui.get_clip_start().as_str())?;
        let source_start = parse_timing(ui.get_clip_source_in().as_str())?;
        let duration = parse_timing(ui.get_clip_duration().as_str())?;
        if !duration.is_positive() {
            return Err("Duration must be greater than zero".to_owned());
        }
        let commands = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or_else(|| "No project available".to_owned())?;
            let sequence = project
                .sequences
                .values()
                .next()
                .ok_or_else(|| "No sequence available".to_owned())?;
            let (track, clip) = sequence
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
                .nth(
                    usize::try_from(ui.get_selected_clip_index())
                        .map_err(|_| "Select a clip first".to_owned())?,
                )
                .ok_or_else(|| "Selected clip unavailable".to_owned())?;
            let asset = project
                .media
                .get(&clip.media_id)
                .ok_or_else(|| "Media unavailable".to_owned())?;
            let end = source_start
                .checked_add(duration)
                .map_err(|e| e.to_string())?;
            // A still image has no length of its own: it can be any duration.
            let available = super::source_length(Path::new(&asset.source_path))?.unwrap_or(end);
            if end > available {
                return Err("The requested trim exceeds the source duration".to_owned());
            }
            if aligned_av_companion_index(project, ui.get_selected_clip_index()).is_some() {
                aligned_av_range_commands(
                    project,
                    ui.get_selected_clip_index(),
                    start,
                    source_start,
                    duration,
                    available,
                )?
            } else {
                vec![Command::TrimClip {
                    sequence_id: sequence.id,
                    track_id: track.id,
                    clip_id: clip.id,
                    timeline_start: start,
                    source_start,
                    source_duration: duration,
                }]
            }
        };
        self.commit_commands(ui, commands, "Change clip timing")
    }

    pub(super) fn adjust_clip_frame(
        &self,
        ui: &PrismStudio,
        operation: &str,
    ) -> Result<(), String> {
        let frame = self.frame_duration();
        if matches!(operation, "timeline.move_left" | "timeline.move_right") {
            let current = parse_timing(ui.get_clip_start().as_str())?;
            let timeline_start = if operation == "timeline.move_left" {
                current
                    .checked_sub(frame)
                    .map_err(|error| error.to_string())?
            } else {
                current
                    .checked_add(frame)
                    .map_err(|error| error.to_string())?
            };
            if timeline_start.is_negative() {
                return Err("A clip cannot move before sequence start".to_owned());
            }
            let commands = {
                let project = self.project.borrow();
                let project = project
                    .as_ref()
                    .ok_or_else(|| "No project available".to_owned())?;
                move_selected_commands(project, ui.get_selected_clip_index(), timeline_start)?
            };
            return self.commit_commands(ui, commands, "Move clip one frame");
        }

        let original_start = ui.get_clip_start();
        let original_source = ui.get_clip_source_in();
        let original_duration = ui.get_clip_duration();
        let mut start = parse_timing(original_start.as_str())?;
        let mut source = parse_timing(original_source.as_str())?;
        let mut duration = parse_timing(original_duration.as_str())?;
        match operation {
            "timeline.trim_in_left" => {
                start = start
                    .checked_sub(frame)
                    .map_err(|error| error.to_string())?;
                source = source
                    .checked_sub(frame)
                    .map_err(|error| error.to_string())?;
                duration = duration
                    .checked_add(frame)
                    .map_err(|error| error.to_string())?;
                if start.is_negative() || source.is_negative() {
                    return Err("No earlier source frame is available".to_owned());
                }
            }
            "timeline.trim_in_right" => {
                start = start
                    .checked_add(frame)
                    .map_err(|error| error.to_string())?;
                source = source
                    .checked_add(frame)
                    .map_err(|error| error.to_string())?;
                duration = duration
                    .checked_sub(frame)
                    .map_err(|error| error.to_string())?;
            }
            "timeline.trim_out_left" => {
                duration = duration
                    .checked_sub(frame)
                    .map_err(|error| error.to_string())?;
            }
            "timeline.trim_out_right" => {
                duration = duration
                    .checked_add(frame)
                    .map_err(|error| error.to_string())?;
            }
            _ => return Err("Unknown clip adjustment".to_owned()),
        }
        if !duration.is_positive() {
            return Err("A clip must remain at least one frame long".to_owned());
        }
        ui.set_clip_start(timing_text(start));
        ui.set_clip_source_in(timing_text(source));
        ui.set_clip_duration(timing_text(duration));
        if let Err(error) = self.apply_timing(ui) {
            ui.set_clip_start(original_start);
            ui.set_clip_source_in(original_source);
            ui.set_clip_duration(original_duration);
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn precision_edit_frame(
        &self,
        ui: &PrismStudio,
        operation: &str,
    ) -> Result<(), String> {
        let frame = self.frame_duration();
        let delta = if operation.ends_with("_left") {
            RationalTime::ZERO
                .checked_sub(frame)
                .map_err(|error| error.to_string())?
        } else {
            frame
        };
        let kind = if operation.contains("slip") {
            "slip"
        } else if operation.contains("roll_in") {
            "roll_in"
        } else if operation.contains("roll_out") {
            "roll_out"
        } else {
            "slide"
        };
        self.precision_edit_delta(ui, kind, delta)
    }

    pub(super) fn precision_edit_delta(
        &self,
        ui: &PrismStudio,
        operation: &str,
        delta: RationalTime,
    ) -> Result<(), String> {
        let commands = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or_else(|| "Open a project first".to_owned())?;
            let sequence = project
                .sequences
                .values()
                .next()
                .ok_or_else(|| "No sequence available".to_owned())?;
            let selected = usize::try_from(ui.get_selected_clip_index())
                .map_err(|_| "Select a clip first".to_owned())?;
            let (track, clip_index) = sequence
                .tracks
                .iter()
                .flat_map(|track| (0..track.clips.len()).map(move |index| (track, index)))
                .nth(selected)
                .ok_or_else(|| "Selected clip unavailable".to_owned())?;
            let clip = &track.clips[clip_index];
            match operation {
                "slip" => slip_selected_commands(project, ui.get_selected_clip_index(), delta)?,
                "roll_in" => {
                    let previous = clip_index
                        .checked_sub(1)
                        .and_then(|index| track.clips.get(index))
                        .ok_or_else(|| {
                            "Roll In requires an adjacent clip before this clip".to_owned()
                        })?;
                    vec![Command::RollEdit {
                        sequence_id: sequence.id,
                        track_id: track.id,
                        left_clip_id: previous.id,
                        right_clip_id: clip.id,
                        delta,
                    }]
                }
                "roll_out" => {
                    let next = track.clips.get(clip_index + 1).ok_or_else(|| {
                        "Roll Out requires an adjacent clip after this clip".to_owned()
                    })?;
                    vec![Command::RollEdit {
                        sequence_id: sequence.id,
                        track_id: track.id,
                        left_clip_id: clip.id,
                        right_clip_id: next.id,
                        delta,
                    }]
                }
                "slide" => {
                    let previous = clip_index
                        .checked_sub(1)
                        .and_then(|index| track.clips.get(index))
                        .ok_or_else(|| "Slide requires clips on both sides".to_owned())?;
                    let next = track
                        .clips
                        .get(clip_index + 1)
                        .ok_or_else(|| "Slide requires clips on both sides".to_owned())?;
                    vec![Command::SlideEdit {
                        sequence_id: sequence.id,
                        track_id: track.id,
                        previous_clip_id: previous.id,
                        clip_id: clip.id,
                        next_clip_id: next.id,
                        delta,
                    }]
                }
                _ => return Err("Unknown precision edit".to_owned()),
            }
        };
        let label = if operation == "slip" {
            "Slip clip"
        } else if operation.starts_with("roll") {
            "Roll edit"
        } else {
            "Slide clip"
        };
        self.commit_commands(ui, commands, label)
    }

    /// The exact time a drag of `delta_ratio` (a share of the sequence)
    /// moves by: snapped to edits and the playhead when snapping is on,
    /// otherwise to whole frames.
    pub(super) fn drag_delta(
        &self,
        ui: &PrismStudio,
        index: i32,
        edge: &str,
        delta_ratio: f32,
        lane_px: f32,
    ) -> Result<RationalTime, String> {
        let sequence_duration = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.values().next()?.duration().ok())
            .ok_or_else(|| "No sequence available".to_owned())?;
        #[allow(clippy::cast_possible_truncation)]
        let raw = RationalTime::new(
            (sequence_duration.as_seconds_f64() * f64::from(delta_ratio) * 300.0).round() as i64,
            300,
        )
        .map_err(|error| error.to_string())?;
        let delta = if ui.get_snap_enabled() {
            if let Some(snapped) =
                self.snap_to_targets(index, edge, raw, sequence_duration, lane_px)
            {
                snapped
            } else {
                let frame = self.frame_duration();
                #[allow(clippy::cast_possible_truncation)]
                let frames = (sequence_duration.as_seconds_f64() * f64::from(delta_ratio)
                    / frame.as_seconds_f64())
                .round() as i64;
                frame
                    .checked_mul_i64(frames)
                    .map_err(|error| error.to_string())?
            }
        } else {
            raw
        };
        Ok(delta)
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn drag_clip(
        &self,
        ui: &PrismStudio,
        index: i32,
        drag: Drag<'_>,
    ) -> Result<(), String> {
        let Drag {
            delta_ratio,
            edge,
            lane_px,
        } = drag;
        if !delta_ratio.is_finite() {
            return Err("Invalid timeline drag".to_owned());
        }
        ui.set_selected_clip_index(index);
        self.update_inspector(ui);
        // A ripple edge snaps like a plain trim of the same edge.
        let snap_edge = match edge {
            "ripple_in" | "stretch_in" => "in",
            "ripple_out" | "stretch_out" => "out",
            other => other,
        };
        let delta = self.drag_delta(ui, index, snap_edge, delta_ratio, lane_px)?;
        if delta.is_zero() {
            return Ok(());
        }
        if matches!(edge, "stretch_in" | "stretch_out") {
            return self.rate_stretch(ui, index, edge == "stretch_in", delta);
        }
        if matches!(edge, "ripple_in" | "ripple_out") {
            return self.ripple_trim(ui, index, edge == "ripple_out", delta);
        }
        if matches!(edge, "slip" | "slide" | "roll_in" | "roll_out") {
            return self.precision_edit_delta(ui, edge, delta);
        }
        if edge == "move" {
            let current = parse_timing(ui.get_clip_start().as_str())?;
            let target = current
                .checked_add(delta)
                .map_err(|error| error.to_string())?;
            if target.is_negative() {
                return Err("A clip cannot move before sequence start".to_owned());
            }
            let commands = {
                let project = self.project.borrow();
                let project = project
                    .as_ref()
                    .ok_or_else(|| "No project available".to_owned())?;
                let sequence = project
                    .sequences
                    .values()
                    .next()
                    .ok_or_else(|| "No sequence available".to_owned())?;
                let (track, clip) = sequence
                    .tracks
                    .iter()
                    .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
                    .nth(usize::try_from(index).map_err(|_| "Select a clip first".to_owned())?)
                    .ok_or_else(|| "Selected clip unavailable".to_owned())?;
                let (has_video, has_audio, _) = media_stream_summary(project, clip.media_id);
                if let Some(refs) = selection::group(project, &ui.get_selected_clips(), index) {
                    vec![selection::move_group(project, refs, clip.id, target)?]
                } else if has_video && has_audio {
                    aligned_av_commands(project, index, "timeline.move_av", target)?
                } else {
                    vec![Command::MoveClip {
                        sequence_id: sequence.id,
                        track_id: track.id,
                        clip_id: clip.id,
                        timeline_start: target,
                    }]
                }
            };
            return self.commit_commands(ui, commands, "Drag clip");
        }

        let original_start = ui.get_clip_start();
        let original_source = ui.get_clip_source_in();
        let original_duration = ui.get_clip_duration();
        let mut start = parse_timing(original_start.as_str())?;
        let mut source = parse_timing(original_source.as_str())?;
        let mut duration = parse_timing(original_duration.as_str())?;
        // A re-timed clip covers `delta * speed` of source per timeline delta.
        let source_delta = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| {
                project
                    .sequences
                    .values()
                    .next()?
                    .tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .nth(usize::try_from(index).ok()?)
                    .map(|clip| clip.source_span(delta))
            })
            .ok_or_else(|| "Selected clip unavailable".to_owned())?
            .map_err(|error| error.to_string())?;
        match edge {
            "in" => {
                start = start
                    .checked_add(delta)
                    .map_err(|error| error.to_string())?;
                source = source
                    .checked_add(source_delta)
                    .map_err(|error| error.to_string())?;
                duration = duration
                    .checked_sub(source_delta)
                    .map_err(|error| error.to_string())?;
            }
            "out" => {
                duration = duration
                    .checked_add(source_delta)
                    .map_err(|error| error.to_string())?;
            }
            _ => return Err("Unknown timeline drag edge".to_owned()),
        }
        if start.is_negative() || source.is_negative() || !duration.is_positive() {
            return Err("The drag would create an invalid clip range".to_owned());
        }
        ui.set_clip_start(timing_text(start));
        ui.set_clip_source_in(timing_text(source));
        ui.set_clip_duration(timing_text(duration));
        let paired_result = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or_else(|| "No project available".to_owned())?;
            let clip = project
                .sequences
                .values()
                .next()
                .and_then(|sequence| {
                    sequence
                        .tracks
                        .iter()
                        .flat_map(|track| &track.clips)
                        .nth(usize::try_from(index).ok()?)
                })
                .ok_or_else(|| "Selected clip unavailable".to_owned())?;
            let (has_video, has_audio, _) = media_stream_summary(project, clip.media_id);
            if has_video && has_audio {
                let asset = project
                    .media
                    .get(&clip.media_id)
                    .ok_or_else(|| "Media unavailable".to_owned())?;
                let available = FfprobeInspector::new(media_tool("ffprobe"))
                    .inspect(Path::new(&asset.source_path))
                    .map_err(|error| error.to_string())?
                    .duration
                    .ok_or_else(|| "Source duration unavailable".to_owned())?;
                Some(aligned_av_range_commands(
                    project, index, start, source, duration, available,
                )?)
            } else {
                None
            }
        };
        let result = if let Some(commands) = paired_result {
            self.commit_commands(ui, commands, "Drag aligned A/V")
        } else {
            self.apply_timing(ui)
        };
        if let Err(error) = result {
            ui.set_clip_start(original_start);
            ui.set_clip_source_in(original_source);
            ui.set_clip_duration(original_duration);
            return Err(error);
        }
        Ok(())
    }

    /// Snaps a move or edge drag of clip `index` to timeline targets. The
    /// dragged clip and the clips that move with it are not targets.
    fn snap_to_targets(
        &self,
        index: i32,
        edge: &str,
        raw: RationalTime,
        sequence_duration: RationalTime,
        lane_px: f32,
    ) -> Option<RationalTime> {
        let tolerance = snapping::tolerance(sequence_duration, lane_px)?;
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let sequence = project.sequences.values().next()?;
        let clips: Vec<_> = sequence
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .collect();
        let clip = clips.get(usize::try_from(index).ok()?)?;
        let end = clip.timeline_end().ok()?;
        let edges = match edge {
            "move" => vec![clip.timeline_start, end],
            "in" => vec![clip.timeline_start],
            "out" => vec![end],
            _ => return None,
        };
        let mut exclude = std::collections::BTreeSet::from([clip.id]);
        exclude.extend(
            super::link_edits::linked_peers(project, sequence, clip.id)
                .into_iter()
                .map(|(_, peer)| peer.id),
        );
        if let Some(companion) = aligned_av_companion_index(project, index) {
            exclude.extend(clips.get(companion).map(|companion| companion.id));
        }
        snapping::snapped_delta(
            sequence,
            &exclude,
            self.playhead.get(),
            &edges,
            raw,
            tolerance,
        )
    }

    pub(super) fn update_ruler(&self, ui: &PrismStudio) {
        let duration = self
            .project
            .borrow()
            .as_ref()
            .and_then(|p| p.sequences.values().next()?.duration().ok())
            .unwrap_or(RationalTime::ZERO);
        let zoom = f64::from(ui.get_timeline_zoom()).clamp(1.0, 8.0);
        let offset = f64::from(ui.get_timeline_offset()).clamp(0.0, 1.0 - 1.0 / zoom);
        let labels = (0..6)
            .map(|index| {
                self.display_timecode(self.quantize_to_frame(
                    duration.as_seconds_f64() * (offset + f64::from(index) / (5.0 * zoom)),
                ))
                .into()
            })
            .collect::<Vec<super::toolkit::SharedString>>();
        ui.set_ruler_labels(super::toolkit::list(labels));
    }

    pub(super) fn update_source_labels(&self, ui: &PrismStudio) {
        ui.set_source_timecode(self.display_timecode(self.source_position.get()).into());
        ui.set_source_duration_label(self.display_timecode(self.source_duration.get()).into());
        ui.set_source_in_label(self.display_timecode(self.source_in.get()).into());
        ui.set_source_out_label(self.display_timecode(self.source_out.get()).into());
        #[allow(clippy::cast_possible_truncation)]
        let ratio = if self.source_duration.get().is_positive() {
            (self.source_position.get().as_seconds_f64()
                / self.source_duration.get().as_seconds_f64()) as f32
        } else {
            0.0
        };
        ui.set_source_ratio(ratio);
        let duration = self.source_duration.get().as_seconds_f64();
        #[allow(clippy::cast_possible_truncation)]
        let (start, end) = if duration > 0.0 {
            (
                (self.source_in.get().as_seconds_f64() / duration) as f32,
                (self.source_out.get().as_seconds_f64() / duration) as f32,
            )
        } else {
            (0.0, 0.0)
        };
        ui.set_source_in_ratio(start.clamp(0.0, 1.0));
        ui.set_source_out_ratio(end.clamp(0.0, 1.0));
        ui.set_source_range_label(
            self.source_out
                .get()
                .checked_sub(self.source_in.get())
                .map_or_else(|_| "—".into(), display_timecode)
                .into(),
        );
        self.refresh_source_markers(ui);
    }

    pub(super) fn seek_source(&self, ui: &PrismStudio, ratio: f32) {
        if !ratio.is_finite() || !self.source_duration.get().is_positive() {
            return;
        }
        let time = self.quantize_to_frame(
            self.source_duration.get().as_seconds_f64() * f64::from(ratio.clamp(0.0, 1.0)),
        );
        self.seek_source_time(ui, time.min(self.source_last_frame()));
    }

    fn source_last_frame(&self) -> RationalTime {
        self.source_duration
            .get()
            .checked_sub(self.frame_duration())
            .unwrap_or(RationalTime::ZERO)
            .max(RationalTime::ZERO)
    }

    pub(super) fn step_source(&self, ui: &PrismStudio, forward: bool) -> Result<(), String> {
        if !ui.get_source_ready() {
            return Err("Select an available source first".to_owned());
        }
        self.stop_source_playback(ui);
        let position = self.source_position.get();
        let frame = self.frame_duration();
        let next = if forward {
            position.checked_add(frame)
        } else {
            position.checked_sub(frame)
        }
        .map_err(|error| error.to_string())?;
        self.seek_source_time(ui, next.clamp(RationalTime::ZERO, self.source_last_frame()));
        ui.set_focused_panel("upper".into());
        Ok(())
    }

    pub(super) fn seek_source_time(&self, ui: &PrismStudio, time: RationalTime) {
        let asset = self.project.borrow().as_ref().and_then(|project| {
            let asset = project
                .media
                .values()
                .nth(usize::try_from(ui.get_selected_media_index()).ok()?)?
                .clone();
            let (has_video, _, _) = media_stream_summary(project, asset.id);
            Some((asset, has_video))
        });
        if let Some((asset, has_video)) = asset {
            self.source_position.set(time);
            self.update_source_labels(ui);
            if has_video {
                let path = if self.use_proxy.get() && self.proxy_is_available(&asset) {
                    asset.proxy_path.as_deref().unwrap_or(&asset.source_path)
                } else {
                    &asset.source_path
                };
                self.source_preview.request(PathBuf::from(path), time);
            }
        }
    }

    pub(super) fn edit_source(&self, ui: &PrismStudio, mode: SourceEditMode) -> Result<(), String> {
        if !ui.get_source_ready() {
            return Err("Select an available source and mark its range first".into());
        }
        let duration = self
            .source_out
            .get()
            .checked_sub(self.source_in.get())
            .map_err(|e| e.to_string())?;
        let position = self.playhead.get();
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let asset = project
                .media
                .values()
                .nth(usize::try_from(ui.get_selected_media_index()).map_err(|e| e.to_string())?)
                .ok_or("Select a source first")?;
            source_edit_commands(
                project,
                asset.id,
                self.source_in.get(),
                duration,
                position,
                mode,
                &project
                    .sequences
                    .values()
                    .next()
                    .map(|sequence| {
                        targeting::source_targets(
                            sequence,
                            &ui.get_track_targets(),
                            ui.source_patches(),
                        )
                    })
                    .unwrap_or_default(),
            )?
        };
        self.commit_commands(
            ui,
            commands,
            if mode.overwrite {
                "Overwrite source range"
            } else {
                "Insert source range"
            },
        )?;
        ui.set_selected_clip_index(-1);
        self.update_inspector(ui);
        self.seek_time(
            ui,
            position.checked_add(duration).map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    pub(super) fn append_source(&self, ui: &PrismStudio) -> Result<(), String> {
        if !ui.get_source_ready() {
            return Err("Select an available source clip first".to_owned());
        }
        let duration = self
            .source_out
            .get()
            .checked_sub(self.source_in.get())
            .map_err(|e| e.to_string())?;
        if !duration.is_positive() {
            return Err("Mark a positive source range".to_owned());
        }
        let commands = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or_else(|| "Open a project first".to_owned())?;
            let media = project
                .media
                .values()
                .nth(usize::try_from(ui.get_selected_media_index()).map_err(|e| e.to_string())?)
                .ok_or_else(|| "Select source footage".to_owned())?;
            append_source_commands(project, media.id, self.source_in.get(), duration)?
        };
        self.commit_commands(ui, commands, "Append source range")
    }

    #[allow(clippy::collapsible_if, clippy::too_many_lines)]
    pub(super) fn poll(&self, ui: &PrismStudio) {
        self.update_meters(ui);
        self.poll_metadata(ui);
        let cache_result = self
            .cache_eviction
            .borrow()
            .as_ref()
            .and_then(|worker| worker.try_result().ok());
        if let Some(result) = cache_result {
            self.cache_eviction.borrow_mut().take();
            match result.result {
                Ok(report) => ui.set_feedback(
                    format!(
                        "Cache cleanup removed {} artifacts ({})",
                        report.removed_files,
                        format_bytes(report.removed_bytes)
                    )
                    .into(),
                ),
                Err(error) => ui.set_feedback(format!("Cache cleanup failed: {error}").into()),
            }
            self.update_cache_state(ui);
        }
        loop {
            let result = self
                .autosave_scheduler
                .borrow()
                .as_ref()
                .and_then(prism_persistence::AutosaveScheduler::try_result);
            let Some(result) = result else {
                break;
            };
            match result.result {
                Ok(()) => {
                    ui.set_autosave_status(format!("SAVED R{}", result.revision).into());
                    if let Some(path) = self.project_path.borrow().as_deref() {
                        if let Err(error) = prism_persistence::retain_autosaves(
                            path,
                            self.autosave_preferences.get().retained_revisions,
                        ) {
                            ui.set_feedback(format!("Autosave retention failed: {error}").into());
                        }
                    }
                    self.refresh_recovery(ui);
                }
                Err(error) => {
                    ui.set_autosave_status("FAILED".into());
                    ui.set_feedback(format!("Autosave failed: {error}").into());
                }
            }
        }
        self.retry_pending_autosave(ui);
        let proxy_result = self
            .proxy_generation
            .borrow()
            .as_ref()
            .and_then(|generation| {
                generation.receiver.try_recv().ok().map(|result| {
                    (
                        generation.media_id,
                        generation.source_fingerprint.clone(),
                        result,
                    )
                })
            });
        if let Some((media_id, source_fingerprint, result)) = proxy_result {
            self.proxy_generation.borrow_mut().take();
            ui.set_proxy_generating(false);
            match result {
                Ok(path) => {
                    let command = Command::SetMediaProxy {
                        media_id,
                        proxy_path: Some(path.display().to_string()),
                        source_fingerprint: Some(source_fingerprint),
                    };
                    if let Err(error) = self.commit(ui, command, "Generate media proxy") {
                        ui.set_feedback(error.into());
                    } else {
                        self.use_proxy.set(true);
                        ui.set_proxy_active(true);
                        let index = self
                            .project
                            .borrow()
                            .as_ref()
                            .and_then(|project| project.media.keys().position(|id| *id == media_id))
                            .and_then(|index| i32::try_from(index).ok())
                            .unwrap_or(-1);
                        self.select_media(ui, index);
                    }
                }
                Err(error) => ui.set_feedback(error.into()),
            }
        }
        self.poll_source_playback(ui);
        self.poll_reverse(ui);
        self.poll_frame_export(ui);
        self.poll_clip_reverse(ui);
        if self.playing.get() {
            if let Some(started) = self.playback_started.get() {
                let observed = self
                    .mix_playback
                    .borrow()
                    .as_ref()
                    .map(super::mix_playback::MixPlayback::elapsed);
                ui.set_playback_buffering(observed == Some(None));
                let delta = match observed {
                    Some(position) => position,
                    None => RationalTime::new(
                        i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX),
                        1000,
                    )
                    .ok(),
                };
                if let Some(delta) = delta {
                    if let Ok(target) = self.playback_origin.get().checked_add(delta) {
                        self.advance_program_playback(ui, target);
                    }
                } else if started.elapsed() > Duration::from_secs(5) {
                    self.stop_playback(ui);
                    ui.set_feedback("Audio playback clock unavailable · playback stopped".into());
                }
                let stalled = self
                    .mix_playback
                    .borrow()
                    .as_ref()
                    .is_some_and(super::mix_playback::MixPlayback::stalled);
                if self.playing.get() && stalled {
                    self.stop_playback(ui);
                    ui.set_feedback("Audio playback clock stalled · playback stopped".into());
                }
            }
        }
        let mut cache_changed = false;
        loop {
            let cache_result = self
                .media_artifacts
                .borrow()
                .as_ref()
                .and_then(|worker| worker.try_result().ok());
            let Some(cache_result) = cache_result else {
                break;
            };
            cache_changed = true;
            match cache_result.result {
                Ok(_) | Err(CacheError::AlreadyExists(_)) => {}
                Err(error) => {
                    ui.set_feedback(format!("Could not cache media preview: {error}").into());
                }
            }
        }
        if cache_changed {
            self.update_cache_state(ui);
            self.update_media_task_state(ui);
        }
        let mut waveform_changed = false;
        loop {
            match self.waveform_worker.borrow().try_result() {
                Ok(Ok(result)) => {
                    waveform_changed = true;
                    self.waveforms.borrow_mut().insert(
                        result.path.display().to_string(),
                        waveform_bars(&result.points, 96),
                    );
                    self.waveform_completed
                        .set(self.waveform_completed.get().saturating_add(1));
                }
                Ok(Err(error)) => {
                    waveform_changed = true;
                    self.waveform_completed
                        .set(self.waveform_completed.get().saturating_add(1));
                    self.waveform_failed
                        .set(self.waveform_failed.get().saturating_add(1));
                    ui.set_feedback(format!("Could not prepare audio waveform: {error}").into());
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if self.waveform_worker.borrow().pending() > 0 {
                        ui.set_feedback("Audio waveform worker stopped unexpectedly".into());
                    }
                    break;
                }
            }
        }
        if waveform_changed {
            self.update_cache_state(ui);
            self.update_media_task_state(ui);
            self.refresh_timeline_waveforms(ui);
            self.update_inspector(ui);
        }
        if let Some(result) = self.thumbnail_preview.poll_decoded() {
            if let Some(index) = self.thumbnail_current.take() {
                if let Some(card) = self.cards.borrow_mut().get_mut(index) {
                    if let Ok((frame, _, source_fingerprint, cache_hit)) = result {
                        if let Some(worker) = self.media_artifacts.borrow().as_ref()
                            && let Some(asset) = self
                                .project
                                .borrow()
                                .as_ref()
                                .and_then(|project| project.media.values().nth(index))
                        {
                            let entry = MediaCatalogEntry {
                                path: PathBuf::from(&asset.source_path),
                                kind: MediaItemKind::Video,
                                metadata: None,
                                fingerprint: source_fingerprint,
                                offline: false,
                                diagnostic: None,
                            };
                            if !cache_hit
                                && let Err(error) = worker.schedule_thumbnail_variant(
                                    &entry,
                                    &frame,
                                    frame.width,
                                    frame.height,
                                    BROWSER_THUMBNAIL_VARIANT,
                                )
                            {
                                ui.set_feedback(
                                    format!("Could not queue thumbnail cache: {error}").into(),
                                );
                            }
                        }
                        card.frame =
                            super::toolkit::rgba_image(&frame.rgba, frame.width, frame.height);
                        card.has_frame = true;
                        card.status = "".into();
                    } else {
                        card.status = if card.offline {
                            "Source offline"
                        } else {
                            "Preview unavailable"
                        }
                        .into();
                        self.thumbnail_failed
                            .set(self.thumbnail_failed.get().saturating_add(1));
                    }
                }
                self.thumbnail_completed
                    .set(self.thumbnail_completed.get().saturating_add(1));
                self.filter_cards(ui);
                self.next_thumbnail(ui);
            }
        }
        if let Some(frame) = self.program_preview.poll_decoded() {
            match frame {
                Ok((frame, _, _, _)) => {
                    ui.set_program_luma_scope(super::toolkit::list(luma_scope(
                        &frame.rgba,
                        32,
                        65_536,
                    )));
                    ui.set_program_luma_waveform(super::toolkit::list(luma_waveform(
                        &frame.rgba,
                        frame.width,
                        frame.height,
                        64,
                        65_536,
                    )));
                    ui.set_program_vectorscope(super::toolkit::list(vectorscope(
                        &frame.rgba,
                        16,
                        65_536,
                    )));
                    ui.set_program_rgb_parade(super::toolkit::list(rgb_parade(
                        &frame.rgba,
                        frame.width,
                        frame.height,
                        64,
                        65_536,
                    )));
                    ui.set_program_frame(super::toolkit::rgba_image(
                        &frame.rgba,
                        frame.width,
                        frame.height,
                    ));
                    ui.set_has_program_frame(true);
                    ui.set_preview_status("Frame ready".into());
                }
                Err(error) => {
                    self.stop_playback(ui);
                    ui.set_has_program_frame(false);
                    ui.set_program_luma_scope(super::toolkit::list(Vec::<f32>::new()));
                    ui.set_program_luma_waveform(super::toolkit::list(
                        Vec::<LumaScopeColumn>::new(),
                    ));
                    ui.set_program_vectorscope(super::toolkit::list(Vec::<f32>::new()));
                    ui.set_program_rgb_parade(super::toolkit::list(Vec::<LumaScopeColumn>::new()));
                    ui.set_preview_status(
                        "Preview unavailable · check FFmpeg and source media".into(),
                    );
                    ui.set_feedback(error.into());
                }
            }
        }
        if self.playing.get() && self.program_preview.timed_out(Duration::from_secs(5)) {
            self.stop_playback(ui);
            ui.set_preview_status("Video decoder timed out · playback stopped".into());
            ui.set_feedback(
                "Video decoder did not produce a frame within 5 seconds · playback stopped".into(),
            );
        }
        if let Some(frame) = self.source_preview.poll() {
            match frame {
                Ok((frame, duration)) => {
                    let size = frame.size();
                    ui.set_source_preview_size(
                        format!(
                            "{} · {} × {} · {}",
                            if ui.get_proxy_active() {
                                "Proxy preview"
                            } else {
                                "Source preview"
                            },
                            size.width,
                            size.height,
                            self.display_timecode(duration)
                        )
                        .into(),
                    );
                    ui.set_source_frame(frame);
                    ui.set_has_source_frame(true);
                    // During playback the decoder reports frame times, not the length.
                    if self.source_playback.borrow().is_none()
                        && self.source_duration.get() != duration
                    {
                        self.source_duration.set(duration);
                        self.source_out.set(duration);
                    }
                    ui.set_source_ready(duration.is_positive());
                    self.update_source_labels(ui);
                }
                Err(error) => {
                    ui.set_has_source_frame(false);
                    ui.set_source_ready(false);
                    ui.set_source_file_status(
                        if Path::new(ui.get_selected_source_path().as_str()).is_file() {
                            "Source found · preview unavailable"
                        } else {
                            "Source offline · choose Relink source"
                        }
                        .into(),
                    );
                    ui.set_source_detail(
                        "Preview unavailable · check FFmpeg and source media".into(),
                    );
                    ui.set_feedback(error.into());
                }
            }
        }
        let event = self
            .worker
            .borrow()
            .as_ref()
            .and_then(|worker| worker.try_next().ok().flatten());
        let Some(event) = event else {
            return;
        };
        let terminal = matches!(
            event,
            ExportWorkerEvent::Completed
                | ExportWorkerEvent::Cancelled
                | ExportWorkerEvent::Failed(_)
        );
        let mut controller = self.controller.borrow_mut();
        let already_cancelled = matches!(
            (controller.state(), &event),
            (
                Some(prism_export::ExportJobState::Cancelled),
                ExportWorkerEvent::Cancelled
            )
        );
        if !already_cancelled {
            let _ = controller.apply_worker_event(event);
        }
        if terminal {
            *self.worker.borrow_mut() = None;
        }
        apply_export_status(ui, controller.status().as_ref());
    }
}

fn parse_transform_value(value: &str, label: &str) -> Result<f32, String> {
    let parsed = value
        .trim()
        .parse::<f32>()
        .map_err(|_| format!("{label} must be a number"))?;
    if parsed.is_finite() {
        Ok(parsed)
    } else {
        Err(format!("{label} must be finite"))
    }
}

fn set_transform_fields(ui: &PrismStudio, transform: ClipTransform) {
    ui.set_clip_transform_position_x(transform.position_x.to_string().into());
    ui.set_clip_transform_position_y(transform.position_y.to_string().into());
    ui.set_clip_transform_scale_x(transform.scale_x.to_string().into());
    ui.set_clip_transform_scale_y(transform.scale_y.to_string().into());
    ui.set_clip_transform_rotation(transform.rotation_degrees.to_string().into());
    ui.set_clip_transform_anchor_x(transform.anchor_x.to_string().into());
    ui.set_clip_transform_anchor_y(transform.anchor_y.to_string().into());
    ui.set_clip_transform_opacity(transform.opacity.to_string().into());
    ui.set_clip_transform_crop_left(transform.crop_left.to_string().into());
    ui.set_clip_transform_crop_top(transform.crop_top.to_string().into());
    ui.set_clip_transform_crop_right(transform.crop_right.to_string().into());
    ui.set_clip_transform_crop_bottom(transform.crop_bottom.to_string().into());
}

/// The transform typed into the inspector's transform fields.
fn transform_fields(ui: &PrismStudio) -> Result<ClipTransform, String> {
    Ok(ClipTransform {
        position_x: parse_transform_value(
            ui.get_clip_transform_position_x().as_str(),
            "Position X",
        )?,
        position_y: parse_transform_value(
            ui.get_clip_transform_position_y().as_str(),
            "Position Y",
        )?,
        scale_x: parse_transform_value(ui.get_clip_transform_scale_x().as_str(), "Scale X")?,
        scale_y: parse_transform_value(ui.get_clip_transform_scale_y().as_str(), "Scale Y")?,
        rotation_degrees: parse_transform_value(
            ui.get_clip_transform_rotation().as_str(),
            "Rotation",
        )?,
        anchor_x: parse_transform_value(ui.get_clip_transform_anchor_x().as_str(), "Anchor X")?,
        anchor_y: parse_transform_value(ui.get_clip_transform_anchor_y().as_str(), "Anchor Y")?,
        opacity: parse_transform_value(ui.get_clip_transform_opacity().as_str(), "Opacity")?,
        crop_left: parse_transform_value(ui.get_clip_transform_crop_left().as_str(), "Crop left")?,
        crop_top: parse_transform_value(ui.get_clip_transform_crop_top().as_str(), "Crop top")?,
        crop_right: parse_transform_value(
            ui.get_clip_transform_crop_right().as_str(),
            "Crop right",
        )?,
        crop_bottom: parse_transform_value(
            ui.get_clip_transform_crop_bottom().as_str(),
            "Crop bottom",
        )?,
    })
}

/// `effect.E.S`: setting `S` of the effect at stack position `E`.
pub(super) fn effect_property(id: &str) -> Option<AnimatedProperty> {
    let (effect, setting) = id.strip_prefix("effect.")?.split_once('.')?;
    Some(AnimatedProperty::Effect {
        effect: effect.parse().ok()?,
        setting: setting.parse().ok()?,
    })
}
