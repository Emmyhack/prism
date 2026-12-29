//! Studio's window state (`docs/decisions/ADR-015-egui.md`): every property
//! and callback the egui front end draws and the runtime reads and writes,
//! and the list item structs. Kept one item per line.
#![allow(dead_code, clippy::all, clippy::pedantic, missing_docs)]

#[allow(unused_imports)]
use super::toolkit::{Color, Image, Model, ModelRc, PlatformError, SharedString, Window};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak as RcWeak};

#[derive(Clone, Debug, Default, PartialEq)] pub struct CaptionItem { pub editor_text: SharedString, pub text: SharedString, pub timecode: SharedString, pub start: SharedString, pub duration: SharedString, pub ratio: f32, pub width_ratio: f32, pub own_style: bool }
#[derive(Clone, Debug, Default, PartialEq)] pub struct ClipMarkerItem { pub comment: SharedString, pub duration: SharedString, pub label: SharedString, pub timecode: SharedString, pub ratio: f32, pub color: Color }
#[derive(Clone, Debug, Default, PartialEq)] pub struct EffectCatalogItem { pub index: i32, pub name: SharedString, pub detail: SharedString }
#[derive(Clone, Debug, Default, PartialEq)] pub struct EffectParam { pub label: SharedString, pub value: SharedString }
#[derive(Clone, Debug, Default, PartialEq)] pub struct EffectItem { pub name: SharedString, pub enabled: bool, pub params: ModelRc<EffectParam>, pub can_limit: bool, pub limits: SharedString }
#[derive(Clone, Debug, Default, PartialEq)] pub struct MixerTrackItem { pub track_index: i32, pub name: SharedString, pub gain_db: SharedString, pub pan: SharedString, pub submix_ids: SharedString, pub submix_id: i32, pub submix_name: SharedString, pub submix_gain_db: SharedString, pub submix_pan: SharedString, pub automation_mode: SharedString, pub has_automation: bool, pub armed: bool, pub loudness: prism_audio::LoudnessLevels, pub loudness_source: bool, pub inserts: Vec<prism_project::AudioEffect>, pub plugin_inserts: Vec<Option<(String, Vec<EffectParam>)>>, pub stereo_width: f32, pub invert_polarity: bool, pub limiter_db: Option<f32>, pub voice: bool, pub ducking: Option<prism_project::Ducking>, pub muted: bool, pub solo: bool, pub level: f32, pub hold: f32, pub clipped: bool }
#[derive(Clone, Copy, Debug, PartialEq)] pub struct TimelineKeyframe { pub ratio: f32, pub keyframe: prism_project::PropertyKeyframe }
#[derive(Clone, Debug, Default, PartialEq)] pub struct TimelineClipItem { pub fade_ratios: [f32; 2], pub linked: bool, pub grouped: bool, pub disabled: bool, pub out_of_sync: SharedString, pub name: SharedString, pub source_path: SharedString, pub start_ratio: f32, pub width_ratio: f32, pub row: i32, pub audio: bool, pub waveform_start_ratio: f32, pub waveform_width_ratio: f32, pub waveform: ModelRc<f32>, pub selected: bool, pub markers: ModelRc<MarkerFlag>, pub keyframes: ModelRc<TimelineKeyframe> }
#[derive(Clone, Debug, Default, PartialEq)] pub struct TranscriptWordItem { pub text: SharedString, pub ratio: f32, pub end_ratio: f32, pub filler: bool, pub estimated: bool, pub caption: i32, pub speaker: SharedString }
#[derive(Clone, Debug, Default, PartialEq)] pub struct TextItem { pub kind: SharedString, pub text: SharedString, pub timecode: SharedString, pub ratio: f32 }
#[derive(Clone, Debug, Default, PartialEq)] pub struct MetadataRow { pub label: SharedString, pub value: SharedString, pub heading: bool }
/// A marker flag: where it sits (0 to 1 across a clip or source) and its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct MarkerFlag { pub at: f32, pub range: f32, pub color: Color }
#[derive(Clone, Debug, Default, PartialEq)] pub struct TimelineMarkerItem { pub comment: SharedString, pub duration: SharedString, pub range: f32, pub label: SharedString, pub ratio: f32, pub timecode: SharedString, pub color: Color }
#[derive(Clone, Debug, Default, PartialEq)] pub struct ShortcutItem { pub keys: SharedString, pub name: SharedString, pub detail: SharedString, pub available: bool, pub id: SharedString, pub custom: bool }
#[derive(Clone, Debug, Default, PartialEq)] pub struct CommandItem { pub id: SharedString, pub label: SharedString, pub detail: SharedString, pub shortcut: SharedString, pub enabled: bool }
#[derive(Clone, Debug, Default, PartialEq)] pub struct TimelineTransitionItem { pub ratio: f32, pub width_ratio: f32, pub row: i32, pub title: SharedString }
#[derive(Clone, Debug, Default, PartialEq)] pub struct MediaCard { pub asset_id: Option<prism_core::MediaAssetId>, pub index: i32, pub name: SharedString, pub frame: Image, pub has_frame: bool, pub status: SharedString, pub offline: bool, pub file_size: SharedString, pub source_path: SharedString, pub proxy_assigned: bool, pub uses: i32, pub log: prism_project::MediaLog }
/// One row of the Export panel's queue.
#[derive(Clone, Debug, Default, PartialEq)] pub struct ExportBatchItem { pub name: SharedString, pub detail: SharedString, pub status: SharedString, pub why: SharedString, pub removable: bool }
#[derive(Clone, Debug, Default, PartialEq)] pub struct HistoryItem { pub label: SharedString, pub applied: bool }
#[derive(Clone, Debug, Default, PartialEq)] pub struct RecentProjectItem { pub name: SharedString, pub path: SharedString, pub missing: bool, pub modified: SharedString }
#[derive(Clone, Debug, Default, PartialEq)] pub struct TrackItem { pub name: SharedString, pub title: SharedString, pub display_row: i32, pub audio: bool, pub locked: bool, pub muted: bool, pub visible: bool, pub targeted: bool, pub source_patched: bool, pub solo: bool, pub sync_locked: bool, pub level: f32, pub hold: f32, pub height: f32 }
#[derive(Clone, Debug, Default, PartialEq)] pub struct PanelTabItem { pub id: SharedString, pub label: SharedString, pub hint: SharedString }
struct Properties {
    palette_open: RefCell<bool>,
    focused_panel: RefCell<SharedString>,
    maximized_panel: RefCell<SharedString>,
    maximized_workspace: RefCell<SharedString>,
    home_filter: RefCell<SharedString>,
    palette_query: RefCell<SharedString>,
    palette_index: RefCell<i32>,
    command_items: RefCell<ModelRc<CommandItem>>,
    inspector_section: RefCell<SharedString>,
    precision_open: RefCell<bool>,
    media_tools_open: RefCell<bool>,
    selected_is_audio: RefCell<bool>,
    selected_waveform: RefCell<ModelRc<f32>>,
    selected_source_path: RefCell<SharedString>,
    marker_label: RefCell<SharedString>,
    export_preset_index: RefCell<i32>,
    export_format_index: RefCell<i32>,
    sequence_width: RefCell<i32>,
    sequence_height: RefCell<i32>,
    sequence_drop_frame: RefCell<bool>,
    sequence_drop_frame_allowed: RefCell<bool>,
    can_export: RefCell<bool>,
    export_video_summary: RefCell<SharedString>,
    export_audio_summary: RefCell<SharedString>,
    export_preflight: RefCell<SharedString>,
    active_workspace: RefCell<SharedString>,
    selected_media: RefCell<SharedString>,
    selected_media_index: RefCell<i32>,
    selected_clip_index: RefCell<i32>,
    selected_gap_row: RefCell<i32>,
    selected_gap_start: RefCell<f32>,
    selected_gap_end: RefCell<f32>,
    selected_companion_index: RefCell<i32>,
    selected_track_index: RefCell<i32>,
    search: RefCell<SharedString>,
    media_sort: RefCell<i32>,
    media_filter: RefCell<i32>,
    selected_media_uses: RefCell<i32>,
    workspace_status: RefCell<SharedString>,
    source_preview_size: RefCell<SharedString>,
    source_file_status: RefCell<SharedString>,
    program_frame: RefCell<Image>,
    has_program_frame: RefCell<bool>,
    program_scope_mode: RefCell<i32>,
    scope_signal: RefCell<i32>,
    scope_units: RefCell<i32>,
    colour_huds: RefCell<i32>,
    show_monitor_scope: RefCell<bool>,
    source_frame: RefCell<Image>,
    has_source_frame: RefCell<bool>,
    source_detail: RefCell<SharedString>,
    preview_status: RefCell<SharedString>,
    playhead_ratio: RefCell<f32>,
    playing: RefCell<bool>,
    source_playing: RefCell<bool>,
    sequence_in_ratio: RefCell<f32>,
    metadata_rows: RefCell<ModelRc<MetadataRow>>,
    workspace_name: RefCell<SharedString>,
    custom_workspaces: RefCell<ModelRc<SharedString>>,
    workspace_save_open: RefCell<bool>,
    workspace_save_name: RefCell<SharedString>,
    text_items: RefCell<ModelRc<TextItem>>,
    transcript_words: RefCell<ModelRc<TranscriptWordItem>>,
    transcript_from: RefCell<i32>,
    transcript_to: RefCell<i32>,
    text_view: RefCell<i32>,
    selected_text: RefCell<i32>,
    text_edit: RefCell<SharedString>,
    text_query: RefCell<SharedString>,
    text_replace: RefCell<SharedString>,
    sequence_in_label: RefCell<SharedString>,
    sequence_out_label: RefCell<SharedString>,
    sequence_range_label: RefCell<SharedString>,
    sequence_out_ratio: RefCell<f32>,
    playback_buffering: RefCell<bool>,
    timecode: RefCell<SharedString>,
    duration_label: RefCell<SharedString>,
    ruler_labels: RefCell<ModelRc<SharedString>>,
    timeline_markers: RefCell<ModelRc<TimelineMarkerItem>>,
    selected_marker_index: RefCell<i32>,
    clip_markers: RefCell<ModelRc<ClipMarkerItem>>,
    selected_clip_marker_index: RefCell<i32>,
    clip_marker_label: RefCell<SharedString>,
    source_marker_ratios: RefCell<ModelRc<MarkerFlag>>,
    captions: RefCell<ModelRc<CaptionItem>>,
    caption_tracks: RefCell<(Vec<String>, usize)>,
    export_batch: RefCell<Vec<ExportBatchItem>>,
    caption_lanes: RefCell<Vec<(usize, Vec<CaptionItem>)>>,
    caption_track_shown_with: RefCell<Option<usize>>,
    caption_track_language: RefCell<Option<String>>,
    selected_caption: RefCell<i32>,
    caption_text: RefCell<SharedString>,
    caption_start: RefCell<SharedString>,
    caption_duration: RefCell<SharedString>,
    export_burn_captions: RefCell<bool>,
    export_caption_sidecar: RefCell<bool>,
    export_caption_webvtt: RefCell<bool>,
    export_caption_embed: RefCell<bool>,
    export_caption_skipped: RefCell<Vec<String>>,
    export_loudness_index: RefCell<i32>,
    export_loudness_text: RefCell<SharedString>,
    timeline_transitions: RefCell<ModelRc<TimelineTransitionItem>>,
    export_status: RefCell<SharedString>,
    export_output: RefCell<SharedString>,
    export_error: RefCell<SharedString>,
    export_progress: RefCell<i32>,
    export_can_cancel: RefCell<bool>,
    export_can_retry: RefCell<bool>,
    export_can_remove: RefCell<bool>,
    has_project: RefCell<bool>,
    project_name: RefCell<SharedString>,
    project_path: RefCell<SharedString>,
    project_summary: RefCell<SharedString>,
    feedback: RefCell<SharedString>,
    media_count: RefCell<i32>,
    clip_count: RefCell<i32>,
    media_items: RefCell<ModelRc<SharedString>>,
    media_cards: RefCell<ModelRc<MediaCard>>,
    timeline_clips: RefCell<ModelRc<TimelineClipItem>>,
    selected_clips: RefCell<SharedString>,
    extend_selection: RefCell<bool>,
    select_single_clip: RefCell<bool>,
    shortcut_capture: RefCell<SharedString>,
    linked_selection: RefCell<bool>,
    floating_panels: RefCell<Vec<crate::view_preferences::FloatingPanel>>,
    moved_panels: RefCell<std::collections::BTreeMap<String, String>>,
    panel_order: RefCell<Vec<String>>,
    tracks: RefCell<ModelRc<TrackItem>>,
    video_track_count: RefCell<i32>,
    track_targets: RefCell<SharedString>,
    source_patches: Cell<[Option<prism_core::TrackId>; 2]>,
    monitor_height: RefCell<f32>,
    compact_mode: RefCell<bool>,
    layout_preset: RefCell<SharedString>,
    browser_tab: RefCell<SharedString>,
    inspector_tab: RefCell<SharedString>,
    keyboard_preset: RefCell<SharedString>,
    shortcut_query: RefCell<SharedString>,
    shortcut_items: RefCell<ModelRc<ShortcutItem>>,
    inspector_open: RefCell<bool>,
    show_safe_guides: RefCell<bool>,
    custom_guides: RefCell<Vec<crate::view_preferences::Guide>>,
    custom_guides_shown: RefCell<bool>,
    custom_guides_locked: RefCell<bool>,
    show_matte: RefCell<bool>,
    program_on_gpu: RefCell<bool>,
    program_loop: RefCell<bool>,
    program_ganged_source: RefCell<bool>,
    program_buttons: RefCell<Option<Vec<String>>>,
    playback_resolution: RefCell<super::playback_resolution::PlaybackResolution>,
    source_playback_resolution: RefCell<super::playback_resolution::PlaybackResolution>,
    dropped_video_frames: Cell<u64>,
    dropped_source_frames: Cell<u64>,
    active_tool: RefCell<SharedString>,
    snap_enabled: RefCell<bool>,
    show_work_area: Cell<bool>,
    show_program_captions: Cell<bool>,
    caption_size: Cell<u8>,
    export_loudness_custom: Cell<prism_export::LoudnessTarget>,
    export_loudness_report: Cell<bool>,
    export_loudness_limiter: Cell<bool>,
    export_render_on_gpu: Cell<bool>,
    export_alpha: Cell<bool>,
    export_stems: Cell<prism_export::StemSet>,
    export_stems_in_file: Cell<bool>,
    interpret_open: Cell<bool>,
    interpret_choice: Cell<i32>,
    interpret_aspect_choice: Cell<i32>,
    interpret_assume_rate: Cell<bool>,
    interpret_rate: RefCell<String>,
    interpret_file_rate: RefCell<String>,
    preferences_open: Cell<bool>,
    preferences_section: RefCell<SharedString>,
    sound_match_targets: Cell<[f32; 5]>,
    colour_picking: Cell<bool>,
    colour_pick_effect: Cell<Option<usize>>,
    keyframe_ease: Cell<prism_project::BezierEase>,
    graph_filter: RefCell<String>,
    graph_animated_only: Cell<bool>,
    title_style_draft: RefCell<prism_project::TitleStyle>,
    title_shadow_color: RefCell<String>,
    text_match_case: Cell<bool>,
    own_presets: RefCell<Vec<crate::saved_presets::SavedPreset>>,
    record_armed: RefCell<Vec<prism_core::TrackId>>,
    track_loudness: RefCell<std::collections::BTreeMap<prism_core::TrackId, prism_audio::LoudnessLevels>>,
    mix_loudness: Cell<prism_audio::LoudnessLevels>,
    loudness_source: Cell<Option<prism_core::TrackId>>,
    input_recording: RefCell<SharedString>,
    sound_match_text: RefCell<SharedString>,
    sound_hum_text: RefCell<SharedString>,
    sound_tag_text: RefCell<SharedString>,
    caption_background: Cell<bool>,
    caption_alignment: Cell<u8>,
    timeline_zoom: RefCell<f32>,
    timeline_offset: RefCell<f32>,
    can_undo: RefCell<bool>,
    can_redo: RefCell<bool>,
    history_items: RefCell<ModelRc<HistoryItem>>,
    event_items: RefCell<ModelRc<SharedString>>,
    sequence_name: RefCell<SharedString>,
    sequence_tab_names: RefCell<ModelRc<SharedString>>,
    sequence_tab: RefCell<i32>,
    sequence_dialog: RefCell<SharedString>,
    sequence_dialog_name: RefCell<SharedString>,
    sequence_dialog_detail: RefCell<SharedString>,
    track_heights: RefCell<std::collections::BTreeMap<String, f32>>,
    renaming_track: RefCell<i32>,
    inspector_name: RefCell<SharedString>,
    inspector_track: RefCell<SharedString>,
    inspector_path: RefCell<SharedString>,
    selected_title_index: RefCell<i32>,
    title_text: RefCell<SharedString>,
    title_font_family: RefCell<SharedString>,
    title_font_size: RefCell<SharedString>,
    title_font_weight: RefCell<SharedString>,
    title_alignment: RefCell<SharedString>,
    title_fill: RefCell<SharedString>,
    title_stroke_enabled: RefCell<bool>,
    title_stroke_color: RefCell<SharedString>,
    title_stroke_width: RefCell<SharedString>,
    title_background_enabled: RefCell<bool>,
    title_background: RefCell<SharedString>,
    title_start: RefCell<SharedString>,
    title_duration: RefCell<SharedString>,
    title_count: RefCell<i32>,
    selected_proxy: RefCell<SharedString>,
    proxy_status: RefCell<SharedString>,
    recovery_count: RefCell<i32>,
    recovery_revision: RefCell<SharedString>,
    recovery_path: RefCell<SharedString>,
    autosave_status: RefCell<SharedString>,
    autosave_enabled: RefCell<bool>,
    autosave_retention: RefCell<i32>,
    media_task_status: RefCell<SharedString>,
    media_task_detail: RefCell<SharedString>,
    media_task_pending: RefCell<i32>,
    cache_status: RefCell<SharedString>,
    cache_detail: RefCell<SharedString>,
    cache_cleaning: RefCell<bool>,
    codec_status: RefCell<SharedString>,
    codec_detail: RefCell<SharedString>,
    proxy_active: RefCell<bool>,
    proxy_generating: RefCell<bool>,
    inspector_locked: RefCell<bool>,
    selected_has_next: RefCell<bool>,
    selected_has_transition: RefCell<bool>,
    selected_transition: RefCell<SharedString>,
    /// Direction and softness of the video transition at the selected cut;
    /// None when there is none.
    selected_transition_settings: RefCell<Option<prism_project::TransitionSettings>>,
    clip_start: RefCell<SharedString>,
    paired_start: RefCell<SharedString>,
    paired_source_in: RefCell<SharedString>,
    paired_duration: RefCell<SharedString>,
    clip_source_in: RefCell<SharedString>,
    clip_duration: RefCell<SharedString>,
    clip_speed: RefCell<SharedString>,
    speed_dialog_open: RefCell<bool>,
    speed_dialog_speed: RefCell<SharedString>,
    speed_dialog_duration: RefCell<SharedString>,
    speed_dialog_ripple: RefCell<bool>,
    speed_dialog_sampling: RefCell<SharedString>,
    speed_dialog_video: RefCell<bool>,
    speed_dialog_audio: RefCell<bool>,
    speed_dialog_pitch: RefCell<bool>,
    scene_dialog_open: RefCell<bool>,
    scene_dialog_sensitivity: RefCell<SharedString>,
    scene_dialog_split: RefCell<bool>,
    speed_dialog_by_duration: RefCell<bool>,
    speed_dialog_detail: RefCell<SharedString>,
    paste_attributes_open: RefCell<bool>,
    paste_attributes_removing: RefCell<bool>,
    paste_attributes_motion: RefCell<bool>,
    paste_attributes_keyframes: RefCell<bool>,
    paste_attributes_speed: RefCell<bool>,
    paste_attributes_fades: RefCell<bool>,
    paste_attributes_effects: RefCell<bool>,
    clip_transform_position_x: RefCell<SharedString>,
    clip_transform_position_y: RefCell<SharedString>,
    clip_transform_scale_x: RefCell<SharedString>,
    clip_transform_scale_y: RefCell<SharedString>,
    clip_transform_rotation: RefCell<SharedString>,
    clip_transform_anchor_x: RefCell<SharedString>,
    clip_transform_anchor_y: RefCell<SharedString>,
    clip_transform_opacity: RefCell<SharedString>,
    clip_transform_crop_left: RefCell<SharedString>,
    clip_transform_crop_top: RefCell<SharedString>,
    clip_transform_crop_right: RefCell<SharedString>,
    clip_transform_crop_bottom: RefCell<SharedString>,
    keyframe_property: RefCell<SharedString>,
    keyframe_time: RefCell<SharedString>,
    keyframe_value: RefCell<SharedString>,
    keyframe_interpolation: RefCell<SharedString>,
    source_timecode: RefCell<SharedString>,
    source_duration_label: RefCell<SharedString>,
    source_in_label: RefCell<SharedString>,
    source_out_label: RefCell<SharedString>,
    source_ratio: RefCell<f32>,
    source_in_ratio: RefCell<f32>,
    source_out_ratio: RefCell<f32>,
    source_range_label: RefCell<SharedString>,
    source_ready: RefCell<bool>,
    can_edit_av: RefCell<bool>,
    aligned_av_detail: RefCell<SharedString>,
    paired_tools_open: RefCell<bool>,
    dragging_media: RefCell<i32>,
    drag_label: RefCell<SharedString>,
    drag_x: RefCell<f32>,
    drag_y: RefCell<f32>,
    recent_projects: RefCell<ModelRc<RecentProjectItem>>,
    mixer_tracks: RefCell<ModelRc<MixerTrackItem>>,
    master_gain_db: RefCell<SharedString>,
    master_level: RefCell<f32>,
    master_hold: RefCell<f32>,
    master_level_left: RefCell<f32>,
    master_level_right: RefCell<f32>,
    master_hold_left: RefCell<f32>,
    master_hold_right: RefCell<f32>,
    master_clipped_channels: Cell<[bool; 2]>,
    master_loudness: Cell<[f32; 3]>,
    master_loudness_range: Cell<f32>,
    master_true_peak: Cell<f32>,
    master_loudness_history: RefCell<super::mixer::history::LoudnessHistory>,
    effect_catalog: RefCell<ModelRc<EffectCatalogItem>>,
    clip_effects: RefCell<ModelRc<EffectItem>>,
    colour_lut: RefCell<SharedString>,
    clip_blend_mode: RefCell<SharedString>,
    colour_lut_missing: RefCell<bool>,
    colour_lut_index: RefCell<i32>,
    colour_lut_intensity: RefCell<f32>,
    colour_clip: RefCell<bool>,
    sound_clip: RefCell<bool>,
    sound_type: RefCell<SharedString>,
    remap_clip: RefCell<bool>,
    remap_rows: RefCell<ModelRc<SharedString>>,
    remap_speeds: RefCell<ModelRc<SharedString>>,
    sound_controls: RefCell<ModelRc<f32>>,
    colour_basic: RefCell<ModelRc<f32>>,
    colour_tone: RefCell<ModelRc<f32>>,
    colour_vignette: RefCell<ModelRc<f32>>,
    colour_huesat: RefCell<ModelRc<f32>>,
    colour_secondary: RefCell<ModelRc<f32>>,
    colour_match: RefCell<ModelRc<f32>>,
    colour_curves: RefCell<ModelRc<f32>>,
    colour_wheels: RefCell<ModelRc<f32>>,
    effect_query: RefCell<SharedString>,
    selected_effect: RefCell<i32>,
    clip_fade_in: RefCell<SharedString>,
    clip_fade_out: RefCell<SharedString>,
}

