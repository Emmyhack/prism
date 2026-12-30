use super::*;
use crate::view_preferences::ProjectPanelLayout;

pub(super) struct StudioUndo {
    pub(super) project: UndoRecord,
    /// Path change to apply to the workspace when this record is used.
    pub(super) bin_rename: Option<(String, String)>,
}

impl From<UndoRecord> for StudioUndo {
    fn from(project: UndoRecord) -> Self {
        Self {
            project,
            bin_rename: None,
        }
    }
}

pub(super) struct NativeExportRuntime {
    pub(super) project: RefCell<Option<Project>>,
    pub(super) project_path: RefCell<Option<PathBuf>>,
    pub(super) project_panel: RefCell<ProjectPanelLayout>,
    pub(super) active_media_bin: RefCell<Option<String>>,
    /// A Project item to scroll into view once, after Reveal in Project.
    pub(super) reveal_media: std::cell::Cell<Option<i32>>,
    pub(super) media_browser: RefCell<super::media_browser::MediaBrowser>,
    pub(super) controller: RefCell<ExportController>,
    pub(super) worker: RefCell<Option<ExportWorker>>,
    pub(super) queued_export:
        RefCell<Option<(Project, ExportPreset, prism_export::SequenceExportOptions)>>,
    /// The export queue (`docs/QUESTIONS.md`, "Export queue").
    pub(super) export_batch: RefCell<super::export_batch::ExportBatch>,
    pub(super) program_preview: PreviewWorker,
    /// Where your metadata sets are kept, and the sets once read.
    pub(super) metadata_set_store: RefCell<Option<PathBuf>>,
    pub(super) metadata_sets: RefCell<Option<Vec<crate::metadata_sets::MetadataSet>>>,
    /// Where your guide sets are kept, and the sets once read (#712).
    pub(super) guide_set_store: RefCell<Option<PathBuf>>,
    pub(super) guide_sets: RefCell<Option<Vec<crate::guide_sets::GuideSet>>>,
    pub(super) insights: RefCell<super::media_insight_ui::InsightState>,
    pub(super) insight_store: RefCell<Option<PathBuf>>,
    /// The open Trim mode session, if any.
    pub(super) trim: RefCell<Option<super::trim_mode::TrimSession>>,
    pub(super) program_title_draft: RefCell<Option<super::program_titles::ProgramTitleDraft>>,
    pub(super) source_preview: PreviewWorker,
    pub(super) playhead: Cell<RationalTime>,
    pub(super) playing: Cell<bool>,
    pub(super) playback_started: Cell<Option<Instant>>,
    pub(super) playback_origin: Cell<RationalTime>,
    pub(super) mix_playback: RefCell<Option<super::mix_playback::MixPlayback>>,
    pub(super) audio_sources: RefCell<super::mix_playback::SourceTable>,
    pub(super) meter_holds: RefCell<super::mixer::MeterHolds>,
    pub(super) automation: RefCell<super::mixer::Recording>,
    pub(super) input_recording: RefCell<Option<super::mixer::InputRecording>>,
    pub(super) source_position: Cell<RationalTime>,
    pub(super) source_before_gang: Cell<Option<(RationalTime, RationalTime)>>,
    pub(super) source_duration: Cell<RationalTime>,
    pub(super) source_in: Cell<RationalTime>,
    pub(super) source_out: Cell<RationalTime>,
    /// Whether source Out was marked, not just the source end (#694).
    pub(super) source_out_marked: Cell<bool>,
    /// The Source view's selected transcript words, first and last (#718).
    pub(super) source_words: Cell<Option<(usize, usize)>>,
    pub(super) undo: RefCell<Vec<StudioUndo>>,
    pub(super) redo: RefCell<Vec<StudioUndo>>,
    pub(super) thumbnail_preview: PreviewWorker,
    pub(super) thumbnail_queue: RefCell<VecDeque<(usize, PathBuf)>>,
    pub(super) thumbnail_current: Cell<Option<usize>>,
    pub(super) thumbnail_total: Cell<usize>,
    pub(super) thumbnail_completed: Cell<usize>,
    pub(super) thumbnail_failed: Cell<usize>,
    pub(super) waveform_worker: RefCell<WaveformWorker>,
    pub(super) waveform_total: Cell<usize>,
    pub(super) waveform_completed: Cell<usize>,
    pub(super) waveform_failed: Cell<usize>,
    pub(super) waveforms: RefCell<BTreeMap<String, Vec<f32>>>,
    pub(super) media_artifacts: RefCell<Option<MediaArtifactWorker>>,
    pub(super) cards: RefCell<Vec<MediaCard>>,
    pub(super) use_proxy: Cell<bool>,
    pub(super) proxy_generation: RefCell<Option<ProxyGeneration>>,
    pub(super) proxy_availability: RefCell<BTreeMap<MediaAssetId, bool>>,
    pub(super) recovery_candidates: RefCell<Vec<prism_persistence::AutosaveCandidate>>,
    pub(super) autosave_scheduler: RefCell<Option<prism_persistence::AutosaveScheduler>>,
    pub(super) pending_autosave: RefCell<Option<Project>>,
    pub(super) autosave_preferences: Cell<AutosavePreferences>,
    pub(super) cache_eviction: RefCell<Option<CacheEvictionWorker>>,
    /// Timeline clipboard; in memory only, never saved with the project.
    pub(super) clipboard: RefCell<Option<prism_commands::ClipboardPayload>>,
    /// The app-level recent-projects file; `None` in tests unless a test sets
    /// one, so they never touch the user's list.
    pub(super) recent_store: RefCell<Option<PathBuf>>,
    /// Where saved workspaces live (none in tests).
    pub(super) workspace_store: RefCell<Option<PathBuf>>,
    /// Where your own effect presets are remembered; None in tests.
    pub(super) preset_store: RefCell<Option<PathBuf>>,
    /// Spell check's word list, loaded when first used.
    pub(super) speller: RefCell<super::text_tools::WordList>,
    /// Probed source lengths by file path (`None`: a still, or unreadable).
    pub(super) source_lengths: RefCell<BTreeMap<String, Option<RationalTime>>>,
    /// The Metadata panel's file inspections.
    pub(super) metadata: super::metadata::MetadataState,
    /// The Source monitor while it plays.
    pub(super) source_playback: RefCell<Option<super::source_playback::SourcePlayback>>,
    /// Sequence In and Out marks (view state, not saved).
    pub(super) sequence_in: Cell<Option<RationalTime>>,
    pub(super) sequence_out: Cell<Option<RationalTime>>,
    /// A J/L shuttle: backward, or forward at 2× or faster.
    pub(super) shuttle: Cell<Option<shuttle::Shuttle>>,
    /// The running shuttle's sound, whose clock moves the playhead.
    pub(super) shuttle_audio: RefCell<Option<super::mix_playback::MixPlayback>>,
    /// Playback › Audio Scrubbing.
    pub(super) audio_scrubbing: Cell<bool>,
    /// The open scrub session, between scrub moves.
    pub(super) scrub_audio: RefCell<Option<super::scrub_audio::ScrubSound>>,
    /// A frame export rendering in the background.
    pub(super) frame_export: RefCell<Option<super::frame_export::FrameExport>>,
    pub(super) clip_reverse: RefCell<Option<super::clip_reverse::ReverseJob>>,
    pub(super) media_conform: RefCell<Option<super::media_conform::ConformJob>>,
    pub(super) sequence_import: RefCell<Option<super::image_sequence_import::SequenceImportJob>>,
    /// A camera card import or ingest in progress.
    pub(super) card_job: RefCell<Option<super::card_ingest::CardJob>>,
    /// File › Project Manager: its dialog, its choices, a run in progress,
    /// and the last collected project.
    pub(super) manager_open: Cell<bool>,
    pub(super) manager_options: RefCell<Option<super::project_manager::ManagerOptions>>,
    pub(super) manager_job: RefCell<Option<super::project_manager::ManagerJob>>,
    pub(super) manager_last: RefCell<Option<PathBuf>>,
    /// New Multicam Source's dialog, its background sync and the In
    /// points it lines angles up by.
    pub(super) multicam: super::multicam_ui::MulticamState,
    /// View › GPU Rendering.
    pub(super) gpu_rendering: Cell<bool>,
    /// Whether audio tracks show their volume automation as a band across
    /// their timeline lanes (`docs/QUESTIONS.md`, "Track volume lane (#700)").
    pub(super) show_track_volume: Cell<bool>,
    /// Sequence › Render In to Out, while it runs.
    pub(super) render_pass: Cell<Option<super::render_pass::RenderPass>>,
    /// The render bar over the timeline ruler.
    pub(super) render_bar: RefCell<super::render_bar::RenderBar>,
    /// Clean Cache removing rendered frames, in the background.
    pub(super) render_clean: RefCell<Option<super::render_pass::RenderClean>>,
    /// View › Hardware Decoding (`docs/QUESTIONS.md`, "Hardware decoding").
    pub(super) hardware_decode: Cell<bool>,
    /// When something last needed the Program frame's pixels (the scopes),
    /// so GPU playback reads them back.
    pub(super) program_pixels_wanted: Cell<Option<std::time::Instant>>,
    /// The GPU's failure has been reported.
    pub(super) gpu_failure_reported: Cell<bool>,
    pub(super) nest_previews: RefCell<super::nest_preview::NestPreviews>,
    pub(super) stabilise_jobs: RefCell<super::stabilise_ui::StabiliseJobs>,
    /// The scene-cut search running, if any (#568).
    pub(super) scene_cuts: RefCell<Option<super::scene_cuts_ui::SceneCutsJob>>,
    /// Source frame sizes for drawing masks on the Program monitor.
    pub(super) frame_sizes: RefCell<super::program_mask::FrameSizes>,
    /// The mask being tracked, if any.
    pub(super) mask_tracking: RefCell<Option<super::mask_tracking::MaskTracking>>,
    pub(super) transcription: RefCell<Option<super::transcription_ui::TranscriptionJob>>,
    pub(super) loudness_job: RefCell<Option<super::loudness_ui::LoudnessJob>>,
    pub(super) match_job: RefCell<Option<super::sound_ui::match_loudness::MatchJob>>,
    pub(super) hum_job: RefCell<Option<super::sound_ui::find_hum::HumJob>>,
    pub(super) tag_job: RefCell<Option<super::sound_ui::auto_tag::TagJob>>,
    pub(super) speech_model: RefCell<Option<PathBuf>>,
    pub(super) speech_model_store: RefCell<Option<PathBuf>>,
    /// Transcribe's language: a whisper code, or `auto`.
    pub(super) speech_language: RefCell<String>,
    pub(super) speech_language_store: RefCell<Option<PathBuf>>,
    /// Whether Transcribe translates the speech into English.
    pub(super) speech_translate: Cell<bool>,
    /// Whether transcription labels who speaks (#720).
    pub(super) speech_speakers: Cell<bool>,
    /// The Shots panel's pictures (#729).
    pub(super) shot_pictures: RefCell<super::shots::ShotPictures>,
    /// The grade Copy Grade took, for Paste Grade (#729).
    pub(super) copied_grade: RefCell<Option<Vec<prism_project::VideoEffect>>>,
}

