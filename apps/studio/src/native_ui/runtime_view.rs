//! Saved view preferences, the derived-media cache, and finding and
//! selecting media in the Project panel and on the timeline.

use super::*;
use crate::view_preferences::ProjectPanelLayout;

impl NativeExportRuntime {
    pub(super) fn reset_view(&self, ui: &PrismStudio) {
        self.transcription.borrow_mut().take();
        self.program_title_draft.borrow_mut().take();
        self.active_media_bin.borrow_mut().take();
        self.project_panel.replace(ProjectPanelLayout::default());
        self.stop_playback(ui);
        self.stop_source_playback(ui);
        self.shuttle.set(None);
        self.shuttle_audio.borrow_mut().take();
        self.stop_scrub_audio();
        self.sequence_in.set(None);
        self.sequence_out.set(None);
        self.show_sequence_marks(ui);
        if let Some(generation) = self.proxy_generation.borrow().as_ref() {
            generation.cancelled.store(true, Ordering::Release);
        }
        self.proxy_generation.borrow_mut().take();
        self.proxy_availability.borrow_mut().clear();
        ui.set_proxy_generating(false);
        self.undo.borrow_mut().clear();
        self.redo.borrow_mut().clear();
        self.update_history(ui);
        ui.set_timeline_zoom(1.0);
        ui.set_timeline_offset(0.0);
        ui.set_snap_enabled(true);
        ui.set_show_work_area(true);
        ui.set_show_program_captions(true);
        ui.set_caption_size(prism_export::CaptionSize::Standard as u8);
        ui.set_caption_background(true);
        ui.set_caption_alignment(1);
        self.refresh_recovery(ui);
        self.reset_autosave_scheduler(ui);
        self.cache_eviction.borrow_mut().take();
        self.media_artifacts.borrow_mut().take();
        if let Some(root) = self.cache_root() {
            *self.media_artifacts.borrow_mut() = Some(MediaArtifactWorker::spawn(root, 8));
        }
        self.update_cache_state(ui);
        self.source_duration.set(RationalTime::ZERO);
        self.source_position.set(RationalTime::ZERO);
        self.source_before_gang.set(None);
        ui.set_program_ganged_source(false);
        self.source_in.set(RationalTime::ZERO);
        self.source_out.set(RationalTime::ZERO);
        self.source_out_marked.set(false);
        ui.set_source_ready(false);
        self.update_source_labels(ui);
        // A search from before must not hide the media just opened or imported.
        ui.set_search("".into());
        self.reset_thumbnails(ui);
        self.reset_waveforms(ui);
        ui.set_inspector_name("".into());
        ui.set_inspector_path("".into());
        ui.set_selected_proxy("".into());
        ui.set_proxy_status(PROXY_MISSING.into());
        self.use_proxy.set(false);
        ui.set_proxy_active(false);
        ui.set_inspector_locked(false);
        ui.set_selected_clip_index(-1);
        ui.set_selected_media_index(-1);
        ui.set_selected_media("".into());
        ui.set_selected_source_path("".into());
        ui.set_source_preview_size("".into());
        ui.set_source_file_status("Select source footage to view its details".into());
        ui.set_has_source_frame(false);
        ui.set_source_detail("Select footage in the media browser".into());
        self.source_preview.invalidate();
        ui.set_active_workspace("EDIT".into());
        self.restore_view(ui);
        self.seek_time(ui, RationalTime::ZERO);
    }

    pub(super) fn capture_project_view(&self, ui: &PrismStudio) -> ViewPreferences {
        ViewPreferences {
            project_panel: self.project_panel.borrow().clone(),
            open_sequence: self.open_sequence_key(),
            ..capture_view(ui)
        }
    }

    pub(super) fn apply_project_view(&self, ui: &PrismStudio, view: ViewPreferences) {
        apply_view(ui, &view);
        self.restore_open_sequence(ui, view.open_sequence.as_deref());
        self.project_panel.replace(view.project_panel);
    }

    pub(super) fn save_view(&self, ui: &PrismStudio) -> Result<(), String> {
        let path = self
            .project_path
            .borrow()
            .as_ref()
            .map(|path| path.with_extension("workspace.json"))
            .ok_or_else(|| "Save a project before saving its workspace".to_owned())?;
        self.capture_project_view(ui)
            .save(&path)
            .map_err(|error| error.to_string())?;
        ui.set_workspace_status("Saved for this project".into());
        ui.set_feedback(
            "Workspace saved · this project will reopen with these panels and preferences".into(),
        );
        Ok(())
    }