#[derive(Default)]
struct Callbacks {
    palette_filter: RefCell<Option<Rc<dyn Fn() -> ()>>>,
    palette_run: RefCell<Option<Rc<dyn Fn(SharedString) -> ()>>>,
    filter_changed: RefCell<Option<Rc<dyn Fn() -> ()>>>,
    shortcuts_changed: RefCell<Option<Rc<dyn Fn() -> ()>>>,
    edit_shortcut: RefCell<Option<Rc<dyn Fn(SharedString, bool, bool, bool) -> bool>>>,
    source_seek: RefCell<Option<Rc<dyn Fn(f32) -> ()>>>,
    view_changed: RefCell<Option<Rc<dyn Fn() -> ()>>>,
    command_invoked: RefCell<Option<Rc<dyn Fn(SharedString) -> ()>>>,
    open_recent: RefCell<Option<Rc<dyn Fn(i32) -> ()>>>,
    media_dropped: RefCell<Option<Rc<dyn Fn(i32, f32, i32) -> ()>>>,
    timeline_gap_clicked: RefCell<Option<Rc<dyn Fn(f32, i32) -> ()>>>,
    media_matches: RefCell<Option<Rc<dyn Fn(SharedString, SharedString) -> bool>>>,
    media_selected: RefCell<Option<Rc<dyn Fn(i32) -> ()>>>,
    clip_selected: RefCell<Option<Rc<dyn Fn(i32) -> ()>>>,
    clip_extend_selected: RefCell<Option<Rc<dyn Fn(i32) -> ()>>>,
    clip_select_forward: RefCell<Option<Rc<dyn Fn(i32) -> ()>>>,
    timeline_marquee: RefCell<Option<Rc<dyn Fn(f32, f32, f32, f32, bool) -> ()>>>,
    clip_adjusted: RefCell<Option<Rc<dyn Fn(i32, f32, SharedString, f32) -> ()>>>,
    clip_moved_to_row: RefCell<Option<Rc<dyn Fn(i32, f32, i32, f32) -> ()>>>,
    seek: RefCell<Option<Rc<dyn Fn(f32) -> ()>>>,
    scrub: RefCell<Option<Rc<dyn Fn(f32) -> ()>>>,
    track_action: RefCell<Option<Rc<dyn Fn(i32, SharedString) -> ()>>>,
    mixer_action: RefCell<Option<Rc<dyn Fn(i32, SharedString, SharedString) -> ()>>>,
    effect_search: RefCell<Option<Rc<dyn Fn(SharedString) -> ()>>>,
    effect_edit: RefCell<Option<Rc<dyn Fn(i32, i32, SharedString) -> ()>>>,
}

pub struct Inner {
    properties: Properties,
    callbacks: Callbacks,
    window: Window,
}

/// The Studio window's state. Cloning shares it, like a component handle.
#[derive(Clone)]
pub struct PrismStudio(Rc<Inner>);

/// A handle that does not keep the window alive.
#[derive(Clone)]
pub struct Weak(RcWeak<Inner>);

impl Weak {
    pub fn upgrade(&self) -> Option<PrismStudio> {
        self.0.upgrade().map(PrismStudio)
    }
}