impl Drop for NativeExportRuntime {
    fn drop(&mut self) {
        self.waveform_worker.borrow().cancel();
        if let Some(worker) = self.worker.get_mut().as_ref() {
            worker.cancel();
        }
        if let Some(generation) = self.proxy_generation.get_mut().as_ref() {
            generation.cancelled.store(true, Ordering::Release);
        }
        self.mix_playback.get_mut().take();
        self.shuttle_audio.get_mut().take();
        self.scrub_audio.get_mut().take();
    }
}

/// `real()` in the app, `test` in tests, so tests never touch the user's
/// config folder.
fn outside_tests<T>(test: T, real: impl FnOnce() -> T) -> T {
    if cfg!(test) { test } else { real() }
}

/// Transcribe's language from an earlier session.
fn remembered_language() -> String {
    super::transcription_ui::saved_language(
        super::transcription_ui::default_language_store().as_deref(),
    )
}

/// Whether Translate to English was on in an earlier session.
/// Whether Identify Speakers was left on (the default) in an earlier
/// session.
fn remembered_speakers() -> bool {
    super::transcription_ui::saved_speakers(
        super::transcription_ui::default_language_store().as_deref(),
    )
}

fn remembered_translation() -> bool {
    super::transcription_ui::saved_translation(
        super::transcription_ui::default_language_store().as_deref(),
    )
}

impl NativeExportRuntime {
    #[allow(clippy::too_many_lines)]
    pub(super) fn new(project: Option<Project>, project_path: Option<PathBuf>) -> Self {
        Self {
            project: RefCell::new(project),
            project_path: RefCell::new(project_path),
            project_panel: RefCell::new(ProjectPanelLayout::default()),
            active_media_bin: RefCell::new(None),
            reveal_media: std::cell::Cell::new(None),
            media_browser: RefCell::new(super::media_browser::MediaBrowser::new()),
            controller: RefCell::new(ExportController::new()),
            worker: RefCell::new(None),
            queued_export: RefCell::new(None),
            export_batch: RefCell::default(),
            program_preview: PreviewWorker::new(),
            trim: RefCell::new(None),
            program_title_draft: RefCell::new(None),
            source_preview: PreviewWorker::new(),
            playhead: Cell::new(RationalTime::ZERO),
            playing: Cell::new(false),
            playback_started: Cell::new(None),
            playback_origin: Cell::new(RationalTime::ZERO),
            mix_playback: RefCell::new(None),
            audio_sources: RefCell::new(super::mix_playback::SourceTable::default()),
            meter_holds: RefCell::new(super::mixer::MeterHolds::default()),
            automation: RefCell::new(super::mixer::Recording::default()),
            input_recording: RefCell::new(None),
            source_position: Cell::new(RationalTime::ZERO),
            source_before_gang: Cell::new(None),
            source_duration: Cell::new(RationalTime::ZERO),
            source_in: Cell::new(RationalTime::ZERO),
            source_out: Cell::new(RationalTime::ZERO),
            source_out_marked: Cell::new(false),
            source_words: Cell::new(None),
            undo: RefCell::new(Vec::new()),
            redo: RefCell::new(Vec::new()),
            thumbnail_preview: PreviewWorker::with_thumbnails(true),
            thumbnail_queue: RefCell::new(VecDeque::new()),
            thumbnail_current: Cell::new(None),
            thumbnail_total: Cell::new(0),
            thumbnail_completed: Cell::new(0),
            thumbnail_failed: Cell::new(0),
            waveform_worker: RefCell::new(WaveformWorker::spawn(media_tool("ffmpeg"), 64)),
            waveform_total: Cell::new(0),
            waveform_completed: Cell::new(0),
            waveform_failed: Cell::new(0),
            waveforms: RefCell::new(BTreeMap::new()),
            media_artifacts: RefCell::new(None),
            cards: RefCell::new(Vec::new()),
            use_proxy: Cell::new(false),
            proxy_generation: RefCell::new(None),
            proxy_availability: RefCell::new(BTreeMap::new()),
            recovery_candidates: RefCell::new(Vec::new()),
            autosave_scheduler: RefCell::new(None),
            pending_autosave: RefCell::new(None),
            autosave_preferences: Cell::new(AutosavePreferences::default()),
            cache_eviction: RefCell::new(None),
            clipboard: RefCell::new(None),
            recent_store: RefCell::new(outside_tests(None, || {
                crate::recent_projects::default_store()
            })),
            workspace_store: RefCell::new(outside_tests(None, || {
                crate::saved_workspaces::default_store()
            })),
            preset_store: RefCell::new(outside_tests(None, || {
                crate::saved_presets::default_store()
            })),
            metadata_set_store: RefCell::new(outside_tests(None, || {
                crate::metadata_sets::default_store()
            })),
            metadata_sets: RefCell::new(None),
            guide_set_store: RefCell::new(outside_tests(None, crate::guide_sets::default_store)),
            guide_sets: RefCell::new(None),
            insights: RefCell::default(),
            insight_store: RefCell::new(outside_tests(None, crate::media_insights::default_store)),
            speller: RefCell::default(),
            source_lengths: RefCell::new(BTreeMap::new()),
            metadata: super::metadata::MetadataState::default(),
            source_playback: RefCell::new(None),
            sequence_in: Cell::new(None),
            sequence_out: Cell::new(None),
            shuttle: Cell::new(None),
            shuttle_audio: RefCell::new(None),
            audio_scrubbing: Cell::new(true),
            scrub_audio: RefCell::new(None),
            frame_export: RefCell::new(None),
            clip_reverse: RefCell::new(None),
            media_conform: RefCell::new(None),
            sequence_import: RefCell::new(None),
            card_job: RefCell::new(None),
            manager_open: Cell::new(false),
            manager_options: RefCell::new(None),
            manager_job: RefCell::new(None),
            manager_last: RefCell::new(None),
            multicam: super::multicam_ui::MulticamState::default(),
            gpu_rendering: Cell::new(true),
            show_track_volume: Cell::new(false),
            render_pass: Cell::new(None),
            render_bar: RefCell::default(),
            render_clean: RefCell::new(None),
            hardware_decode: Cell::new(false),
            program_pixels_wanted: Cell::new(None),
            gpu_failure_reported: Cell::new(false),
            nest_previews: RefCell::default(),
            stabilise_jobs: RefCell::default(),
            scene_cuts: RefCell::new(None),
            frame_sizes: RefCell::default(),
            mask_tracking: RefCell::default(),
            transcription: RefCell::new(None),
            loudness_job: RefCell::new(None),
            match_job: RefCell::new(None),
            hum_job: RefCell::new(None),
            tag_job: RefCell::new(None),
            speech_model: RefCell::new(outside_tests(None, || {
                super::transcription_ui::saved_model(
                    super::transcription_ui::default_model_store().as_deref(),
                )
            })),
            speech_model_store: RefCell::new(outside_tests(None, || {
                super::transcription_ui::default_model_store()
            })),
            speech_language: RefCell::new(outside_tests("auto".to_owned(), remembered_language)),
            speech_language_store: RefCell::new(outside_tests(None, || {
                super::transcription_ui::default_language_store()
            })),
            speech_translate: Cell::new(outside_tests(false, remembered_translation)),
            speech_speakers: Cell::new(outside_tests(true, remembered_speakers)),
            shot_pictures: RefCell::default(),
            copied_grade: RefCell::new(None),
        }
    }

