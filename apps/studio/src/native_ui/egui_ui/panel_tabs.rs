//! The tabs of the Edit workspace's two panel groups (#662): each group
//! shows its anchor, its own panels still at home and the panels moved in
//! from the other group, and can draw any of them.

use super::Studio;
use super::panels::Tab;
use crate::i18n::{en, ident, tr, tr_with};
use crate::native_ui::panel_groups;
use egui::{Rect, Ui};

/// A tab, and whether it shows only while its panel is in front (such as
/// the Media Browser or the Audio Clip Mixer).
type Candidate = (Tab<'static>, bool);

fn tab(id: &'static str, label: String, hint: &'static str) -> Tab<'static> {
    Tab { id, label, hint }
}

impl Studio {
    /// Every tab the Source group can hold at home, the Source monitor
    /// first.
    fn upper_candidates(&self) -> Vec<Candidate> {
        let media = self.ui.get_selected_media();
        let source_label = if media.is_empty() {
            tr("Source: (no clips)").into_owned()
        } else {
            tr_with("Source: {}", &media)
        };
        let always = |id, label: &str, hint| (tab(id, tr(label).into_owned(), hint), false);
        let shown = |id, label: &str, hint| (tab(id, tr(label).into_owned(), hint), true);
        vec![
            (tab(ident("Source"), source_label, ""), false),
            always(
                ident("Properties"),
                en("Effect Controls"),
                en("Properties of the selected clip, title or source"),
            ),
            always(
                ident("Mixer"),
                en("Audio Track Mixer"),
                en("Track gain, pan, mute, solo and levels"),
            ),
            always(
                ident("Colour"),
                en("Colour"),
                en("Basic correction, curves and colour wheels for the selected clip"),
            ),
            always(
                ident("Scopes"),
                en("Scopes"),
                en("Program brightness and colour"),
            ),
            always(
                ident("Sound"),
                en("Sound"),
                en("Audio type, rumble, clarity and levels for the selected audio clip"),
            ),
            always(
                ident("Timecode"),
                en("Timecode"),
                en("Program and Source timecodes in large type"),
            ),
            shown(
                ident("Clip Mixer"),
                en("Audio Clip Mixer"),
                en("Clip gain at the playhead"),
            ),
            shown(
                ident("Selection Properties"),
                en("Properties"),
                en("Transform, audio, and text controls for the current selection"),
            ),
            shown(
                ident("Reference"),
                en("Reference Monitor"),
                en("Hold a Program frame for comparison"),
            ),
            shown(
                ident("Shortcuts"),
                en("Keyboard Shortcuts"),
                en("Keyboard preset and shortcut list"),
            ),
        ]
    }

    /// Every tab the Project group can hold at home, the Project panel
    /// first.
    fn lower_candidates(&self) -> Vec<Candidate> {
        let project = if self.ui.get_has_project() {
            self.ui.get_project_name().to_string()
        } else {
            tr("Untitled").into_owned()
        };
        let mut tabs = vec![(
            tab(
                ident("Media"),
                tr_with("Project: {}", &project),
                en("Media in this project"),
            ),
            false,
        )];
        tabs.extend(
            super::project_panel::BROWSER_TABS
                .iter()
                .map(|&(id, label, hint)| (tab(id, tr(label).into_owned(), hint), false)),
        );
        tabs.push((
            tab(
                ident("Media Browser"),
                tr("Media Browser").into_owned(),
                en("Browse folders and import media"),
            ),
            true,
        ));
        tabs.push((
            tab(
                ident("Graphics"),
                tr("Graphics").into_owned(),
                en("Sequence title overlays"),
            ),
            true,
        ));
        tabs
    }

    /// The tabs `group` (`upper` or `lower`) shows with `current` in
    /// front: its anchor and home panels, then those moved in, never a
    /// floating one.
    pub(super) fn group_tabs(&self, group: &str, current: &str) -> Vec<Tab<'static>> {
        let floating: Vec<String> = self
            .ui
            .get_floating_panels()
            .into_iter()
            .map(|panel| panel.id)
            .collect();
        let (home, other) = if group == "upper" {
            (self.upper_candidates(), self.lower_candidates())
        } else {
            (self.lower_candidates(), self.upper_candidates())
        };
        // The anchor first, then the panels in their arranged order (#666).
        let order = panel_groups::order(&self.ui);
        let rank = |id: &str| {
            order
                .iter()
                .position(|placed| placed == id)
                .map_or(0, |at| at + 1)
        };
        let mut tabs: Vec<Tab<'static>> = home
            .into_iter()
            .chain(other)
            .filter(|(tab, only_in_front)| {
                panel_groups::group_of(&self.ui, tab.id) == group
                    && (!only_in_front || tab.id == current)
                    && !floating.iter().any(|id| id == tab.id)
            })
            .map(|(tab, _)| tab)
            .collect();
        tabs.sort_by_key(|tab| rank(tab.id));
        tabs
    }

    /// The Project group's front panel: the browser tab while it sits in
    /// this group and does not float, else the Project panel.
    pub(super) fn lower_panel(&self) -> String {
        let browser = self.ui.get_browser_tab().to_string();
        let floating = crate::native_ui::floating_panels::is_floating(&self.ui, &browser);
        if browser == "Media"
            || (panel_groups::movable(&browser)
                && panel_groups::group_of(&self.ui, &browser) == "lower"
                && !floating)
        {
            browser
        } else {
            ident("Media").to_owned()
        }
    }

    /// Draws panel `id` in `body`, whichever group holds it.
    pub(super) fn draw_panel(&self, ui: &mut Ui, id: &str, body: Rect) {
        match id {
            "Source" => self.source_monitor(ui, body),
            "Properties" => self.effect_controls(ui, body),
            "Selection Properties" => self.properties_panel(ui, body),
            "Mixer" => self.mixer(ui, body),
            "Clip Mixer" => self.clip_mixer(ui, body),
            "Scopes" => self.scopes(ui, body),
            "Timecode" => self.timecode_panel(ui, body),
            "Reference" => self.reference_monitor(ui, body),
            "Colour" => self.colour_panel(ui, body),
            "Sound" => self.sound_panel(ui, body),
            "Shortcuts" => self.shortcuts(ui, body),
            "Media" => self.media_list(ui, body),
            "Media Browser" => self.media_browser(ui, body),
            "Markers" => self.markers_list(ui, body),
            "Captions" => self.captions_list(ui, body),
            "Graphics" => self.graphics_panel(ui, body),
            "Text" => self.text_panel(ui, body),
            "Effects" => self.effects_browser(ui, body),
            "Shots" => self.shots_panel(ui, body),
            "Metadata" => self.metadata_panel(ui, body),
            "Info" => self.project_info(ui, body),
            "History" => self.history_list(ui, body),
            "Events" => self.events_list(ui, body),
            "Sequence Index" => self.sequence_index(ui, body),
            "Prism Stock" => self.prism_stock(ui, body),
            "Libraries" => self.shared_libraries(ui, body),
            _ => self.jobs(ui, body),
        }
    }
}
