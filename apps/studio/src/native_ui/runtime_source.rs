//! The ruler and the Source monitor: its labels, seeking and stepping, and
//! editing or appending the marked source range into the sequence.

use super::*;

impl NativeExportRuntime {
    pub(super) fn update_ganged_source(
        &self,
        ui: &PrismStudio,
        target: &super::preview::ProgramPreviewTarget,
    ) {
        self.source_position.set(target.source_time);
        let target_path = target.path.to_string_lossy().into_owned();
        let duration = self.project.borrow().as_ref().and_then(|project| {
            project
                .media
                .values()
                .find(|asset| {
                    asset.source_path == target_path
                        || asset.proxy_path.as_deref() == Some(target_path.as_str())
                })
                .and_then(|asset| media_stream_summary(project, asset.id).2)
        });
        if let Some(duration) = duration {
            self.source_duration.set(duration);
            ui.set_source_duration_label(self.display_timecode(duration).into());
            #[allow(clippy::cast_possible_truncation)]
            let ratio = if duration.is_positive() {
                (target.source_time.as_seconds_f64() / duration.as_seconds_f64()) as f32
            } else {
                0.0
            };
            ui.set_source_ratio(ratio.clamp(0.0, 1.0));
            ui.set_source_in_ratio(0.0);
            ui.set_source_out_ratio(1.0);
            ui.set_source_range_label("—".into());
        }
        ui.set_source_timecode(self.display_timecode(target.source_time).into());
        ui.set_source_detail(
            format!(
                "Ganged Source · {}",
                target
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Timeline clip")
            )
            .into(),
        );
        if self.playing.get() {
            if let Ok(canvas) = prism_project::SequenceCanvas::new(1920, 1080) {
                let canvas = ui.get_source_playback_resolution().canvas(canvas);
                self.source_preview.request_playback(
                    target.path.clone(),
                    target.source_time,
                    super::preview::source_frame_rate(self.frame_rate(), target.speed),
                    prism_project::ClipTransform::default(),
                    target.timeline_time,
                    Vec::new(),
                    canvas,
                );
            }
        } else {
            self.source_preview.request(
                target.path.clone(),
                target.source_time,
                ui.get_source_playback_resolution(),
            );
        }
    }

    pub(super) fn update_ruler(&self, ui: &PrismStudio) {
        let duration = self
            .project
            .borrow()
            .as_ref()
            .and_then(|p| p.active_sequence()?.duration().ok())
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

    pub(super) fn source_last_frame(&self) -> RationalTime {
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
                self.source_preview.request(
                    PathBuf::from(path),
                    time,
                    ui.get_source_playback_resolution(),
                );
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
                    .active_sequence()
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
}