impl PrismStudio {
    pub fn new() -> Result<Self, PlatformError> {
        Ok(Self(Rc::new(Inner {
            properties: Properties {
                palette_open: RefCell::new(false),
                focused_panel: RefCell::new(SharedString::from("timeline")),
                maximized_panel: RefCell::new(SharedString::default()),
                maximized_workspace: RefCell::new(SharedString::default()),
                home_filter: RefCell::new(SharedString::from("")),
                palette_query: RefCell::new(SharedString::from("")),
                palette_index: RefCell::new(0),
                command_items: RefCell::new(Default::default()),
                inspector_section: RefCell::new(SharedString::from("Clip")),
                precision_open: RefCell::new(false),
                media_tools_open: RefCell::new(false),
                selected_is_audio: RefCell::new(false),
                selected_waveform: RefCell::new(Default::default()),
                selected_source_path: RefCell::new(SharedString::from("")),
                marker_label: RefCell::new(SharedString::from("")),
                export_preset_index: RefCell::new(0),
                export_format_index: RefCell::new(0),
                sequence_width: RefCell::new(1920),
                sequence_height: RefCell::new(1080),
                sequence_drop_frame: RefCell::new(false),
                sequence_drop_frame_allowed: RefCell::new(false),
                can_export: RefCell::new(false),
                export_video_summary: RefCell::new(SharedString::from("No video sequence")),
                export_audio_summary: RefCell::new(SharedString::from("No audio track")),
                export_preflight: RefCell::new(SharedString::from("Import footage to prepare an export.")),
                active_workspace: RefCell::new(SharedString::from("HOME")),
                selected_media: RefCell::new(SharedString::from("")),
                selected_media_index: RefCell::new(-1),
                selected_clip_index: RefCell::new(-1),
                selected_gap_row: RefCell::new(-1),
                selected_gap_start: RefCell::new(0.0),
                selected_gap_end: RefCell::new(0.0),
                selected_companion_index: RefCell::new(-1),
                selected_track_index: RefCell::new(-1),
                search: RefCell::new(SharedString::from("")),
                media_sort: RefCell::new(0),
                media_filter: RefCell::new(0),
                selected_media_uses: RefCell::new(0),
                workspace_status: RefCell::new(SharedString::from("Not saved")),
                source_preview_size: RefCell::new(SharedString::from("")),
                source_file_status: RefCell::new(SharedString::from("")),
                program_frame: RefCell::new(Default::default()),
                has_program_frame: RefCell::new(false),
                program_scope_mode: RefCell::new(0),
                scope_signal: RefCell::new(0),
                scope_units: RefCell::new(0),
                colour_huds: RefCell::new(5),
                show_monitor_scope: RefCell::new(false),
                source_frame: RefCell::new(Default::default()),
                has_source_frame: RefCell::new(false),
                source_detail: RefCell::new(SharedString::from("Select footage in the media browser")),
                preview_status: RefCell::new(SharedString::from("No sequence loaded")),
                playhead_ratio: RefCell::new(0.0_f32),
                playing: RefCell::new(false),
                source_playing: RefCell::new(false),
                sequence_in_ratio: RefCell::new(-1.0_f32),
                metadata_rows: RefCell::new(Default::default()),
                workspace_name: RefCell::new(SharedString::from("Editing")),
                custom_workspaces: RefCell::new(Default::default()),
                workspace_save_open: RefCell::new(false),
                workspace_save_name: RefCell::new(Default::default()),
                text_items: RefCell::new(Default::default()),
                transcript_words: RefCell::new(Default::default()),
                transcript_from: RefCell::new(-1),
                transcript_to: RefCell::new(-1),
                text_view: RefCell::new(0),
                selected_text: RefCell::new(-1),
                text_edit: RefCell::new(Default::default()),
                text_query: RefCell::new(Default::default()),
                text_replace: RefCell::new(Default::default()),
                sequence_in_label: RefCell::new(SharedString::from("—")),
                sequence_out_label: RefCell::new(SharedString::from("—")),
                sequence_range_label: RefCell::new(SharedString::from("—")),
                sequence_out_ratio: RefCell::new(-1.0_f32),
                playback_buffering: RefCell::new(false),
                timecode: RefCell::new(SharedString::from("00:00:00:00")),
                duration_label: RefCell::new(SharedString::from("00:00:00:00")),
                ruler_labels: RefCell::new(Default::default()),
                timeline_markers: RefCell::new(Default::default()),
                selected_marker_index: RefCell::new(-1),
                clip_markers: RefCell::new(Default::default()),
                selected_clip_marker_index: RefCell::new(-1),
                clip_marker_label: RefCell::new(Default::default()),
                source_marker_ratios: RefCell::new(Default::default()),
                captions: RefCell::new(Default::default()),
                caption_tracks: RefCell::new((Vec::new(), 0)),
                export_batch: RefCell::new(Vec::new()),
                caption_lanes: RefCell::new(Vec::new()),
                caption_track_shown_with: RefCell::new(None),
                caption_track_language: RefCell::new(None),
                selected_caption: RefCell::new(-1),
                caption_text: RefCell::new(Default::default()),
                caption_start: RefCell::new(Default::default()),
                caption_duration: RefCell::new(Default::default()),
                export_burn_captions: RefCell::new(false),
                export_caption_sidecar: RefCell::new(false),
                export_caption_webvtt: RefCell::new(false),
                export_caption_embed: RefCell::new(false),
                export_caption_skipped: RefCell::new(Vec::new()),
                export_loudness_index: RefCell::new(0),
                export_loudness_text: RefCell::new(Default::default()),
                timeline_transitions: RefCell::new(Default::default()),
                export_status: RefCell::new(SharedString::from("READY")),
                export_output: RefCell::new(SharedString::from("Untitled Export.mp4")),
                export_error: RefCell::new(SharedString::from("")),
                export_progress: RefCell::new(-1),
                export_can_cancel: RefCell::new(false),
                export_can_retry: RefCell::new(false),
                export_can_remove: RefCell::new(false),
                has_project: RefCell::new(false),
                project_name: RefCell::new(SharedString::from("Untitled")),
                project_path: RefCell::new(SharedString::from("")),
                project_summary: RefCell::new(SharedString::from("Ready when you are")),
                feedback: RefCell::new(SharedString::from("")),
                media_count: RefCell::new(0),
                clip_count: RefCell::new(0),
                media_items: RefCell::new(Default::default()),
                media_cards: RefCell::new(Default::default()),
                timeline_clips: RefCell::new(Default::default()),
                selected_clips: RefCell::new(Default::default()),
                extend_selection: RefCell::new(Default::default()),
                select_single_clip: RefCell::new(false),
                shortcut_capture: RefCell::new(SharedString::default()),
                linked_selection: RefCell::new(true),
                floating_panels: RefCell::new(Vec::new()),
                moved_panels: RefCell::new(std::collections::BTreeMap::new()),
                panel_order: RefCell::new(Vec::new()),
                tracks: RefCell::new(Default::default()),
                video_track_count: RefCell::new(Default::default()),
                track_targets: RefCell::new(Default::default()),
                source_patches: Cell::new([None; 2]),
                monitor_height: RefCell::new(330.0_f32),
                compact_mode: RefCell::new(false),
                layout_preset: RefCell::new(SharedString::from("Editing")),
                browser_tab: RefCell::new(SharedString::from("Media")),
                inspector_tab: RefCell::new(SharedString::from("Properties")),
                keyboard_preset: RefCell::new(SharedString::from("Premiere")),
                shortcut_query: RefCell::new(SharedString::from("")),
                shortcut_items: RefCell::new(Default::default()),
                inspector_open: RefCell::new(true),
                show_safe_guides: RefCell::new(false),
                custom_guides: RefCell::new(Vec::new()),
                custom_guides_shown: RefCell::new(true),
                custom_guides_locked: RefCell::new(false),
                show_matte: RefCell::new(false),
                program_on_gpu: RefCell::new(false),
                program_loop: RefCell::new(false),
                program_ganged_source: RefCell::new(false),
                program_buttons: RefCell::new(None),
                playback_resolution: RefCell::new(super::playback_resolution::PlaybackResolution::Full),
                source_playback_resolution: RefCell::new(super::playback_resolution::PlaybackResolution::Full),
                dropped_video_frames: Cell::new(0),
                dropped_source_frames: Cell::new(0),
                active_tool: RefCell::new(SharedString::from("V")),
                snap_enabled: RefCell::new(true),
                show_work_area: Cell::new(true),
                show_program_captions: Cell::new(true),
                caption_size: Cell::new(prism_export::CaptionSize::Standard as u8),
                export_loudness_custom: Cell::new(super::loudness_ui::DEFAULT_CUSTOM),
                export_loudness_report: Cell::new(false),
                export_loudness_limiter: Cell::new(false),
                export_render_on_gpu: Cell::new(true),
                export_alpha: Cell::new(false),
                export_stems: Cell::new(prism_export::StemSet::None),
                export_stems_in_file: Cell::new(false),
                interpret_open: Cell::new(false),
                interpret_choice: Cell::new(0),
                interpret_aspect_choice: Cell::new(0),
                interpret_assume_rate: Cell::new(false),
                interpret_rate: RefCell::new(String::new()),
                interpret_file_rate: RefCell::new(String::new()),
                preferences_open: Cell::new(false),
                preferences_section: RefCell::new(SharedString::from("general")),
                sound_match_targets: Cell::new(super::sound_ui::match_loudness::DEFAULT_TARGETS),
                colour_picking: Cell::new(false),
                colour_pick_effect: Cell::new(None),
                keyframe_ease: Cell::new(prism_project::BezierEase::SMOOTH),
                graph_filter: RefCell::new(String::new()),
                graph_animated_only: Cell::new(false),
                title_style_draft: RefCell::new(prism_project::TitleStyle::DEFAULT),
                title_shadow_color: RefCell::new("#000000C0".to_owned()),
                text_match_case: Cell::new(true),
                own_presets: RefCell::new(Vec::new()),
                record_armed: RefCell::new(Vec::new()),
                track_loudness: RefCell::new(std::collections::BTreeMap::new()),
                mix_loudness: Cell::new(prism_audio::LoudnessLevels::default()),
                loudness_source: Cell::new(None),
                input_recording: RefCell::new(SharedString::default()),
                sound_match_text: RefCell::new(Default::default()),
                sound_hum_text: RefCell::new(Default::default()),
                sound_tag_text: RefCell::new(Default::default()),
                caption_background: Cell::new(true),
                caption_alignment: Cell::new(1),
                timeline_zoom: RefCell::new(1.0_f32),
                timeline_offset: RefCell::new(0.0_f32),
                can_undo: RefCell::new(false),
                can_redo: RefCell::new(false),
                history_items: RefCell::new(Default::default()),
                event_items: RefCell::new(Default::default()),
                sequence_name: RefCell::new(SharedString::from("Main sequence")),
                sequence_tab_names: RefCell::new(Default::default()),
                sequence_tab: RefCell::new(0),
                sequence_dialog: RefCell::new(Default::default()),
                sequence_dialog_name: RefCell::new(Default::default()),
                sequence_dialog_detail: RefCell::new(Default::default()),
                track_heights: RefCell::new(std::collections::BTreeMap::new()),
                renaming_track: RefCell::new(-1),
                inspector_name: RefCell::new(SharedString::from("")),
                inspector_track: RefCell::new(SharedString::from("")),
                inspector_path: RefCell::new(SharedString::from("")),
                selected_title_index: RefCell::new(-1),
                title_text: RefCell::new(SharedString::from("")),
                title_font_family: RefCell::new(SharedString::from("Inter")),
                title_font_size: RefCell::new(SharedString::from("64")),
                title_font_weight: RefCell::new(SharedString::from("Bold")),
                title_alignment: RefCell::new(SharedString::from("Center")),
                title_fill: RefCell::new(SharedString::from("#FFFFFFFF")),
                title_stroke_enabled: RefCell::new(false),
                title_stroke_color: RefCell::new(SharedString::from("#000000FF")),
                title_stroke_width: RefCell::new(SharedString::from("2")),
                title_background_enabled: RefCell::new(false),
                title_background: RefCell::new(SharedString::from("#00000080")),
                title_start: RefCell::new(SharedString::from("0")),
                title_duration: RefCell::new(SharedString::from("3")),
                title_count: RefCell::new(0),
                selected_proxy: RefCell::new(SharedString::from("")),
                proxy_status: RefCell::new(SharedString::from("MISSING")),
                recovery_count: RefCell::new(0),
                recovery_revision: RefCell::new(SharedString::from("")),
                recovery_path: RefCell::new(SharedString::from("")),
                autosave_status: RefCell::new(SharedString::from("UNAVAILABLE")),
                autosave_enabled: RefCell::new(false),
                autosave_retention: RefCell::new(5),
                media_task_status: RefCell::new(SharedString::from("IDLE")),
                media_task_detail: RefCell::new(SharedString::from("0/0 previews")),
                media_task_pending: RefCell::new(0),
                cache_status: RefCell::new(SharedString::from("UNAVAILABLE")),
                cache_detail: RefCell::new(SharedString::from("Save the project to enable its derived cache")),
                cache_cleaning: RefCell::new(false),
                codec_status: RefCell::new(SharedString::from("UNCHECKED")),
                codec_detail: RefCell::new(SharedString::from("Media runtime has not been checked")),
                proxy_active: RefCell::new(false),
                proxy_generating: RefCell::new(false),
                inspector_locked: RefCell::new(false),
                selected_has_next: RefCell::new(false),
                selected_has_transition: RefCell::new(false),
                selected_transition: RefCell::new(SharedString::default()),
                selected_transition_settings: RefCell::new(None),
                clip_start: RefCell::new(SharedString::from("0")),
                paired_start: RefCell::new(SharedString::from("0")),
                paired_source_in: RefCell::new(SharedString::from("0")),
                paired_duration: RefCell::new(SharedString::from("0")),
                clip_source_in: RefCell::new(SharedString::from("0")),
                clip_duration: RefCell::new(SharedString::from("0")),
                clip_speed: RefCell::new(SharedString::from("100%")),
                speed_dialog_open: RefCell::new(false),
                speed_dialog_speed: RefCell::new(Default::default()),
                speed_dialog_duration: RefCell::new(Default::default()),
                speed_dialog_ripple: RefCell::new(false),
                speed_dialog_sampling: RefCell::new(Default::default()),
                speed_dialog_video: RefCell::new(false),
                speed_dialog_audio: RefCell::new(false),
                speed_dialog_pitch: RefCell::new(true),
                scene_dialog_open: RefCell::new(false),
                scene_dialog_sensitivity: RefCell::new("medium".into()),
                scene_dialog_split: RefCell::new(true),
                speed_dialog_by_duration: RefCell::new(false),
                speed_dialog_detail: RefCell::new(Default::default()),
                paste_attributes_open: RefCell::new(false),
                paste_attributes_removing: RefCell::new(false),
                paste_attributes_motion: RefCell::new(true),
                paste_attributes_keyframes: RefCell::new(true),
                paste_attributes_speed: RefCell::new(true),
                paste_attributes_fades: RefCell::new(true),
                paste_attributes_effects: RefCell::new(false),
                clip_transform_position_x: RefCell::new(SharedString::from("0")),
                clip_transform_position_y: RefCell::new(SharedString::from("0")),
                clip_transform_scale_x: RefCell::new(SharedString::from("1")),
                clip_transform_scale_y: RefCell::new(SharedString::from("1")),
                clip_transform_rotation: RefCell::new(SharedString::from("0")),
                clip_transform_anchor_x: RefCell::new(SharedString::from("0.5")),
                clip_transform_anchor_y: RefCell::new(SharedString::from("0.5")),
                clip_transform_opacity: RefCell::new(SharedString::from("1")),
                clip_transform_crop_left: RefCell::new(SharedString::from("0")),
                clip_transform_crop_top: RefCell::new(SharedString::from("0")),
                clip_transform_crop_right: RefCell::new(SharedString::from("0")),
                clip_transform_crop_bottom: RefCell::new(SharedString::from("0")),
                keyframe_property: RefCell::new(SharedString::from("opacity")),
                keyframe_time: RefCell::new(SharedString::from("0")),
                keyframe_value: RefCell::new(SharedString::from("1")),
                keyframe_interpolation: RefCell::new(SharedString::from("linear")),
                source_timecode: RefCell::new(SharedString::from("00:00:00:00")),
                source_duration_label: RefCell::new(SharedString::from("00:00:00:00")),
                source_in_label: RefCell::new(SharedString::from("—")),
                source_out_label: RefCell::new(SharedString::from("—")),
                source_ratio: RefCell::new(0.0_f32),
                source_in_ratio: RefCell::new(0.0_f32),
                source_out_ratio: RefCell::new(0.0_f32),
                source_range_label: RefCell::new(SharedString::from("—")),
                source_ready: RefCell::new(false),
                can_edit_av: RefCell::new(false),
                aligned_av_detail: RefCell::new(SharedString::from("Select a timeline clip")),
                paired_tools_open: RefCell::new(false),
                dragging_media: RefCell::new(-1),
                drag_label: RefCell::new(Default::default()),
                drag_x: RefCell::new(Default::default()),
                drag_y: RefCell::new(Default::default()),
                recent_projects: RefCell::new(Default::default()),
                mixer_tracks: RefCell::new(Default::default()),
                master_gain_db: RefCell::new(SharedString::from("0.0 dB")),
                master_level: RefCell::new(Default::default()),
                master_hold: RefCell::new(Default::default()),
                master_level_left: RefCell::new(Default::default()),
                master_level_right: RefCell::new(Default::default()),
                master_hold_left: RefCell::new(Default::default()),
                master_hold_right: RefCell::new(Default::default()),
                master_clipped_channels: Cell::new([false; 2]),
                master_loudness: Cell::new([f32::NEG_INFINITY; 3]),
                master_loudness_range: Cell::new(0.0),
                master_true_peak: Cell::new(f32::NEG_INFINITY),
                master_loudness_history: RefCell::new(Default::default()),
                effect_catalog: RefCell::new(Default::default()),
                clip_effects: RefCell::new(Default::default()),
                colour_lut: RefCell::new(Default::default()),
                clip_blend_mode: RefCell::new(Default::default()),
                colour_lut_missing: RefCell::new(false),
                colour_lut_index: RefCell::new(-1),
                colour_lut_intensity: RefCell::new(1.0),
                colour_clip: RefCell::new(false),
                sound_clip: RefCell::new(false),
                sound_type: RefCell::new(Default::default()),
                remap_clip: RefCell::new(false),
                remap_rows: RefCell::new(Default::default()),
                remap_speeds: RefCell::new(Default::default()),
                sound_controls: RefCell::new(Default::default()),
                colour_basic: RefCell::new(Default::default()),
                colour_tone: RefCell::new(Default::default()),
                colour_vignette: RefCell::new(Default::default()),
                colour_huesat: RefCell::new(Default::default()),
                colour_secondary: RefCell::new(Default::default()),
                colour_match: RefCell::new(Default::default()),
                colour_curves: RefCell::new(Default::default()),
                colour_wheels: RefCell::new(Default::default()),
                effect_query: RefCell::new(Default::default()),
                selected_effect: RefCell::new(-1),
                clip_fade_in: RefCell::new(SharedString::from("0")),
                clip_fade_out: RefCell::new(SharedString::from("0")),
            },
            callbacks: Callbacks::default(),
            window: Window::default(),
        })))
    }

    pub fn as_weak(&self) -> Weak {
        Weak(Rc::downgrade(&self.0))
    }

