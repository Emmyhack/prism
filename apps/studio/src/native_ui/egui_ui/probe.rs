//! Where the last frame put the panels tests aim at: the Program monitor,
//! the Timeline lanes and their view, each clip, each track header and each
//! Project media row. Tests compute pointer positions from it instead of
//! fixed coordinates.

use super::timeline::View;
use egui::Rect;

#[derive(Clone, Debug, Default)]
pub(in crate::native_ui) struct LayoutProbe {
    /// The Program monitor group.
    pub(in crate::native_ui) program: Option<Rect>,
    /// The multicam angle grid's tiles, angle 1 first.
    pub(in crate::native_ui) angle_tiles: Vec<Rect>,
    /// The maximized panel group's area, when one fills the workspace.
    #[cfg(test)]
    pub(in crate::native_ui) maximized: Option<Rect>,
    /// Each floating panel's window contents (#640).
    #[cfg(test)]
    pub(in crate::native_ui) floating: Vec<(String, Rect)>,
    pub(super) program_compare: Option<Rect>,
    /// The picture the custom guides were drawn over (#712).
    #[cfg(test)]
    pub(in crate::native_ui) guide_picture: Option<Rect>,
    /// Trim mode's outgoing and incoming pictures (#710).
    #[cfg(test)]
    pub(in crate::native_ui) trim_pictures: [Option<Rect>; 2],
    pub(super) media_browser_file: Option<Rect>,
    pub(super) media_browser_import: Option<Rect>,
    /// The Media Browser's first camera card recording and its Import button.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) card_recording: Option<Rect>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) card_import: Option<Rect>,
    #[cfg(test)]
    pub(super) program_button_editor: Option<Rect>,
    #[cfg(test)]
    pub(super) program_button_apply: Option<Rect>,
    #[cfg(test)]
    pub(super) program_button_hide_first: Option<Rect>,
    #[cfg(test)]
    pub(super) program_button_move_first: Option<Rect>,
    pub(super) source_compare: Option<Rect>,
    pub(super) source_picture: Option<Rect>,
    pub(in crate::native_ui) marker_comment: Option<Rect>,
    pub(in crate::native_ui) program_image: Option<Rect>,
    /// The Colour panel's Pick from Program button.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) colour_pick: Option<Rect>,
    /// The last of your own presets in the Effects browser.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) own_preset_row: Option<Rect>,
    /// Effect Controls' value graph, its ease's outgoing handle, and the
    /// settings filter.
    #[cfg(test)]
    pub(in crate::native_ui) graph_value: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) graph_ease_out: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) property_filter: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) follow_mask: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) find_text: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) replace_all: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) add_word: Option<Rect>,
    pub(super) program_zoom: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) video_transitions_tab: Option<Rect>,
    #[cfg(test)]
    pub(super) audio_effects_tab: Option<Rect>,
    #[cfg(test)]
    pub(super) dissolve_apply: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) add_ellipse: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) show_matte: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) title_roll: Option<Rect>,
    /// The Shots panel's cards: each shot's clip index and where.
    #[cfg(test)]
    pub(in crate::native_ui) shot_cards: Vec<(i32, Rect)>,
    /// The chosen shape's Gradient On/Off button.
    #[cfg(test)]
    pub(in crate::native_ui) gradient_toggle: Option<Rect>,
    /// Speaker names drawn in the Transcript view, with where.
    #[cfg(test)]
    pub(in crate::native_ui) speaker_labels: Vec<(String, Rect)>,
    /// The Text panel Source view's words, in order.
    #[cfg(test)]
    pub(in crate::native_ui) source_words: Vec<Rect>,
    /// The Source view's Transcribe Source button.
    #[cfg(test)]
    pub(in crate::native_ui) transcribe_source: Option<Rect>,
    /// The Scale row's Key button in a title's Keyframes section.
    #[cfg(test)]
    pub(in crate::native_ui) title_scale_key: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) limit_next_effect: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) crossfade_apply: Vec<(prism_project::TransitionKind, Rect)>,
    /// The Transitions tab's Apply to Cut buttons for video transitions.
    #[cfg(test)]
    pub(in crate::native_ui) video_transition_apply: Vec<(prism_project::TransitionKind, Rect)>,
    /// The selected gap on the timeline.
    #[cfg(test)]
    pub(in crate::native_ui) selected_gap: Option<Rect>,
    /// Effect Controls' colour picker for a Dip to Colour.
    #[cfg(test)]
    pub(in crate::native_ui) transition_colour: Option<Rect>,
    #[cfg(test)]
    pub(super) effect_presets_tab: Option<Rect>,
    #[cfg(test)]
    pub(super) effect_preset_apply: Option<Rect>,
    #[cfg(test)]
    pub(super) video_preset_row: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_text_editor: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) title_text_editor: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) text_editor: Option<(Rect, Rect)>,
    #[cfg(test)]
    pub(super) text_import: Option<Rect>,
    #[cfg(test)]
    pub(super) text_transcribe: Option<Rect>,
    /// The Sound panel's Dialogue, Music, SFX and Ambience buttons.
    #[cfg(test)]
    pub(super) sound_types: [Option<Rect>; 4],
    /// The Sound panel's Match Loudness button.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) sound_match: Option<Rect>,
    /// The Sound panel's Find Hum button.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) sound_hum: Option<Rect>,
    /// The Sound panel's Auto Tag button.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) sound_auto_tag: Option<Rect>,
    #[cfg(test)]
    pub(super) text_mark_range: Option<Rect>,
    /// Where the Transcript view drew each word.
    #[cfg(test)]
    pub(super) transcript_words: Vec<Rect>,
    /// Transcript view footer buttons by command.
    #[cfg(test)]
    pub(super) transcript_buttons: Vec<(&'static str, Rect)>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_apply: Option<Rect>,
    /// The Captions panel's Style button and its preset buttons, by name.
    #[cfg(test)]
    pub(in crate::native_ui) caption_style: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_words: Option<Rect>,
    /// The Words menu's items, one to three words.
    #[cfg(test)]
    pub(in crate::native_ui) caption_word_items: Vec<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_presets: Vec<(&'static str, Rect)>,
    /// The caption Style popup's font buttons.
    #[cfg(test)]
    pub(in crate::native_ui) caption_fonts: Vec<(prism_project::FontFamily, Rect)>,
    /// The Captions panel's track button, and its menu's items: each track,
    /// then New Track, the name field, Rename and Delete Track.
    #[cfg(test)]
    pub(in crate::native_ui) caption_track: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_track_items: Vec<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_track_actions: Vec<(&'static str, Rect)>,
    /// The track menu's Also show items: No Second Track, then each other
    /// track.
    #[cfg(test)]
    pub(in crate::native_ui) caption_track_with: Vec<Rect>,
    /// The track menu's Language button and, while it is open, its items:
    /// None, then each offered language.
    #[cfg(test)]
    pub(in crate::native_ui) caption_track_language: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_track_languages: Vec<Rect>,
    /// The Language menu's code field and its Set button.
    #[cfg(test)]
    pub(in crate::native_ui) caption_language_code: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_language_set: Option<Rect>,
    /// The Style popup's All Tracks and track-only choices, when shown.
    #[cfg(test)]
    pub(in crate::native_ui) caption_style_scope: Vec<Rect>,
    /// The caption lane's blocks, one per caption of the active track.
    #[cfg(test)]
    pub(in crate::native_ui) caption_lane_blocks: Vec<Rect>,
    /// A lane caption's open menu: Split at Playhead, Merge with Next,
    /// Delete.
    #[cfg(test)]
    pub(in crate::native_ui) caption_lane_menu: Vec<Rect>,
    /// Each caption lane, top to bottom, the active track's included.
    #[cfg(test)]
    pub(in crate::native_ui) caption_lanes: Vec<Rect>,
    /// The blocks on the other tracks' lanes, lane by lane.
    #[cfg(test)]
    pub(in crate::native_ui) caption_other_blocks: Vec<Rect>,
    /// The lane's text field while a caption is edited in place.
    #[cfg(test)]
    pub(in crate::native_ui) caption_lane_editor: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_rows: Vec<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) caption_previous: Option<Rect>,
    #[cfg(test)]
    pub(super) master_clip_lamps: [Option<Rect>; 2],
    /// A1's insert slot, its first insert's bypass and the first Add button.
    #[cfg(test)]
    pub(super) mixer_inserts: Option<Rect>,
    #[cfg(test)]
    pub(super) mixer_insert_bypass: Option<Rect>,
    #[cfg(test)]
    pub(super) mixer_insert_add: Option<Rect>,
    /// A1's fader travel.
    #[cfg(test)]
    pub(super) mixer_fader: Option<Rect>,
    /// A1's record arm and the Mixer's Record button.
    #[cfg(test)]
    pub(super) mixer_arm: Option<Rect>,
    #[cfg(test)]
    pub(super) mixer_record: Option<Rect>,
    /// A1's loudness readout and the Loudness panel's source list.
    #[cfg(test)]
    pub(super) mixer_strip_loudness: Option<Rect>,
    #[cfg(test)]
    pub(super) mixer_loudness_source: Option<Rect>,
    #[cfg(test)]
    pub(super) mixer_loudness_match: Option<Rect>,
    #[cfg(test)]
    pub(super) program_zoom_choices: Vec<(u16, Rect)>,
    pub(in crate::native_ui) program_title_edit: Option<Rect>,
    pub(in crate::native_ui) program_title_apply: Option<Rect>,
    /// The mask handles: the centre, then the sides and corners.
    pub(in crate::native_ui) program_mask_handles: Vec<Rect>,
    /// The path mask's points, in order.
    pub(in crate::native_ui) program_path_points: Vec<Rect>,
    /// The path mask's bezier handles that are not at their point.
    pub(in crate::native_ui) program_path_handles: Vec<Rect>,
    /// The place on the path's edge offered for a new point.
    pub(in crate::native_ui) program_path_add: Option<Rect>,
    /// How many path points are selected.
    pub(in crate::native_ui) program_path_selected: usize,
    /// The shape bar's Add, Subtract and Intersect buttons.
    pub(in crate::native_ui) program_shape_modes: Vec<Rect>,
    /// The shape bar's Remove Shape button.
    pub(in crate::native_ui) program_shape_remove: Option<Rect>,
    /// The feather field for the selected path points.
    pub(in crate::native_ui) program_point_feather: Option<Rect>,
    /// The Add Shape button beside Redraw Mask.
    pub(in crate::native_ui) program_pen_add_shape: Option<Rect>,
    /// The Track Forward button for the selected clip's mask.
    pub(in crate::native_ui) program_mask_track: Option<Rect>,
    /// The Track Backward button for the selected clip's mask.
    pub(in crate::native_ui) program_mask_track_back: Option<Rect>,
    /// The Scale (& Rotation) toggle under the track buttons.
    pub(in crate::native_ui) program_mask_track_whole: Option<Rect>,
    /// The Program monitor's Perspective tracking toggle.
    pub(in crate::native_ui) program_mask_track_perspective: Option<Rect>,
    /// The Draw Mask (or Redraw Mask) button.
    pub(in crate::native_ui) program_pen: Option<Rect>,
    /// The points of the path being drawn, in order.
    pub(in crate::native_ui) program_pen_points: Vec<Rect>,
    /// The lanes below the ruler, and how ratios map to x across them.
    pub(in crate::native_ui) lanes: Option<(Rect, View)>,
    #[cfg(test)]
    pub(super) timeline_source_edits: Vec<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) sequence_in_handle: Option<Rect>,
    /// The Markers panel's listed rows: (clip marker, index in its list).
    #[cfg(test)]
    pub(in crate::native_ui) marker_rows: Vec<(bool, i32)>,
    /// The timeline ruler.
    #[cfg(test)]
    pub(in crate::native_ui) ruler: Option<Rect>,
    /// The ruler flag of the first sequence marker.
    #[cfg(test)]
    pub(in crate::native_ui) first_marker_flag: Option<Rect>,
    #[cfg(test)]
    pub(in crate::native_ui) empty_fade_in_handle: Option<Rect>,
    /// Each timeline clip, by its index in `timeline-clips`.
    pub(in crate::native_ui) clips: Vec<Option<Rect>>,
    /// Each track's header row, by its index in `tracks`.
    pub(in crate::native_ui) track_headers: Vec<Option<Rect>>,
    /// Each track header's bottom edge, which sets its height (#631).
    #[cfg(test)]
    pub(in crate::native_ui) track_height_grips: Vec<Option<Rect>>,
    /// Each media row in the Project panel, top to bottom.
    pub(in crate::native_ui) media_rows: Vec<Rect>,
}

fn put(slots: &mut Vec<Option<Rect>>, index: usize, rect: Rect) {
    if slots.len() <= index {
        slots.resize(index + 1, None);
    }
    slots[index] = Some(rect);
}

impl LayoutProbe {
    pub(super) fn clip(&mut self, index: usize, rect: Rect) {
        put(&mut self.clips, index, rect);
    }

    pub(super) fn track_header(&mut self, index: usize, rect: Rect) {
        put(&mut self.track_headers, index, rect);
    }
}
