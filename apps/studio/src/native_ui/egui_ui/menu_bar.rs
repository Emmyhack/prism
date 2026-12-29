//! The standard editor menus (File, Edit, Clip, Sequence, Markers, Playback,
//! View, Window, Help). Every item runs an existing command or
//! changes the same view state. They are drawn in the window on
//! every platform; the Ctrl/Cmd shortcuts are handled by the
//! window's keyboard handling.

use super::{Studio, theme};
use crate::i18n::{en, ident, tr, tr_args};
use crate::native_ui::toolkit::Model;
use egui::Ui;

/// What a menu item does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    Command(&'static str),
    Workspace(&'static str),
    Preset(&'static str),
    /// A saved guide set, by index (#712).
    GuideSet(usize),
    DeleteGuideSet(usize),
    /// A saved workspace, by index.
    Saved(usize),
    DeleteSaved(usize),
    /// A sequence tab, by index.
    Sequence(usize),
    /// A sequence tab to place inside the open sequence, by index.
    Nest(usize),
    Browser(&'static str),
    Panel(&'static str),
    Recent(i32),
    Palette,
    Shortcuts,
    Scopes,
    SafeMargins,
    Matte,
    ScopeOverlay,
    Language(crate::i18n::Language),
    HighContrast,
}

/// A menu item as the command palette lists it (#680).
#[derive(Clone, Debug)]
pub(super) struct MenuCommand {
    /// The menus leading to it, as "Clip › Speed".
    pub path: String,
    pub label: String,
    pub shortcut: String,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub act: Act,
}

/// One menu entry.
enum Entry {
    Item {
        label: String,
        shortcut: &'static str,
        enabled: bool,
        checked: Option<bool>,
        act: Act,
    },
    Separator,
    Submenu(&'static str, Vec<Entry>),
}

/// The keys a menu item shows: its command's keys in the shortcut table,
/// custom ones included (#727), else its own label.
fn menu_shortcut(premiere: bool, shortcut: &'static str, act: &Act) -> String {
    match act {
        Act::Command(command) => crate::edit_shortcuts::menu_keys(premiere, command),
        _ => None,
    }
    .unwrap_or_else(|| tr(shortcut).into_owned())
}

fn item(label: impl Into<String>, enabled: bool, act: Act) -> Entry {
    Entry::Item {
        label: label.into(),
        shortcut: "",
        enabled,
        checked: None,
        act,
    }
}

fn keyed(label: &str, shortcut: &'static str, enabled: bool, act: Act) -> Entry {
    Entry::Item {
        label: label.to_owned(),
        shortcut,
        enabled,
        checked: None,
        act,
    }
}

fn check(label: impl Into<String>, checked: bool, enabled: bool, act: Act) -> Entry {
    Entry::Item {
        label: label.into(),
        shortcut: "",
        enabled,
        checked: Some(checked),
        act,
    }
}

use Act::Command as C;
use Entry::Separator as S;

/// The `marker.color.N` commands, in `MarkerColor::ALL` order.
const MARKER_COLOURS: [&str; 8] = [
    "marker.color.0",
    "marker.color.1",
    "marker.color.2",
    "marker.color.3",
    "marker.color.4",
    "marker.color.5",
    "marker.color.6",
    "marker.color.7",
];

/// How a Window menu panel entry is shown: an inspector tab (`P`), a
/// browser tab (`B`) or the Scopes toggle.
enum Shows {
    P(&'static str),
    B(&'static str),
    Scopes,
}

impl Studio {
    fn file_menu(&self) -> Vec<Entry> {
        let project = self.ui.get_has_project();
        let recent = self.ui.get_recent_projects();
        let mut open_recent: Vec<Entry> = recent
            .iter()
            .enumerate()
            .map(|(index, item_)| {
                item(
                    item_.name.to_string(),
                    !item_.missing,
                    Act::Recent(i32::try_from(index).unwrap_or(-1)),
                )
            })
            .collect();
        open_recent.push(S);
        open_recent.push(item(
            "Clear Recent Projects",
            recent.row_count() > 0,
            C("project.clear_recent"),
        ));
        vec![
            keyed("New Project", "Ctrl/⌘ N", true, C("project.new")),
            keyed("Open Project…", "Ctrl/⌘ O", true, C("project.open")),
            Entry::Submenu("Open Recent", open_recent),
            S,
            keyed("Save", "Ctrl/⌘ S", project, C("project.save")),
            keyed("Save As…", "Ctrl/⌘ Shift S", project, C("project.save_as")),
            item(
                "Recover Latest Autosave…",
                self.ui.get_recovery_count() > 0,
                C("recovery.recover_latest"),
            ),
            S,
            keyed("Import…", "Ctrl/⌘ I", true, C("project.import_media")),
            Entry::Submenu("Import Image Sequence", {
                let mut rates = vec![
                    item("At Sequence Rate…", project, C("media.import_sequence")),
                    S,
                ];
                rates.extend(
                    crate::native_ui::image_sequence_import::SEQUENCE_RATES
                        .iter()
                        .map(|(label, command)| item(format!("{label}…"), project, C(command))),
                );
                rates
            }),
            item("Import Timeline…", project, C("project.import_timeline")),
            item("New Multicam Source…", project, C("multicam.new")),
            item(
                "Relink Media…",
                self.ui.get_selected_media_index() >= 0,
                C("media.relink_source"),
            ),
            item(
                "Conform Frame Rate",
                self.ui.get_selected_media_index() >= 0,
                C("media.conform"),
            ),
            item(
                "Conform to Sequence Rate",
                self.ui.get_selected_media_index() >= 0,
                C("media.conform_sequence"),
            ),
            S,
            item("Export Media…", project, Act::Workspace("EXPORT")),
            item(
                "Export Timeline…",
                self.ui.get_has_project(),
                C("project.export_timeline"),
            ),
            item(
                "Export Frame…",
                self.ui.get_clip_count() > 0,
                C("program.export_frame"),
            ),
            S,
            item("Project Manager…", project, C("project.manager")),
        ]
    }

    fn help_menu() -> Vec<Entry> {
        vec![
            item("Keyboard Shortcuts", true, Act::Shortcuts),
            item("Find an Action…", true, Act::Palette),
            S,
            item("Crash Reports…", true, C("help.crash_reports")),
        ]
    }

    fn edit_menu(&self) -> Vec<Entry> {
        let clip = self.ui.get_selected_clip_index() >= 0;
        let project = self.ui.get_has_project();
        vec![
            item("Undo", self.ui.get_can_undo(), C("edit.undo")),
            item("Redo", self.ui.get_can_redo(), C("edit.redo")),
            S,
            item("Cut", clip, C("timeline.cut")),
            item("Copy", clip, C("timeline.copy")),
            item(
                "Paste",
                self.ui.get_clip_count() > 0 || project,
                C("timeline.paste"),
            ),
            item("Paste Insert", project, C("timeline.paste_insert")),
            keyed(
                "Paste Attributes…",
                "Ctrl/⌘ Alt V",
                clip,
                C("edit.paste_attributes"),
            ),
            item("Remove Attributes…", clip, C("edit.remove_attributes")),
            S,
            item("Clear", clip, C("timeline.delete")),
            item(
                "Ripple Delete",
                clip || self.ui.get_selected_gap_row() >= 0,
                C("timeline.ripple_delete"),
            ),
            item("Duplicate", clip, C("timeline.duplicate")),
            S,
            item("Keyboard Shortcuts…", true, Act::Shortcuts),
            keyed("Preferences…", "Ctrl/⌘ ,", true, C("edit.preferences")),
        ]
    }

    fn clip_menu_bar(&self) -> Vec<Entry> {
        let clip = self.ui.get_selected_clip_index() >= 0;
        let video = clip && !self.ui.get_selected_is_audio();
        let av = self.ui.get_can_edit_av();
        // Checked while the selected clip is shown and heard (#682).
        let enabled = usize::try_from(self.ui.get_selected_clip_index())
            .ok()
            .and_then(|index| self.ui.get_timeline_clips().row_data(index))
            .is_none_or(|item| !item.disabled);
        vec![
            Entry::Item {
                label: en("Enable").to_owned(),
                shortcut: en("Shift E"),
                enabled: clip,
                checked: Some(enabled),
                act: C("clip.enable"),
            },
            S,
            item("Match Frame", clip, C("source.match_frame")),
            // Replace Edit (#696).
            Entry::Submenu(
                "Replace With Clip",
                vec![
                    item(
                        "From Source Monitor",
                        clip && self.ui.get_source_ready(),
                        C("clip.replace_source"),
                    ),
                    item(
                        "From Source Monitor, Match Frame",
                        clip && self.ui.get_source_ready(),
                        C("clip.replace_source_match"),
                    ),
                ],
            ),
            item("Reveal in Project", clip, C("clip.reveal_project")),
            item(
                crate::native_ui::reveal_ui::reveal_label(),
                clip,
                C("clip.reveal_file"),
            ),
            item(
                "Move Clip to Track Above",
                clip,
                C("timeline.clip_track_up"),
            ),
            item(
                "Move Clip to Track Below",
                clip,
                C("timeline.clip_track_down"),
            ),
            item("Speed/Duration…", clip, C("clip.speed_dialog")),
            if self.runtime.scene_cuts_running() {
                item("Cancel Scene Detection", true, C("clip.scene_cuts"))
            } else {
                item("Detect Scene Cuts…", video, C("clip.scene_cuts"))
            },
            item("Add Clip Marker", clip, C("clip.add_marker")),
            item("Reverse", clip, C("clip.reverse")),
            item("Open Nested Sequence", clip, C("clip.open_nest")),
            Entry::Submenu("Switch Angle", self.switch_angle_entries()),
            Entry::Submenu(
                "Frame Hold",
                vec![
                    item("Add Frame Hold", video, C("clip.hold.add")),
                    item("Insert Frame Hold Segment", video, C("clip.hold.insert")),
                    S,
                    item("Hold on First Frame", video, C("clip.hold.first")),
                    item("Hold on Last Frame", video, C("clip.hold.last")),
                    item("Hold on Playhead Frame", video, C("clip.hold.playhead")),
                    item("Remove Frame Hold", video, C("clip.hold.off")),
                ],
            ),
            item("Link", clip, C("clip.link")),
            item("Unlink", clip, C("clip.unlink")),
            keyed("Group", "Ctrl/⌘ G", clip, C("clip.group")),
            keyed("Ungroup", "Ctrl/⌘ Shift G", clip, C("clip.ungroup")),
            S,
            item("Move Track Up", clip, C("timeline.track_up")),
            item("Move Track Down", clip, C("timeline.track_down")),
            S,
            item("Reset Transform", video, C("timeline.reset_transform")),
            item("Add Keyframe", clip, C("timeline.set_keyframe")),
            item("Delete Keyframe", clip, C("timeline.delete_keyframe")),
            S,
            Entry::Submenu(
                "Linked Audio and Video",
                vec![
                    item("Split Both at Playhead", av, C("timeline.split_av")),
                    item("Delete Both", av, C("timeline.delete_av")),
                    item("Ripple Delete Both", av, C("timeline.ripple_delete_av")),
                ],
            ),
        ]
    }

    /// Clip › Switch Angle: one checked entry per angle of the multicam
    /// clip under the playhead, keyed 1 to 9.
    fn switch_angle_entries(&self) -> Vec<Entry> {
        use crate::native_ui::multicam_ui::{ANGLE_COMMANDS, ANGLE_KEYS};
        let Some((names, current)) = self.runtime.switch_angle_menu(&self.ui) else {
            return vec![item("No multicam clip under the playhead", false, C(""))];
        };
        names
            .iter()
            .zip(ANGLE_COMMANDS.iter().zip(ANGLE_KEYS))
            .enumerate()
            .map(|(index, (name, (command, key)))| Entry::Item {
                label: tr_args("Angle {} · {}", &[&(index + 1).to_string(), name]),
                shortcut: key,
                enabled: true,
                checked: Some(index == current),
                act: C(command),
            })
            .collect()
    }

    /// Open Sequence's checked list and Insert Sequence's list, one entry
    /// per sequence tab; the open sequence cannot go inside itself.
    fn sequence_lists(&self, open: Option<usize>) -> (Vec<Entry>, Vec<Entry>) {
        let sequences = self
            .ui
            .get_sequence_tab_names()
            .iter()
            .enumerate()
            .map(|(index, name)| {
                check(
                    name.as_str(),
                    open == Some(index),
                    true,
                    Act::Sequence(index),
                )
            })
            .collect::<Vec<_>>();
        let nests = self
            .ui
            .get_sequence_tab_names()
            .iter()
            .enumerate()
            .map(|(index, name)| item(name.as_str(), open != Some(index), Act::Nest(index)))
            .collect::<Vec<_>>();
        (sequences, nests)
    }

    #[allow(clippy::too_many_lines)]
    fn sequence_menu(&self) -> Vec<Entry> {
        let project = self.ui.get_has_project();
        let marked =
            self.ui.get_sequence_in_ratio() >= 0.0 || self.ui.get_sequence_out_ratio() >= 0.0;
        let (width, height) = (self.ui.get_sequence_width(), self.ui.get_sequence_height());
        let dissolve = match (
            self.ui.get_selected_has_transition(),
            self.ui.get_selected_is_audio(),
        ) {
            (true, false) => en("Remove Cross Dissolve"),
            (false, false) => en("Apply Cross Dissolve"),
            (true, true) => en("Remove Crossfade"),
            (false, true) => en("Apply Crossfade"),
        };
        let open = usize::try_from(self.ui.get_sequence_tab()).ok();
        let has_sequence = self.ui.get_sequence_tab_names().row_count() > 0;
        let (sequences, nests) = self.sequence_lists(open);
        vec![
            item("New Sequence", project, C("sequence.new")),
            item("Duplicate Sequence", has_sequence, C("sequence.duplicate")),
            keyed(
                "Make Subsequence",
                "Shift U",
                has_sequence,
                C("sequence.make_subsequence"),
            ),
            item("Rename Sequence…", has_sequence, C("sequence.rename_open")),
            item("Delete Sequence…", has_sequence, C("sequence.delete_open")),
            Entry::Submenu("Open Sequence", sequences),
            Entry::Submenu("Insert Sequence at Playhead", nests),
            S,
            item("Render In to Out", has_sequence, C("sequence.render")),
            item(
                "Render Selection",
                has_sequence,
                C("sequence.render_selection"),
            ),
            item(
                "Delete Render Files",
                has_sequence,
                C("sequence.delete_renders"),
            ),
            S,
            keyed(
                "Add Edit",
                "Ctrl/⌘ K",
                self.ui.get_selected_clip_index() >= 0 || !self.ui.get_track_targets().is_empty(),
                C("timeline.add_edit"),
            ),
            keyed(
                "Trim Edit",
                "Shift T",
                self.ui.get_clip_count() > 1,
                C("timeline.trim_mode"),
            ),
            keyed(
                "Extend Edit to Playhead",
                "E",
                self.ui.get_selected_clip_index() >= 0 || self.runtime.trim.borrow().is_some(),
                C("timeline.extend_edit"),
            ),
            item("Lift", marked, C("sequence.lift")),
            item("Extract", marked, C("sequence.extract")),
            keyed(
                "Add Edit to All Tracks",
                "Ctrl/⌘ Shift K",
                self.ui.get_clip_count() > 0,
                C("timeline.split_all"),
            ),
            item(
                dissolve,
                self.ui.get_selected_clip_index() >= 0 && self.ui.get_selected_has_next(),
                C("timeline.toggle_dissolve"),
            ),
            item("Add Title", project, C("timeline.add_title")),
            Entry::Submenu(
                "Frame Size",
                vec![
                    check(
                        "1920 × 1080 (16:9)",
                        width == 1920 && height == 1080,
                        project,
                        C("sequence.frame_landscape"),
                    ),
                    check(
                        "3840 × 2160 (4K)",
                        width == 3840,
                        project,
                        C("sequence.frame_4k"),
                    ),
                    check(
                        "1080 × 1920 (9:16 Vertical)",
                        width == 1080 && height == 1920,
                        project,
                        C("sequence.frame_vertical"),
                    ),
                    check(
                        "1080 × 1080 (1:1 Square)",
                        width == 1080 && height == 1080,
                        project,
                        C("sequence.frame_square"),
                    ),
                ],
            ),
            check(
                "Drop-Frame Timecode",
                self.ui.get_sequence_drop_frame(),
                project && self.ui.get_sequence_drop_frame_allowed(),
                C("sequence.drop_frame"),
            ),
            S,
            item("Add Video Track", project, C("timeline.add_video_track")),
            item("Add Audio Track", project, C("timeline.add_audio_track")),
            item(
                "Delete Track",
                self.ui.get_selected_track_index() >= 0,
                C("timeline.delete_track"),
            ),
            keyed(
                "Expand Tracks",
                "Shift =",
                project,
                C("timeline.expand_tracks"),
            ),
            keyed(
                "Shrink Tracks",
                "Shift -",
                project,
                C("timeline.shrink_tracks"),
            ),
            item(
                "Rename Track…",
                self.ui.get_selected_track_index() >= 0,
                C("timeline.rename_track"),
            ),
            item(
                "Delete Empty Tracks",
                project,
                C("sequence.delete_empty_tracks"),
            ),
            S,
            check(
                "Snapping",
                self.ui.get_snap_enabled(),
                true,
                C("timeline.toggle_snap"),
            ),
            check(
                "Linked Selection",
                self.ui.get_linked_selection(),
                true,
                C("timeline.toggle_linked_selection"),
            ),
            item("Zoom In", true, C("view.zoom_in")),
            item("Zoom Out", true, C("view.zoom_out")),
            item("Zoom to Sequence", true, C("timeline.fit")),
        ]
    }

    fn markers_menu(&self) -> Vec<Entry> {
        let ready = self.ui.get_source_ready();
        let clips = self.ui.get_clip_count() > 0;
        let marked =
            self.ui.get_sequence_in_ratio() >= 0.0 || self.ui.get_sequence_out_ratio() >= 0.0;
        let markers = self.ui.get_timeline_markers().row_count() > 0;
        let clip_markers = self.ui.get_clip_markers().row_count() > 0;
        let source_markers = self.ui.get_source_marker_ratios().row_count() > 0;
        let any_marker = self.ui.get_selected_marker_index() >= 0
            || self.ui.get_selected_clip_marker_index() >= 0;
        vec![
            item("Mark In", ready, C("source.mark_in")),
            item("Mark Out", ready, C("source.mark_out")),
            item("Go to Source In", ready, C("source.go_in")),
            item("Go to Source Out", ready, C("source.go_out")),
            item("Clear Source In and Out", ready, C("source.clear_marks")),
            S,
            item("Mark Sequence In", clips, C("sequence.mark_in")),
            item("Mark Sequence Out", clips, C("sequence.mark_out")),
            item(
                "Clear Sequence In and Out",
                marked,
                C("sequence.clear_marks"),
            ),
            S,
            item("Add Marker", clips, C("timeline.add_marker")),
            item(
                "Add Sequence Marker",
                clips,
                C("timeline.add_sequence_marker"),
            ),
            item(
                "Delete Marker",
                self.ui.get_selected_marker_index() >= 0,
                C("timeline.delete_marker"),
            ),
            Entry::Submenu(
                "Marker Colour",
                MARKER_COLOURS
                    .into_iter()
                    .zip(prism_project::MarkerColor::ALL)
                    .map(|(command, color)| {
                        item(
                            crate::native_ui::marker_colors_ui::marker_color_label(color),
                            any_marker,
                            C(command),
                        )
                    })
                    .collect(),
            ),
            item("Go to Next Marker", markers, C("playback.next_marker")),
            item(
                "Go to Previous Marker",
                markers,
                C("playback.previous_marker"),
            ),
            item(
                "Go to Next Clip Marker",
                clip_markers,
                C("playback.next_clip_marker"),
            ),
            item(
                "Go to Previous Clip Marker",
                clip_markers,
                C("playback.previous_clip_marker"),
            ),
            item(
                "Go to Next Source Marker",
                source_markers,
                C("source.next_marker"),
            ),
            item(
                "Go to Previous Source Marker",
                source_markers,
                C("source.previous_marker"),
            ),
            item("Show Markers", true, Act::Browser(ident("Markers"))),
        ]
    }

    fn playback_menu(&self) -> Vec<Entry> {
        let clips = self.ui.get_clip_count() > 0;
        let source = if self.ui.get_source_playing() {
            en("Stop Source")
        } else {
            en("Play Source")
        };
        vec![
            item(
                if self.ui.get_playing() {
                    "Stop"
                } else {
                    "Play"
                },
                clips,
                C("playback.play_pause"),
            ),
            check(
                "Loop Playback",
                self.ui.get_program_loop(),
                clips,
                C("playback.loop"),
            ),
            check(
                "Audio Scrubbing",
                self.runtime.audio_scrubbing.get(),
                true,
                C("playback.toggle_audio_scrub"),
            ),
            item("Play Backward", clips, C("playback.reverse")),
            item("Play Forward", clips, C("playback.forward")),
            item(source, self.ui.get_source_ready(), C("source.play_pause")),
            item(
                "Reverse Match Frame",
                self.ui.get_source_ready(),
                C("source.reverse_match_frame"),
            ),
            item(
                "Export Source Frame",
                self.ui.get_has_source_frame(),
                C("source.export_frame"),
            ),
            S,
            item("Step Back One Frame", clips, C("playback.step_backward")),
            item("Step Forward One Frame", clips, C("playback.step_forward")),
            item("Go to Previous Edit", clips, C("playback.previous_edit")),
            item("Go to Next Edit", clips, C("playback.next_edit")),
            item(
                "Go to Previous Edit on Any Track",
                clips,
                C("playback.previous_edit_any"),
            ),
            item(
                "Go to Next Edit on Any Track",
                clips,
                C("playback.next_edit_any"),
            ),
            item("Go to Start", clips, C("playback.start")),
            item("Go to End", clips, C("playback.end")),
        ]
    }

    /// View › Guides (#712).
    fn guides_menu(&self) -> Vec<Entry> {
        let any = !self.ui.get_custom_guides().is_empty();
        let sets = self.runtime.guide_sets();
        vec![
            check(
                "Show Guides",
                self.ui.get_custom_guides_shown(),
                true,
                C("guides.toggle_show"),
            ),
            item("Add Horizontal Guide", true, C("guides.add_horizontal")),
            item("Add Vertical Guide", true, C("guides.add_vertical")),
            check(
                "Lock Guides",
                self.ui.get_custom_guides_locked(),
                true,
                C("guides.toggle_lock"),
            ),
            item("Clear Guides", any, C("guides.clear")),
            S,
            item("Save Guide Set…", any, C("guides.save_dialog")),
            Entry::Submenu(
                "Apply Guide Set",
                sets.iter()
                    .enumerate()
                    .map(|(index, set)| Entry::Item {
                        label: set.name.clone(),
                        shortcut: "",
                        enabled: true,
                        checked: None,
                        act: Act::GuideSet(index),
                    })
                    .collect(),
            ),
            Entry::Submenu(
                "Delete Guide Set",
                sets.iter()
                    .enumerate()
                    .map(|(index, set)| Entry::Item {
                        label: set.name.clone(),
                        shortcut: "",
                        enabled: true,
                        checked: None,
                        act: Act::DeleteGuideSet(index),
                    })
                    .collect(),
            ),
        ]
    }

    fn view_menu(&self) -> Vec<Entry> {
        vec![
            keyed("Command Palette…", "Ctrl/⌘ Shift P", true, Act::Palette),
            S,
            check(
                "Safe Margins",
                self.ui.get_show_safe_guides(),
                true,
                Act::SafeMargins,
            ),
            Entry::Submenu("Guides", self.guides_menu()),
            check("Show Matte", self.ui.get_show_matte(), true, Act::Matte),
            check(
                "Scope Overlay on Program",
                self.ui.get_show_monitor_scope(),
                true,
                Act::ScopeOverlay,
            ),
            check(
                "Multicam Angles in Program",
                self.runtime.multicam.grid.shown.get(),
                true,
                C("multicam.toggle_grid"),
            ),
            check(
                "Show Track Volume",
                self.runtime.show_track_volume.get(),
                true,
                C("view.track_volume"),
            ),
            check(
                "GPU Rendering",
                self.runtime.gpu_rendering.get() && self.runtime.gpu_available(),
                self.runtime.gpu_available(),
                C("view.gpu_rendering"),
            ),
            check(
                "Hardware Decoding",
                prism_media::hardware_decode_method().is_some(),
                true,
                C("view.hardware_decode"),
            ),
            check(
                "Use Proxies",
                self.ui.get_proxy_active(),
                self.ui.get_proxy_status().as_str() == "AVAILABLE",
                C("media.toggle_proxy"),
            ),
            S,
            check(
                "High Contrast",
                crate::contrast::high_contrast(),
                true,
                Act::HighContrast,
            ),
            Entry::Submenu(
                "Language",
                crate::i18n::Language::ALL
                    .into_iter()
                    .map(|language| {
                        check(
                            language.native_name(),
                            crate::i18n::language() == language,
                            true,
                            Act::Language(language),
                        )
                    })
                    .collect(),
            ),
        ]
    }

    /// Window › Workspaces: presets, saved workspaces and layout actions.
    fn workspaces_menu(&self) -> Vec<Entry> {
        let current = self.ui.get_workspace_name();
        let mut items: Vec<Entry> = crate::native_ui::workspaces::PRESETS
            .iter()
            .map(|preset| {
                check(
                    preset.name,
                    current.as_str() == preset.name,
                    true,
                    Act::Preset(preset.id),
                )
            })
            .collect();
        let saved = self.ui.get_custom_workspaces();
        if saved.row_count() > 0 {
            items.push(S);
        }
        for (index, name) in (0..).zip(saved.iter()) {
            items.push(check(
                name.to_string(),
                current.as_str() == name.as_str(),
                true,
                Act::Saved(index),
            ));
        }
        items.push(S);
        items.push(item(
            "Save as New Workspace…",
            true,
            C("workspace.save_dialog"),
        ));
        items.push(item("Import Workspace…", true, C("workspace.import")));
        items.push(item(
            "Export Current Workspace…",
            true,
            C("workspace.export"),
        ));
        if saved.row_count() > 0 {
            items.push(Entry::Submenu(
                "Delete Workspace",
                (0..)
                    .zip(saved.iter())
                    .map(|(index, name)| item(name.to_string(), true, Act::DeleteSaved(index)))
                    .collect(),
            ));
        }
        items.push(S);
        items.push(item(
            "Save Layout",
            self.ui.get_has_project(),
            C("view.save_layout"),
        ));
        items.push(item("Reset Layout", true, C("view.reset")));
        items
    }

    fn window_menu(&self) -> Vec<Entry> {
        let workspace = self.ui.get_active_workspace();
        let browser = self.ui.get_browser_tab();
        let panel =
            |tab: &str| self.ui.get_inspector_open() && self.ui.get_inspector_tab().as_str() == tab;
        let mut entries = vec![
            Entry::Submenu("Workspaces", self.workspaces_menu()),
            S,
            Entry::Item {
                label: en("Maximize Frame").to_owned(),
                shortcut: "`",
                enabled: true,
                checked: Some(
                    !crate::native_ui::panel_focus::maximized_in(&self.ui, workspace.as_str())
                        .is_empty(),
                ),
                act: C("panel.maximize"),
            },
            keyed("Project Panel", "Shift 1", true, C("panel.focus_project")),
            keyed("Source Panel", "Shift 2", true, C("panel.focus_source")),
            keyed("Timeline Panel", "Shift 3", true, C("panel.focus_timeline")),
            keyed("Program Panel", "Shift 4", true, C("panel.focus_program")),
            item(
                "Dock All Panels",
                !self.ui.get_floating_panels().is_empty(),
                C("window.dock_all"),
            ),
            item(
                "Reset Panel Groups",
                !self.ui.get_moved_panels().is_empty(),
                C("window.reset_panel_groups"),
            ),
            S,
        ];
        for (label, id) in [
            (en("Home"), "HOME"),
            (en("Import"), "IMPORT"),
            (en("Edit"), "EDIT"),
            (en("Colour Mode"), "COLOUR"),
            (en("Export"), "EXPORT"),
        ] {
            entries.push(check(
                label,
                workspace.as_str() == id,
                true,
                Act::Workspace(id),
            ));
        }
        entries.push(S);
        let panels: [(&str, Shows); 23] = [
            (en("Project"), Shows::B(ident("Media"))),
            (en("Effect Controls"), Shows::P(ident("Properties"))),
            (en("Properties"), Shows::P(ident("Selection Properties"))),
            (en("Audio Track Mixer"), Shows::P(ident("Mixer"))),
            (en("Audio Clip Mixer"), Shows::P(ident("Clip Mixer"))),
            (en("Effects"), Shows::B(ident("Effects"))),
            (en("Colour"), Shows::P(ident("Colour"))),
            (en("Scopes"), Shows::Scopes),
            (en("Sound"), Shows::P(ident("Sound"))),
            (en("Timecode"), Shows::P(ident("Timecode"))),
            (en("Reference Monitor"), Shows::P(ident("Reference"))),
            (en("Markers"), Shows::B(ident("Markers"))),
            (en("Metadata"), Shows::B(ident("Metadata"))),
            (en("Text"), Shows::B(ident("Text"))),
            (en("Media Browser"), Shows::B(ident("Media Browser"))),
            (en("Graphics"), Shows::B(ident("Graphics"))),
            (en("Info"), Shows::B(ident("Info"))),
            (en("History"), Shows::B(ident("History"))),
            (en("Events"), Shows::B(ident("Events"))),
            (en("Sequence Index"), Shows::B(ident("Sequence Index"))),
            (en("Prism Stock"), Shows::B(ident("Prism Stock"))),
            (en("Libraries"), Shows::B(ident("Libraries"))),
            (en("Progress"), Shows::B(ident("Jobs"))),
        ];
        entries.extend(panels.into_iter().map(|(label, shows)| {
            let (shown, act) = match shows {
                Shows::P(tab) => (
                    panel(tab) || crate::native_ui::floating_panels::is_floating(&self.ui, tab),
                    Act::Panel(tab),
                ),
                Shows::B(tab) => (browser.as_str() == tab, Act::Browser(tab)),
                Shows::Scopes => (panel(ident("Scopes")), Act::Scopes),
            };
            // The panels Shift+5 to Shift+9 bring forward show their key.
            let shortcut = match label {
                "Effect Controls" => en("Shift 5"),
                "Audio Track Mixer" => en("Shift 6"),
                "Effects" => en("Shift 7"),
                "Media Browser" => en("Shift 8"),
                "Audio Clip Mixer" => en("Shift 9"),
                _ => "",
            };
            Entry::Item {
                label: label.to_owned(),
                shortcut,
                enabled: true,
                checked: Some(shown),
                act,
            }
        }));
        entries
    }

    fn act(&self, act: Act) {
        match act {
            Act::Command(command) => self.ui.invoke_command_invoked(command.into()),
            Act::Workspace(id) => self.ui.set_active_workspace(id.into()),
            Act::Preset(id) => self
                .ui
                .invoke_command_invoked(format!("workspace.{id}").into()),
            Act::GuideSet(index) => self
                .ui
                .invoke_command_invoked(format!("guides.set.apply.{index}").into()),
            Act::DeleteGuideSet(index) => self
                .ui
                .invoke_command_invoked(format!("guides.set.delete.{index}").into()),
            Act::Saved(index) => self
                .ui
                .invoke_command_invoked(format!("workspace.saved.{index}").into()),
            Act::DeleteSaved(index) => self
                .ui
                .invoke_command_invoked(format!("workspace.delete.{index}").into()),
            Act::Sequence(index) => self
                .ui
                .invoke_command_invoked(format!("sequence.open.{index}").into()),
            Act::Nest(index) => self
                .ui
                .invoke_command_invoked(format!("sequence.nest.{index}").into()),
            Act::Browser(tab) => self.show_browser(tab),
            Act::Panel(tab) => {
                self.ui.set_active_workspace("EDIT".into());
                self.ui.set_inspector_tab(tab.into());
                self.ui.set_inspector_open(true);
            }
            Act::Recent(index) => self.ui.invoke_open_recent(index),
            Act::Palette => self.open_palette(),
            Act::Shortcuts => {
                self.ui.set_active_workspace("EDIT".into());
                self.ui.invoke_command_invoked("view.shortcuts".into());
            }
            Act::Scopes => {
                self.ui.set_active_workspace("EDIT".into());
                self.ui.invoke_command_invoked("view.scopes".into());
            }
            Act::SafeMargins => self
                .ui
                .set_show_safe_guides(!self.ui.get_show_safe_guides()),
            Act::Matte => self.ui.invoke_command_invoked("view.matte".into()),
            Act::ScopeOverlay => self
                .ui
                .set_show_monitor_scope(!self.ui.get_show_monitor_scope()),
            Act::Language(language) => crate::native_ui::preferences::set_language(language),
            Act::HighContrast => {
                crate::native_ui::preferences::set_high_contrast(!crate::contrast::high_contrast());
            }
        }
    }

    fn entries(&self, ui: &mut Ui, entries: Vec<Entry>) {
        for entry in entries {
            match entry {
                Entry::Separator => {
                    ui.separator();
                }
                Entry::Submenu(label, inner) => {
                    // "›" rather than egui's arrow, which Inter does not have.
                    let button = egui::Button::new(tr(label)).right_text("›");
                    egui::containers::menu::SubMenuButton::from_button(button)
                        .ui(ui, |ui| self.entries(ui, inner));
                }
                Entry::Item {
                    label,
                    shortcut,
                    enabled,
                    checked,
                    act,
                } => {
                    let label = tr(&label);
                    let text = match checked {
                        Some(true) => format!("✓ {label}"),
                        Some(false) => format!("   {label}"),
                        None => label.into_owned(),
                    };
                    let keys = menu_shortcut(
                        self.ui.get_keyboard_preset().as_str() == "Premiere",
                        shortcut,
                        &act,
                    );
                    let button = egui::Button::new(text).shortcut_text(keys);
                    if ui.add_enabled(enabled, button).clicked() {
                        self.run_menu_act(ui.ctx(), act);
                        ui.close();
                    }
                }
            }
        }
    }

    /// The menu bar along the top of the window.
    /// The menus, by title, as the menu bar shows them now.
    fn menus(&self) -> [(&'static str, Vec<Entry>); 9] {
        [
            (en("File"), self.file_menu()),
            (en("Edit"), self.edit_menu()),
            (en("Clip"), self.clip_menu_bar()),
            (en("Sequence"), self.sequence_menu()),
            (en("Markers"), self.markers_menu()),
            (en("Playback"), self.playback_menu()),
            (en("View"), self.view_menu()),
            (en("Window"), self.window_menu()),
            (en("Help"), Self::help_menu()),
        ]
    }

    /// Every menu item as the menu bar shows it now, translated, with the
    /// menu path leading to it (`docs/QUESTIONS.md`, "Every menu command in
    /// the command palette (#680)"). Opening the palette itself is left out.
    pub(super) fn menu_commands(&self) -> Vec<MenuCommand> {
        fn walk(path: &str, entries: Vec<Entry>, found: &mut Vec<MenuCommand>, premiere: bool) {
            for entry in entries {
                match entry {
                    Entry::Separator => {}
                    Entry::Submenu(label, inner) => {
                        walk(&format!("{path} › {}", tr(label)), inner, found, premiere);
                    }
                    Entry::Item {
                        label,
                        shortcut,
                        enabled,
                        checked,
                        act,
                    } => {
                        if act != Act::Palette {
                            found.push(MenuCommand {
                                path: path.to_owned(),
                                label: tr(&label).into_owned(),
                                shortcut: menu_shortcut(premiere, shortcut, &act),
                                enabled,
                                checked,
                                act,
                            });
                        }
                    }
                }
            }
        }
        let mut found = Vec::new();
        let premiere = self.ui.get_keyboard_preset().as_str() == "Premiere";
        for (title, entries) in self.menus() {
            walk(&tr(title), entries, &mut found, premiere);
        }
        found
    }

    /// Runs a menu item's action as clicking it does: a floating panel's
    /// window comes to the front instead of moving.
    pub(super) fn run_menu_act(&self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Panel(tab) if crate::native_ui::floating_panels::is_floating(&self.ui, tab) => {
                ctx.send_viewport_cmd_to(
                    super::floating::viewport(tab),
                    egui::ViewportCommand::Focus,
                );
            }
            act => self.act(act),
        }
    }

    pub(super) fn menu_bar(&self, ui: &mut Ui) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::GUTTER);
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, entries) in self.menus() {
                ui.menu_button(tr(title), |ui| {
                    ui.set_min_width(220.0);
                    self.entries(ui, entries);
                });
            }
        });
    }
}