    pub(super) fn frame_duration(&self) -> RationalTime {
        self.project
            .borrow()
            .as_ref()
            .and_then(|project| {
                let sequence_id = *project.active_sequence_key()?;
                project.sequence_frame_duration(sequence_id)
            })
            .unwrap_or_else(|| RationalTime::new(1, 30).unwrap_or(RationalTime::from_integer(1)))
    }

    pub(super) fn frame_rate(&self) -> RationalTime {
        self.project
            .borrow()
            .as_ref()
            .and_then(|project| {
                let sequence_id = *project.active_sequence_key()?;
                project.sequence_frame_rate(sequence_id)
            })
            .unwrap_or(RationalTime::from_integer(30))
    }

    pub(super) fn quantize_to_frame(&self, seconds: f64) -> RationalTime {
        let frame = self.frame_duration();
        #[allow(clippy::cast_possible_truncation)]
        let count = (seconds.max(0.0) / frame.as_seconds_f64()).floor() as i64;
        frame.checked_mul_i64(count).unwrap_or(RationalTime::ZERO)
    }

    /// The start of the frame `time` falls in, exactly.
    pub(super) fn frame_floor(&self, time: RationalTime) -> RationalTime {
        floor_to_frame(time, self.frame_duration())
    }

    /// `time` in the active sequence's timecode: drop-frame when it is set
    /// so (`docs/QUESTIONS.md`, "Drop-frame timecode").
    pub(super) fn display_timecode(&self, time: RationalTime) -> String {
        super::display_timecode_in(time, self.timecode())
    }