    pub(super) fn restore_view(&self, ui: &PrismStudio) {
        let path = self
            .project_path
            .borrow()
            .as_ref()
            .map(|path| path.with_extension("workspace.json"));
        let saved = path
            .as_ref()
            .map_or(Ok(None), |path| ViewPreferences::load(path));
        let view = match saved {
            Ok(Some(view)) => {
                ui.set_workspace_status("Restored saved view".into());
                view
            }
            Ok(None) => {
                ui.set_workspace_status("Default view".into());
                ViewPreferences::default()
            }
            Err(error) => {
                ui.set_workspace_status("Default view".into());
                ui.set_feedback(format!("Could not restore the saved workspace: {error}").into());
                ViewPreferences::default()
            }
        };
        self.apply_project_view(ui, view);
        targeting::refresh(ui, self.project.borrow().as_ref());
        self.filter_cards(ui);
        self.update_ruler(ui);
    }

    pub(super) fn cache_root(&self) -> Option<PathBuf> {
        self.project_path
            .borrow()
            .as_ref()
            .map(|path| path.with_extension("prism-cache"))
    }

    pub(super) fn update_cache_state(&self, ui: &PrismStudio) {
        let pending = self
            .cache_eviction
            .borrow()
            .as_ref()
            .is_some_and(|worker| worker.pending_evictions() > 0)
            || self.render_clean.borrow().is_some();
        ui.set_cache_cleaning(pending);
        let Some(root) = self.cache_root() else {
            ui.set_cache_status("UNAVAILABLE".into());
            ui.set_cache_detail("Save the project to enable its derived cache".into());
            return;
        };
        match CacheLayout::new(root).inventory() {
            Ok(inventory) => {
                // Rendered frames are kept in a folder of their own.
                let (frames, frame_bytes) = self
                    .project_render_cache()
                    .map_or((0, 0), |cache| cache.size());
                ui.set_cache_status(if pending { "CLEANING" } else { "READY" }.into());
                ui.set_cache_detail(
                    format!(
                        "{} artifacts · {}",
                        inventory.artifact_count + frames,
                        format_bytes(inventory.total_bytes + frame_bytes)
                    )
                    .into(),
                );
            }
            Err(error) => {
                ui.set_cache_status("FAILED".into());
                ui.set_cache_detail(error.to_string().into());
            }
        }
    }

    pub(super) fn clean_cache(&self, ui: &PrismStudio) -> Result<(), String> {
        if self
            .cache_eviction
            .borrow()
            .as_ref()
            .is_some_and(|worker| worker.pending_evictions() > 0)
        {
            return Err("Cache cleanup is already running".to_owned());
        }
        let root = self
            .cache_root()
            .ok_or_else(|| "Save the project before cleaning its cache".to_owned())?;
        let worker = CacheEvictionWorker::spawn(CacheLayout::new(root), 1);
        worker
            .try_submit(CacheEvictionPolicy {
                max_bytes: Some(0),
                max_age: None,
            })
            .map_err(|error| error.to_string())?;
        *self.cache_eviction.borrow_mut() = Some(worker);
        // Rendered frames live in a folder of their own.
        self.clean_render_files();
        ui.set_cache_cleaning(true);
        ui.set_cache_status("CLEANING".into());
        ui.set_feedback("Cleaning project derived cache in the background…".into());
        Ok(())
    }

