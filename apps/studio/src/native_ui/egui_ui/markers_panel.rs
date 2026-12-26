//! The Markers panel (`docs/QUESTIONS.md`, "Clip markers", "Marker
//! navigation and colours" and "Moving markers"): sequence and clip markers
//! found by name or comment and filtered by kind and colour, with the
//! selected marker's name, duration, comment and colour, and Move to
//! Playhead.

use super::project_panel::{column_header, list_frame, list_row};
use super::property_list::plain_field;
use super::widgets::{Action, empty_state, text_elided};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

/// Which markers the Markers panel lists.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::native_ui) enum MarkerKind {
    /// Sequence and clip markers.
    #[default]
    All,
    /// Sequence markers only.
    Sequence,
    /// Clip markers only.
    Clip,
}

/// The Markers panel's search and filters, kept while Studio runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::native_ui) struct MarkerFilter {
    /// Matched against names and comments, ignoring case.
    pub(in crate::native_ui) query: String,
    pub(in crate::native_ui) kind: MarkerKind,
    /// Only markers of this colour, when set.
    pub(in crate::native_ui) colour: Option<prism_project::MarkerColor>,
}

impl MarkerFilter {
    /// Whether a marker of `clip` kind with this name, comment and look is
    /// listed.
    pub(super) fn shows(
        &self,
        clip: bool,
        label: &str,
        comment: &str,
        look: crate::native_ui::toolkit::Color,
    ) -> bool {
        let kind = match self.kind {
            MarkerKind::All => true,
            MarkerKind::Sequence => !clip,
            MarkerKind::Clip => clip,
        };
        let needle = self.query.to_lowercase();
        let text = needle.is_empty()
            || label.to_lowercase().contains(&needle)
            || comment.to_lowercase().contains(&needle);
        let colour = self
            .colour
            .is_none_or(|colour| crate::native_ui::marker_colors_ui::marker_rgb(colour) == look);
        kind && text && colour
    }

    fn is_filtering(&self) -> bool {
        self.kind != MarkerKind::All || self.colour.is_some()
    }
}