    /// How the active sequence numbers its frames.
    pub(super) fn timecode(&self) -> prism_timeline::Timecode {
        self.project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequence_timecode(*project.active_sequence_key()?))
            .unwrap_or_default()
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn handle(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        super::one_side::sync(ui);
        match command {
            "view.markers" => {
                ui.set_active_workspace("EDIT".into());
                ui.set_browser_tab("Markers".into());
                Ok(())
            }
            // History and Progress are tabs of the Project group; the rest share
            // the Source monitor's group.
            "view.history" | "view.jobs" | "view.events" | "view.sequence_index" => {
                ui.set_active_workspace("EDIT".into());
                ui.set_browser_tab(
                    if command == "view.history" {
                        "History"
                    } else if command == "view.events" {
                        "Events"
                    } else if command == "view.sequence_index" {
                        "Sequence Index"
                    } else {
                        "Jobs"
                    }
                    .into(),
                );
                Ok(())
            }
            "project.new_adjustment_layer" => self.new_adjustment_layer(ui),
            "project.export_timeline" => self.export_timeline(ui),
            "project.import_timeline" => self.import_timeline(ui),
            "view.matte" => {
                ui.set_show_matte(!ui.get_show_matte());
                self.seek_time(ui, self.playhead.get());
                Ok(())
            }
            "view.properties" | "view.source" | "view.scopes" | "view.shortcuts" => {
                ui.set_active_workspace("EDIT".into());
                ui.set_inspector_open(true);
                ui.set_inspector_tab(
                    match command {
                        "view.scopes" => "Scopes",
                        "view.shortcuts" => "Shortcuts",
                        _ => "Properties",
                    }
                    .into(),
                );
                if matches!(command, "view.properties" | "view.source") {
                    ui.set_inspector_section(
                        if command == "view.source" {
                            "Source"
                        } else {
                            "Clip"
                        }
                        .into(),
                    );
                }
                Ok(())
            }
            "view.export" => {
                ui.set_active_workspace("EXPORT".into());
                Ok(())
            }
            "view.save_layout" => self.save_view(ui),
            "view.reset" => {
                self.project_panel.replace(ProjectPanelLayout::default());
                apply_view(ui, &ViewPreferences::default());
                ui.set_workspace_status("Default view · not saved".into());
                self.filter_cards(ui);
                self.update_ruler(ui);
                Ok(())
            }
            "tool.V" | "tool.A" | "tool.C" | "tool.T" | "tool.B" | "tool.Y" | "tool.U"
            | "tool.R" | "tool.H" | "tool.P" | "tool.Z" => {
                ui.set_active_workspace("EDIT".into());
                ui.set_active_tool(command.trim_start_matches("tool.").into());
                Ok(())
            }
            "timeline.rename_marker" => self.rename_marker(ui),
            "project.new" => self.new_project(ui),
            "media.find_timeline" => self.find_media_in_timeline(ui),
            "project.save" => self.save(ui),
            "project.save_as" => self.save_as(ui),
            "edit.undo" | "edit.redo" => self.apply_history(ui, command == "edit.redo"),
            "timeline.apply_timing" => self.apply_timing(ui),
            "timeline.audio_fade_in"
            | "timeline.audio_fade_out"
            | "timeline.remove_audio_fade_in"
            | "timeline.remove_audio_fade_out" => {
                let edit = if command.starts_with("timeline.remove_") {
                    super::mixer::FadeEdit::Remove
                } else {
                    super::mixer::FadeEdit::Apply
                };
                self.change_audio_transition(
                    ui,
                    ui.get_selected_clip_index(),
                    command.ends_with("_out"),
                    edit,
                )
            }
            "timeline.apply_fades" => self.apply_clip_fades(ui),
            "timeline.apply_transform" | "timeline.reset_transform" => {
                self.apply_transform(ui, command == "timeline.reset_transform")
            }
            "timeline.scale_proportionally" => self.scale_proportionally(ui),
            "timeline.reset_motion" | "timeline.reset_opacity" | "timeline.reset_crop" => {
                self.reset_transform_section(ui, command)
            }
            "timeline.set_keyframe" => self.edit_keyframe(ui, false),
            "timeline.delete_keyframe" => self.edit_keyframe(ui, true),
            "timeline.move_left"
            | "timeline.move_right"
            | "timeline.trim_in_left"
            | "timeline.trim_in_right"
            | "timeline.trim_out_left"
            | "timeline.trim_out_right" => self.adjust_clip_frame(ui, command),
            "timeline.slip_left"
            | "timeline.slip_right"
            | "timeline.roll_in_left"
            | "timeline.roll_in_right"
            | "timeline.roll_out_left"
            | "timeline.roll_out_right"
            | "timeline.slide_left"
            | "timeline.slide_right" => self.precision_edit_frame(ui, command),
            "source.append" => self.append_source(ui),
            "source.insert"
            | "source.overwrite"
            | "source.insert_video"
            | "source.overwrite_video"
            | "source.insert_audio"
            | "source.overwrite_audio" => {
                let stream = if command.ends_with("_video") {
                    Some(TrackKind::Video)
                } else if command.ends_with("_audio") {
                    Some(TrackKind::Audio)
                } else {
                    None
                };
                self.edit_source(
                    ui,
                    SourceEditMode {
                        overwrite: command.starts_with("source.overwrite"),
                        stream,
                    },
                )
            }
            "media.assign_proxy" => self.assign_proxy(ui),
            "media.relink_source" => self.relink_source(ui),
            "media.clear_proxy" => self.clear_proxy(ui),
            "media.generate_proxy" => self.generate_proxy(ui),
            "media.regenerate_proxy" => self.regenerate_proxy(ui),
            "media.cancel_proxy" => {
                if let Some(generation) = self.proxy_generation.borrow().as_ref() {
                    generation.cancelled.store(true, Ordering::Release);
                    ui.set_feedback("Cancelling proxy generation…".into());
                }
                Ok(())
            }
            "cache.clean" => self.clean_cache(ui),
            "autosave.toggle" => self.update_autosave_preferences(ui, true),
            "autosave.retention" => self.update_autosave_preferences(ui, false),
            "media.toggle_proxy" => {
                self.use_proxy.set(!self.use_proxy.get());
                ui.set_proxy_active(self.use_proxy.get());
                self.select_media(ui, ui.get_selected_media_index());
                self.seek_time(ui, self.playhead.get());
                Ok(())
            }
            "source.match_program_frame" => {
                let index = self
                    .project
                    .borrow()
                    .as_ref()
                    .and_then(|project| program_clip_index(project, self.playhead.get()))
                    .ok_or("No visible video clip beneath the playhead")?;
                ui.set_selected_clip_index(index);
                self.update_inspector(ui);
                self.match_frame(ui)
            }
            "source.match_frame" => self.match_frame(ui),
            "clip.replace_source" | "clip.replace_source_match" => {
                self.replace_from_source(ui, command == "clip.replace_source_match")
            }
            "clip.replace_dropped" => {
                // Alt/Option-drop of a Project item onto a clip: from its start.
                let media = self.selected_media_id(ui)?;
                self.replace_clip(
                    ui,
                    ui.get_selected_clip_index(),
                    media,
                    super::replace_edit::ReplaceFrom::Start(RationalTime::ZERO),
                )
            }
            "source.reverse_match_frame" => self.reverse_match_frame(ui),
            "source.export_frame" => self.export_source_frame(ui),
            "source.step_backward" | "source.step_forward" => {
                self.step_source(ui, command == "source.step_forward")
            }
            "source.go_in" | "source.go_out" => {
                if !ui.get_source_ready() {
                    return Err("Select an available source first".to_owned());
                }
                let time = if command == "source.go_in" {
                    self.source_in.get()
                } else {
                    // Source Out is stored as the exclusive end of the marked range.
                    self.source_out
                        .get()
                        .checked_sub(self.frame_duration())
                        .unwrap_or(RationalTime::ZERO)
                        .max(self.source_in.get())
                };
                self.stop_source_playback(ui);
                self.seek_source_time(ui, time);
                ui.set_focused_panel("upper".into());
                Ok(())
            }
            "source.clear_marks" => {
                if !ui.get_source_ready() {
                    return Err("Select an available source first".to_owned());
                }
                self.source_in.set(RationalTime::ZERO);
                self.source_out.set(self.source_duration.get());
                self.source_out_marked.set(false);
                if let Ok(media) = self.selected_media_id(ui) {
                    self.multicam.in_points.borrow_mut().remove(&media);
                }
                self.update_source_labels(ui);
                ui.set_feedback("Source range reset to the full clip".into());
                Ok(())
            }
            "source.mark_in" | "source.mark_out" => {
                if !ui.get_source_ready() {
                    return Err("Select an available source first".to_owned());
                }
                let position = self.source_position.get();
                if command == "source.mark_in" {
                    if position >= self.source_out.get() {
                        return Err("In point must be before Out".to_owned());
                    }
                    self.source_in.set(position);
                    if let Ok(media) = self.selected_media_id(ui) {
                        self.multicam.in_points.borrow_mut().insert(media, position);
                    }
                } else {
                    let end = position
                        .checked_add(self.frame_duration())
                        .map_err(|e| e.to_string())?
                        .min(self.source_duration.get());
                    if end <= self.source_in.get() {
                        return Err("Out point must be after In".to_owned());
                    }
                    self.source_out.set(end);
                    self.source_out_marked.set(true);
                }
                self.update_source_labels(ui);
                Ok(())
            }
            "timeline.add_edit" if ui.get_track_targets().is_empty() => {
                self.edit_clip_or_aligned("timeline.split", ui)
            }
            "timeline.add_edit" | "timeline.split_all" => {
                let targets = ui.get_track_targets();
                let commands = {
                    let project = self.project.borrow();
                    let project = project.as_ref().ok_or("Open a project first")?;
                    if command == "timeline.add_edit" {
                        split_crossing_commands(
                            project,
                            self.playhead.get(),
                            Some(targets.as_str()),
                        )?
                    } else {
                        split_all_commands(project, self.playhead.get())?
                    }
                };
                let label = if command == "timeline.add_edit" {
                    "Add edit to targeted tracks"
                } else {
                    "Add edit to all unlocked tracks"
                };
                self.commit_commands(ui, commands, label)?;
                ui.set_selected_clip_index(-1);
                self.update_inspector(ui);
                Ok(())
            }
            "timeline.split_av"
            | "timeline.delete_av"
            | "timeline.ripple_delete_av"
            | "timeline.move_av"
            | "timeline.trim_av" => self.edit_aligned_av(command, ui),
            "timeline.delete" | "timeline.ripple_delete"
                if ui.get_selected_gap_row() >= 0 && ui.get_selected_clip_index() < 0 =>
            {
                self.ripple_delete_gap(ui)
            }
            "timeline.delete" | "timeline.ripple_delete" if self.selection_group(ui).is_some() => {
                self.delete_selection(command, ui)
            }
            "timeline.split" | "timeline.delete" | "timeline.ripple_delete" => {
                self.edit_clip_or_aligned(command, ui)
            }
            "timeline.copy" | "timeline.cut" | "timeline.paste" | "timeline.paste_insert" => {
                self.clipboard_command(command, ui)
            }
            "timeline.add_marker" => self.add_marker_here(ui),
            "timeline.add_sequence_marker" => self.add_marker(ui),
            "clip.add_marker" | "clip.rename_marker" | "clip.delete_marker" => {
                self.clip_marker_command(command, ui)
            }
            "timeline.add_title" => self.add_title(ui),
            "graphics.save_template" => self.save_graphic_template(ui),
            "graphics.open_template" => self.open_graphic_template(ui),
            "graphics.duplicate" => self.duplicate_graphic(ui),
            "graphics.template_name" | "graphics.template_location" => {
                self.add_graphic_template(ui, command)
            }
            command if command.starts_with("shots.") => self.shots_command(command, ui),
            "metadata.read_sidecar" => {
                let done = self.read_selected_sidecar(ui)?;
                ui.set_feedback(done.into());
                Ok(())
            }
            command if command.starts_with("graphics.shape.") => {
                self.add_shape_graphic(ui, &command["graphics.shape.".len()..])
            }
            "timeline.select_title" => {
                self.update_title_inspector(ui);
                Ok(())
            }
            command if command.starts_with("timeline.select_clip.") => {
                let index = command
                    .strip_prefix("timeline.select_clip.")
                    .and_then(|value| value.parse::<i32>().ok())
                    .ok_or_else(|| "Invalid clip index".to_owned())?;
                self.select_clip(ui, index);
                Ok(())
            }
            "timeline.apply_title" => self.apply_title(ui),
            "timeline.delete_title" => self.delete_title(ui),
            "timeline.delete_marker" => self.delete_marker(ui),
            "timeline.duplicate" => self.duplicate_clip(ui),
            "timeline.track_up" => self.change_track(ui, ui.get_selected_track_index(), "raise"),
            "timeline.clip_track_up" | "timeline.clip_track_down" => self.move_clip_rows(
                ui,
                ui.get_selected_clip_index(),
                if command == "timeline.clip_track_up" {
                    -1
                } else {
                    1
                },
                RationalTime::ZERO,
            ),
            "clip.speed_dialog" => self.open_speed_dialog(ui),
            scenes if scenes.starts_with("clip.scene_cuts") => self.scene_cuts_command(scenes, ui),
            hold if hold.starts_with("clip.hold.") => self.frame_hold_command(hold, ui),
            blend if blend.starts_with("clip.blend.") => self.blend_command(blend, ui),
            reverse if reverse.starts_with("clip.reverse") => self.reverse_command(reverse, ui),
            conform if conform.starts_with("media.conform") => self.conform_command(conform, ui),
            interpret if interpret.starts_with("media.interpret") => {
                self.interpret_command(ui, interpret)
            }
            images if images.starts_with("media.import_sequence") => {
                self.sequence_import_command(images, ui)
            }
            card if card.starts_with("media.card_") => self.card_command(card, ui),
            manager if manager.starts_with("project.manager") => {
                self.project_manager_command(manager, ui)
            }
            multicam if multicam.starts_with("multicam.") => self.multicam_command(multicam, ui),
            guides if guides.starts_with("guides.") => self.guide_command(guides, ui),
            "view.track_volume" => {
                self.show_track_volume.set(!self.show_track_volume.get());
                ui.set_feedback(
                    if self.show_track_volume.get() {
                        "Showing track volume"
                    } else {
                        "Hiding track volume"
                    }
                    .into(),
                );
                Ok(())
            }
            "view.gpu_rendering" => {
                self.toggle_gpu_rendering(ui);
                Ok(())
            }
            "view.hardware_decode" => {
                self.toggle_hardware_decode(ui);
                Ok(())
            }
            "caption.toggle_program" => {
                ui.set_show_program_captions(!ui.show_program_captions());
                self.seek_time(ui, self.playhead.get());
                Ok(())
            }
            style if style.starts_with("caption.") && caption_style_command(style).is_some() => {
                let current = self.caption_style(ui);
                let next = caption_style_command(style)
                    .and_then(|change| change(current))
                    .ok_or("Unknown caption style command")?;
                self.set_caption_style(ui, next)
            }
            "caption.transcribe"
            | "caption.speech_model"
            | "caption.translate_english"
            | "caption.identify_speakers"
            | "media.transcribe" => self.transcription_command(command, ui),
            language if language.starts_with("caption.language.") => {
                self.transcription_command(command, ui)
            }
            caption if caption.starts_with("caption.") => self.caption_command(caption, ui),
            effect if effect.starts_with("effect.") => self.effect_command(effect, ui),
            lut if lut.starts_with("colour.lut.") => self.lut_command(lut, ui),
            colour if colour.starts_with("colour.") => self.colour_command(colour, ui),
            sound if sound.starts_with("sound.") => self.sound_command(sound, ui),
            remap if remap.starts_with("remap.") => self.remap_command(remap, ui),
            "sequence.new"
            | "sequence.duplicate"
            | "sequence.rename_open"
            | "sequence.rename"
            | "sequence.delete_open"
            | "sequence.delete" => self.sequence_tab_command(command, ui),
            tab if tab.starts_with("sequence.open.") => self.sequence_tab_command(tab, ui),
            nest if nest.starts_with("sequence.nest.") || nest == "clip.open_nest" => {
                self.nest_command(nest, ui)
            }
            "edit.paste_attributes" => self.open_paste_attributes(ui),
            "edit.paste_attributes_apply" => self.apply_paste_attributes(ui),
            "edit.remove_attributes" => Self::open_remove_attributes(ui),
            "edit.remove_attributes_apply" => self.apply_remove_attributes(ui),
            "clip.link" => self.set_linked(ui, Some(true)),
            "clip.unlink" => self.set_linked(ui, Some(false)),
            "clip.move_into_sync" => self.sync_clip(ui, false),
            "clip.slip_into_sync" => self.sync_clip(ui, true),
            "clip.toggle_link" => self.set_linked(ui, None),
            "clip.group" | "clip.ungroup" => self.clip_group_command(command, ui),
            "clip.enable" => self.toggle_clip_enable(ui),
            "help.crash_reports" => {
                let folder = crate::crash_reports::default_folder()
                    .ok_or("No settings folder for crash reports")?;
                if crate::crash_reports::reports(&folder).is_empty() {
                    return Err("No crash reports: Prism has not crashed".to_owned());
                }
                crate::crash_reports::reveal(&folder).map_err(|error| error.to_string())
            }
            "clip.speed_apply" => self.apply_speed_dialog(ui),
            "sequence.frame_landscape"
            | "sequence.frame_4k"
            | "sequence.frame_vertical"
            | "sequence.frame_square" => self.set_frame_size(ui, command),
            "sequence.drop_frame" => self.toggle_drop_frame(ui),
            "export.refresh" => {
                if let Some(project) = self.project.borrow().as_ref() {
                    update_export_summary(ui, project);
                }
                Ok(())
            }
            "timeline.add_video_track" => self.add_track(ui, TrackKind::Video),
            "timeline.add_audio_track" => self.add_track(ui, TrackKind::Audio),
            "timeline.delete_track" => self.delete_track(ui, ui.get_selected_track_index()),
            "timeline.expand_tracks" => self.step_track_heights(ui, true),
            "timeline.shrink_tracks" => self.step_track_heights(ui, false),
            "timeline.rename_track" => self.open_rename_track(ui, ui.get_selected_track_index()),
            "track.rename" => self.rename_track(ui),
            "sequence.delete_empty_tracks" => self.delete_empty_tracks(ui),
            "timeline.track_down" => self.change_track(ui, ui.get_selected_track_index(), "lower"),
            "timeline.toggle_work_area" => {
                ui.set_show_work_area(!ui.show_work_area());
                Ok(())
            }
            "timeline.toggle_linked_selection" => {
                ui.set_linked_selection(!ui.get_linked_selection());
                ui.set_select_single_clip(false);
                super::one_side::sync(ui);
                Self::update_companion_selection(ui, self.project.borrow().as_ref());
                ui.set_feedback(
                    if ui.get_linked_selection() {
                        "Linked Selection on: linked clips edit together"
                    } else {
                        "Linked Selection off: clips edit on their own"
                    }
                    .into(),
                );
                Ok(())
            }
            "window.dock_all" => super::floating_panels::dock_all(ui),
            "window.reset_panel_groups" => {
                super::panel_groups::reset(ui);
                ui.set_feedback("Every panel is back in its home group".into());
                Ok(())
            }
            "edit.preferences" => {
                ui.set_preferences_open(true);
                Ok(())
            }
            prefs if prefs.starts_with("preferences.") => self.preferences_command(ui, prefs),
            "keyboard.reset" => Self::reset_shortcuts(ui),
            "keyboard.export" => Self::export_shortcuts(ui),
            "keyboard.import" => Self::import_shortcuts(ui),
            "timeline.toggle_snap" => {
                ui.set_snap_enabled(!ui.get_snap_enabled());
                ui.set_feedback(
                    if ui.get_snap_enabled() {
                        "Timeline snapping enabled"
                    } else {
                        "Timeline snapping disabled"
                    }
                    .into(),
                );
                Ok(())
            }
            "program.export_frame" => self.export_frame(ui),
            "playback.forward" => self.shuttle_forward(ui),
            "playback.reverse" => self.shuttle_reverse(ui),
            "playback.stop" => {
                self.stop_shuttle(ui);
                let retain_picture = ui.get_has_program_frame();
                self.stop_playback(ui);
                self.seek_time(ui, self.playhead.get());
                ui.set_has_program_frame(retain_picture);
                Ok(())
            }
            "view.zoom_in" | "view.zoom_out" => {
                let zoom = if command == "view.zoom_in" {
                    ui.get_timeline_zoom() * 2.0
                } else {
                    ui.get_timeline_zoom() / 2.0
                }
                .clamp(1.0, 8.0);
                ui.set_timeline_zoom(zoom);
                ui.set_timeline_offset(ui.get_timeline_offset().min(1.0 - 1.0 / zoom));
                self.update_ruler(ui);
                Ok(())
            }
            "source.play_pause" => self.toggle_source_playback(ui),
            "sequence.mark_in" | "sequence.mark_out" => {
                self.mark_sequence(ui, command == "sequence.mark_out")
            }
            "sequence.clear_marks" => {
                self.clear_sequence_marks(ui);
                Ok(())
            }
            "sequence.render" => self.render_in_to_out(ui),
            "sequence.render_selection" => self.render_selection(ui),
            "sequence.make_subsequence" => self.make_subsequence(ui),
            "sequence.delete_renders" => self.delete_render_files(ui),
            "sequence.lift" | "sequence.extract" => {
                self.lift_or_extract(ui, command == "sequence.extract")
            }
            "playback.play_pause" if self.shuttle.get().is_some() => {
                self.stop_shuttle(ui);
                Ok(())
            }
            "playback.play_pause" => {
                let playing = !self.playing.get();
                self.playing.set(playing);
                ui.set_playing(playing);
                if playing {
                    ui.set_dropped_video_frames(0);
                    self.stop_source_playback(ui);
                    self.start_program_playback(ui);
                } else {
                    let retain_picture = ui.get_has_program_frame();
                    self.stop_playback(ui);
                    self.seek_time(ui, self.playhead.get());
                    ui.set_has_program_frame(retain_picture);
                }
                Ok(())
            }
            command if command.starts_with("playback.resolution.") => {
                let (resolution, _, _) = super::playback_resolution::PlaybackResolution::CHOICES
                    .into_iter()
                    .find(|(_, _, id)| *id == command)
                    .ok_or("Unknown Program playback resolution")?;
                ui.set_playback_resolution(resolution);
                if self.playing.get() {
                    self.program_preview.invalidate();
                    self.seek_time(ui, self.playhead.get());
                }
                Ok(())
            }
            command if command.starts_with("source.playback.resolution.") => {
                let protocol = command.replace("source.playback.", "playback.");
                let (resolution, _, _) = super::playback_resolution::PlaybackResolution::CHOICES
                    .into_iter()
                    .find(|(_, _, id)| *id == protocol)
                    .ok_or("Unknown Source playback resolution")?;
                ui.set_source_playback_resolution(resolution);
                self.seek_source_time(ui, self.source_position.get());
                Ok(())
            }
            "playback.loop" => {
                ui.set_program_loop(!ui.get_program_loop());
                Ok(())
            }
            "playback.gang_source" => {
                let gang = !ui.get_program_ganged_source();
                ui.set_program_ganged_source(gang);
                if gang {
                    self.source_before_gang.set(Some((
                        self.source_position.get(),
                        self.source_duration.get(),
                    )));
                } else if let Some((time, duration)) = self.source_before_gang.take() {
                    self.source_duration.set(duration);
                    self.seek_source_time(ui, time.min(self.source_last_frame()));
                    ui.set_source_detail(ui.get_selected_source_path());
                }
                self.seek_time(ui, self.playhead.get());
                Ok(())
            }
            "timeline.fit" => {
                ui.set_timeline_zoom(1.0);
                ui.set_timeline_offset(0.0);
                self.update_ruler(ui);
                Ok(())
            }
            "playback.start"
            | "playback.end"
            | "playback.previous_edit"
            | "playback.next_edit"
            | "playback.previous_edit_any"
            | "playback.next_edit_any" => {
                let targets = ui.get_track_targets();
                let target = self
                    .project
                    .borrow()
                    .as_ref()
                    .and_then(|project| {
                        navigation_target(project, self.playhead.get(), command, &targets)
                    })
                    .ok_or_else(|| "Open a sequence to navigate its edits".to_owned())?;
                self.stop_playback(ui);
                self.seek_time(ui, target);
                Ok(())
            }
            command if command.starts_with("marker.") => self.marker_command(command, ui),
            "clip.reveal_project" | "clip.reveal_file" | "media.reveal_file" => {
                self.reveal_command(command, ui)
            }
            "media.analyse" | "media.find_similar" | "media.clear_similar" => {
                self.insight_command(command, ui)
            }
            "timeline.extend_edit" => self.extend_edit(ui),
            command if command.starts_with("trim.") || command == "timeline.trim_mode" => {
                self.trim_command(command, ui)
            }
            command if command.starts_with("text.") => self.text_command(command, ui),
            command if command.starts_with("transcript.") => self.transcript_command(command, ui),
            command if command.starts_with("workspace.") => self.workspace_command(command, ui),
            command if command.starts_with("panel.") => {
                super::panel_focus::panel_command(command, ui)
            }
            "playback.next_marker" => self.go_to_marker(ui, true),
            "playback.previous_marker" => self.go_to_marker(ui, false),
            "playback.next_clip_marker" => self.go_to_clip_marker(ui, true),
            "playback.previous_clip_marker" => self.go_to_clip_marker(ui, false),
            "source.next_marker" => self.go_to_source_marker(ui, true),
            "source.previous_marker" => self.go_to_source_marker(ui, false),
            "playback.step_backward" | "playback.step_forward" => {
                self.stop_playback(ui);
                let frame = self.frame_duration();
                let delta = if command == "playback.step_forward" {
                    frame
                } else {
                    RationalTime::ZERO
                        .checked_sub(frame)
                        .map_err(|error| error.to_string())?
                };
                let time = self
                    .playhead
                    .get()
                    .checked_add(delta)
                    .map_err(|e| e.to_string())?;
                let from = self.playhead.get();
                self.seek_time(ui, time.max(RationalTime::ZERO));
                // That frame's sound.
                let frames = usize::try_from(
                    frame
                        .to_ticks(48_000, prism_timeline::RoundingMode::NearestTiesAway)
                        .unwrap_or(1_600),
                )
                .unwrap_or(1_600);
                self.scrub_sound(ui, from, frames);
                Ok(())
            }
            "playback.toggle_audio_scrub" => {
                self.toggle_audio_scrubbing(ui);
                Ok(())
            }
            "export.destination" => {
                let format = ui.export_format();
                let extension = format.extension();
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Export")
                    .set_file_name(format!("Prism export.{extension}"))
                    .add_filter(format.label(), &[extension])
                    .save_file()
                {
                    ui.set_export_output(path.display().to_string().into());
                }
                Ok(())
            }
            "project.open" => self.open_project(ui),
            "project.clear_recent" => self.clear_recent(ui),
            "recovery.recover_latest" => self.recover_latest(ui),
            "project.import_media" => self.import_media(ui),
            loudness if loudness.starts_with("export.loudness_") => {
                self.loudness_command(loudness, ui)
            }
            "audio.reset_loudness" => {
                self.reset_loudness(ui);
                Ok(())
            }
            "export.queue" => self.queue(ui),
            batch if batch.starts_with("export.batch_") => self.export_batch_command(batch, ui),
            "export.cancel" => {
                if let Some(worker) = self.worker.borrow().as_ref() {
                    worker.cancel();
                }
                self.controller
                    .borrow_mut()
                    .cancel()
                    .map_err(|error| error.to_string())
            }
            "export.retry" => self.retry(),
            "export.remove" => self
                .controller
                .borrow_mut()
                .remove()
                .map_err(|error| error.to_string()),
            "timeline.toggle_dissolve" => self.toggle_transition(ui, None),
            _ if command.starts_with("timeline.restyle_transition.") => {
                match super::transition_ui::parse_restyle_command(command) {
                    Some((kind, settings)) => self.restyle_transition(ui, kind, settings),
                    None => Err("This command is not available".to_owned()),
                }
            }
            _ => match command
                .strip_prefix("timeline.crossfade.")
                .or_else(|| command.strip_prefix("timeline.transition."))
                .and_then(TransitionKind::from_name)
            {
                Some(kind) => self.toggle_transition(ui, Some(kind)),
                None => Err("This command is not available".to_owned()),
            },
        }
    }