    pub(super) fn find_media_in_timeline(&self, ui: &PrismStudio) -> Result<(), String> {
        let target = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let media_id = project
                .media
                .keys()
                .nth(
                    usize::try_from(ui.get_selected_media_index())
                        .map_err(|_| "Select source footage first")?,
                )
                .ok_or("Selected media is no longer available")?;
            let sequence = project.active_sequence().ok_or("No sequence available")?;
            let uses = sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .enumerate()
                .filter(|(_, clip)| clip.media_id == *media_id)
                .map(|(index, clip)| (index, clip.timeline_start))
                .collect::<Vec<_>>();
            uses.iter()
                .find(|(index, _)| {
                    i32::try_from(*index).is_ok_and(|index| index > ui.get_selected_clip_index())
                })
                .or_else(|| uses.first())
                .copied()
                .ok_or("This source is not used in the active sequence")?
        };
        self.stop_playback(ui);
        self.select_clip(
            ui,
            i32::try_from(target.0).map_err(|error| error.to_string())?,
        );
        self.seek_time(ui, target.1);
        ui.set_active_workspace("EDIT".into());
        ui.set_inspector_open(true);
        ui.set_inspector_tab("Properties".into());
        ui.set_inspector_section("Clip".into());
        ui.set_feedback("Located source usage · choose Find again for the next occurrence".into());
        Ok(())
    }

    pub(super) fn select_media(&self, ui: &PrismStudio, index: i32) {
        self.stop_source_playback(ui);
        let project = self.project.borrow();
        let Some(project) = project.as_ref() else {
            return;
        };
        let Ok(media_index) = usize::try_from(index) else {
            return;
        };
        let Some(asset) = project.media.values().nth(media_index) else {
            return;
        };
        self.proxy_availability.borrow_mut().remove(&asset.id);
        ui.set_selected_media_index(index);
        ui.set_selected_media_uses(
            i32::try_from(*media_usage(project).get(&asset.id).unwrap_or(&0)).unwrap_or(i32::MAX),
        );
        ui.set_selected_media(
            Path::new(&asset.source_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&asset.source_path)
                .into(),
        );
        self.source_position.set(RationalTime::ZERO);
        self.source_duration.set(RationalTime::ZERO);
        self.source_in.set(RationalTime::ZERO);
        self.source_out.set(RationalTime::ZERO);
        self.source_out_marked.set(false);
        ui.set_source_ready(false);
        ui.set_source_preview_size("".into());
        ui.set_source_file_status(
            match std::fs::metadata(&asset.source_path) {
                Ok(metadata) if metadata.is_file() => {
                    format!("Source online · {}", format_bytes(metadata.len()))
                }
                _ => "Source offline · locate the original file".to_owned(),
            }
            .into(),
        );
        self.update_source_labels(ui);
        ui.set_has_source_frame(false);
        ui.set_selected_source_path(asset.source_path.clone().into());
        ui.set_source_detail(asset.source_path.clone().into());
        ui.set_selected_proxy(asset.proxy_path.clone().unwrap_or_default().into());
        let status = proxy_status(
            Path::new(&asset.source_path),
            asset.proxy_path.as_deref().map(Path::new),
            asset.proxy_source_fingerprint.as_ref(),
        );
        self.proxy_availability
            .borrow_mut()
            .insert(asset.id, status == PROXY_AVAILABLE);
        ui.set_proxy_status(status.into());
        if status != PROXY_AVAILABLE {
            self.use_proxy.set(false);
            ui.set_proxy_active(false);
        }
        let (has_video, has_audio, source_duration) = media_stream_summary(project, asset.id);
        if !has_video && has_audio {
            self.source_preview.invalidate();
            let duration = source_duration.unwrap_or(RationalTime::ZERO);
            self.source_duration.set(duration);
            self.source_out.set(duration);
            let available = Path::new(&asset.source_path).is_file() && duration.is_positive();
            ui.set_source_ready(available);
            ui.set_source_preview_size(
                format!("Audio source · {}", self.display_timecode(duration)).into(),
            );
            ui.set_source_detail("Audio source · waveform available in timeline".into());
            self.update_source_labels(ui);
            return;
        }
        let preview_path = if self.use_proxy.get() && status == PROXY_AVAILABLE {
            asset.proxy_path.as_deref().unwrap_or(&asset.source_path)
        } else {
            &asset.source_path
        };
        self.source_preview.request(
            PathBuf::from(preview_path),
            RationalTime::ZERO,
            ui.get_source_playback_resolution(),
        );
    }

    pub(super) fn proxy_is_available(&self, asset: &MediaAsset) -> bool {
        if let Some(available) = self.proxy_availability.borrow().get(&asset.id) {
            return *available;
        }
        let available = proxy_status(
            Path::new(&asset.source_path),
            asset.proxy_path.as_deref().map(Path::new),
            asset.proxy_source_fingerprint.as_ref(),
        ) == PROXY_AVAILABLE;
        self.proxy_availability
            .borrow_mut()
            .insert(asset.id, available);
        available
    }
}
