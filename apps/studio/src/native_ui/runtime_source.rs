//! The ruler and the Source monitor: its labels, seeking and stepping, and
//! editing or appending the marked source range into the sequence.

use super::*;

impl NativeExportRuntime {
    /// The selected source in the Project panel, if any.
    fn selected_media(&self, ui: &PrismStudio) -> Option<MediaAssetId> {
        let index = usize::try_from(ui.get_selected_media_index()).ok()?;
        self.project
            .borrow()
            .as_ref()
            .and_then(|project| project.media.keys().nth(index).copied())
    }

    /// The file time read for source time `time` of `media_id`: the
    /// Source monitor works in source time, which a rate set in Interpret
    /// Footage stretches (#668).
    pub(super) fn media_file_time(
        &self,
        media_id: MediaAssetId,
        time: RationalTime,
    ) -> RationalTime {
        self.project
            .borrow()
            .as_ref()
            .and_then(|project| project.file_time(media_id, time).ok())
            .unwrap_or(time)
    }

    /// The selected source's source time at file time `time` (#668).
    pub(super) fn selected_source_time_of_file(
        &self,
        ui: &PrismStudio,
        time: RationalTime,
    ) -> RationalTime {
        self.selected_media(ui)
            .and_then(|media_id| {
                self.project
                    .borrow()
                    .as_ref()
                    .and_then(|project| project.source_time_of_file(media_id, time).ok())
            })
            .unwrap_or(time)
    }

    /// The rate the selected source's file is stepped through when it
    /// plays at normal speed: the Interpret Footage ratio (#668).
    pub(super) fn selected_file_speed(&self, ui: &PrismStudio) -> RationalTime {
        let speed = prism_project::NORMAL_SPEED;
        self.selected_media(ui)
            .and_then(|media_id| {
                self.project
                    .borrow()
                    .as_ref()
                    .map(|project| project.file_speed(media_id, speed))
            })
            .unwrap_or(speed)
    }

    /// The selected source and the rate it is read at, for
    /// [`Self::follow_source_rate`] after the project changes.
    pub(super) fn selected_source_rate(
        &self,
        ui: &PrismStudio,
    ) -> Option<(MediaAssetId, Option<prism_project::MediaFrameRate>)> {
        let media_id = self.selected_media(ui)?;
        let rate = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.media_frame_rate(media_id));
        Some((media_id, rate))
    }

    /// Keeps the Source monitor on the same file frames when an edit, undo
    /// or redo changed the selected source's rate from `before`.
    pub(super) fn follow_source_rate(
        &self,
        ui: &PrismStudio,
        before: Option<(MediaAssetId, Option<prism_project::MediaFrameRate>)>,
    ) {
        if let Some((media_id, rate)) = before
            && self.selected_source_rate(ui) != Some((media_id, rate))
        {
            self.rebase_source_monitor(ui, media_id, rate);
        }
    }

    /// After `media_id`'s rate changed from `before`, keeps the Source
    /// monitor on the same file frames: its position, marks and length are
    /// moved to the new source time, as clips are (#668).
    fn rebase_source_monitor(
        &self,
        ui: &PrismStudio,
        media_id: MediaAssetId,
        before: Option<prism_project::MediaFrameRate>,
    ) {
        if self.selected_media(ui) != Some(media_id) {
            return;
        }
        let rebase = |time: RationalTime| {
            let file = before.map_or(Ok(time), |rate| rate.file_time(time));
            file.map_or(time, |file| self.selected_source_time_of_file(ui, file))
        };
        self.source_in.set(rebase(self.source_in.get()));
        self.source_out.set(rebase(self.source_out.get()));
        self.source_duration.set(rebase(self.source_duration.get()));
        self.seek_source_time(ui, rebase(self.source_position.get()));
    }

    /// The selected source's file time at source time `time` (#668).
    pub(super) fn selected_file_time(&self, ui: &PrismStudio, time: RationalTime) -> RationalTime {
        self.selected_media(ui)
            .map_or(time, |media_id| self.media_file_time(media_id, time))
    }

    pub(super) fn update_ganged_source(
        &self,
        ui: &PrismStudio,
        target: &super::preview::ProgramPreviewTarget,
    ) {
        let target_path = target.path.to_string_lossy().into_owned();
        // The target reads file time; the monitor shows source time (#668).
        let (position, duration) = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| {
                let asset = project.media.values().find(|asset| {
                    asset.source_path == target_path
                        || asset.proxy_path.as_deref() == Some(target_path.as_str())
                })?;
                let position = project
                    .source_time_of_file(asset.id, target.source_time)
                    .unwrap_or(target.source_time);
                Some((position, media_stream_summary(project, asset.id).2))
            })
            .unwrap_or((target.source_time, None));
        self.source_position.set(position);
        if let Some(duration) = duration {
            self.source_duration.set(duration);
            ui.set_source_duration_label(self.display_timecode(duration).into());
            #[allow(clippy::cast_possible_truncation)]
            let ratio = if duration.is_positive() {
                (position.as_seconds_f64() / duration.as_seconds_f64()) as f32
            } else {
                0.0
            };
            ui.set_source_ratio(ratio.clamp(0.0, 1.0));
            ui.set_source_in_ratio(0.0);
            ui.set_source_out_ratio(1.0);
            ui.set_source_range_label("—".into());
        }
        ui.set_source_timecode(self.display_timecode(position).into());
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
                    self.media_file_time(asset.id, time),
                    ui.get_source_playback_resolution(),
                );
            }
        }
    }

    /// Insert or Overwrite of the source range, placed by the three- and
    /// four-point rules (#694).
    pub(super) fn edit_source(&self, ui: &PrismStudio, mode: SourceEditMode) -> Result<(), String> {
        if !ui.get_source_ready() {
            return Err("Select an available source and mark its range first".into());
        }
        let duration = self
            .source_out
            .get()
            .checked_sub(self.source_in.get())
            .map_err(|e| e.to_string())?;
        let placement = super::three_point::placement(
            self.playhead.get(),
            (self.sequence_in.get(), self.sequence_out.get()),
            duration,
            self.source_out_marked.get(),
        )?;
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let asset = project
                .media
                .values()
                .nth(usize::try_from(ui.get_selected_media_index()).map_err(|e| e.to_string())?)
                .ok_or("Select a source first")?;
            // Placed at its timeline length; Fit to Fill then retimes it.
            let mut commands = source_edit_commands(
                project,
                asset.id,
                self.source_in.get(),
                placement.length,
                placement.position,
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
            )?;
            if placement.fits() {
                let edit = commands.last().ok_or("No edit to fit")?;
                let fit = super::three_point::fit_commands(edit, placement, self.source_in.get())?;
                commands.extend(fit);
            }
            commands
        };
        let label = match (placement.fits(), mode.overwrite) {
            (true, _) => "Fit to Fill",
            (false, true) => "Overwrite source range",
            (false, false) => "Insert source range",
        };
        self.commit_commands(ui, commands, label)?;
        ui.set_selected_clip_index(-1);
        self.update_inspector(ui);
        self.seek_time(
            ui,
            placement
                .position
                .checked_add(placement.length)
                .map_err(|e| e.to_string())?,
        );
        if placement.fits() {
            ui.set_feedback(
                format!(
                    "Fit to Fill at {}",
                    super::three_point::percent(placement.speed()?)
                )
                .into(),
            );
        } else if self.sequence_in.get().is_some() || self.sequence_out.get().is_some() {
            ui.set_feedback(format!("{label} at the sequence marks").into());
        }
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