    pub(super) fn new_project(&self, ui: &PrismStudio) -> Result<(), String> {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Create Prism Project")
            .set_file_name("Untitled.prism")
            .add_filter("Prism Project", &["prism"])
            .save_file()
        else {
            return Ok(());
        };
        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Untitled");
        let project = Project::new(name);
        prism_persistence::save_atomic(&project, &path).map_err(|error| error.to_string())?;
        apply_project_summary(ui, &project, &path);
        ui.set_export_output(
            path.with_extension("export.mp4")
                .display()
                .to_string()
                .into(),
        );
        *self.project.borrow_mut() = Some(project);
        self.set_project_path(ui, path);
        self.reset_view(ui);
        Ok(())
    }

    pub(super) fn open_project(&self, ui: &PrismStudio) -> Result<(), String> {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Open Prism Project")
            .add_filter("Prism Project", &["prism", "json"])
            .pick_file()
        else {
            return Ok(());
        };
        self.open_project_at(ui, &path)
    }

    pub(super) fn queue(&self, ui: &PrismStudio) -> Result<(), String> {
        if self.worker.borrow().is_some() {
            return Err("An export is already running".to_owned());
        }
        let (project, preset, options, output) = self.prepare_export(ui)?;
        if self
            .export_batch
            .borrow()
            .jobs
            .iter()
            .any(|job| job.output == output)
        {
            return Err(format!(
                "{} is queued; choose another name or start the queue",
                output.display()
            ));
        }
        *self.queued_export.borrow_mut() = Some((project.clone(), preset, options.clone()));
        let mut controller = self.controller.borrow_mut();
        controller.queue(output.clone());
        launch_default_export(
            &mut controller,
            &mut self.worker.borrow_mut(),
            &project,
            output,
            (preset, options),
        )
    }