    pub fn window(&self) -> &Window {
        &self.0.window
    }
    pub fn get_palette_open(&self) -> bool { self.0.properties.palette_open.borrow().clone() }
    pub fn set_palette_open(&self, value: bool) { *self.0.properties.palette_open.borrow_mut() = value; }
    pub fn get_focused_panel(&self) -> SharedString { self.0.properties.focused_panel.borrow().clone() }
    pub fn set_focused_panel(&self, value: SharedString) { *self.0.properties.focused_panel.borrow_mut() = value; }
    /// The Edit panel group filling the workspace (`upper`, `program`, `lower` or `timeline`), or empty.
    pub fn get_maximized_panel(&self) -> SharedString { self.0.properties.maximized_panel.borrow().clone() }
    pub fn set_maximized_panel(&self, value: SharedString) { *self.0.properties.maximized_panel.borrow_mut() = value; }
    /// The workspace (`EDIT` or `COLOUR`) whose group is maximized (#654).
    pub fn get_maximized_workspace(&self) -> SharedString { self.0.properties.maximized_workspace.borrow().clone() }
    pub fn set_maximized_workspace(&self, value: SharedString) { *self.0.properties.maximized_workspace.borrow_mut() = value; }
    pub fn get_home_filter(&self) -> SharedString { self.0.properties.home_filter.borrow().clone() }
    pub fn set_home_filter(&self, value: SharedString) { *self.0.properties.home_filter.borrow_mut() = value; }
    pub fn get_palette_query(&self) -> SharedString { self.0.properties.palette_query.borrow().clone() }
    pub fn set_palette_query(&self, value: SharedString) { *self.0.properties.palette_query.borrow_mut() = value; }
    pub fn get_palette_index(&self) -> i32 { self.0.properties.palette_index.borrow().clone() }
    pub fn set_palette_index(&self, value: i32) { *self.0.properties.palette_index.borrow_mut() = value; }
    pub fn get_command_items(&self) -> ModelRc<CommandItem> { self.0.properties.command_items.borrow().clone() }
    pub fn set_command_items(&self, value: ModelRc<CommandItem>) { *self.0.properties.command_items.borrow_mut() = value; }
    pub fn get_inspector_section(&self) -> SharedString { self.0.properties.inspector_section.borrow().clone() }
    pub fn set_inspector_section(&self, value: SharedString) { *self.0.properties.inspector_section.borrow_mut() = value; }
    pub fn get_precision_open(&self) -> bool { self.0.properties.precision_open.borrow().clone() }
    pub fn set_precision_open(&self, value: bool) { *self.0.properties.precision_open.borrow_mut() = value; }
    pub fn get_media_tools_open(&self) -> bool { self.0.properties.media_tools_open.borrow().clone() }
    pub fn set_media_tools_open(&self, value: bool) { *self.0.properties.media_tools_open.borrow_mut() = value; }
    pub fn get_selected_is_audio(&self) -> bool { self.0.properties.selected_is_audio.borrow().clone() }
    pub fn set_selected_is_audio(&self, value: bool) { *self.0.properties.selected_is_audio.borrow_mut() = value; }
    pub fn get_selected_waveform(&self) -> ModelRc<f32> { self.0.properties.selected_waveform.borrow().clone() }
    pub fn set_selected_waveform(&self, value: ModelRc<f32>) { *self.0.properties.selected_waveform.borrow_mut() = value; }
    pub fn get_selected_source_path(&self) -> SharedString { self.0.properties.selected_source_path.borrow().clone() }
    pub fn set_selected_source_path(&self, value: SharedString) { *self.0.properties.selected_source_path.borrow_mut() = value; }
    pub fn get_marker_label(&self) -> SharedString { self.0.properties.marker_label.borrow().clone() }
    pub fn set_marker_label(&self, value: SharedString) { *self.0.properties.marker_label.borrow_mut() = value; }
    pub fn get_export_preset_index(&self) -> i32 { self.0.properties.export_preset_index.borrow().clone() }
    pub fn set_export_preset_index(&self, value: i32) { *self.0.properties.export_preset_index.borrow_mut() = value; }
    pub fn get_export_format_index(&self) -> i32 { *self.0.properties.export_format_index.borrow() }
    pub fn set_export_format_index(&self, value: i32) { *self.0.properties.export_format_index.borrow_mut() = value; }
    /// The format chosen in the Export panel (`docs/QUESTIONS.md`, "Export formats").
    pub fn export_format(&self) -> prism_export::ExportFormat {
        usize::try_from(self.get_export_format_index())
            .ok()
            .and_then(|index| prism_export::ExportFormat::ALL.get(index).copied())
            .unwrap_or_default()
    }
    pub fn get_sequence_width(&self) -> i32 { self.0.properties.sequence_width.borrow().clone() }
    pub fn set_sequence_width(&self, value: i32) { *self.0.properties.sequence_width.borrow_mut() = value; }
    pub fn get_sequence_height(&self) -> i32 { self.0.properties.sequence_height.borrow().clone() }
    pub fn set_sequence_height(&self, value: i32) { *self.0.properties.sequence_height.borrow_mut() = value; }
    pub fn get_sequence_drop_frame(&self) -> bool { self.0.properties.sequence_drop_frame.borrow().clone() }
    pub fn set_sequence_drop_frame(&self, value: bool) { *self.0.properties.sequence_drop_frame.borrow_mut() = value; }
    pub fn get_sequence_drop_frame_allowed(&self) -> bool { self.0.properties.sequence_drop_frame_allowed.borrow().clone() }
    pub fn set_sequence_drop_frame_allowed(&self, value: bool) { *self.0.properties.sequence_drop_frame_allowed.borrow_mut() = value; }
    pub fn get_can_export(&self) -> bool { self.0.properties.can_export.borrow().clone() }
    pub fn set_can_export(&self, value: bool) { *self.0.properties.can_export.borrow_mut() = value; }
    pub fn get_export_video_summary(&self) -> SharedString { self.0.properties.export_video_summary.borrow().clone() }
    pub fn set_export_video_summary(&self, value: SharedString) { *self.0.properties.export_video_summary.borrow_mut() = value; }
    pub fn get_export_audio_summary(&self) -> SharedString { self.0.properties.export_audio_summary.borrow().clone() }
    pub fn set_export_audio_summary(&self, value: SharedString) { *self.0.properties.export_audio_summary.borrow_mut() = value; }
    pub fn get_export_preflight(&self) -> SharedString { self.0.properties.export_preflight.borrow().clone() }
    pub fn set_export_preflight(&self, value: SharedString) { *self.0.properties.export_preflight.borrow_mut() = value; }
    pub fn get_active_workspace(&self) -> SharedString { self.0.properties.active_workspace.borrow().clone() }
    pub fn set_active_workspace(&self, value: SharedString) { *self.0.properties.active_workspace.borrow_mut() = value; }
    pub fn get_selected_media(&self) -> SharedString { self.0.properties.selected_media.borrow().clone() }
    pub fn set_selected_media(&self, value: SharedString) { *self.0.properties.selected_media.borrow_mut() = value; }
    pub fn get_selected_media_index(&self) -> i32 { self.0.properties.selected_media_index.borrow().clone() }
    pub fn set_selected_media_index(&self, value: i32) { *self.0.properties.selected_media_index.borrow_mut() = value; }
    pub fn get_selected_clip_index(&self) -> i32 { self.0.properties.selected_clip_index.borrow().clone() }
    pub fn set_selected_clip_index(&self, value: i32) { *self.0.properties.selected_clip_index.borrow_mut() = value; }
    pub fn get_selected_gap_row(&self) -> i32 { self.0.properties.selected_gap_row.borrow().clone() }
    pub fn set_selected_gap_row(&self, value: i32) { *self.0.properties.selected_gap_row.borrow_mut() = value; }
    pub fn get_selected_gap_start(&self) -> f32 { self.0.properties.selected_gap_start.borrow().clone() }
    pub fn set_selected_gap_start(&self, value: f32) { *self.0.properties.selected_gap_start.borrow_mut() = value; }
    pub fn get_selected_gap_end(&self) -> f32 { self.0.properties.selected_gap_end.borrow().clone() }
    pub fn set_selected_gap_end(&self, value: f32) { *self.0.properties.selected_gap_end.borrow_mut() = value; }
    pub fn get_selected_companion_index(&self) -> i32 { self.0.properties.selected_companion_index.borrow().clone() }
    pub fn set_selected_companion_index(&self, value: i32) { *self.0.properties.selected_companion_index.borrow_mut() = value; }
    pub fn get_selected_track_index(&self) -> i32 { self.0.properties.selected_track_index.borrow().clone() }
    pub fn set_selected_track_index(&self, value: i32) { *self.0.properties.selected_track_index.borrow_mut() = value; }
    pub fn get_search(&self) -> SharedString { self.0.properties.search.borrow().clone() }
    pub fn set_search(&self, value: SharedString) { *self.0.properties.search.borrow_mut() = value; }
    pub fn get_media_sort(&self) -> i32 { self.0.properties.media_sort.borrow().clone() }
    pub fn set_media_sort(&self, value: i32) { *self.0.properties.media_sort.borrow_mut() = value; }
    pub fn get_media_filter(&self) -> i32 { self.0.properties.media_filter.borrow().clone() }
    pub fn set_media_filter(&self, value: i32) { *self.0.properties.media_filter.borrow_mut() = value; }
    pub fn get_selected_media_uses(&self) -> i32 { self.0.properties.selected_media_uses.borrow().clone() }
    pub fn set_selected_media_uses(&self, value: i32) { *self.0.properties.selected_media_uses.borrow_mut() = value; }
    pub fn get_workspace_status(&self) -> SharedString { self.0.properties.workspace_status.borrow().clone() }
    pub fn set_workspace_status(&self, value: SharedString) { *self.0.properties.workspace_status.borrow_mut() = value; }
    pub fn get_source_preview_size(&self) -> SharedString { self.0.properties.source_preview_size.borrow().clone() }
    pub fn set_source_preview_size(&self, value: SharedString) { *self.0.properties.source_preview_size.borrow_mut() = value; }
    pub fn get_source_file_status(&self) -> SharedString { self.0.properties.source_file_status.borrow().clone() }
    pub fn set_source_file_status(&self, value: SharedString) { *self.0.properties.source_file_status.borrow_mut() = value; }
    pub fn get_program_frame(&self) -> Image { self.0.properties.program_frame.borrow().clone() }
    pub fn set_program_frame(&self, value: Image) { *self.0.properties.program_frame.borrow_mut() = value; }
    pub fn get_has_program_frame(&self) -> bool { self.0.properties.has_program_frame.borrow().clone() }
    pub fn set_has_program_frame(&self, value: bool) { *self.0.properties.has_program_frame.borrow_mut() = value; }
    pub fn get_program_scope_mode(&self) -> i32 { self.0.properties.program_scope_mode.borrow().clone() }
    pub fn set_program_scope_mode(&self, value: i32) { *self.0.properties.program_scope_mode.borrow_mut() = value; }
    pub fn get_scope_signal(&self) -> i32 { self.0.properties.scope_signal.borrow().clone() }
    pub fn set_scope_signal(&self, value: i32) { *self.0.properties.scope_signal.borrow_mut() = value; }
    pub fn get_scope_units(&self) -> i32 { self.0.properties.scope_units.borrow().clone() }
    pub fn set_scope_units(&self, value: i32) { *self.0.properties.scope_units.borrow_mut() = value; }
    pub fn get_colour_huds(&self) -> i32 { self.0.properties.colour_huds.borrow().clone() }
    pub fn set_colour_huds(&self, value: i32) { *self.0.properties.colour_huds.borrow_mut() = value; }
    pub fn get_show_monitor_scope(&self) -> bool { self.0.properties.show_monitor_scope.borrow().clone() }
    pub fn set_show_monitor_scope(&self, value: bool) { *self.0.properties.show_monitor_scope.borrow_mut() = value; }
    pub fn get_source_frame(&self) -> Image { self.0.properties.source_frame.borrow().clone() }
    pub fn set_source_frame(&self, value: Image) { *self.0.properties.source_frame.borrow_mut() = value; }
    pub fn get_has_source_frame(&self) -> bool { self.0.properties.has_source_frame.borrow().clone() }
    pub fn set_has_source_frame(&self, value: bool) { *self.0.properties.has_source_frame.borrow_mut() = value; }
    pub fn get_source_detail(&self) -> SharedString { self.0.properties.source_detail.borrow().clone() }
    pub fn set_source_detail(&self, value: SharedString) { *self.0.properties.source_detail.borrow_mut() = value; }
    pub fn get_preview_status(&self) -> SharedString { self.0.properties.preview_status.borrow().clone() }
    pub fn set_preview_status(&self, value: SharedString) { *self.0.properties.preview_status.borrow_mut() = value; }
    pub fn get_playhead_ratio(&self) -> f32 { self.0.properties.playhead_ratio.borrow().clone() }
    pub fn set_playhead_ratio(&self, value: f32) { *self.0.properties.playhead_ratio.borrow_mut() = value; }
    pub fn get_playing(&self) -> bool { self.0.properties.playing.borrow().clone() }
    pub fn set_playing(&self, value: bool) { *self.0.properties.playing.borrow_mut() = value; }
    pub fn get_source_playing(&self) -> bool { self.0.properties.source_playing.borrow().clone() }
    pub fn set_source_playing(&self, value: bool) { *self.0.properties.source_playing.borrow_mut() = value; }
    pub fn get_sequence_in_label(&self) -> SharedString { self.0.properties.sequence_in_label.borrow().clone() }
    pub fn set_sequence_in_label(&self, value: SharedString) { *self.0.properties.sequence_in_label.borrow_mut() = value; }
    pub fn get_sequence_out_label(&self) -> SharedString { self.0.properties.sequence_out_label.borrow().clone() }
    pub fn set_sequence_out_label(&self, value: SharedString) { *self.0.properties.sequence_out_label.borrow_mut() = value; }
    pub fn get_sequence_range_label(&self) -> SharedString { self.0.properties.sequence_range_label.borrow().clone() }
    pub fn set_sequence_range_label(&self, value: SharedString) { *self.0.properties.sequence_range_label.borrow_mut() = value; }
    pub fn get_text_items(&self) -> ModelRc<TextItem> { self.0.properties.text_items.borrow().clone() }
    pub fn set_text_items(&self, value: ModelRc<TextItem>) { *self.0.properties.text_items.borrow_mut() = value; }
    pub fn get_transcript_words(&self) -> ModelRc<TranscriptWordItem> { self.0.properties.transcript_words.borrow().clone() }
    pub fn set_transcript_words(&self, value: ModelRc<TranscriptWordItem>) { *self.0.properties.transcript_words.borrow_mut() = value; }
    pub fn get_transcript_from(&self) -> i32 { self.0.properties.transcript_from.borrow().clone() }
    pub fn set_transcript_from(&self, value: i32) { *self.0.properties.transcript_from.borrow_mut() = value; }
    pub fn get_transcript_to(&self) -> i32 { self.0.properties.transcript_to.borrow().clone() }
    pub fn set_transcript_to(&self, value: i32) { *self.0.properties.transcript_to.borrow_mut() = value; }
    pub fn get_text_view(&self) -> i32 { self.0.properties.text_view.borrow().clone() }
    pub fn set_text_view(&self, value: i32) { *self.0.properties.text_view.borrow_mut() = value; }
    pub fn get_selected_text(&self) -> i32 { self.0.properties.selected_text.borrow().clone() }
    pub fn set_selected_text(&self, value: i32) { *self.0.properties.selected_text.borrow_mut() = value; }
    pub fn get_text_edit(&self) -> SharedString { self.0.properties.text_edit.borrow().clone() }
    pub fn set_text_edit(&self, value: SharedString) { *self.0.properties.text_edit.borrow_mut() = value; }
    pub fn get_text_query(&self) -> SharedString { self.0.properties.text_query.borrow().clone() }
    pub fn set_text_query(&self, value: SharedString) { *self.0.properties.text_query.borrow_mut() = value; }
    pub fn get_text_replace(&self) -> SharedString { self.0.properties.text_replace.borrow().clone() }
    pub fn set_text_replace(&self, value: SharedString) { *self.0.properties.text_replace.borrow_mut() = value; }
    pub fn get_custom_workspaces(&self) -> ModelRc<SharedString> { self.0.properties.custom_workspaces.borrow().clone() }
    pub fn set_custom_workspaces(&self, value: ModelRc<SharedString>) { *self.0.properties.custom_workspaces.borrow_mut() = value; }
    pub fn get_workspace_save_open(&self) -> bool { self.0.properties.workspace_save_open.borrow().clone() }
    pub fn set_workspace_save_open(&self, value: bool) { *self.0.properties.workspace_save_open.borrow_mut() = value; }
    pub fn get_workspace_save_name(&self) -> SharedString { self.0.properties.workspace_save_name.borrow().clone() }
    pub fn set_workspace_save_name(&self, value: SharedString) { *self.0.properties.workspace_save_name.borrow_mut() = value; }
    pub fn get_workspace_name(&self) -> SharedString { self.0.properties.workspace_name.borrow().clone() }
    pub fn set_workspace_name(&self, value: SharedString) { *self.0.properties.workspace_name.borrow_mut() = value; }
    pub fn get_metadata_rows(&self) -> ModelRc<MetadataRow> { self.0.properties.metadata_rows.borrow().clone() }
    pub fn set_metadata_rows(&self, value: ModelRc<MetadataRow>) { *self.0.properties.metadata_rows.borrow_mut() = value; }
    pub fn get_sequence_in_ratio(&self) -> f32 { self.0.properties.sequence_in_ratio.borrow().clone() }
    pub fn set_sequence_in_ratio(&self, value: f32) { *self.0.properties.sequence_in_ratio.borrow_mut() = value; }
    pub fn get_sequence_out_ratio(&self) -> f32 { self.0.properties.sequence_out_ratio.borrow().clone() }
    pub fn set_sequence_out_ratio(&self, value: f32) { *self.0.properties.sequence_out_ratio.borrow_mut() = value; }
    pub fn get_playback_buffering(&self) -> bool { self.0.properties.playback_buffering.borrow().clone() }
    pub fn set_playback_buffering(&self, value: bool) { *self.0.properties.playback_buffering.borrow_mut() = value; }
    pub fn get_timecode(&self) -> SharedString { self.0.properties.timecode.borrow().clone() }
    pub fn set_timecode(&self, value: SharedString) { *self.0.properties.timecode.borrow_mut() = value; }
    pub fn get_duration_label(&self) -> SharedString { self.0.properties.duration_label.borrow().clone() }
    pub fn set_duration_label(&self, value: SharedString) { *self.0.properties.duration_label.borrow_mut() = value; }
    pub fn get_ruler_labels(&self) -> ModelRc<SharedString> { self.0.properties.ruler_labels.borrow().clone() }
    pub fn set_ruler_labels(&self, value: ModelRc<SharedString>) { *self.0.properties.ruler_labels.borrow_mut() = value; }
    pub fn get_timeline_markers(&self) -> ModelRc<TimelineMarkerItem> { self.0.properties.timeline_markers.borrow().clone() }
    pub fn set_timeline_markers(&self, value: ModelRc<TimelineMarkerItem>) { *self.0.properties.timeline_markers.borrow_mut() = value; }
    pub fn get_selected_marker_index(&self) -> i32 { self.0.properties.selected_marker_index.borrow().clone() }
    pub fn set_selected_marker_index(&self, value: i32) { *self.0.properties.selected_marker_index.borrow_mut() = value; }
    pub fn get_clip_markers(&self) -> ModelRc<ClipMarkerItem> { self.0.properties.clip_markers.borrow().clone() }
    pub fn set_clip_markers(&self, value: ModelRc<ClipMarkerItem>) { *self.0.properties.clip_markers.borrow_mut() = value; }
    pub fn get_selected_clip_marker_index(&self) -> i32 { self.0.properties.selected_clip_marker_index.borrow().clone() }
    pub fn set_selected_clip_marker_index(&self, value: i32) { *self.0.properties.selected_clip_marker_index.borrow_mut() = value; }
    pub fn get_clip_marker_label(&self) -> SharedString { self.0.properties.clip_marker_label.borrow().clone() }
    pub fn set_clip_marker_label(&self, value: SharedString) { *self.0.properties.clip_marker_label.borrow_mut() = value; }
    pub fn get_source_marker_ratios(&self) -> ModelRc<MarkerFlag> { self.0.properties.source_marker_ratios.borrow().clone() }
    pub fn set_source_marker_ratios(&self, value: ModelRc<MarkerFlag>) { *self.0.properties.source_marker_ratios.borrow_mut() = value; }
    pub fn get_captions(&self) -> ModelRc<CaptionItem> { self.0.properties.captions.borrow().clone() }
    pub fn set_captions(&self, value: ModelRc<CaptionItem>) { *self.0.properties.captions.borrow_mut() = value; }
    /// The export queue's rows.
    pub fn export_batch(&self) -> Vec<ExportBatchItem> { self.0.properties.export_batch.borrow().clone() }
    pub fn set_export_batch(&self, value: Vec<ExportBatchItem>) { *self.0.properties.export_batch.borrow_mut() = value; }
    /// The active sequence's caption track names and the active one's position.
    pub fn caption_tracks(&self) -> (Vec<String>, usize) { self.0.properties.caption_tracks.borrow().clone() }
    pub fn set_caption_tracks(&self, value: (Vec<String>, usize)) { *self.0.properties.caption_tracks.borrow_mut() = value; }
    /// The other caption tracks that have captions: each track's position and its captions.
    pub fn caption_lanes(&self) -> Vec<(usize, Vec<CaptionItem>)> { self.0.properties.caption_lanes.borrow().clone() }
    pub fn set_caption_lanes(&self, value: Vec<(usize, Vec<CaptionItem>)>) { *self.0.properties.caption_lanes.borrow_mut() = value; }
    /// The caption track shown with the active one, if any.
    pub fn caption_track_shown_with(&self) -> Option<usize> { *self.0.properties.caption_track_shown_with.borrow() }
    pub fn set_caption_track_shown_with(&self, value: Option<usize>) { *self.0.properties.caption_track_shown_with.borrow_mut() = value; }
    /// The active caption track's language code, if set.
    pub fn caption_track_language(&self) -> Option<String> { self.0.properties.caption_track_language.borrow().clone() }
    pub fn set_caption_track_language(&self, value: Option<String>) { *self.0.properties.caption_track_language.borrow_mut() = value; }
    pub fn get_selected_caption(&self) -> i32 { self.0.properties.selected_caption.borrow().clone() }
    pub fn set_selected_caption(&self, value: i32) { *self.0.properties.selected_caption.borrow_mut() = value; }
    pub fn get_caption_text(&self) -> SharedString { self.0.properties.caption_text.borrow().clone() }
    pub fn set_caption_text(&self, value: SharedString) { *self.0.properties.caption_text.borrow_mut() = value; }
    pub fn get_caption_start(&self) -> SharedString { self.0.properties.caption_start.borrow().clone() }
    pub fn set_caption_start(&self, value: SharedString) { *self.0.properties.caption_start.borrow_mut() = value; }
    pub fn get_caption_duration(&self) -> SharedString { self.0.properties.caption_duration.borrow().clone() }
    pub fn set_caption_duration(&self, value: SharedString) { *self.0.properties.caption_duration.borrow_mut() = value; }
    pub fn get_export_burn_captions(&self) -> bool { self.0.properties.export_burn_captions.borrow().clone() }
    pub fn set_export_burn_captions(&self, value: bool) { *self.0.properties.export_burn_captions.borrow_mut() = value; }
    pub fn get_export_caption_sidecar(&self) -> bool { self.0.properties.export_caption_sidecar.borrow().clone() }
    pub fn set_export_caption_sidecar(&self, value: bool) { *self.0.properties.export_caption_sidecar.borrow_mut() = value; }
    pub fn get_export_caption_webvtt(&self) -> bool { *self.0.properties.export_caption_webvtt.borrow() }
    pub fn set_export_caption_webvtt(&self, value: bool) { *self.0.properties.export_caption_webvtt.borrow_mut() = value; }
    pub fn get_export_caption_embed(&self) -> bool { *self.0.properties.export_caption_embed.borrow() }
    pub fn set_export_caption_embed(&self, value: bool) { *self.0.properties.export_caption_embed.borrow_mut() = value; }
    /// The caption tracks, by name, left out of the export's caption files and subtitle streams.
    pub fn export_caption_skipped(&self) -> Vec<String> { self.0.properties.export_caption_skipped.borrow().clone() }
    pub fn set_export_caption_skipped(&self, value: Vec<String>) { *self.0.properties.export_caption_skipped.borrow_mut() = value; }
    pub fn get_export_loudness_index(&self) -> i32 { self.0.properties.export_loudness_index.borrow().clone() }
    pub fn set_export_loudness_index(&self, value: i32) { *self.0.properties.export_loudness_index.borrow_mut() = value; }
    pub fn get_export_loudness_text(&self) -> SharedString { self.0.properties.export_loudness_text.borrow().clone() }
    pub fn set_export_loudness_text(&self, value: SharedString) { *self.0.properties.export_loudness_text.borrow_mut() = value; }
    pub fn get_timeline_transitions(&self) -> ModelRc<TimelineTransitionItem> { self.0.properties.timeline_transitions.borrow().clone() }
    pub fn set_timeline_transitions(&self, value: ModelRc<TimelineTransitionItem>) { *self.0.properties.timeline_transitions.borrow_mut() = value; }
    pub fn get_export_status(&self) -> SharedString { self.0.properties.export_status.borrow().clone() }
    pub fn set_export_status(&self, value: SharedString) { *self.0.properties.export_status.borrow_mut() = value; }
    pub fn get_export_output(&self) -> SharedString { self.0.properties.export_output.borrow().clone() }
    pub fn set_export_output(&self, value: SharedString) { *self.0.properties.export_output.borrow_mut() = value; }
    pub fn get_export_error(&self) -> SharedString { self.0.properties.export_error.borrow().clone() }
    pub fn set_export_error(&self, value: SharedString) { *self.0.properties.export_error.borrow_mut() = value; }
    pub fn get_export_progress(&self) -> i32 { self.0.properties.export_progress.borrow().clone() }
    pub fn set_export_progress(&self, value: i32) { *self.0.properties.export_progress.borrow_mut() = value; }
    pub fn get_export_can_cancel(&self) -> bool { self.0.properties.export_can_cancel.borrow().clone() }
    pub fn set_export_can_cancel(&self, value: bool) { *self.0.properties.export_can_cancel.borrow_mut() = value; }
    pub fn get_export_can_retry(&self) -> bool { self.0.properties.export_can_retry.borrow().clone() }
    pub fn set_export_can_retry(&self, value: bool) { *self.0.properties.export_can_retry.borrow_mut() = value; }
    pub fn get_export_can_remove(&self) -> bool { self.0.properties.export_can_remove.borrow().clone() }
    pub fn set_export_can_remove(&self, value: bool) { *self.0.properties.export_can_remove.borrow_mut() = value; }
    pub fn get_has_project(&self) -> bool { self.0.properties.has_project.borrow().clone() }
    pub fn set_has_project(&self, value: bool) { *self.0.properties.has_project.borrow_mut() = value; }
    pub fn get_project_name(&self) -> SharedString { self.0.properties.project_name.borrow().clone() }
    pub fn set_project_name(&self, value: SharedString) { *self.0.properties.project_name.borrow_mut() = value; }
    pub fn get_project_path(&self) -> SharedString { self.0.properties.project_path.borrow().clone() }
    pub fn set_project_path(&self, value: SharedString) { *self.0.properties.project_path.borrow_mut() = value; }
    pub fn get_project_summary(&self) -> SharedString { self.0.properties.project_summary.borrow().clone() }
    pub fn set_project_summary(&self, value: SharedString) { *self.0.properties.project_summary.borrow_mut() = value; }
    pub fn get_feedback(&self) -> SharedString { self.0.properties.feedback.borrow().clone() }
    pub fn set_feedback(&self, value: SharedString) {
        let message = value.as_str();
        if !message.is_empty() {
            let lower = message.to_ascii_lowercase();
            let severity = if ["failed", "could not", "error", "unavailable", "stopped unexpectedly"].iter().any(|needle| lower.contains(needle)) { "Error" } else { "Info" };
            self.log_event(severity, message);
        }
        *self.0.properties.feedback.borrow_mut() = value;
    }
    pub fn get_media_count(&self) -> i32 { self.0.properties.media_count.borrow().clone() }
    pub fn set_media_count(&self, value: i32) { *self.0.properties.media_count.borrow_mut() = value; }
    pub fn get_clip_count(&self) -> i32 { self.0.properties.clip_count.borrow().clone() }
    pub fn set_clip_count(&self, value: i32) { *self.0.properties.clip_count.borrow_mut() = value; }
    pub fn get_media_items(&self) -> ModelRc<SharedString> { self.0.properties.media_items.borrow().clone() }
    pub fn set_media_items(&self, value: ModelRc<SharedString>) { *self.0.properties.media_items.borrow_mut() = value; }
    pub fn get_media_cards(&self) -> ModelRc<MediaCard> { self.0.properties.media_cards.borrow().clone() }
    pub fn set_media_cards(&self, value: ModelRc<MediaCard>) { *self.0.properties.media_cards.borrow_mut() = value; }
    pub fn get_timeline_clips(&self) -> ModelRc<TimelineClipItem> { self.0.properties.timeline_clips.borrow().clone() }
    pub fn set_timeline_clips(&self, value: ModelRc<TimelineClipItem>) { *self.0.properties.timeline_clips.borrow_mut() = value; }
    pub fn get_selected_clips(&self) -> SharedString { self.0.properties.selected_clips.borrow().clone() }
    pub fn set_selected_clips(&self, value: SharedString) { *self.0.properties.selected_clips.borrow_mut() = value; }
    pub fn get_extend_selection(&self) -> bool { self.0.properties.extend_selection.borrow().clone() }
    /// Whether the clip click in progress selects one clip of a group (Alt).
    pub fn get_select_single_clip(&self) -> bool { *self.0.properties.select_single_clip.borrow() }
    pub fn set_select_single_clip(&self, value: bool) { *self.0.properties.select_single_clip.borrow_mut() = value; }
    /// The binding (by its default keys' id) whose new keys the next key press sets (#642).
    pub fn get_shortcut_capture(&self) -> SharedString { self.0.properties.shortcut_capture.borrow().clone() }
    pub fn set_shortcut_capture(&self, value: SharedString) { *self.0.properties.shortcut_capture.borrow_mut() = value; }
    pub fn get_linked_selection(&self) -> bool { *self.0.properties.linked_selection.borrow() }
    pub fn set_linked_selection(&self, value: bool) { *self.0.properties.linked_selection.borrow_mut() = value; }
    pub fn get_floating_panels(&self) -> Vec<crate::view_preferences::FloatingPanel> { self.0.properties.floating_panels.borrow().clone() }
    pub fn set_floating_panels(&self, value: Vec<crate::view_preferences::FloatingPanel>) { *self.0.properties.floating_panels.borrow_mut() = value; }
    /// Panels moved out of their home group (#662), by tab ID, to `upper` or `lower`.
    pub fn get_moved_panels(&self) -> std::collections::BTreeMap<String, String> { self.0.properties.moved_panels.borrow().clone() }
    pub fn set_moved_panels(&self, value: std::collections::BTreeMap<String, String>) { *self.0.properties.moved_panels.borrow_mut() = value; }
    /// Panels in the order arranged by dragging tabs (#666); empty for the default order.
    pub fn get_panel_order(&self) -> Vec<String> { self.0.properties.panel_order.borrow().clone() }
    pub fn set_panel_order(&self, value: Vec<String>) { *self.0.properties.panel_order.borrow_mut() = value; }
    pub fn set_extend_selection(&self, value: bool) { *self.0.properties.extend_selection.borrow_mut() = value; }
    pub fn get_tracks(&self) -> ModelRc<TrackItem> { self.0.properties.tracks.borrow().clone() }
    pub fn set_tracks(&self, value: ModelRc<TrackItem>) { *self.0.properties.tracks.borrow_mut() = value; }
    pub fn get_video_track_count(&self) -> i32 { self.0.properties.video_track_count.borrow().clone() }
    pub fn set_video_track_count(&self, value: i32) { *self.0.properties.video_track_count.borrow_mut() = value; }
    pub(super) fn source_patches(&self) -> [Option<prism_core::TrackId>; 2] { self.0.properties.source_patches.get() }
    pub(super) fn set_source_patches(&self, patches: [Option<prism_core::TrackId>; 2]) { self.0.properties.source_patches.set(patches); }
    pub fn get_track_targets(&self) -> SharedString { self.0.properties.track_targets.borrow().clone() }
    pub fn set_track_targets(&self, value: SharedString) { *self.0.properties.track_targets.borrow_mut() = value; }
    pub fn get_monitor_height(&self) -> f32 { self.0.properties.monitor_height.borrow().clone() }
    pub fn set_monitor_height(&self, value: f32) { *self.0.properties.monitor_height.borrow_mut() = value; }
    pub fn get_compact_mode(&self) -> bool { self.0.properties.compact_mode.borrow().clone() }
    pub fn set_compact_mode(&self, value: bool) { *self.0.properties.compact_mode.borrow_mut() = value; }
    pub fn get_layout_preset(&self) -> SharedString { self.0.properties.layout_preset.borrow().clone() }
    pub fn set_layout_preset(&self, value: SharedString) { *self.0.properties.layout_preset.borrow_mut() = value; }
    pub fn get_browser_tab(&self) -> SharedString { self.0.properties.browser_tab.borrow().clone() }
    pub fn set_browser_tab(&self, value: SharedString) { *self.0.properties.browser_tab.borrow_mut() = value; }
    pub fn get_inspector_tab(&self) -> SharedString { self.0.properties.inspector_tab.borrow().clone() }
    pub fn set_inspector_tab(&self, value: SharedString) { *self.0.properties.inspector_tab.borrow_mut() = value; }
    pub fn get_keyboard_preset(&self) -> SharedString { self.0.properties.keyboard_preset.borrow().clone() }
    pub fn set_keyboard_preset(&self, value: SharedString) { *self.0.properties.keyboard_preset.borrow_mut() = value; }
    pub fn get_shortcut_query(&self) -> SharedString { self.0.properties.shortcut_query.borrow().clone() }
    pub fn set_shortcut_query(&self, value: SharedString) { *self.0.properties.shortcut_query.borrow_mut() = value; }
    pub fn get_shortcut_items(&self) -> ModelRc<ShortcutItem> { self.0.properties.shortcut_items.borrow().clone() }
    pub fn set_shortcut_items(&self, value: ModelRc<ShortcutItem>) { *self.0.properties.shortcut_items.borrow_mut() = value; }
    pub fn get_inspector_open(&self) -> bool { self.0.properties.inspector_open.borrow().clone() }
    pub fn set_inspector_open(&self, value: bool) { *self.0.properties.inspector_open.borrow_mut() = value; }
    pub(super) fn get_playback_resolution(&self) -> super::playback_resolution::PlaybackResolution { *self.0.properties.playback_resolution.borrow() }
    pub(super) fn set_playback_resolution(&self, value: super::playback_resolution::PlaybackResolution) { *self.0.properties.playback_resolution.borrow_mut() = value; }
    pub(super) fn get_source_playback_resolution(&self) -> super::playback_resolution::PlaybackResolution { *self.0.properties.source_playback_resolution.borrow() }
    pub(super) fn set_source_playback_resolution(&self, value: super::playback_resolution::PlaybackResolution) { *self.0.properties.source_playback_resolution.borrow_mut() = value; }
    pub(super) fn get_dropped_video_frames(&self) -> u64 { self.0.properties.dropped_video_frames.get() }
    pub(super) fn set_dropped_video_frames(&self, value: u64) { self.0.properties.dropped_video_frames.set(value); }
    pub(super) fn add_dropped_video_frames(&self, value: u64) { self.0.properties.dropped_video_frames.set(self.get_dropped_video_frames().saturating_add(value)); }
    pub(super) fn get_dropped_source_frames(&self) -> u64 { self.0.properties.dropped_source_frames.get() }
    pub(super) fn set_dropped_source_frames(&self, value: u64) { self.0.properties.dropped_source_frames.set(value); }
    pub(super) fn add_dropped_source_frames(&self, value: u64) { self.0.properties.dropped_source_frames.set(self.get_dropped_source_frames().saturating_add(value)); }
    pub(super) fn get_program_buttons(&self) -> Option<Vec<String>> { self.0.properties.program_buttons.borrow().clone() }
    pub(super) fn set_program_buttons(&self, value: Option<Vec<String>>) { *self.0.properties.program_buttons.borrow_mut() = value; }
    pub fn get_program_loop(&self) -> bool { *self.0.properties.program_loop.borrow() }
    pub fn set_program_loop(&self, value: bool) { *self.0.properties.program_loop.borrow_mut() = value; }
    pub(super) fn get_program_ganged_source(&self) -> bool { *self.0.properties.program_ganged_source.borrow() }
    pub(super) fn set_program_ganged_source(&self, value: bool) { *self.0.properties.program_ganged_source.borrow_mut() = value; }
    pub fn get_show_safe_guides(&self) -> bool { self.0.properties.show_safe_guides.borrow().clone() }
    pub fn set_show_safe_guides(&self, value: bool) { *self.0.properties.show_safe_guides.borrow_mut() = value; }
    pub fn get_custom_guides(&self) -> Vec<crate::view_preferences::Guide> { self.0.properties.custom_guides.borrow().clone() }
    pub fn set_custom_guides(&self, value: Vec<crate::view_preferences::Guide>) { *self.0.properties.custom_guides.borrow_mut() = value; }
    pub fn get_custom_guides_shown(&self) -> bool { *self.0.properties.custom_guides_shown.borrow() }
    pub fn set_custom_guides_shown(&self, value: bool) { *self.0.properties.custom_guides_shown.borrow_mut() = value; }
    pub fn get_custom_guides_locked(&self) -> bool { *self.0.properties.custom_guides_locked.borrow() }
    pub fn set_custom_guides_locked(&self, value: bool) { *self.0.properties.custom_guides_locked.borrow_mut() = value; }
    /// Whether the paused Program monitor shows the top clip's transparency
    /// in grey (the matte) instead of the picture.
    pub fn get_show_matte(&self) -> bool { *self.0.properties.show_matte.borrow() }
    /// Whether the Program frame on show is the one in the GPU's texture.
    pub fn get_program_on_gpu(&self) -> bool { *self.0.properties.program_on_gpu.borrow() }
    pub fn set_program_on_gpu(&self, value: bool) { *self.0.properties.program_on_gpu.borrow_mut() = value; }
    pub fn set_show_matte(&self, value: bool) { *self.0.properties.show_matte.borrow_mut() = value; }
    pub fn get_active_tool(&self) -> SharedString { self.0.properties.active_tool.borrow().clone() }
    pub fn set_active_tool(&self, value: SharedString) { *self.0.properties.active_tool.borrow_mut() = value; }
    pub fn get_snap_enabled(&self) -> bool { self.0.properties.snap_enabled.borrow().clone() }
    /// The caption style older view preferences describe; a sequence's own
    /// style replaces it.
    pub(super) fn caption_style(&self) -> prism_export::CaptionStyle {
        let alignment = match self.caption_alignment() {
            0 => prism_project::TitleAlignment::Left,
            2 => prism_project::TitleAlignment::Right,
            _ => prism_project::TitleAlignment::Center,
        };
        prism_export::legacy_caption_style(self.caption_size(), self.0.properties.caption_background.get(), alignment)
    }
    pub(super) fn caption_alignment(&self) -> u8 { self.0.properties.caption_alignment.get() }
    pub(super) fn set_caption_alignment(&self, value: u8) { self.0.properties.caption_alignment.set(value); }
    pub(super) fn set_caption_background(&self, value: bool) { self.0.properties.caption_background.set(value); }
    pub(super) fn caption_size(&self) -> prism_export::CaptionSize {
        match self.0.properties.caption_size.get() {
            0 => prism_export::CaptionSize::Small,
            2 => prism_export::CaptionSize::Large,
            _ => prism_export::CaptionSize::Standard,
        }
    }
    pub(super) fn set_caption_size(&self, value: u8) { self.0.properties.caption_size.set(value); }
    pub(super) fn export_loudness_custom(&self) -> prism_export::LoudnessTarget { self.0.properties.export_loudness_custom.get() }
    pub(super) fn export_loudness_report(&self) -> bool { self.0.properties.export_loudness_report.get() }
    pub(super) fn set_export_loudness_report(&self, value: bool) { self.0.properties.export_loudness_report.set(value); }
    pub(super) fn export_loudness_limiter(&self) -> bool { self.0.properties.export_loudness_limiter.get() }
    pub(super) fn set_export_loudness_limiter(&self, value: bool) { self.0.properties.export_loudness_limiter.set(value); }
    /// Export › Render on GPU (#509): off by default.
    pub(super) fn export_render_on_gpu(&self) -> bool { self.0.properties.export_render_on_gpu.get() }
    pub(super) fn set_export_render_on_gpu(&self, value: bool) { self.0.properties.export_render_on_gpu.set(value); }
    /// Keep Transparency for `ProRes` 4444 exports (#648); off by default.
    pub(super) fn export_alpha(&self) -> bool { self.0.properties.export_alpha.get() }
    pub(super) fn set_export_alpha(&self, value: bool) { self.0.properties.export_alpha.set(value); }
    /// Stems written beside the export (#674).
    pub(super) fn export_stems(&self) -> prism_export::StemSet { self.0.properties.export_stems.get() }
    pub(super) fn set_export_stems(&self, value: prism_export::StemSet) { self.0.properties.export_stems.set(value); }
    /// Stems carried in the export after the mix (#676).
    pub(super) fn export_stems_in_file(&self) -> bool { self.0.properties.export_stems_in_file.get() }
    pub(super) fn set_export_stems_in_file(&self, value: bool) { self.0.properties.export_stems_in_file.set(value); }
    /// Interpret Footage (#652): the dialog and its chosen field order.
    pub(super) fn get_interpret_open(&self) -> bool { self.0.properties.interpret_open.get() }
    pub(super) fn set_interpret_open(&self, value: bool) { self.0.properties.interpret_open.set(value); }
    pub(super) fn get_interpret_choice(&self) -> i32 { self.0.properties.interpret_choice.get() }
    pub(super) fn set_interpret_choice(&self, value: i32) { self.0.properties.interpret_choice.set(value); }
    /// Interpret Footage's pixel aspect choice (#656); -1 for one the dialog does not offer.
    pub(super) fn get_interpret_aspect_choice(&self) -> i32 { self.0.properties.interpret_aspect_choice.get() }
    pub(super) fn set_interpret_aspect_choice(&self, value: i32) { self.0.properties.interpret_aspect_choice.set(value); }
    /// Interpret Footage (#668): whether to assume a frame rate, the rate typed, and the file's own as shown.
    pub(super) fn get_interpret_assume_rate(&self) -> bool { self.0.properties.interpret_assume_rate.get() }
    pub(super) fn set_interpret_assume_rate(&self, value: bool) { self.0.properties.interpret_assume_rate.set(value); }
    pub(super) fn get_interpret_rate(&self) -> String { self.0.properties.interpret_rate.borrow().clone() }
    pub(super) fn set_interpret_rate(&self, value: String) { *self.0.properties.interpret_rate.borrow_mut() = value; }
    pub(super) fn get_interpret_file_rate(&self) -> String { self.0.properties.interpret_file_rate.borrow().clone() }
    pub(super) fn set_interpret_file_rate(&self, value: String) { *self.0.properties.interpret_file_rate.borrow_mut() = value; }
    /// Edit › Preferences… (#650) and its section.
    pub(super) fn get_preferences_open(&self) -> bool { self.0.properties.preferences_open.get() }
    pub(super) fn set_preferences_open(&self, value: bool) { self.0.properties.preferences_open.set(value); }
    pub(super) fn get_preferences_section(&self) -> SharedString { self.0.properties.preferences_section.borrow().clone() }
    pub(super) fn set_preferences_section(&self, value: SharedString) { *self.0.properties.preferences_section.borrow_mut() = value; }
    pub(super) fn sound_match_targets(&self) -> [f32; 5] { self.0.properties.sound_match_targets.get() }
    pub(super) fn set_sound_match_targets(&self, value: [f32; 5]) { self.0.properties.sound_match_targets.set(value); }
    /// Whether the next click on the Program picture picks the HSL
    /// Secondary key colour.
    pub(super) fn colour_picking(&self) -> bool { self.0.properties.colour_picking.get() }
    pub(super) fn set_colour_picking(&self, value: bool) { self.0.properties.colour_picking.set(value); }
    /// The Colour Mask or Chroma Key the eyedropper picks for; none for HSL
    /// Secondary.
    pub(super) fn colour_pick_effect(&self) -> Option<usize> { self.0.properties.colour_pick_effect.get() }
    pub(super) fn set_colour_pick_effect(&self, value: Option<usize>) { self.0.properties.colour_pick_effect.set(value); }
    /// The custom ease shown and set for the chosen keyframe.
    pub(super) fn keyframe_ease(&self) -> prism_project::BezierEase { self.0.properties.keyframe_ease.get() }
    pub(super) fn set_keyframe_ease(&self, value: prism_project::BezierEase) { self.0.properties.keyframe_ease.set(value); }
    /// Effect Controls' property filter: words a setting's name must contain.
    pub(super) fn property_filter(&self) -> String { self.0.properties.graph_filter.borrow().clone() }
    pub(super) fn set_property_filter(&self, value: String) { *self.0.properties.graph_filter.borrow_mut() = value; }
    /// Whether Effect Controls shows only settings that have keyframes.
    pub(super) fn animated_only(&self) -> bool { self.0.properties.graph_animated_only.get() }
    pub(super) fn set_animated_only(&self, value: bool) { self.0.properties.graph_animated_only.set(value); }
    /// The chosen title's text style as edited, applied by Apply Title.
    pub(super) fn title_style_draft(&self) -> prism_project::TitleStyle { self.0.properties.title_style_draft.borrow().clone() }
    pub(super) fn set_title_style_draft(&self, value: prism_project::TitleStyle) { *self.0.properties.title_style_draft.borrow_mut() = value; }
    /// The shadow colour as typed, #RRGGBBAA.
    pub(super) fn title_shadow_color(&self) -> String { self.0.properties.title_shadow_color.borrow().clone() }
    pub(super) fn set_title_shadow_color(&self, value: String) { *self.0.properties.title_shadow_color.borrow_mut() = value; }
    /// Whether Replace All matches letters' case.
    pub(super) fn text_match_case(&self) -> bool { self.0.properties.text_match_case.get() }
    pub(super) fn set_text_match_case(&self, value: bool) { self.0.properties.text_match_case.set(value); }
    /// Your own effect presets, newest first.
    pub(super) fn own_presets(&self) -> Vec<crate::saved_presets::SavedPreset> { self.0.properties.own_presets.borrow().clone() }
    /// The latest loudness of each audio track (view state, not saved).
    pub(super) fn track_loudness(&self, track_id: prism_core::TrackId) -> prism_audio::LoudnessLevels { self.0.properties.track_loudness.borrow().get(&track_id).copied().unwrap_or_default() }
    pub(super) fn set_track_loudness(&self, track_id: prism_core::TrackId, levels: prism_audio::LoudnessLevels) { self.0.properties.track_loudness.borrow_mut().insert(track_id, levels); }
    /// The latest loudness of the whole mix.
    pub(super) fn mix_loudness(&self) -> prism_audio::LoudnessLevels { self.0.properties.mix_loudness.get() }
    pub(super) fn set_mix_loudness(&self, levels: prism_audio::LoudnessLevels) { self.0.properties.mix_loudness.set(levels); }
    /// The track the Loudness panel reads, or None for the mix.
    pub(super) fn loudness_source(&self) -> Option<prism_core::TrackId> { self.0.properties.loudness_source.get() }
    pub(super) fn set_loudness_source(&self, track_id: Option<prism_core::TrackId>) { self.0.properties.loudness_source.set(track_id); }
    /// Audio tracks armed for input recording (view state, not saved).
    pub(super) fn record_armed(&self) -> Vec<prism_core::TrackId> { self.0.properties.record_armed.borrow().clone() }
    pub(super) fn set_record_armed(&self, value: Vec<prism_core::TrackId>) { *self.0.properties.record_armed.borrow_mut() = value; }
    /// The Mixer's recording status ("Recording 0:05"); empty when idle.
    pub(super) fn get_input_recording(&self) -> SharedString { self.0.properties.input_recording.borrow().clone() }
    pub(super) fn set_input_recording(&self, value: SharedString) { *self.0.properties.input_recording.borrow_mut() = value; }
    pub(super) fn set_own_presets(&self, value: Vec<crate::saved_presets::SavedPreset>) { *self.0.properties.own_presets.borrow_mut() = value; }
    /// The Match Loudness target for the Sound panel's current type.
    pub(super) fn sound_match_lufs(&self) -> f32 {
        let kind = prism_project::AudioClipType::from_name(self.get_sound_type().as_str());
        self.sound_match_targets()[super::sound_ui::match_loudness::slot(kind)]
    }
    pub(super) fn sound_match_text(&self) -> SharedString { self.0.properties.sound_match_text.borrow().clone() }
    pub(super) fn set_sound_match_text(&self, value: SharedString) { *self.0.properties.sound_match_text.borrow_mut() = value; }
    pub(super) fn sound_hum_text(&self) -> SharedString { self.0.properties.sound_hum_text.borrow().clone() }
    pub(super) fn set_sound_hum_text(&self, value: SharedString) { *self.0.properties.sound_hum_text.borrow_mut() = value; }
    pub(super) fn sound_tag_text(&self) -> SharedString { self.0.properties.sound_tag_text.borrow().clone() }
    pub(super) fn set_sound_tag_text(&self, value: SharedString) { *self.0.properties.sound_tag_text.borrow_mut() = value; }
    pub(super) fn set_export_loudness_custom(&self, value: prism_export::LoudnessTarget) { self.0.properties.export_loudness_custom.set(value); }
    pub(super) fn show_program_captions(&self) -> bool { self.0.properties.show_program_captions.get() }
    pub(super) fn set_show_program_captions(&self, value: bool) { self.0.properties.show_program_captions.set(value); }
    pub(super) fn show_work_area(&self) -> bool { self.0.properties.show_work_area.get() }
    pub(super) fn set_show_work_area(&self, value: bool) { self.0.properties.show_work_area.set(value); }
    pub fn set_snap_enabled(&self, value: bool) { *self.0.properties.snap_enabled.borrow_mut() = value; }
    pub fn get_timeline_zoom(&self) -> f32 { self.0.properties.timeline_zoom.borrow().clone() }
    pub fn set_timeline_zoom(&self, value: f32) { *self.0.properties.timeline_zoom.borrow_mut() = value; }
    pub fn get_timeline_offset(&self) -> f32 { self.0.properties.timeline_offset.borrow().clone() }
    pub fn set_timeline_offset(&self, value: f32) { *self.0.properties.timeline_offset.borrow_mut() = value; }
    pub fn get_can_undo(&self) -> bool { self.0.properties.can_undo.borrow().clone() }
    pub fn set_can_undo(&self, value: bool) { *self.0.properties.can_undo.borrow_mut() = value; }
    pub fn get_can_redo(&self) -> bool { self.0.properties.can_redo.borrow().clone() }
    pub fn set_can_redo(&self, value: bool) { *self.0.properties.can_redo.borrow_mut() = value; }
    pub fn get_history_items(&self) -> ModelRc<HistoryItem> { self.0.properties.history_items.borrow().clone() }
    pub fn set_history_items(&self, value: ModelRc<HistoryItem>) { *self.0.properties.history_items.borrow_mut() = value; }
    pub fn get_event_items(&self) -> ModelRc<SharedString> { self.0.properties.event_items.borrow().clone() }
    pub fn clear_event_items(&self) { *self.0.properties.event_items.borrow_mut() = Default::default(); }
    pub fn log_event(&self, severity: &str, message: &str) {
        if message.is_empty() { return; }
        let mut rows = self.get_event_items().iter().map(|row| row.to_string().into()).collect::<Vec<SharedString>>();
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let stamp = format!("{:02}:{:02}:{:02}", (seconds / 3600) % 24, (seconds / 60) % 60, seconds % 60);
        rows.push(format!("{stamp}  {severity}  {message}").into());
        if rows.len() > 200 { rows.drain(..rows.len() - 200); }
        *self.0.properties.event_items.borrow_mut() = super::toolkit::list(rows);
    }
    pub fn get_sequence_name(&self) -> SharedString { self.0.properties.sequence_name.borrow().clone() }
    pub fn set_sequence_name(&self, value: SharedString) { *self.0.properties.sequence_name.borrow_mut() = value; }
    pub fn get_sequence_tab_names(&self) -> ModelRc<SharedString> { self.0.properties.sequence_tab_names.borrow().clone() }
    pub fn set_sequence_tab_names(&self, value: ModelRc<SharedString>) { *self.0.properties.sequence_tab_names.borrow_mut() = value; }
    pub fn get_sequence_tab(&self) -> i32 { *self.0.properties.sequence_tab.borrow() }
    pub fn set_sequence_tab(&self, value: i32) { *self.0.properties.sequence_tab.borrow_mut() = value; }
    pub fn get_sequence_dialog(&self) -> SharedString { self.0.properties.sequence_dialog.borrow().clone() }
    pub fn set_sequence_dialog(&self, value: SharedString) { *self.0.properties.sequence_dialog.borrow_mut() = value; }
    pub fn get_sequence_dialog_name(&self) -> SharedString { self.0.properties.sequence_dialog_name.borrow().clone() }
    pub fn set_sequence_dialog_name(&self, value: SharedString) { *self.0.properties.sequence_dialog_name.borrow_mut() = value; }
    pub fn get_track_heights(&self) -> std::collections::BTreeMap<String, f32> { self.0.properties.track_heights.borrow().clone() }
    pub fn set_track_heights(&self, value: std::collections::BTreeMap<String, f32>) { *self.0.properties.track_heights.borrow_mut() = value; }
    pub fn get_renaming_track(&self) -> i32 { *self.0.properties.renaming_track.borrow() }
    pub fn set_renaming_track(&self, value: i32) { *self.0.properties.renaming_track.borrow_mut() = value; }
    pub fn get_sequence_dialog_detail(&self) -> SharedString { self.0.properties.sequence_dialog_detail.borrow().clone() }
    pub fn set_sequence_dialog_detail(&self, value: SharedString) { *self.0.properties.sequence_dialog_detail.borrow_mut() = value; }
    pub fn get_inspector_name(&self) -> SharedString { self.0.properties.inspector_name.borrow().clone() }
    pub fn set_inspector_name(&self, value: SharedString) { *self.0.properties.inspector_name.borrow_mut() = value; }
    pub fn get_inspector_track(&self) -> SharedString { self.0.properties.inspector_track.borrow().clone() }
    pub fn set_inspector_track(&self, value: SharedString) { *self.0.properties.inspector_track.borrow_mut() = value; }
    pub fn get_inspector_path(&self) -> SharedString { self.0.properties.inspector_path.borrow().clone() }
    pub fn set_inspector_path(&self, value: SharedString) { *self.0.properties.inspector_path.borrow_mut() = value; }
    pub fn get_selected_title_index(&self) -> i32 { self.0.properties.selected_title_index.borrow().clone() }
    pub fn set_selected_title_index(&self, value: i32) { *self.0.properties.selected_title_index.borrow_mut() = value; }
    pub fn get_title_text(&self) -> SharedString { self.0.properties.title_text.borrow().clone() }
    pub fn set_title_text(&self, value: SharedString) { *self.0.properties.title_text.borrow_mut() = value; }
    pub fn get_title_font_family(&self) -> SharedString { self.0.properties.title_font_family.borrow().clone() }
    pub fn set_title_font_family(&self, value: SharedString) { *self.0.properties.title_font_family.borrow_mut() = value; }
    pub fn get_title_font_size(&self) -> SharedString { self.0.properties.title_font_size.borrow().clone() }
    pub fn set_title_font_size(&self, value: SharedString) { *self.0.properties.title_font_size.borrow_mut() = value; }
    pub fn get_title_font_weight(&self) -> SharedString { self.0.properties.title_font_weight.borrow().clone() }
    pub fn set_title_font_weight(&self, value: SharedString) { *self.0.properties.title_font_weight.borrow_mut() = value; }
    pub fn get_title_alignment(&self) -> SharedString { self.0.properties.title_alignment.borrow().clone() }
    pub fn set_title_alignment(&self, value: SharedString) { *self.0.properties.title_alignment.borrow_mut() = value; }
    pub fn get_title_fill(&self) -> SharedString { self.0.properties.title_fill.borrow().clone() }
    pub fn set_title_fill(&self, value: SharedString) { *self.0.properties.title_fill.borrow_mut() = value; }
    pub fn get_title_stroke_enabled(&self) -> bool { self.0.properties.title_stroke_enabled.borrow().clone() }
    pub fn set_title_stroke_enabled(&self, value: bool) { *self.0.properties.title_stroke_enabled.borrow_mut() = value; }
    pub fn get_title_stroke_color(&self) -> SharedString { self.0.properties.title_stroke_color.borrow().clone() }
    pub fn set_title_stroke_color(&self, value: SharedString) { *self.0.properties.title_stroke_color.borrow_mut() = value; }
    pub fn get_title_stroke_width(&self) -> SharedString { self.0.properties.title_stroke_width.borrow().clone() }
    pub fn set_title_stroke_width(&self, value: SharedString) { *self.0.properties.title_stroke_width.borrow_mut() = value; }
    pub fn get_title_background_enabled(&self) -> bool { self.0.properties.title_background_enabled.borrow().clone() }
    pub fn set_title_background_enabled(&self, value: bool) { *self.0.properties.title_background_enabled.borrow_mut() = value; }
    pub fn get_title_background(&self) -> SharedString { self.0.properties.title_background.borrow().clone() }
    pub fn set_title_background(&self, value: SharedString) { *self.0.properties.title_background.borrow_mut() = value; }
    pub fn get_title_start(&self) -> SharedString { self.0.properties.title_start.borrow().clone() }
    pub fn set_title_start(&self, value: SharedString) { *self.0.properties.title_start.borrow_mut() = value; }
    pub fn get_title_duration(&self) -> SharedString { self.0.properties.title_duration.borrow().clone() }
    pub fn set_title_duration(&self, value: SharedString) { *self.0.properties.title_duration.borrow_mut() = value; }
    pub fn get_title_count(&self) -> i32 { self.0.properties.title_count.borrow().clone() }
    pub fn set_title_count(&self, value: i32) { *self.0.properties.title_count.borrow_mut() = value; }
    pub fn get_selected_proxy(&self) -> SharedString { self.0.properties.selected_proxy.borrow().clone() }
    pub fn set_selected_proxy(&self, value: SharedString) { *self.0.properties.selected_proxy.borrow_mut() = value; }
    pub fn get_proxy_status(&self) -> SharedString { self.0.properties.proxy_status.borrow().clone() }
    pub fn set_proxy_status(&self, value: SharedString) { *self.0.properties.proxy_status.borrow_mut() = value; }
    pub fn get_recovery_count(&self) -> i32 { self.0.properties.recovery_count.borrow().clone() }
    pub fn set_recovery_count(&self, value: i32) { *self.0.properties.recovery_count.borrow_mut() = value; }
    pub fn get_recovery_revision(&self) -> SharedString { self.0.properties.recovery_revision.borrow().clone() }
    pub fn set_recovery_revision(&self, value: SharedString) { *self.0.properties.recovery_revision.borrow_mut() = value; }
    pub fn get_recovery_path(&self) -> SharedString { self.0.properties.recovery_path.borrow().clone() }
    pub fn set_recovery_path(&self, value: SharedString) { *self.0.properties.recovery_path.borrow_mut() = value; }
    pub fn get_autosave_status(&self) -> SharedString { self.0.properties.autosave_status.borrow().clone() }
    pub fn set_autosave_status(&self, value: SharedString) { *self.0.properties.autosave_status.borrow_mut() = value; }
    pub fn get_autosave_enabled(&self) -> bool { self.0.properties.autosave_enabled.borrow().clone() }
    pub fn set_autosave_enabled(&self, value: bool) { *self.0.properties.autosave_enabled.borrow_mut() = value; }
    pub fn get_autosave_retention(&self) -> i32 { self.0.properties.autosave_retention.borrow().clone() }
    pub fn set_autosave_retention(&self, value: i32) { *self.0.properties.autosave_retention.borrow_mut() = value; }
    pub fn get_media_task_status(&self) -> SharedString { self.0.properties.media_task_status.borrow().clone() }
    pub fn set_media_task_status(&self, value: SharedString) { *self.0.properties.media_task_status.borrow_mut() = value; }
    pub fn get_media_task_detail(&self) -> SharedString { self.0.properties.media_task_detail.borrow().clone() }
    pub fn set_media_task_detail(&self, value: SharedString) { *self.0.properties.media_task_detail.borrow_mut() = value; }
    pub fn get_media_task_pending(&self) -> i32 { self.0.properties.media_task_pending.borrow().clone() }
    pub fn set_media_task_pending(&self, value: i32) { *self.0.properties.media_task_pending.borrow_mut() = value; }
    pub fn get_cache_status(&self) -> SharedString { self.0.properties.cache_status.borrow().clone() }
    pub fn set_cache_status(&self, value: SharedString) { *self.0.properties.cache_status.borrow_mut() = value; }
    pub fn get_cache_detail(&self) -> SharedString { self.0.properties.cache_detail.borrow().clone() }
    pub fn set_cache_detail(&self, value: SharedString) { *self.0.properties.cache_detail.borrow_mut() = value; }
    pub fn get_cache_cleaning(&self) -> bool { self.0.properties.cache_cleaning.borrow().clone() }
    pub fn set_cache_cleaning(&self, value: bool) { *self.0.properties.cache_cleaning.borrow_mut() = value; }
    pub fn get_codec_status(&self) -> SharedString { self.0.properties.codec_status.borrow().clone() }
    pub fn set_codec_status(&self, value: SharedString) { *self.0.properties.codec_status.borrow_mut() = value; }
    pub fn get_codec_detail(&self) -> SharedString { self.0.properties.codec_detail.borrow().clone() }
    pub fn set_codec_detail(&self, value: SharedString) { *self.0.properties.codec_detail.borrow_mut() = value; }
    pub fn get_proxy_active(&self) -> bool { self.0.properties.proxy_active.borrow().clone() }
    pub fn set_proxy_active(&self, value: bool) { *self.0.properties.proxy_active.borrow_mut() = value; }
    pub fn get_proxy_generating(&self) -> bool { self.0.properties.proxy_generating.borrow().clone() }
    pub fn set_proxy_generating(&self, value: bool) { *self.0.properties.proxy_generating.borrow_mut() = value; }
    pub fn get_inspector_locked(&self) -> bool { self.0.properties.inspector_locked.borrow().clone() }
    pub fn set_inspector_locked(&self, value: bool) { *self.0.properties.inspector_locked.borrow_mut() = value; }
    pub fn get_selected_has_next(&self) -> bool { self.0.properties.selected_has_next.borrow().clone() }
    pub fn set_selected_has_next(&self, value: bool) { *self.0.properties.selected_has_next.borrow_mut() = value; }
    pub fn get_selected_has_transition(&self) -> bool { self.0.properties.selected_has_transition.borrow().clone() }
    pub fn set_selected_has_transition(&self, value: bool) { *self.0.properties.selected_has_transition.borrow_mut() = value; }
    pub fn get_selected_transition(&self) -> SharedString { self.0.properties.selected_transition.borrow().clone() }
    pub fn set_selected_transition(&self, value: SharedString) { *self.0.properties.selected_transition.borrow_mut() = value; }
    pub fn get_selected_transition_settings(&self) -> Option<prism_project::TransitionSettings> { *self.0.properties.selected_transition_settings.borrow() }
    pub fn set_selected_transition_settings(&self, value: Option<prism_project::TransitionSettings>) { *self.0.properties.selected_transition_settings.borrow_mut() = value; }
    pub fn get_clip_start(&self) -> SharedString { self.0.properties.clip_start.borrow().clone() }
    pub fn set_clip_start(&self, value: SharedString) { *self.0.properties.clip_start.borrow_mut() = value; }
    pub fn get_paired_start(&self) -> SharedString { self.0.properties.paired_start.borrow().clone() }
    pub fn set_paired_start(&self, value: SharedString) { *self.0.properties.paired_start.borrow_mut() = value; }
    pub fn get_paired_source_in(&self) -> SharedString { self.0.properties.paired_source_in.borrow().clone() }
    pub fn set_paired_source_in(&self, value: SharedString) { *self.0.properties.paired_source_in.borrow_mut() = value; }
    pub fn get_paired_duration(&self) -> SharedString { self.0.properties.paired_duration.borrow().clone() }
    pub fn set_paired_duration(&self, value: SharedString) { *self.0.properties.paired_duration.borrow_mut() = value; }
    pub fn get_clip_source_in(&self) -> SharedString { self.0.properties.clip_source_in.borrow().clone() }
    pub fn set_clip_source_in(&self, value: SharedString) { *self.0.properties.clip_source_in.borrow_mut() = value; }
    pub fn get_clip_duration(&self) -> SharedString { self.0.properties.clip_duration.borrow().clone() }
    pub fn set_clip_duration(&self, value: SharedString) { *self.0.properties.clip_duration.borrow_mut() = value; }
    pub fn get_clip_speed(&self) -> SharedString { self.0.properties.clip_speed.borrow().clone() }
    pub fn set_clip_speed(&self, value: SharedString) { *self.0.properties.clip_speed.borrow_mut() = value; }
    pub fn get_speed_dialog_open(&self) -> bool { self.0.properties.speed_dialog_open.borrow().clone() }
    pub fn set_speed_dialog_open(&self, value: bool) { *self.0.properties.speed_dialog_open.borrow_mut() = value; }
    pub fn get_speed_dialog_speed(&self) -> SharedString { self.0.properties.speed_dialog_speed.borrow().clone() }
    pub fn set_speed_dialog_speed(&self, value: SharedString) { *self.0.properties.speed_dialog_speed.borrow_mut() = value; }
    pub fn get_speed_dialog_duration(&self) -> SharedString { self.0.properties.speed_dialog_duration.borrow().clone() }
    pub fn set_speed_dialog_duration(&self, value: SharedString) { *self.0.properties.speed_dialog_duration.borrow_mut() = value; }
    pub fn get_speed_dialog_ripple(&self) -> bool { self.0.properties.speed_dialog_ripple.borrow().clone() }
    pub fn set_speed_dialog_ripple(&self, value: bool) { *self.0.properties.speed_dialog_ripple.borrow_mut() = value; }
    pub fn get_speed_dialog_sampling(&self) -> SharedString { self.0.properties.speed_dialog_sampling.borrow().clone() }
    pub fn set_speed_dialog_sampling(&self, value: SharedString) { *self.0.properties.speed_dialog_sampling.borrow_mut() = value; }
    pub fn get_speed_dialog_video(&self) -> bool { self.0.properties.speed_dialog_video.borrow().clone() }
    pub fn set_speed_dialog_video(&self, value: bool) { *self.0.properties.speed_dialog_video.borrow_mut() = value; }
    pub fn get_speed_dialog_audio(&self) -> bool { self.0.properties.speed_dialog_audio.borrow().clone() }
    pub fn set_speed_dialog_audio(&self, value: bool) { *self.0.properties.speed_dialog_audio.borrow_mut() = value; }
    pub fn get_speed_dialog_pitch(&self) -> bool { self.0.properties.speed_dialog_pitch.borrow().clone() }
    pub fn set_speed_dialog_pitch(&self, value: bool) { *self.0.properties.speed_dialog_pitch.borrow_mut() = value; }
    pub fn get_scene_dialog_open(&self) -> bool { self.0.properties.scene_dialog_open.borrow().clone() }
    pub fn set_scene_dialog_open(&self, value: bool) { *self.0.properties.scene_dialog_open.borrow_mut() = value; }
    pub fn get_scene_dialog_sensitivity(&self) -> SharedString { self.0.properties.scene_dialog_sensitivity.borrow().clone() }
    pub fn set_scene_dialog_sensitivity(&self, value: SharedString) { *self.0.properties.scene_dialog_sensitivity.borrow_mut() = value; }
    pub fn get_scene_dialog_split(&self) -> bool { self.0.properties.scene_dialog_split.borrow().clone() }
    pub fn set_scene_dialog_split(&self, value: bool) { *self.0.properties.scene_dialog_split.borrow_mut() = value; }
    pub fn get_speed_dialog_by_duration(&self) -> bool { self.0.properties.speed_dialog_by_duration.borrow().clone() }
    pub fn set_speed_dialog_by_duration(&self, value: bool) { *self.0.properties.speed_dialog_by_duration.borrow_mut() = value; }
    pub fn get_speed_dialog_detail(&self) -> SharedString { self.0.properties.speed_dialog_detail.borrow().clone() }
    pub fn set_speed_dialog_detail(&self, value: SharedString) { *self.0.properties.speed_dialog_detail.borrow_mut() = value; }
    pub fn get_paste_attributes_open(&self) -> bool { self.0.properties.paste_attributes_open.borrow().clone() }
    pub fn set_paste_attributes_open(&self, value: bool) { *self.0.properties.paste_attributes_open.borrow_mut() = value; }
    /// Whether the Paste Attributes dialog is removing attributes instead.
    pub fn get_paste_attributes_removing(&self) -> bool { *self.0.properties.paste_attributes_removing.borrow() }
    pub fn set_paste_attributes_removing(&self, value: bool) { *self.0.properties.paste_attributes_removing.borrow_mut() = value; }
    pub fn get_paste_attributes_motion(&self) -> bool { self.0.properties.paste_attributes_motion.borrow().clone() }
    pub fn set_paste_attributes_motion(&self, value: bool) { *self.0.properties.paste_attributes_motion.borrow_mut() = value; }
    pub fn get_paste_attributes_keyframes(&self) -> bool { self.0.properties.paste_attributes_keyframes.borrow().clone() }
    pub fn set_paste_attributes_keyframes(&self, value: bool) { *self.0.properties.paste_attributes_keyframes.borrow_mut() = value; }
    pub fn get_paste_attributes_speed(&self) -> bool { self.0.properties.paste_attributes_speed.borrow().clone() }
    pub fn set_paste_attributes_speed(&self, value: bool) { *self.0.properties.paste_attributes_speed.borrow_mut() = value; }
    pub fn get_paste_attributes_effects(&self) -> bool { *self.0.properties.paste_attributes_effects.borrow() }
    pub fn set_paste_attributes_effects(&self, value: bool) { *self.0.properties.paste_attributes_effects.borrow_mut() = value; }
    pub fn get_paste_attributes_fades(&self) -> bool { self.0.properties.paste_attributes_fades.borrow().clone() }
    pub fn set_paste_attributes_fades(&self, value: bool) { *self.0.properties.paste_attributes_fades.borrow_mut() = value; }
    pub fn get_clip_transform_position_x(&self) -> SharedString { self.0.properties.clip_transform_position_x.borrow().clone() }
    pub fn set_clip_transform_position_x(&self, value: SharedString) { *self.0.properties.clip_transform_position_x.borrow_mut() = value; }
    pub fn get_clip_transform_position_y(&self) -> SharedString { self.0.properties.clip_transform_position_y.borrow().clone() }
    pub fn set_clip_transform_position_y(&self, value: SharedString) { *self.0.properties.clip_transform_position_y.borrow_mut() = value; }
    pub fn get_clip_transform_scale_x(&self) -> SharedString { self.0.properties.clip_transform_scale_x.borrow().clone() }
    pub fn set_clip_transform_scale_x(&self, value: SharedString) { *self.0.properties.clip_transform_scale_x.borrow_mut() = value; }
    pub fn get_clip_transform_scale_y(&self) -> SharedString { self.0.properties.clip_transform_scale_y.borrow().clone() }
    pub fn set_clip_transform_scale_y(&self, value: SharedString) { *self.0.properties.clip_transform_scale_y.borrow_mut() = value; }
    pub fn get_clip_transform_rotation(&self) -> SharedString { self.0.properties.clip_transform_rotation.borrow().clone() }
    pub fn set_clip_transform_rotation(&self, value: SharedString) { *self.0.properties.clip_transform_rotation.borrow_mut() = value; }
    pub fn get_clip_transform_anchor_x(&self) -> SharedString { self.0.properties.clip_transform_anchor_x.borrow().clone() }
    pub fn set_clip_transform_anchor_x(&self, value: SharedString) { *self.0.properties.clip_transform_anchor_x.borrow_mut() = value; }
    pub fn get_clip_transform_anchor_y(&self) -> SharedString { self.0.properties.clip_transform_anchor_y.borrow().clone() }
    pub fn set_clip_transform_anchor_y(&self, value: SharedString) { *self.0.properties.clip_transform_anchor_y.borrow_mut() = value; }
    pub fn get_clip_transform_opacity(&self) -> SharedString { self.0.properties.clip_transform_opacity.borrow().clone() }
    pub fn set_clip_transform_opacity(&self, value: SharedString) { *self.0.properties.clip_transform_opacity.borrow_mut() = value; }
    pub fn get_clip_transform_crop_left(&self) -> SharedString { self.0.properties.clip_transform_crop_left.borrow().clone() }
    pub fn set_clip_transform_crop_left(&self, value: SharedString) { *self.0.properties.clip_transform_crop_left.borrow_mut() = value; }
    pub fn get_clip_transform_crop_top(&self) -> SharedString { self.0.properties.clip_transform_crop_top.borrow().clone() }
    pub fn set_clip_transform_crop_top(&self, value: SharedString) { *self.0.properties.clip_transform_crop_top.borrow_mut() = value; }
    pub fn get_clip_transform_crop_right(&self) -> SharedString { self.0.properties.clip_transform_crop_right.borrow().clone() }
    pub fn set_clip_transform_crop_right(&self, value: SharedString) { *self.0.properties.clip_transform_crop_right.borrow_mut() = value; }
    pub fn get_clip_transform_crop_bottom(&self) -> SharedString { self.0.properties.clip_transform_crop_bottom.borrow().clone() }
    pub fn set_clip_transform_crop_bottom(&self, value: SharedString) { *self.0.properties.clip_transform_crop_bottom.borrow_mut() = value; }
    pub fn get_keyframe_property(&self) -> SharedString { self.0.properties.keyframe_property.borrow().clone() }
    pub fn set_keyframe_property(&self, value: SharedString) { *self.0.properties.keyframe_property.borrow_mut() = value; }
    pub fn get_keyframe_time(&self) -> SharedString { self.0.properties.keyframe_time.borrow().clone() }
    pub fn set_keyframe_time(&self, value: SharedString) { *self.0.properties.keyframe_time.borrow_mut() = value; }
    pub fn get_keyframe_value(&self) -> SharedString { self.0.properties.keyframe_value.borrow().clone() }
    pub fn set_keyframe_value(&self, value: SharedString) { *self.0.properties.keyframe_value.borrow_mut() = value; }
    pub fn get_keyframe_interpolation(&self) -> SharedString { self.0.properties.keyframe_interpolation.borrow().clone() }
    pub fn set_keyframe_interpolation(&self, value: SharedString) { *self.0.properties.keyframe_interpolation.borrow_mut() = value; }
    pub fn get_source_timecode(&self) -> SharedString { self.0.properties.source_timecode.borrow().clone() }
    pub fn set_source_timecode(&self, value: SharedString) { *self.0.properties.source_timecode.borrow_mut() = value; }
    pub fn get_source_duration_label(&self) -> SharedString { self.0.properties.source_duration_label.borrow().clone() }
    pub fn set_source_duration_label(&self, value: SharedString) { *self.0.properties.source_duration_label.borrow_mut() = value; }
    pub fn get_source_in_label(&self) -> SharedString { self.0.properties.source_in_label.borrow().clone() }
    pub fn set_source_in_label(&self, value: SharedString) { *self.0.properties.source_in_label.borrow_mut() = value; }
    pub fn get_source_out_label(&self) -> SharedString { self.0.properties.source_out_label.borrow().clone() }
    pub fn set_source_out_label(&self, value: SharedString) { *self.0.properties.source_out_label.borrow_mut() = value; }
    pub fn get_source_ratio(&self) -> f32 { self.0.properties.source_ratio.borrow().clone() }
    pub fn set_source_ratio(&self, value: f32) { *self.0.properties.source_ratio.borrow_mut() = value; }
    pub fn get_source_in_ratio(&self) -> f32 { self.0.properties.source_in_ratio.borrow().clone() }
    pub fn set_source_in_ratio(&self, value: f32) { *self.0.properties.source_in_ratio.borrow_mut() = value; }
    pub fn get_source_out_ratio(&self) -> f32 { self.0.properties.source_out_ratio.borrow().clone() }
    pub fn set_source_out_ratio(&self, value: f32) { *self.0.properties.source_out_ratio.borrow_mut() = value; }
    pub fn get_source_range_label(&self) -> SharedString { self.0.properties.source_range_label.borrow().clone() }
    pub fn set_source_range_label(&self, value: SharedString) { *self.0.properties.source_range_label.borrow_mut() = value; }
    pub fn get_source_ready(&self) -> bool { self.0.properties.source_ready.borrow().clone() }
    pub fn set_source_ready(&self, value: bool) { *self.0.properties.source_ready.borrow_mut() = value; }
    pub fn get_can_edit_av(&self) -> bool { self.0.properties.can_edit_av.borrow().clone() }
    pub fn set_can_edit_av(&self, value: bool) { *self.0.properties.can_edit_av.borrow_mut() = value; }
    pub fn get_aligned_av_detail(&self) -> SharedString { self.0.properties.aligned_av_detail.borrow().clone() }
    pub fn set_aligned_av_detail(&self, value: SharedString) { *self.0.properties.aligned_av_detail.borrow_mut() = value; }
    pub fn get_paired_tools_open(&self) -> bool { self.0.properties.paired_tools_open.borrow().clone() }
    pub fn set_paired_tools_open(&self, value: bool) { *self.0.properties.paired_tools_open.borrow_mut() = value; }
    pub fn get_dragging_media(&self) -> i32 { self.0.properties.dragging_media.borrow().clone() }
    pub fn set_dragging_media(&self, value: i32) { *self.0.properties.dragging_media.borrow_mut() = value; }
    pub fn get_drag_label(&self) -> SharedString { self.0.properties.drag_label.borrow().clone() }
    pub fn set_drag_label(&self, value: SharedString) { *self.0.properties.drag_label.borrow_mut() = value; }
    pub fn get_drag_x(&self) -> f32 { self.0.properties.drag_x.borrow().clone() }
    pub fn set_drag_x(&self, value: f32) { *self.0.properties.drag_x.borrow_mut() = value; }
    pub fn get_drag_y(&self) -> f32 { self.0.properties.drag_y.borrow().clone() }
    pub fn set_drag_y(&self, value: f32) { *self.0.properties.drag_y.borrow_mut() = value; }
    pub fn get_recent_projects(&self) -> ModelRc<RecentProjectItem> { self.0.properties.recent_projects.borrow().clone() }
    pub fn set_recent_projects(&self, value: ModelRc<RecentProjectItem>) { *self.0.properties.recent_projects.borrow_mut() = value; }
    pub fn get_mixer_tracks(&self) -> ModelRc<MixerTrackItem> { self.0.properties.mixer_tracks.borrow().clone() }
    pub fn set_mixer_tracks(&self, value: ModelRc<MixerTrackItem>) { *self.0.properties.mixer_tracks.borrow_mut() = value; }
    pub fn get_master_gain_db(&self) -> SharedString { self.0.properties.master_gain_db.borrow().clone() }
    pub fn set_master_gain_db(&self, value: SharedString) { *self.0.properties.master_gain_db.borrow_mut() = value; }
    pub fn get_master_level(&self) -> f32 { self.0.properties.master_level.borrow().clone() }
    pub fn set_master_level(&self, value: f32) { *self.0.properties.master_level.borrow_mut() = value; }
    pub fn get_master_hold(&self) -> f32 { self.0.properties.master_hold.borrow().clone() }
    pub fn set_master_hold(&self, value: f32) { *self.0.properties.master_hold.borrow_mut() = value; }
    pub fn get_master_level_left(&self) -> f32 { self.0.properties.master_level_left.borrow().clone() }
    pub fn set_master_level_left(&self, value: f32) { *self.0.properties.master_level_left.borrow_mut() = value; }
    pub fn get_master_level_right(&self) -> f32 { self.0.properties.master_level_right.borrow().clone() }
    pub fn set_master_level_right(&self, value: f32) { *self.0.properties.master_level_right.borrow_mut() = value; }
    pub fn get_master_hold_left(&self) -> f32 { self.0.properties.master_hold_left.borrow().clone() }
    pub fn set_master_hold_left(&self, value: f32) { *self.0.properties.master_hold_left.borrow_mut() = value; }
    pub fn get_master_hold_right(&self) -> f32 { self.0.properties.master_hold_right.borrow().clone() }
    pub fn set_master_hold_right(&self, value: f32) { *self.0.properties.master_hold_right.borrow_mut() = value; }
    pub fn get_master_clipped(&self) -> bool { self.master_clipped_channels().into_iter().any(|clipped| clipped) }
    pub(super) fn master_clipped_channels(&self) -> [bool; 2] { self.0.properties.master_clipped_channels.get() }
    pub(super) fn set_master_clipped_channels(&self, channels: [bool; 2]) { self.0.properties.master_clipped_channels.set(channels); }
    /// Momentary, short-term and integrated loudness of the last playback, in LUFS.
    pub(super) fn master_loudness(&self) -> [f32; 3] { self.0.properties.master_loudness.get() }
    pub(super) fn set_master_loudness(&self, loudness: [f32; 3]) { self.0.properties.master_loudness.set(loudness); }
    /// Loudness range of the last playback, in LU.
    pub(super) fn master_loudness_range(&self) -> f32 { self.0.properties.master_loudness_range.get() }
    pub(super) fn set_master_loudness_range(&self, range: f32) { self.0.properties.master_loudness_range.set(range); }
    pub(super) fn master_true_peak(&self) -> f32 { self.0.properties.master_true_peak.get() }
    pub(super) fn set_master_true_peak(&self, dbtp: f32) { self.0.properties.master_true_peak.set(dbtp); }
    pub(super) fn record_master_loudness(&self, frame: i64, short_term: f32) { self.0.properties.master_loudness_history.borrow_mut().record(frame, short_term); }
    pub(super) fn clear_master_loudness_history(&self) { self.0.properties.master_loudness_history.borrow_mut().clear(); }
    pub(super) fn master_loudness_history(&self) -> Vec<f32> { self.0.properties.master_loudness_history.borrow().readings().collect() }
    pub fn get_effect_catalog(&self) -> ModelRc<EffectCatalogItem> { self.0.properties.effect_catalog.borrow().clone() }
    pub fn set_effect_catalog(&self, value: ModelRc<EffectCatalogItem>) { *self.0.properties.effect_catalog.borrow_mut() = value; }
    pub fn get_clip_effects(&self) -> ModelRc<EffectItem> { self.0.properties.clip_effects.borrow().clone() }
    pub fn get_colour_clip(&self) -> bool { self.0.properties.colour_clip.borrow().clone() }
    pub fn set_colour_clip(&self, value: bool) { *self.0.properties.colour_clip.borrow_mut() = value; }
    pub fn get_colour_match(&self) -> ModelRc<f32> { self.0.properties.colour_match.borrow().clone() }
    pub fn set_colour_match(&self, value: ModelRc<f32>) { *self.0.properties.colour_match.borrow_mut() = value; }
    pub fn get_colour_secondary(&self) -> ModelRc<f32> { self.0.properties.colour_secondary.borrow().clone() }
    pub fn set_colour_secondary(&self, value: ModelRc<f32>) { *self.0.properties.colour_secondary.borrow_mut() = value; }
    pub fn get_colour_huesat(&self) -> ModelRc<f32> { self.0.properties.colour_huesat.borrow().clone() }
    pub fn set_colour_huesat(&self, value: ModelRc<f32>) { *self.0.properties.colour_huesat.borrow_mut() = value; }
    pub fn get_colour_vignette(&self) -> ModelRc<f32> { self.0.properties.colour_vignette.borrow().clone() }
    pub fn set_colour_vignette(&self, value: ModelRc<f32>) { *self.0.properties.colour_vignette.borrow_mut() = value; }
    pub fn get_colour_tone(&self) -> ModelRc<f32> { self.0.properties.colour_tone.borrow().clone() }
    pub fn set_colour_tone(&self, value: ModelRc<f32>) { *self.0.properties.colour_tone.borrow_mut() = value; }
    pub fn get_sound_clip(&self) -> bool { *self.0.properties.sound_clip.borrow() }
    pub fn set_sound_clip(&self, value: bool) { *self.0.properties.sound_clip.borrow_mut() = value; }
    pub fn get_sound_type(&self) -> SharedString { self.0.properties.sound_type.borrow().clone() }
    pub fn set_sound_type(&self, value: SharedString) { *self.0.properties.sound_type.borrow_mut() = value; }
    pub fn get_remap_clip(&self) -> bool { *self.0.properties.remap_clip.borrow() }
    pub fn set_remap_clip(&self, value: bool) { *self.0.properties.remap_clip.borrow_mut() = value; }
    pub fn get_remap_rows(&self) -> ModelRc<SharedString> { self.0.properties.remap_rows.borrow().clone() }
    pub fn set_remap_rows(&self, value: ModelRc<SharedString>) { *self.0.properties.remap_rows.borrow_mut() = value; }
    pub fn get_remap_speeds(&self) -> ModelRc<SharedString> { self.0.properties.remap_speeds.borrow().clone() }
    pub fn set_remap_speeds(&self, value: ModelRc<SharedString>) { *self.0.properties.remap_speeds.borrow_mut() = value; }
    pub fn get_sound_controls(&self) -> ModelRc<f32> { self.0.properties.sound_controls.borrow().clone() }
    pub fn set_sound_controls(&self, value: ModelRc<f32>) { *self.0.properties.sound_controls.borrow_mut() = value; }
    pub fn get_colour_basic(&self) -> ModelRc<f32> { self.0.properties.colour_basic.borrow().clone() }
    pub fn set_colour_basic(&self, value: ModelRc<f32>) { *self.0.properties.colour_basic.borrow_mut() = value; }
    pub fn get_colour_curves(&self) -> ModelRc<f32> { self.0.properties.colour_curves.borrow().clone() }
    pub fn set_colour_curves(&self, value: ModelRc<f32>) { *self.0.properties.colour_curves.borrow_mut() = value; }
    pub fn get_colour_wheels(&self) -> ModelRc<f32> { self.0.properties.colour_wheels.borrow().clone() }
    pub fn set_colour_wheels(&self, value: ModelRc<f32>) { *self.0.properties.colour_wheels.borrow_mut() = value; }
    pub fn get_colour_lut(&self) -> SharedString { self.0.properties.colour_lut.borrow().clone() }
    pub fn set_colour_lut(&self, value: SharedString) { *self.0.properties.colour_lut.borrow_mut() = value; }
    pub fn get_clip_blend_mode(&self) -> SharedString { self.0.properties.clip_blend_mode.borrow().clone() }
    pub fn set_clip_blend_mode(&self, value: SharedString) { *self.0.properties.clip_blend_mode.borrow_mut() = value; }
    pub fn get_colour_lut_index(&self) -> i32 { *self.0.properties.colour_lut_index.borrow() }
    pub fn set_colour_lut_index(&self, value: i32) { *self.0.properties.colour_lut_index.borrow_mut() = value; }
    pub fn get_colour_lut_intensity(&self) -> f32 { *self.0.properties.colour_lut_intensity.borrow() }
    pub fn set_colour_lut_intensity(&self, value: f32) { *self.0.properties.colour_lut_intensity.borrow_mut() = value; }
    pub fn get_colour_lut_missing(&self) -> bool { self.0.properties.colour_lut_missing.borrow().clone() }
    pub fn set_colour_lut_missing(&self, value: bool) { *self.0.properties.colour_lut_missing.borrow_mut() = value; }
    pub fn set_clip_effects(&self, value: ModelRc<EffectItem>) { *self.0.properties.clip_effects.borrow_mut() = value; }
    pub fn get_effect_query(&self) -> SharedString { self.0.properties.effect_query.borrow().clone() }
    pub fn set_effect_query(&self, value: SharedString) { *self.0.properties.effect_query.borrow_mut() = value; }
    pub fn get_selected_effect(&self) -> i32 { self.0.properties.selected_effect.borrow().clone() }
    pub fn set_selected_effect(&self, value: i32) { *self.0.properties.selected_effect.borrow_mut() = value; }
    pub fn get_clip_fade_in(&self) -> SharedString { self.0.properties.clip_fade_in.borrow().clone() }
    pub fn set_clip_fade_in(&self, value: SharedString) { *self.0.properties.clip_fade_in.borrow_mut() = value; }
    pub fn get_clip_fade_out(&self) -> SharedString { self.0.properties.clip_fade_out.borrow().clone() }
    pub fn set_clip_fade_out(&self, value: SharedString) { *self.0.properties.clip_fade_out.borrow_mut() = value; }
    pub fn on_palette_filter(&self, handler: impl Fn() -> () + 'static) { *self.0.callbacks.palette_filter.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_palette_filter(&self) -> () { let handler = self.0.callbacks.palette_filter.borrow().clone(); handler.map(|handler| handler()).unwrap_or_default() }
    pub fn on_palette_run(&self, handler: impl Fn(SharedString) -> () + 'static) { *self.0.callbacks.palette_run.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_palette_run(&self, arg0: SharedString) -> () { let handler = self.0.callbacks.palette_run.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_filter_changed(&self, handler: impl Fn() -> () + 'static) { *self.0.callbacks.filter_changed.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_filter_changed(&self) -> () { let handler = self.0.callbacks.filter_changed.borrow().clone(); handler.map(|handler| handler()).unwrap_or_default() }
    pub fn on_shortcuts_changed(&self, handler: impl Fn() -> () + 'static) { *self.0.callbacks.shortcuts_changed.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_shortcuts_changed(&self) -> () { let handler = self.0.callbacks.shortcuts_changed.borrow().clone(); handler.map(|handler| handler()).unwrap_or_default() }
    pub fn on_edit_shortcut(&self, handler: impl Fn(SharedString, bool, bool, bool) -> bool + 'static) { *self.0.callbacks.edit_shortcut.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_edit_shortcut(&self, arg0: SharedString, arg1: bool, arg2: bool, arg3: bool) -> bool { let handler = self.0.callbacks.edit_shortcut.borrow().clone(); handler.map(|handler| handler(arg0, arg1, arg2, arg3)).unwrap_or_default() }
    pub fn on_source_seek(&self, handler: impl Fn(f32) -> () + 'static) { *self.0.callbacks.source_seek.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_source_seek(&self, arg0: f32) -> () { let handler = self.0.callbacks.source_seek.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_view_changed(&self, handler: impl Fn() -> () + 'static) { *self.0.callbacks.view_changed.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_view_changed(&self) -> () { let handler = self.0.callbacks.view_changed.borrow().clone(); handler.map(|handler| handler()).unwrap_or_default() }
    pub fn on_command_invoked(&self, handler: impl Fn(SharedString) -> () + 'static) { *self.0.callbacks.command_invoked.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_command_invoked(&self, arg0: SharedString) -> () { let handler = self.0.callbacks.command_invoked.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_open_recent(&self, handler: impl Fn(i32) -> () + 'static) { *self.0.callbacks.open_recent.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_open_recent(&self, arg0: i32) -> () { let handler = self.0.callbacks.open_recent.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_media_dropped(&self, handler: impl Fn(i32, f32, i32) -> () + 'static) { *self.0.callbacks.media_dropped.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_media_dropped(&self, arg0: i32, arg1: f32, arg2: i32) -> () { let handler = self.0.callbacks.media_dropped.borrow().clone(); handler.map(|handler| handler(arg0, arg1, arg2)).unwrap_or_default() }
    pub fn on_timeline_gap_clicked(&self, handler: impl Fn(f32, i32) -> () + 'static) { *self.0.callbacks.timeline_gap_clicked.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_timeline_gap_clicked(&self, arg0: f32, arg1: i32) -> () { let handler = self.0.callbacks.timeline_gap_clicked.borrow().clone(); handler.map(|handler| handler(arg0, arg1)).unwrap_or_default() }
    pub fn on_media_matches(&self, handler: impl Fn(SharedString, SharedString) -> bool + 'static) { *self.0.callbacks.media_matches.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_media_matches(&self, arg0: SharedString, arg1: SharedString) -> bool { let handler = self.0.callbacks.media_matches.borrow().clone(); handler.map(|handler| handler(arg0, arg1)).unwrap_or_default() }
    pub fn on_media_selected(&self, handler: impl Fn(i32) -> () + 'static) { *self.0.callbacks.media_selected.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_media_selected(&self, arg0: i32) -> () { let handler = self.0.callbacks.media_selected.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_clip_selected(&self, handler: impl Fn(i32) -> () + 'static) { *self.0.callbacks.clip_selected.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_clip_selected(&self, arg0: i32) -> () { let handler = self.0.callbacks.clip_selected.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_clip_extend_selected(&self, handler: impl Fn(i32) -> () + 'static) { *self.0.callbacks.clip_extend_selected.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_clip_extend_selected(&self, arg0: i32) -> () { let handler = self.0.callbacks.clip_extend_selected.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_clip_select_forward(&self, handler: impl Fn(i32) -> () + 'static) { *self.0.callbacks.clip_select_forward.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_clip_select_forward(&self, arg0: i32) -> () { let handler = self.0.callbacks.clip_select_forward.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_timeline_marquee(&self, handler: impl Fn(f32, f32, f32, f32, bool) -> () + 'static) { *self.0.callbacks.timeline_marquee.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_timeline_marquee(&self, arg0: f32, arg1: f32, arg2: f32, arg3: f32, arg4: bool) -> () { let handler = self.0.callbacks.timeline_marquee.borrow().clone(); handler.map(|handler| handler(arg0, arg1, arg2, arg3, arg4)).unwrap_or_default() }
    pub fn on_clip_adjusted(&self, handler: impl Fn(i32, f32, SharedString, f32) -> () + 'static) { *self.0.callbacks.clip_adjusted.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_clip_adjusted(&self, arg0: i32, arg1: f32, arg2: SharedString, arg3: f32) -> () { let handler = self.0.callbacks.clip_adjusted.borrow().clone(); handler.map(|handler| handler(arg0, arg1, arg2, arg3)).unwrap_or_default() }
    pub fn on_clip_moved_to_row(&self, handler: impl Fn(i32, f32, i32, f32) -> () + 'static) { *self.0.callbacks.clip_moved_to_row.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_clip_moved_to_row(&self, arg0: i32, arg1: f32, arg2: i32, arg3: f32) -> () { let handler = self.0.callbacks.clip_moved_to_row.borrow().clone(); handler.map(|handler| handler(arg0, arg1, arg2, arg3)).unwrap_or_default() }
    pub fn on_seek(&self, handler: impl Fn(f32) -> () + 'static) { *self.0.callbacks.seek.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_seek(&self, arg0: f32) -> () { let handler = self.0.callbacks.seek.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_scrub(&self, handler: impl Fn(f32) -> () + 'static) { *self.0.callbacks.scrub.borrow_mut() = Some(Rc::new(handler)); }
    /// A ruler or scrub-bar move: the scrub handler, or else the seek one.
    pub fn invoke_scrub(&self, arg0: f32) -> () { let handler = self.0.callbacks.scrub.borrow().clone(); match handler { Some(handler) => handler(arg0), None => self.invoke_seek(arg0) } }
    pub fn on_track_action(&self, handler: impl Fn(i32, SharedString) -> () + 'static) { *self.0.callbacks.track_action.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_track_action(&self, arg0: i32, arg1: SharedString) -> () { let handler = self.0.callbacks.track_action.borrow().clone(); handler.map(|handler| handler(arg0, arg1)).unwrap_or_default() }
    pub fn on_mixer_action(&self, handler: impl Fn(i32, SharedString, SharedString) -> () + 'static) { *self.0.callbacks.mixer_action.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_mixer_action(&self, arg0: i32, arg1: SharedString, arg2: SharedString) -> () { let handler = self.0.callbacks.mixer_action.borrow().clone(); handler.map(|handler| handler(arg0, arg1, arg2)).unwrap_or_default() }
    pub fn on_effect_search(&self, handler: impl Fn(SharedString) -> () + 'static) { *self.0.callbacks.effect_search.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_effect_search(&self, arg0: SharedString) -> () { let handler = self.0.callbacks.effect_search.borrow().clone(); handler.map(|handler| handler(arg0)).unwrap_or_default() }
    pub fn on_effect_edit(&self, handler: impl Fn(i32, i32, SharedString) -> () + 'static) { *self.0.callbacks.effect_edit.borrow_mut() = Some(Rc::new(handler)); }
    pub fn invoke_effect_edit(&self, arg0: i32, arg1: i32, arg2: SharedString) -> () { let handler = self.0.callbacks.effect_edit.borrow().clone(); handler.map(|handler| handler(arg0, arg1, arg2)).unwrap_or_default() }
}