impl Studio {
    /// One sequence marker: colour swatch, name and timecode. Clicking it
    /// selects the marker and seeks to it.
    fn marker_row(
        &self,
        ui: &mut Ui,
        index: i32,
        marker: &crate::native_ui::TimelineMarkerItem,
        selected: bool,
    ) {
        let (rect, response) = list_row(ui, 28.0, selected);
        super::widgets::describe_row(&response, selected, &marker.label);
        #[cfg(test)]
        self.probe.borrow_mut().marker_rows.push((false, index));
        let painter = ui.painter();
        painter.rect_filled(
            Rect::from_min_size(rect.min + vec2(8.0, 9.0), vec2(10.0, 10.0)),
            1.0,
            theme::color(marker.color),
        );
        text_elided(
            painter,
            rect.left() + 26.0,
            rect.center().y,
            &marker.label,
            theme::font(12.0),
            theme::TEXT,
            rect.width() - 140.0,
        );
        painter.text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            marker.timecode.as_str(),
            egui::FontId::monospace(11.0),
            theme::text_dim(),
        );
        if response.clicked() {
            self.ui.set_selected_clip_marker_index(-1);
            self.ui.set_selected_marker_index(index);
            self.ui.set_marker_label(marker.label.clone());
            self.ui.invoke_seek(marker.ratio);
        }
    }

    pub(super) fn markers_list(&self, ui: &mut Ui, body: Rect) {
        let markers = self.ui.get_timeline_markers();
        let clip_markers = self.ui.get_clip_markers();
        let filter = self.markers.borrow().clone();
        let search_rect = Rect::from_min_size(body.min, vec2(body.width(), 56.0));
        self.marker_filter_bar(ui, search_rect, &filter);
        let body = Rect::from_min_max(pos2(body.left(), search_rect.bottom()), body.max);
        let selected = self.ui.get_selected_marker_index();
        let clip_selected = self.ui.get_selected_clip_marker_index() >= 0;
        // The rename row for a sequence marker, and the colour swatches for
        // either kind.
        let rename = if selected >= 0 { 34.0 } else { 0.0 };
        let swatches = if selected >= 0 || clip_selected {
            28.0
        } else {
            0.0
        };
        let duration_height = if swatches > 0.0 { 28.0 } else { 0.0 };
        let editor = rename + swatches + duration_height;
        let summary = tr_args(
            "{} sequence · {} clip markers",
            &[
                &markers.row_count().to_string(),
                &clip_markers.row_count().to_string(),
            ],
        );
        let (header, list, editor_rect, footer) = list_frame(ui, body, &summary, editor);
        column_header(ui, header, &tr("Name"), &tr("In"));
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("project_panel-2")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let matches = |marker: &crate::native_ui::TimelineMarkerItem| {
                    filter.shows(false, &marker.label, &marker.comment, marker.color)
                };
                let clip_shown = clip_markers
                    .iter()
                    .any(|marker| filter.shows(true, &marker.label, &marker.comment, marker.color));
                if !markers.iter().any(|marker| matches(&marker)) && !clip_shown {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
                    let (title, detail) = if filter == MarkerFilter::default() {
                        (
                            en("No markers"),
                            en("Press M to add a marker at the playhead, or on the selected clip."),
                        )
                    } else {
                        (
                            en("No matching markers"),
                            en("Change the search or the filters."),
                        )
                    };
                    empty_state(ui, rect, title, detail);
                }
                for (index, marker) in markers.iter().enumerate() {
                    if matches(&marker) {
                        let index = i32::try_from(index).unwrap_or(-1);
                        self.marker_row(ui, index, &marker, selected == index);
                    }
                }
                self.clip_marker_list(ui, &filter);
            });
        if selected >= 0 {
            let rename_rect =
                Rect::from_min_size(editor_rect.min, vec2(editor_rect.width(), rename));
            let mut edit = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rename_rect.shrink(4.0))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            self.rename_row(&mut edit, false);
        }
        if swatches > 0.0 {
            let current = self.selected_marker_color(selected);
            let row = Rect::from_min_max(
                pos2(editor_rect.left(), editor_rect.bottom() - swatches),
                editor_rect.max,
            );
            self.marker_swatches(ui, row, current);
            let duration_row = Rect::from_min_size(
                row.min - vec2(0.0, duration_height),
                vec2(row.width(), duration_height),
            );
            self.marker_details_row(ui, duration_row, selected);
        }
        self.add_marker_button(ui, footer);
    }

    fn add_marker_button(&self, ui: &mut Ui, footer: Rect) {
        let add = Rect::from_min_size(
            pos2(footer.right() - 32.0, footer.top() + 2.0),
            vec2(28.0, 28.0),
        );
        if Action::new("Add Marker")
            .icon_only("marker")
            .hint("Add Marker · M")
            .quiet()
            .enabled(self.ui.get_clip_count() > 0)
            .show_at(ui, &self.icons, add)
            .clicked()
        {
            self.ui.invoke_command_invoked("timeline.add_marker".into());
        }
    }

    /// The clip markers below the sequence markers, with its rename row for the selected one.
    fn clip_marker_list(&self, ui: &mut Ui, filter: &MarkerFilter) {
        let markers = self.ui.get_clip_markers();
        if !markers
            .iter()
            .any(|marker| filter.shows(true, &marker.label, &marker.comment, marker.color))
        {
            return;
        }
        let (title, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        ui.painter().rect_filled(title, 0.0, theme::RAISED);
        ui.painter().text(
            pos2(title.left() + 10.0, title.center().y),
            Align2::LEFT_CENTER,
            tr("Clip markers"),
            theme::font(11.0),
            theme::text_dim(),
        );
        let selected = self.ui.get_selected_clip_marker_index();
        for (index, marker) in markers.iter().enumerate() {
            if !filter.shows(true, &marker.label, &marker.comment, marker.color) {
                continue;
            }
            let index = i32::try_from(index).unwrap_or(-1);
            #[cfg(test)]
            self.probe.borrow_mut().marker_rows.push((true, index));
            let (rect, response) = list_row(ui, 28.0, selected == index);
            super::widgets::describe_row(&response, selected == index, &marker.label);
            let painter = ui.painter();
            painter.circle_filled(rect.min + vec2(13.0, 14.0), 5.0, theme::color(marker.color));
            text_elided(
                painter,
                rect.left() + 26.0,
                rect.center().y,
                &marker.label,
                theme::font(12.0),
                theme::TEXT,
                rect.width() - 140.0,
            );
            painter.text(
                pos2(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                marker.timecode.as_str(),
                egui::FontId::monospace(11.0),
                theme::text_dim(),
            );
            if response.clicked() {
                self.ui.set_selected_marker_index(-1);
                self.ui.set_selected_clip_marker_index(index);
                self.ui.set_clip_marker_label(marker.label.clone());
                self.ui.invoke_seek(marker.ratio);
            }
        }
        if selected >= 0 {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 34.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    self.rename_row(ui, true);
                },
            );
        }
    }

    fn marker_details_row(&self, ui: &mut Ui, row: Rect, selected: i32) {
        let value = if let Ok(index) = usize::try_from(selected) {
            self.ui
                .get_timeline_markers()
                .row_data(index)
                .map(|marker| (marker.duration, marker.comment))
        } else {
            usize::try_from(self.ui.get_selected_clip_marker_index())
                .ok()
                .and_then(|index| self.ui.get_clip_markers().row_data(index))
                .map(|marker| (marker.duration, marker.comment))
        };
        let Some((duration, comment)) = value else {
            return;
        };
        let mut edit = ui.new_child(egui::UiBuilder::new().max_rect(row.shrink(4.0)));
        edit.horizontal(|ui| {
            ui.label(tr("Duration (s)"))
                .on_hover_text(tr("Zero makes a point marker"));
            let edit = super::property_list::value_field(ui, "marker-duration", &duration, true);
            if edit.accepted
                && let Some(value) = edit.text
                && let Err(error) = self.runtime.set_marker_duration(&self.ui, &value)
            {
                self.ui.set_feedback(error.into());
            }
            ui.label(tr("Comment"));
            let width = ui.available_width().max(44.0);
            let id = format!(
                "marker-comment-{selected}-{}",
                self.ui.get_selected_clip_marker_index()
            );
            self.probe.borrow_mut().marker_comment =
                Some(Rect::from_min_size(ui.cursor().min, vec2(width, 24.0)));
            let note = super::property_list::plain_field(ui, &id, &comment, width, "Add a comment");
            if note.accepted
                && let Some(text) = note.text
                && let Err(error) = self.runtime.set_marker_comment(&self.ui, text)
            {
                self.ui.set_feedback(error.into());
            }
        });
    }

    /// The colour of the selected sequence marker, or else of the selected
    /// clip marker.
    fn selected_marker_color(&self, selected: i32) -> Option<crate::native_ui::toolkit::Color> {
        if selected >= 0 {
            let index = usize::try_from(selected).ok()?;
            return self
                .ui
                .get_timeline_markers()
                .row_data(index)
                .map(|marker| marker.color);
        }
        let index = usize::try_from(self.ui.get_selected_clip_marker_index()).ok()?;
        self.ui
            .get_clip_markers()
            .row_data(index)
            .map(|marker| marker.color)
    }

    /// "Colour" then one swatch per marker colour; the selected marker's is
    /// outlined. Clicking one colours the marker.
    fn marker_swatches(
        &self,
        ui: &mut Ui,
        row: Rect,
        current: Option<crate::native_ui::toolkit::Color>,
    ) {
        let painter = ui.painter().clone();
        painter.text(
            pos2(row.left() + 8.0, row.center().y),
            Align2::LEFT_CENTER,
            tr("Colour"),
            theme::font(11.0),
            theme::text_dim(),
        );
        for (index, color) in prism_project::MarkerColor::ALL.into_iter().enumerate() {
            let look = crate::native_ui::marker_colors_ui::marker_rgb(color);
            #[allow(clippy::cast_precision_loss)]
            let swatch = Rect::from_min_size(
                pos2(
                    row.left() + 56.0 + index as f32 * 24.0,
                    row.center().y - 9.0,
                ),
                vec2(18.0, 18.0),
            );
            let label = crate::native_ui::marker_colors_ui::marker_color_label(color);
            let response = ui
                .interact(
                    swatch,
                    ui.id().with(("marker-swatch", index)),
                    Sense::click(),
                )
                .on_hover_text(label);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::RadioButton,
                    true,
                    current == Some(look),
                    label,
                )
            });
            painter.rect_filled(swatch, 3.0, theme::color(look));
            if current == Some(look) {
                painter.rect_stroke(
                    swatch,
                    3.0,
                    Stroke::new(2.0, Color32::WHITE),
                    egui::StrokeKind::Outside,
                );
            } else if response.hovered() {
                painter.rect_stroke(
                    swatch,
                    3.0,
                    Stroke::new(1.0, theme::text_dim()),
                    egui::StrokeKind::Outside,
                );
            }
            if response.clicked() {
                self.ui
                    .invoke_command_invoked(format!("marker.color.{index}").into());
            }
        }
    }

    /// Name field, Rename and Delete for the selected marker or clip marker.
    fn rename_row(&self, ui: &mut Ui, clip: bool) {
        let (salt, placeholder, rename, delete, delete_label) = if clip {
            (
                "clip-marker-name",
                en("Clip marker name"),
                "clip.rename_marker",
                "clip.delete_marker",
                en("Delete Clip Marker"),
            )
        } else {
            (
                "marker-name",
                en("Marker name"),
                "timeline.rename_marker",
                "timeline.delete_marker",
                en("Delete Marker"),
            )
        };
        ui.spacing_mut().item_spacing.x = 4.0;
        let current = if clip {
            self.ui.get_clip_marker_label()
        } else {
            self.ui.get_marker_label()
        };
        let width = ui.available_width() - 138.0;
        let edit = plain_field(ui, salt, &current, width, placeholder);
        if let Some(text) = edit.text {
            if clip {
                self.ui.set_clip_marker_label(text.into());
            } else {
                self.ui.set_marker_label(text.into());
            }
        }
        if edit.accepted
            || Action::new("Rename")
                .size(70.0, 26.0)
                .show(ui, &self.icons)
                .clicked()
        {
            self.ui.invoke_command_invoked(rename.into());
        }
        if Action::new("Move to Playhead")
            .icon_only("arrow-right")
            .hint("Move to Playhead")
            .quiet()
            .size(28.0, 26.0)
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui
                .invoke_command_invoked("marker.move_to_playhead".into());
        }
        if Action::new(delete_label)
            .icon_only("delete")
            .quiet()
            .size(28.0, 26.0)
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui.invoke_command_invoked(delete.into());
        }
    }

    /// The search field, then Show (all, sequence or clip markers) and
    /// Colour filters.
    fn marker_filter_bar(&self, ui: &mut Ui, rect: Rect, filter: &MarkerFilter) {
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(3.0)));
        let mut changed = filter.clone();
        bar.add(
            egui::TextEdit::singleline(&mut changed.query)
                .hint_text(tr("Find markers by name or comment"))
                .desired_width(rect.width()),
        );
        bar.horizontal(|ui| {
            let kinds = [
                (MarkerKind::All, en("All markers")),
                (MarkerKind::Sequence, en("Sequence markers")),
                (MarkerKind::Clip, en("Clip markers")),
            ];
            let current = kinds
                .iter()
                .find(|(kind, _)| *kind == changed.kind)
                .map_or(en("All markers"), |(_, label)| label);
            egui::ComboBox::from_id_salt("marker-kind")
                .selected_text(tr(current))
                .show_ui(ui, |ui| {
                    for (kind, label) in kinds {
                        ui.selectable_value(&mut changed.kind, kind, tr(label));
                    }
                });
            let colour = changed.colour.map_or(
                en("Any colour"),
                crate::native_ui::marker_colors_ui::marker_color_label,
            );
            egui::ComboBox::from_id_salt("marker-colour")
                .selected_text(tr(colour))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut changed.colour, None, tr("Any colour"));
                    for colour in prism_project::MarkerColor::ALL {
                        let label = crate::native_ui::marker_colors_ui::marker_color_label(colour);
                        ui.selectable_value(&mut changed.colour, Some(colour), tr(label));
                    }
                });
            if changed.is_filtering() && ui.small_button(tr("Clear")).clicked() {
                changed.kind = MarkerKind::All;
                changed.colour = None;
            }
        });
        if changed != *filter {
            *self.markers.borrow_mut() = changed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MarkerFilter, MarkerKind};
    use crate::native_ui::marker_colors_ui::marker_rgb;
    use prism_project::MarkerColor;

    #[test]
    fn filters_combine_kind_colour_and_text() {
        let green = marker_rgb(MarkerColor::Green);
        let mut filter = MarkerFilter::default();
        assert!(filter.shows(true, "Laugh", "", green));
        filter.kind = MarkerKind::Sequence;
        assert!(!filter.shows(true, "Laugh", "", green));
        assert!(filter.shows(false, "Chapter", "", green));
        filter.colour = Some(MarkerColor::Red);
        assert!(!filter.shows(false, "Chapter", "", green));
        filter.colour = Some(MarkerColor::Green);
        filter.query = "INTRO".to_owned();
        assert!(filter.shows(false, "Chapter", "intro take", green));
        assert!(!filter.shows(false, "Chapter", "", green));
        filter.kind = MarkerKind::Clip;
        assert!(filter.shows(true, "Intro", "", green));
    }
}