    /// Checks the Export panel's settings and destination, and returns the
    /// project to export with them.
    pub(super) fn prepare_export(
        &self,
        ui: &PrismStudio,
    ) -> Result<
        (
            Project,
            ExportPreset,
            prism_export::SequenceExportOptions,
            PathBuf,
        ),
        String,
    > {
        media_runtime_status()?;
        let project = self
            .project
            .borrow()
            .clone()
            .ok_or_else(|| "open a project before exporting".to_owned())?;
        if ui.get_export_output().trim().is_empty() {
            return Err("Choose an output destination first".to_owned());
        }
        let output = PathBuf::from(ui.get_export_output().as_str());
        if output.exists() {
            return Err(
                "Choose a new output filename; Prism does not replace existing media".to_owned(),
            );
        }
        let preset = export_preset(ui.get_export_preset_index())?;
        update_export_summary(ui, &project);
        if !ui.get_can_export() {
            return Err(ui.get_export_preflight().to_string());
        }
        let format = ui.export_format();
        let captions = prism_export::CaptionExport {
            burn_in: ui.get_export_burn_captions() && !format.is_audio_only(),
            sidecar: ui.get_export_caption_sidecar(),
            sidecar_format: if ui.get_export_caption_webvtt() {
                prism_export::CaptionSidecar::WebVtt
            } else {
                prism_export::CaptionSidecar::Srt
            },
            embed: ui.get_export_caption_embed() && !format.is_audio_only(),
            tracks: project.active_sequence().and_then(|sequence| {
                super::launcher::export_caption_tracks(&project, sequence.id, ui)
            }),
            style: ui.caption_style(),
        };
        let sidecars = project.active_sequence().map_or_else(Vec::new, |sequence| {
            prism_export::sidecar_files(&project, sequence.id, &output, &captions)
        });
        if let Some((sidecar, _)) = sidecars.iter().find(|(path, _)| path.exists())
            && captions.sidecar
        {
            return Err(format!(
                "{} already exists; choose a new output name",
                sidecar.display()
            ));
        }
        let options = prism_export::SequenceExportOptions {
            captions,
            loudness: super::loudness_ui::chosen_target(ui),
            loudness_report: ui.export_loudness_report(),
            limiter: ui.export_loudness_limiter(),
            render_on_gpu: ui.export_render_on_gpu() && !format.is_audio_only(),
            // Only the formats that can carry it (#648).
            alpha: ui.export_alpha() && prism_export::supports_alpha(format),
            format,
            stems: ui.export_stems(),
            stems_in_file: ui.export_stems_in_file() && !format.is_audio_only(),
        };
        // No stem may replace a file (#674).
        if let Some(stem) = project
            .active_sequence()
            .filter(|_| !options.stems_in_file)
            .and_then(|sequence| {
                prism_export::stems(&project, sequence.id, &output, options.stems)
                    .into_iter()
                    .find(|stem| stem.path.exists())
            })
        {
            return Err(format!(
                "{} already exists; choose a new output name",
                stem.path.display()
            ));
        }
        let report = prism_export::loudness_report_path(&output);
        if options.loudness_report && options.loudness.is_some() && report.exists() {
            return Err(format!(
                "{} already exists; choose a new output name",
                report.display()
            ));
        }
        Ok((project, preset, options, output))
    }

    pub(super) fn retry(&self) -> Result<(), String> {
        if self.worker.borrow().is_some() {
            return Err("Wait for the current export worker to finish".to_owned());
        }
        let (project, preset, options) = self
            .queued_export
            .borrow()
            .clone()
            .ok_or_else(|| "Export job is unavailable".to_owned())?;
        let mut controller = self.controller.borrow_mut();
        controller.retry().map_err(|error| error.to_string())?;
        let output = controller
            .status()
            .map(|status| PathBuf::from(status.output))
            .ok_or_else(|| "export job is unavailable".to_owned())?;
        launch_default_export(
            &mut controller,
            &mut self.worker.borrow_mut(),
            &project,
            output,
            (preset, options),
        )
    }

    pub(super) fn import_media(&self, ui: &PrismStudio) -> Result<(), String> {
        let Some(paths) = rfd::FileDialog::new()
            .set_title("Import Media")
            .add_filter("Video and audio", super::media_browser::VIDEO_EXTENSIONS)
            .add_filter("Audio", super::media_browser::AUDIO_EXTENSIONS)
            .pick_files()
        else {
            return Ok(());
        };
        self.import_selected_paths(ui, &paths)
    }

    pub(super) fn import_selected_paths(
        &self,
        ui: &PrismStudio,
        paths: &[PathBuf],
    ) -> Result<(), String> {
        self.import_paths(ui, paths, |name| {
            rfd::FileDialog::new()
                .set_title("Save Prism Project")
                .set_file_name(format!("{name}.prism"))
                .add_filter("Prism Project", &["prism"])
                .save_file()
        })
    }

    /// Imports `paths` into the open project, or a new one saved where
    /// `choose_destination` says (given the project name; `None` cancels).
    pub(super) fn import_paths(
        &self,
        ui: &PrismStudio,
        paths: &[PathBuf],
        choose_destination: impl FnOnce(&str) -> Option<PathBuf>,
    ) -> Result<(), String> {
        let mut project = self.project.borrow().clone().unwrap_or_else(|| {
            let name = paths
                .first()
                .and_then(|path| path.file_stem())
                .and_then(|name| name.to_str())
                .unwrap_or("Untitled");
            Project::new(name)
        });
        let mut import_history = Vec::new();
        for path in paths {
            import_history.push(import_media_into_project(&mut project, path)?);
        }
        let project_path = if let Some(path) = self.project_path.borrow().clone() {
            path
        } else {
            let Some(path) = choose_destination(&project.name) else {
                return Ok(());
            };
            path
        };
        prism_persistence::save_atomic(&project, &project_path)
            .map_err(|error| error.to_string())?;
        apply_project_summary(ui, &project, &project_path);
        *self.project.borrow_mut() = Some(project);
        self.set_project_path(ui, project_path);
        self.reset_view(ui);
        self.undo
            .borrow_mut()
            .extend(import_history.into_iter().map(StudioUndo::from));
        self.update_history(ui);
        Ok(())
    }

    pub(super) fn save(&self, ui: &PrismStudio) -> Result<(), String> {
        let project = self.project.borrow();
        let project = project
            .as_ref()
            .ok_or_else(|| "Open a project first".to_owned())?;
        let path = self.project_path.borrow();
        let path = path
            .as_ref()
            .ok_or_else(|| "Project has no save destination".to_owned())?;
        prism_persistence::save_atomic(project, path).map_err(|e| e.to_string())?;
        ui.set_feedback("Project saved".into());
        Ok(())
    }

    pub(super) fn save_as(&self, ui: &PrismStudio) -> Result<(), String> {
        let default_name = self
            .project_path
            .borrow()
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|name| name.to_str())
            .map_or_else(
                || "Prism copy.prism".to_owned(),
                |name| format!("{name} copy.prism"),
            );
        let Some(destination) = rfd::FileDialog::new()
            .set_title("Save Prism Project As")
            .set_file_name(default_name)
            .add_filter("Prism Project", &["prism"])
            .save_file()
        else {
            return Ok(());
        };
        self.save_as_to(ui, &destination)
    }

    pub(super) fn save_as_to(&self, ui: &PrismStudio, destination: &Path) -> Result<(), String> {
        let project = self
            .project
            .borrow()
            .clone()
            .ok_or_else(|| "Open a project first".to_owned())?;
        // Existing projects must never be replaced by Save As.
        prism_persistence::save_backup(&project, destination).map_err(|error| error.to_string())?;
        let view = self.capture_project_view(ui);
        let undo = self.undo.borrow_mut().drain(..).collect::<Vec<_>>();
        let redo = self.redo.borrow_mut().drain(..).collect::<Vec<_>>();
        self.set_project_path(ui, destination.to_path_buf());
        apply_project_summary(ui, &project, destination);
        ui.set_export_output(
            destination
                .with_extension("export.mp4")
                .display()
                .to_string()
                .into(),
        );
        self.reset_view(ui);
        *self.undo.borrow_mut() = undo;
        *self.redo.borrow_mut() = redo;
        self.update_history(ui);
        self.apply_project_view(ui, view);
        targeting::refresh(ui, self.project.borrow().as_ref());
        self.filter_cards(ui);
        self.update_ruler(ui);
        ui.set_workspace_status("Current view · not saved for this copy".into());
        ui.set_feedback("Saved a new project copy · further edits use this copy".into());
        Ok(())
    }

    pub(super) fn queue_autosave(&self, ui: &PrismStudio, project: &Project) {
        if !self.autosave_preferences.get().enabled {
            ui.set_autosave_status("DISABLED".into());
            return;
        }
        if self.pending_autosave.borrow().is_some() {
            *self.pending_autosave.borrow_mut() = Some(project.clone());
            ui.set_autosave_status("BUSY".into());
            return;
        }
        let scheduler_ref = self.autosave_scheduler.borrow();
        let Some(scheduler) = scheduler_ref.as_ref() else {
            ui.set_autosave_status("UNAVAILABLE".into());
            return;
        };
        match scheduler.try_submit(project) {
            prism_persistence::AutosaveSubmit::Queued => {
                ui.set_autosave_status("QUEUED".into());
            }
            prism_persistence::AutosaveSubmit::QueueFull => {
                *self.pending_autosave.borrow_mut() = Some(project.clone());
                ui.set_autosave_status("BUSY".into());
            }
            prism_persistence::AutosaveSubmit::WorkerStopped => {
                ui.set_autosave_status("FAILED".into());
            }
        }
    }

    pub(super) fn retry_pending_autosave(&self, ui: &PrismStudio) {
        let Some(project) = self.pending_autosave.borrow().clone() else {
            return;
        };
        let scheduler_ref = self.autosave_scheduler.borrow();
        let Some(scheduler) = scheduler_ref.as_ref() else {
            return;
        };
        match scheduler.try_submit(&project) {
            prism_persistence::AutosaveSubmit::Queued => {
                self.pending_autosave.borrow_mut().take();
                ui.set_autosave_status("QUEUED".into());
            }
            prism_persistence::AutosaveSubmit::QueueFull => {
                ui.set_autosave_status("BUSY".into());
            }
            prism_persistence::AutosaveSubmit::WorkerStopped => {
                ui.set_autosave_status("FAILED".into());
            }
        }
    }

    pub(super) fn match_frame(&self, ui: &PrismStudio) -> Result<(), String> {
        let (media_index, time) = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| {
                matched_source(project, ui.get_selected_clip_index(), self.playhead.get())
            })
            .ok_or_else(|| "Select a timeline clip to match its source frame".to_owned())?;
        let index = i32::try_from(media_index).map_err(|error| error.to_string())?;
        self.stop_playback(ui);
        self.select_media(ui, index);
        let source = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| {
                let asset = project.media.values().nth(media_index).cloned()?;
                let (has_video, _, _) = media_stream_summary(project, asset.id);
                Some((asset, has_video))
            })
            .ok_or_else(|| "Selected source is no longer available".to_owned())?;
        let (asset, has_video) = source;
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
        ui.set_inspector_open(true);
        ui.set_inspector_tab("Properties".into());
        ui.set_inspector_section("Source".into());
        ui.set_feedback(
            format!(
                "Matched {} at {}",
                if has_video {
                    "source frame"
                } else {
                    "audio source"
                },
                self.display_timecode(time)
            )
            .into(),
        );
        Ok(())
    }

    pub(super) fn select_clip(&self, ui: &PrismStudio, index: i32) {
        if index >= 0 {
            super::gap_selection::clear(ui);
        }
        ui.set_selected_clip_index(index);
        self.update_inspector(ui);
        let selected = self.project.borrow().as_ref().and_then(|p| {
            let sequence = p.active_sequence()?;
            let clip = sequence
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .nth(usize::try_from(index).ok()?)?;
            let media_index = p.media.keys().position(|id| *id == clip.media_id)?;
            Some((clip.timeline_start, media_index))
        });
        if let Some((time, media_index)) = selected {
            if let Ok(index) = i32::try_from(media_index) {
                ui.set_selected_media_index(index);
                if let Some(name) =
                    super::toolkit::Model::row_data(&ui.get_media_items(), media_index)
                {
                    ui.set_selected_media(name);
                }
                self.select_media(ui, index);
            }
            let _ = time;
        }
    }

    pub(super) fn seek_ratio(&self, ui: &PrismStudio, ratio: f32) {
        self.stop_playback(ui);
        if !ratio.is_finite() {
            return;
        }
        let duration = self
            .project
            .borrow()
            .as_ref()
            .and_then(|p| p.active_sequence()?.duration().ok());
        if let Some(duration) = duration {
            // Pointer coordinates are display values; quantize once at the UI boundary.
            let time = self
                .quantize_to_frame(duration.as_seconds_f64() * f64::from(ratio.clamp(0.0, 1.0)));
            self.seek_time(ui, time);
        }
    }

    /// Scrolls the timeline when the playhead at `ratio` of the sequence has
    /// left the visible span.
    fn keep_playhead_visible(&self, ui: &PrismStudio, ratio: f32) {
        let span = 1.0 / ui.get_timeline_zoom().clamp(1.0, 8.0);
        let offset = ui.get_timeline_offset();
        if ratio < offset || ratio > offset + span {
            ui.set_timeline_offset((ratio - span * 0.15).clamp(0.0, 1.0 - span));
            self.update_ruler(ui);
        }
    }

    /// The Program monitor's decode size: the playback setting while
    /// playing, full size when paused.
    fn program_resolution(
        &self,
        ui: &PrismStudio,
    ) -> super::playback_resolution::PlaybackResolution {
        if self.playing.get() {
            ui.get_playback_resolution()
        } else {
            super::playback_resolution::PlaybackResolution::Full
        }
    }

    /// What Program shows of `sequence` at `time`, decoded at `resolution`.
    pub(super) fn program_target(
        &self,
        ui: &PrismStudio,
        project: &Project,
        sequence: &prism_project::Sequence,
        time: RationalTime,
        resolution: super::playback_resolution::PlaybackResolution,
    ) -> Option<super::preview::ProgramPreviewTarget> {
        program_preview_target(
            project,
            sequence,
            time,
            resolution,
            ui.show_program_captions().then(|| ui.caption_style()),
            |asset| self.program_media_path(project, asset),
        )
    }

    pub(super) fn seek_time(&self, ui: &PrismStudio, time: RationalTime) {
        let project = self.project.borrow();
        let sequence = project.as_ref().and_then(|p| p.active_sequence());
        let duration = sequence
            .and_then(|s| s.duration().ok())
            .unwrap_or(RationalTime::ZERO);
        let time = time.min(duration).max(RationalTime::ZERO);
        let same_position = self.playhead.replace(time) == time;
        ui.set_timecode(self.display_timecode(time).into());
        #[allow(clippy::cast_possible_truncation)]
        let ratio = if duration.is_positive() {
            (time.as_seconds_f64() / duration.as_seconds_f64()) as f32
        } else {
            0.0
        };
        ui.set_playhead_ratio(ratio);
        self.keep_playhead_visible(ui, ratio);
        // Playing frames are asked for at their starts, so the same frame
        // is always the same request (and the render cache finds it).
        let time = if self.playing.get() {
            self.frame_floor(time)
        } else {
            time
        };
        let resolution = self.program_resolution(ui);
        let target = project
            .as_ref()
            .zip(sequence)
            .and_then(|(project, sequence)| {
                self.program_target(ui, project, sequence, time, resolution)
            });
        if let Some(mut target) = target {
            if super::nest_ui::is_nest_path(&target.path.to_string_lossy()) {
                ui.set_has_program_frame(false);
                ui.set_preview_status(self.nest_preview_status().into());
                return;
            }
            if ui.get_program_ganged_source() {
                self.update_ganged_source(ui, &target);
            }
            let draft_preview = !self.playing.get()
                && project
                    .as_ref()
                    .zip(sequence)
                    .is_some_and(|(project, sequence)| {
                        self.preview_title_draft(project.id, sequence.id, time, &mut target.titles)
                    });
            if self.playing.get()
                && let (Some(project), Some(sequence)) = (project.as_ref(), sequence)
            {
                self.request_playing_frame(project, sequence, target, time);
            } else {
                if !draft_preview || !same_position {
                    ui.set_has_program_frame(false);
                }
                if let (Some(project), Some(sequence)) = (project.as_ref(), sequence) {
                    let matte = ui.get_show_matte();
                    self.request_paused_program(project, sequence, target, time, matte);
                }
            }
            ui.set_preview_status("Decoding frame…".into());
        } else {
            ui.set_has_program_frame(false);
            self.program_preview.invalidate();
            ui.set_preview_status(
                if duration.is_positive() {
                    "Gap / no visible video at playhead"
                } else if ui.get_tracks().row_count() > 0 {
                    "Empty sequence"
                } else {
                    "Import footage to create a sequence"
                }
                .into(),
            );
        }
    }

    pub(super) fn stop_playback(&self, ui: &PrismStudio) {
        if self.rendering() {
            self.finish_render(ui);
        }
        self.program_preview.invalidate();
        self.playing.set(false);
        self.playback_started.set(None);
        self.finish_automation_passes(ui);
        self.finish_input_recording(ui);
        self.stop_audio_preview();
        ui.set_playing(false);
        ui.set_playback_buffering(false);
    }
}

/// The caption style a menu or keyboard command gives, from the current
/// one; `None` inside clears the sequence's own style.
type CaptionStyleChange =
    fn(prism_project::CaptionStyle) -> Option<Option<prism_project::CaptionStyle>>;

fn caption_style_command(command: &str) -> Option<CaptionStyleChange> {
    use prism_project::{CaptionPlacement, CaptionStyle, TitleAlignment};
    let change: CaptionStyleChange = match command {
        "caption.toggle_background" => |style| {
            Some(Some(CaptionStyle {
                background: style.background.xor(CaptionStyle::STANDARD.background),
                ..style
            }))
        },
        "caption.size_small" => |style| {
            Some(Some(CaptionStyle {
                size: 0.04,
                ..style
            }))
        },
        "caption.size_standard" => |style| {
            Some(Some(CaptionStyle {
                size: 0.05,
                ..style
            }))
        },
        "caption.size_large" => |style| {
            Some(Some(CaptionStyle {
                size: 0.07,
                ..style
            }))
        },
        "caption.align_left" => |style| {
            Some(Some(CaptionStyle {
                alignment: TitleAlignment::Left,
                ..style
            }))
        },
        "caption.align_center" => |style| {
            Some(Some(CaptionStyle {
                alignment: TitleAlignment::Center,
                ..style
            }))
        },
        "caption.align_right" => |style| {
            Some(Some(CaptionStyle {
                alignment: TitleAlignment::Right,
                ..style
            }))
        },
        "caption.place_top" => |style| {
            Some(Some(CaptionStyle {
                placement: CaptionPlacement::Top,
                ..style
            }))
        },
        "caption.place_middle" => |style| {
            Some(Some(CaptionStyle {
                placement: CaptionPlacement::Middle,
                ..style
            }))
        },
        "caption.place_bottom" => |style| {
            Some(Some(CaptionStyle {
                placement: CaptionPlacement::Bottom,
                ..style
            }))
        },
        "caption.reset_style" => |_| Some(None),
        _ => return None,
    };
    Some(change)
}

/// The start of the frame of length `frame` that `time` falls in, by exact
/// arithmetic; `time` itself when it cannot be worked out.
pub(super) fn floor_to_frame(time: RationalTime, frame: RationalTime) -> RationalTime {
    if !frame.is_positive() || time.is_negative() {
        return time;
    }
    // time / frame = (tv / tt) / (fv / ft) = (tv * ft) / (tt * fv).
    let numerator = i128::from(time.value()) * i128::from(frame.timescale());
    let denominator = i128::from(time.timescale()) * i128::from(frame.value());
    i64::try_from(numerator / denominator)
        .ok()
        .and_then(|count| frame.checked_mul_i64(count).ok())
        .unwrap_or(time)
}
