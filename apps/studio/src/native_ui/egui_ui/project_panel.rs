//! The Project group: tabs for Project media, Markers, Captions,
//! Effects, Info, History and Progress. Media, Markers, Info and History are
//! here; Captions, Effects and Progress in `project_panel_more.rs`.

use super::panels::{Tab, panel_group};
use super::property_list::plain_field;
use super::widgets::{Action, empty_state, field, text_elided};
use super::{Studio, theme};
use crate::native_ui::toolkit::Model;
use crate::view_preferences::{MediaColumns, ProjectMediaView, ThumbnailSize};
use egui::{Align2, Color32, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

const VIDEO_CLIP: Color32 = Color32::from_rgb(0x4f, 0x43, 0x6a);

/// A list row `height` points tall across the list; selected rows are
/// violet-grey, hovered rows lighter.
pub(super) fn list_row(ui: &mut Ui, height: f32, selected: bool) -> (Rect, Response) {
    list_row_sensing(ui, height, selected, Sense::click())
}

/// A list row that senses `sense` (media rows also drag).
pub(super) fn list_row_sensing(
    ui: &mut Ui,
    height: f32,
    selected: bool,
    sense: Sense,
) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    let fill = if selected {
        theme::SELECTED
    } else if response.hovered() {
        theme::HOVER
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    (rect, response)
}

/// A 22-point column header: `left` at the left, `right` right-aligned in
/// the last 110 points.
pub(super) fn column_header(ui: &Ui, rect: Rect, left: &str, right: &str) {
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, theme::RAISED);
    painter.text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        left,
        theme::font(11.0),
        theme::TEXT_DIM,
    );
    painter.text(
        pos2(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        right,
        theme::font(11.0),
        theme::TEXT_DIM,
    );
}

/// Splits `body` into a 22-point header, the list, and a 32-point footer
/// (with a divider), drawing `summary` at the footer's left.
pub(super) fn list_frame(
    ui: &Ui,
    body: Rect,
    summary: &str,
    extra: f32,
) -> (Rect, Rect, Rect, Rect) {
    let header = Rect::from_min_size(body.min, vec2(body.width(), 22.0));
    let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - 32.0), body.max);
    let editor = Rect::from_min_max(
        pos2(body.left(), footer.top() - 1.0 - extra),
        pos2(body.right(), footer.top() - 1.0),
    );
    let list = Rect::from_min_max(
        pos2(body.left(), header.bottom()),
        pos2(body.right(), editor.top()),
    );
    let painter = ui.painter();
    painter.hline(
        body.x_range(),
        footer.top() - 0.5,
        Stroke::new(1.0, theme::DIVIDER),
    );
    painter.text(
        pos2(footer.left() + 8.0, footer.center().y),
        Align2::LEFT_CENTER,
        summary,
        theme::font(11.0),
        theme::TEXT_DIM,
    );
    (header, list, editor, footer)
}

fn thumbnail_size(ui: &mut Ui, header: Rect, selected: &mut ThumbnailSize) -> f32 {
    use super::media_grid::DEFAULT_CARD_HEIGHT;

    let sizes = [
        (ThumbnailSize::Small, "Small"),
        (ThumbnailSize::Medium, "Medium"),
        (ThumbnailSize::Large, "Large"),
    ];
    ui.painter().rect_filled(header, 0.0, theme::RAISED);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(header.shrink2(vec2(6.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.label("Thumbnails");
            for (size, label) in sizes {
                if ui.selectable_label(*selected == size, label).clicked() {
                    *selected = size;
                }
            }
        },
    );
    match selected {
        ThumbnailSize::Small => 116.0,
        ThumbnailSize::Medium => DEFAULT_CARD_HEIGHT,
        ThumbnailSize::Large => 204.0,
    }
}

impl MediaColumns {
    const fn layout(self) -> (f32, &'static [(&'static str, f32, f32)]) {
        match self {
            Self::Compact => (0.0, &[]),
            Self::Logging => (
                690.0,
                &[
                    ("Description", 210.0, 130.0),
                    ("Scene", 350.0, 60.0),
                    ("Take", 420.0, 45.0),
                    ("Notes", 475.0, 145.0),
                ],
            ),
            Self::File => (
                840.0,
                &[
                    ("Size", 210.0, 80.0),
                    ("Availability", 300.0, 90.0),
                    ("Proxy", 400.0, 80.0),
                    ("Source location", 490.0, 270.0),
                ],
            ),
        }
    }
}

fn paint_media_columns(
    painter: &egui::Painter,
    rect: Rect,
    columns: MediaColumns,
    values: impl IntoIterator<Item = impl AsRef<str>>,
) {
    for ((_, x, width), value) in columns.layout().1.iter().copied().zip(values) {
        text_elided(
            painter,
            rect.left() + x,
            rect.center().y,
            value.as_ref().lines().next().unwrap_or_default(),
            theme::font(11.0),
            theme::TEXT_DIM,
            width,
        );
    }
}

impl Studio {
    /// The media list header's right-click menu: sort by label and the
    /// column set. The column choice is copied out so no layout borrow is
    /// held while the menu runs.
    fn media_columns_menu(&self, response: &Response) {
        let mut columns = self.runtime.project_panel.borrow().media_columns;
        let before = columns;
        response.context_menu(|ui| {
            let by_label = self.ui.get_media_sort() == 3;
            if ui.selectable_label(by_label, "Sort by Label").clicked() {
                self.ui.set_media_sort(if by_label { 0 } else { 3 });
                self.ui.invoke_filter_changed();
                ui.close();
            }
            ui.separator();
            for (label, choice) in [
                ("Compact Columns", MediaColumns::Compact),
                ("Log Columns", MediaColumns::Logging),
                ("File Columns", MediaColumns::File),
            ] {
                if ui.selectable_label(columns == choice, label).clicked() {
                    columns = choice;
                    ui.close();
                }
            }
        });
        if columns != before {
            self.runtime.project_panel.borrow_mut().media_columns = columns;
        }
    }
}

/// (id, label, hint) of the browser tabs after the Project tab.
const BROWSER_TABS: [(&str, &str, &str); 12] = [
    ("Markers", "Markers", "Sequence markers"),
    ("Captions", "Captions", "Timed text; import and export SRT"),
    (
        "Text",
        "Text",
        "Every title and caption: find, edit and replace",
    ),
    ("Effects", "Effects", "Video effects to apply to clips"),
    (
        "Metadata",
        "Metadata",
        "File, video and audio details of the selected media",
    ),
    ("Info", "Info", "Project details"),
    ("History", "History", "Every edit, reversible"),
    (
        "Events",
        "Events",
        "Warnings, errors and information events",
    ),
    (
        "Sequence Index",
        "Sequence Index",
        "Navigate clips in the active timeline sequence",
    ),
    (
        "Prism Stock",
        "Prism Stock",
        "Find free media on Wikimedia Commons with item-level licenses",
    ),
    (
        "Libraries",
        "Libraries",
        "Browse local, NAS, or synced shared asset folders",
    ),
    (
        "Jobs",
        "Progress",
        "Autosave, media preparation, cache and exports",
    ),
];

impl Studio {
    pub(super) fn project_group(&self, ui: &mut Ui, rect: Rect) {
        let project = if self.ui.get_has_project() {
            self.ui.get_project_name().to_string()
        } else {
            "Untitled".to_owned()
        };
        let mut tabs = vec![Tab {
            id: "Media",
            label: format!("Project: {project}"),
            hint: "Media in this project",
        }];
        tabs.extend(BROWSER_TABS.iter().map(|&(id, label, hint)| Tab {
            id,
            label: label.into(),
            hint,
        }));
        let current = self.ui.get_browser_tab().to_string();
        if current == "Media Browser" {
            tabs.push(Tab {
                id: "Media Browser",
                label: "Media Browser".into(),
                hint: "Browse folders and import media",
            });
        }
        if current == "Graphics" {
            tabs.push(Tab {
                id: "Graphics",
                label: "Graphics".into(),
                hint: "Sequence title overlays",
            });
        }
        let (clicked, body) = panel_group(
            ui,
            rect,
            &tabs,
            &current,
            self.ui.get_focused_panel().as_str() == "lower",
        );
        if let Some(id) = clicked {
            self.ui.set_focused_panel("lower".into());
            self.ui.set_browser_tab(id.into());
        }
        let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(body));
        match current.as_str() {
            "Media" => self.media_list(&mut panel, body),
            "Media Browser" => self.media_browser(&mut panel, body),
            "Markers" => self.markers_list(&mut panel, body),
            "Captions" => self.captions_list(&mut panel, body),
            "Graphics" => self.graphics_panel(&mut panel, body),
            "Text" => self.text_panel(&mut panel, body),
            "Effects" => self.effects_browser(&mut panel, body),
            "Metadata" => self.metadata_panel(&mut panel, body),
            "Info" => self.project_info(&mut panel, body),
            "History" => self.history_list(&mut panel, body),
            "Events" => self.events_list(&mut panel, body),
            "Sequence Index" => self.sequence_index(&mut panel, body),
            "Prism Stock" => self.prism_stock(&mut panel, body),
            "Libraries" => self.shared_libraries(&mut panel, body),
            _ => self.jobs(&mut panel, body),
        }
    }

    fn media_list(&self, ui: &mut Ui, body: Rect) {
        let cards = self.ui.get_media_cards();
        let count = self.ui.get_media_count();
        let bar = Rect::from_min_size(body.min, vec2(body.width(), 34.0));
        self.media_search_bar(ui, bar);
        let inner = Rect::from_min_max(pos2(body.left(), bar.bottom()), body.max);
        let (header, list, _, footer) = list_frame(
            ui,
            inner,
            &format!("{} of {count} items", cards.row_count()),
            0.0,
        );
        let view = self.runtime.project_panel.borrow().view;
        if view != ProjectMediaView::List {
            let card_height = thumbnail_size(
                ui,
                header,
                &mut self.runtime.project_panel.borrow_mut().thumbnail_size,
            );
            let area = list;
            let mut canvas = ui.new_child(egui::UiBuilder::new().max_rect(area));
            match view {
                ProjectMediaView::Icons => self.media_grid(&mut canvas, Some(card_height)),
                ProjectMediaView::Freeform => self.freeform_media(&mut canvas, card_height),
                ProjectMediaView::List => {}
            }
            self.media_footer(ui, footer);
            return;
        }
        let columns = self.runtime.project_panel.borrow().media_columns;
        if columns != MediaColumns::Compact {
            let area = Rect::from_min_max(header.min, list.max);
            self.expanded_media_table(ui, area, &cards, columns);
            self.media_footer(ui, footer);
            return;
        }
        self.media_list_header(ui, header);
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("project_panel-1")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if count == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
                    empty_state(
                        ui,
                        rect,
                        "Import media to start",
                        "File › Import, or the import button below.",
                    );
                }
                for card in cards.iter() {
                    self.media_row(ui, &card, MediaColumns::Compact);
                }
                if count > 0 && cards.row_count() == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "No matches",
                        theme::font(12.0),
                        theme::TEXT_DIM,
                    );
                    ui.vertical_centered(|ui| {
                        if Action::new("Clear filters")
                            .size(110.0, 26.0)
                            .show(ui, &self.icons)
                            .clicked()
                        {
                            self.ui.set_search("".into());
                            self.ui.set_media_filter(0);
                            self.ui.invoke_filter_changed();
                        }
                    });
                }
            });
        self.media_footer(ui, footer);
    }

    /// Search and the media filter above the Media list.
    fn media_list_header(&self, ui: &Ui, header: Rect) {
        let sort = self.ui.get_media_sort();
        let heading = match sort {
            1 => "Name  ▲",
            2 => "Name  ▼",
            3 => "Name  · by label",
            _ => "Name",
        };
        ui.painter().rect_filled(header, 0.0, theme::RAISED);
        ui.painter().text(
            pos2(header.left() + 30.0, header.center().y),
            Align2::LEFT_CENTER,
            heading,
            theme::font(11.0),
            theme::TEXT_DIM,
        );
        ui.painter().text(
            pos2(header.right() - 8.0, header.center().y),
            Align2::RIGHT_CENTER,
            "Uses",
            theme::font(11.0),
            theme::TEXT_DIM,
        );
        let sort_header = ui
            .interact(header, ui.id().with("media-sort"), Sense::click())
            .on_hover_text("Sort by name. Right-click to sort by label or choose columns.");
        self.media_columns_menu(&sort_header);
        if sort_header.clicked() {
            self.ui.set_media_sort((sort + 1) % 3);
            self.ui.invoke_filter_changed();
        }
    }

    fn media_search_bar(&self, ui: &mut Ui, bar: Rect) {
        let mut search = self.ui.get_search().to_string();
        let mut bar_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar.shrink(4.0))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        field(
            &mut bar_ui,
            &self.icons,
            &mut search,
            "Search",
            true,
            bar.width() - 184.0,
        );
        if search != self.ui.get_search().as_str() {
            self.ui.set_search(search.into());
            self.ui.invoke_filter_changed();
        }
        let filter = self.ui.get_media_filter();
        let label = ["All", "In sequence", "Unused", "Offline"]
            [usize::try_from(filter.clamp(0, 3)).unwrap_or(0)];
        if Action::new(label)
            .hint("Show all, used, unused or offline media")
            .quiet()
            .size(86.0, 26.0)
            .show(&mut bar_ui, &self.icons)
            .clicked()
        {
            self.ui.set_media_filter((filter + 1) % 4);
            self.ui.invoke_filter_changed();
        }
        let view = self.runtime.project_panel.borrow().view;
        let (label, next) = match view {
            ProjectMediaView::List => ("Icon View", ProjectMediaView::Icons),
            ProjectMediaView::Icons => ("Freeform", ProjectMediaView::Freeform),
            ProjectMediaView::Freeform => ("List View", ProjectMediaView::List),
        };
        if Action::new(label)
            .hint("Switch Project panel view")
            .quiet()
            .size(72.0, 26.0)
            .show(&mut bar_ui, &self.icons)
            .clicked()
        {
            self.runtime.project_panel.borrow_mut().view = next;
        }
    }

    /// Project media and creation controls.
    fn media_footer(&self, ui: &mut Ui, footer: Rect) {
        let bins = Rect::from_min_size(
            pos2(footer.right() - 140.0, footer.top() + 4.0),
            vec2(70.0, 24.0),
        );
        self.project_bins_button(ui, bins);
        let uses = self.ui.get_selected_media_uses();
        let slot = |x: f32| {
            Rect::from_min_size(
                pos2(footer.right() - x, footer.top() + 2.0),
                vec2(28.0, 28.0),
            )
        };
        self.project_new_item(ui, slot(170.0));
        if Action::new("Find in Timeline")
            .icon_only("search")
            .hint(format!("Find in Timeline: cycle this source's {uses} uses"))
            .quiet()
            .enabled(self.ui.get_selected_media_index() >= 0 && uses > 0)
            .show_at(ui, &self.icons, slot(62.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("media.find_timeline".into());
        }
        if Action::new("Import")
            .icon_only("import")
            .hint("Import media · Ctrl / Cmd I")
            .quiet()
            .show_at(ui, &self.icons, slot(32.0))
            .clicked()
        {
            self.ui
                .invoke_command_invoked("project.import_media".into());
        }
    }

    fn expanded_media_table(
        &self,
        ui: &mut Ui,
        area: Rect,
        cards: &crate::native_ui::toolkit::ModelRc<crate::native_ui::MediaCard>,
        columns: MediaColumns,
    ) {
        let mut table = ui.new_child(egui::UiBuilder::new().max_rect(area));
        egui::ScrollArea::both()
            .id_salt("project-expanded-columns")
            .auto_shrink(false)
            .show(&mut table, |ui| {
                let (width, headers) = columns.layout();
                ui.set_min_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                let (header, header_click) = ui.allocate_exact_size(
                    vec2(ui.available_width().max(width), 22.0),
                    Sense::click(),
                );
                column_header(ui, header, "Name", "Uses");
                paint_media_columns(
                    ui.painter(),
                    header,
                    columns,
                    headers.iter().map(|(label, _, _)| *label),
                );
                self.media_columns_menu(&header_click);
                if header_click.clicked() {
                    self.ui.set_media_sort((self.ui.get_media_sort() + 1) % 3);
                    self.ui.invoke_filter_changed();
                }
                if cards.row_count() == 0 {
                    ui.label("No matching media");
                }
                for card in cards.iter() {
                    self.media_row(ui, &card, columns);
                }
            });
    }

    fn media_row(&self, ui: &mut Ui, card: &crate::native_ui::MediaCard, columns: MediaColumns) {
        let (rect, response) = list_row_sensing(
            ui,
            28.0,
            self.ui.get_selected_media_index() == card.index,
            Sense::click_and_drag(),
        );
        self.probe.borrow_mut().media_rows.push(rect);
        let painter = ui.painter().clone();
        painter.rect_filled(
            Rect::from_min_size(rect.min + vec2(8.0, 9.0), vec2(10.0, 10.0)),
            1.0,
            if card.offline {
                theme::WARNING
            } else {
                super::media_labels::label_colour(card).unwrap_or(VIDEO_CLIP)
            },
        );
        let thumb = Rect::from_min_size(rect.min + vec2(26.0, 3.0), vec2(36.0, 22.0));
        painter.rect_filled(thumb, 0.0, theme::WELL);
        if card.has_frame {
            self.textures.contain(ui, &card.frame, thumb);
        }
        let colour = if card.offline {
            theme::WARNING
        } else {
            theme::TEXT
        };
        text_elided(
            &painter,
            rect.left() + 70.0,
            rect.center().y,
            &card.name,
            theme::font(12.0),
            colour,
            if columns == MediaColumns::Compact {
                rect.width() - 122.0
            } else {
                126.0
            },
        );
        let detail = match columns {
            MediaColumns::Compact => [""; 4],
            MediaColumns::Logging => [
                card.log.description.as_str(),
                card.log.scene.as_str(),
                card.log.take.as_str(),
                card.log.notes.as_str(),
            ],
            MediaColumns::File => [
                card.file_size.as_str(),
                if card.offline { "Offline" } else { "Online" },
                if card.proxy_assigned {
                    "Assigned"
                } else {
                    "None"
                },
                card.source_path.as_str(),
            ],
        };
        paint_media_columns(&painter, rect, columns, detail);
        let uses = if card.offline {
            "Offline".to_owned()
        } else {
            card.uses.to_string()
        };
        painter.text(
            pos2(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            uses,
            theme::font(11.0),
            if card.offline {
                theme::WARNING
            } else {
                theme::TEXT_DIM
            },
        );
        if response.clicked() {
            self.ui.set_focused_panel("lower".into());
            self.media_command(card.index, &card.name, "");
        }
        self.drag_project_media(&response, card);
        self.media_menu(&response, card);
    }

    pub(super) fn drag_project_media(
        &self,
        response: &Response,
        card: &crate::native_ui::MediaCard,
    ) {
        // Drag onto the timeline: the name follows the pointer and the
        // release point picks the track and time (see `timeline_lanes.rs`).
        if response.drag_started() && !card.offline {
            self.ui.set_dragging_media(card.index);
            self.ui.set_drag_label(card.name.clone());
        }
    }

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
            theme::TEXT_DIM,
        );
        if response.clicked() {
            self.ui.set_selected_clip_marker_index(-1);
            self.ui.set_selected_marker_index(index);
            self.ui.set_marker_label(marker.label.clone());
            self.ui.invoke_seek(marker.ratio);
        }
    }

    fn markers_list(&self, ui: &mut Ui, body: Rect) {
        let markers = self.ui.get_timeline_markers();
        let clip_markers = self.ui.get_clip_markers();
        let search_id = ui.id().with("marker-search");
        let mut query = ui
            .data(|data| data.get_temp::<String>(search_id))
            .unwrap_or_default();
        let search_rect = Rect::from_min_size(body.min, vec2(body.width(), 30.0));
        let mut search_ui = ui.new_child(egui::UiBuilder::new().max_rect(search_rect.shrink(3.0)));
        let response = search_ui.add(
            egui::TextEdit::singleline(&mut query)
                .hint_text("Find markers by name or comment")
                .desired_width(search_rect.width()),
        );
        if response.changed() {
            ui.data_mut(|data| data.insert_temp(search_id, query.clone()));
        }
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
        let summary = format!(
            "{} sequence · {} clip markers",
            markers.row_count(),
            clip_markers.row_count()
        );
        let (header, list, editor_rect, footer) = list_frame(ui, body, &summary, editor);
        column_header(ui, header, "Name", "In");
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("project_panel-2")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let needle = query.to_lowercase();
                let matches = |marker: &crate::native_ui::TimelineMarkerItem| {
                    needle.is_empty()
                        || marker.label.to_lowercase().contains(&needle)
                        || marker.comment.to_lowercase().contains(&needle)
                };
                if !markers.iter().any(|marker| matches(&marker)) && clip_markers.row_count() == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
                    empty_state(
                        ui,
                        rect,
                        "No markers",
                        "Press M to add a marker at the playhead, or on the selected clip.",
                    );
                }
                for (index, marker) in markers.iter().enumerate() {
                    if matches(&marker) {
                        let index = i32::try_from(index).unwrap_or(-1);
                        self.marker_row(ui, index, &marker, selected == index);
                    }
                }
                self.clip_marker_list(ui);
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
    fn clip_marker_list(&self, ui: &mut Ui) {
        let markers = self.ui.get_clip_markers();
        if markers.row_count() == 0 {
            return;
        }
        let (title, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        ui.painter().rect_filled(title, 0.0, theme::RAISED);
        ui.painter().text(
            pos2(title.left() + 10.0, title.center().y),
            Align2::LEFT_CENTER,
            "Clip markers",
            theme::font(11.0),
            theme::TEXT_DIM,
        );
        let selected = self.ui.get_selected_clip_marker_index();
        for (index, marker) in markers.iter().enumerate() {
            let index = i32::try_from(index).unwrap_or(-1);
            let (rect, response) = list_row(ui, 28.0, selected == index);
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
                theme::TEXT_DIM,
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
            ui.label("Duration (s)")
                .on_hover_text("Zero makes a point marker");
            let edit = super::property_list::value_field(ui, "marker-duration", &duration, true);
            if edit.accepted
                && let Some(value) = edit.text
                && let Err(error) = self.runtime.set_marker_duration(&self.ui, &value)
            {
                self.ui.set_feedback(error.into());
            }
            ui.label("Comment");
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
            "Colour",
            theme::font(11.0),
            theme::TEXT_DIM,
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
                    Stroke::new(1.0, theme::TEXT_DIM),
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
                "Clip marker name",
                "clip.rename_marker",
                "clip.delete_marker",
                "Delete Clip Marker",
            )
        } else {
            (
                "marker-name",
                "Marker name",
                "timeline.rename_marker",
                "timeline.delete_marker",
                "Delete Marker",
            )
        };
        ui.spacing_mut().item_spacing.x = 4.0;
        let current = if clip {
            self.ui.get_clip_marker_label()
        } else {
            self.ui.get_marker_label()
        };
        let width = ui.available_width() - 106.0;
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

    fn project_info(&self, ui: &mut Ui, body: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(10.0)));
        ui.spacing_mut().item_spacing.y = 6.0;
        let wrap = |ui: &mut Ui, text: &str, size: f32, colour: Color32| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .font(theme::font(size))
                        .color(colour),
                )
                .wrap(),
            );
        };
        wrap(
            &mut ui,
            &self.ui.get_project_name(),
            13.0,
            theme::TEXT_STRONG,
        );
        wrap(
            &mut ui,
            &self.ui.get_project_summary(),
            11.0,
            theme::TEXT_DIM,
        );
        wrap(
            &mut ui,
            &format!("Workspace: {}", self.ui.get_workspace_status()),
            11.0,
            theme::TEXT_DIM,
        );
        wrap(&mut ui, "Location", 11.0, theme::TEXT);
        wrap(&mut ui, &self.ui.get_project_path(), 11.0, theme::TEXT_DIM);
        if self.ui.get_selected_clip_index() >= 0 {
            ui.add_space(8.0);
            wrap(&mut ui, "Selected clip", 12.0, theme::TEXT_STRONG);
            for line in [
                format!("Name: {}", self.ui.get_inspector_name()),
                format!("Track: {}", self.ui.get_inspector_track()),
                format!("Timeline start: {}", self.ui.get_clip_start()),
                format!("Source in: {}", self.ui.get_clip_source_in()),
                format!("Duration: {}", self.ui.get_clip_duration()),
                format!("Speed: {}", self.ui.get_clip_speed()),
                format!("Source: {}", self.ui.get_inspector_path()),
            ] {
                wrap(&mut ui, &line, 11.0, theme::TEXT_DIM);
            }
        }
    }

    fn history_list(&self, ui: &mut Ui, body: Rect) {
        let items = self.ui.get_history_items();
        let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - 32.0), body.max);
        let list = Rect::from_min_max(body.min, pos2(body.right(), footer.top() - 1.0));
        ui.painter().hline(
            body.x_range(),
            footer.top() - 0.5,
            Stroke::new(1.0, theme::DIVIDER),
        );
        ui.painter().text(
            pos2(footer.left() + 8.0, footer.center().y),
            Align2::LEFT_CENTER,
            "Up to 50 edits this session",
            theme::font(11.0),
            theme::TEXT_DIM,
        );
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("project_panel-3")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if items.row_count() == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 100.0), Sense::hover());
                    empty_state(
                        ui,
                        rect,
                        "No edits yet",
                        "Every edit appears here and can be undone.",
                    );
                }
                let applied_count = items.iter().take_while(|item| item.applied).count();
                for (index, item) in items.iter().enumerate() {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                    if response.clicked() {
                        let target = if item.applied { index + 1 } else { index };
                        let current = applied_count;
                        for _ in target..current {
                            self.ui.invoke_command_invoked("edit.undo".into());
                        }
                        for _ in current..target {
                            self.ui.invoke_command_invoked("edit.redo".into());
                        }
                    }
                    if !item.applied {
                        ui.painter()
                            .rect_filled(rect, 0.0, Color32::from_black_alpha(0x40));
                    }
                    let colour = if item.applied {
                        theme::TEXT
                    } else {
                        theme::TEXT_FAINT
                    };
                    text_elided(
                        ui.painter(),
                        rect.left() + 10.0,
                        rect.center().y,
                        &item.label,
                        theme::font(12.0),
                        colour,
                        rect.width() - 20.0,
                    );
                }
            });
        let slot = |x: f32| {
            Rect::from_min_size(
                pos2(footer.right() - x, footer.top() + 2.0),
                vec2(28.0, 28.0),
            )
        };
        if Action::new("Undo")
            .icon_only("undo")
            .hint("Undo · Ctrl / Cmd Z")
            .quiet()
            .enabled(self.ui.get_can_undo())
            .show_at(ui, &self.icons, slot(62.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("edit.undo".into());
        }
        if Action::new("Redo")
            .icon_only("redo")
            .hint("Redo · Ctrl / Cmd Shift Z")
            .quiet()
            .enabled(self.ui.get_can_redo())
            .show_at(ui, &self.icons, slot(32.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("edit.redo".into());
        }
    }

    fn events_list(&self, ui: &mut Ui, body: Rect) {
        let rows = self.ui.get_event_items();
        let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - 32.0), body.max);
        let list = Rect::from_min_max(body.min, pos2(body.right(), footer.top() - 1.0));
        ui.painter().hline(
            body.x_range(),
            footer.top() - 0.5,
            Stroke::new(1.0, theme::DIVIDER),
        );
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("project_panel-events")
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show(&mut content, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if rows.row_count() == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 90.0), Sense::hover());
                    empty_state(
                        ui,
                        rect,
                        "No events",
                        "Warnings, errors and status information will appear here.",
                    );
                }
                for row in rows.iter().rev() {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    let colour = if row.contains("  Error  ") {
                        theme::ERROR
                    } else {
                        theme::TEXT_DIM
                    };
                    text_elided(
                        ui.painter(),
                        rect.left() + 8.0,
                        rect.center().y,
                        &row,
                        theme::font(11.0),
                        colour,
                        rect.width() - 16.0,
                    );
                }
            });
        if Action::new("Clear events")
            .quiet()
            .size(92.0, 26.0)
            .show_at(
                ui,
                &self.icons,
                Rect::from_min_size(
                    pos2(footer.right() - 100.0, footer.top() + 2.0),
                    vec2(96.0, 28.0),
                ),
            )
            .clicked()
        {
            self.ui.clear_event_items();
        }
    }

    fn sequence_index(&self, ui: &mut Ui, body: Rect) {
        use crate::native_ui::active_sequence::ActiveSequence;
        let project = self.runtime.project.borrow();
        let Some(sequence) = project.as_ref().and_then(ActiveSequence::active_sequence) else {
            empty_state(
                ui,
                body,
                "No active sequence",
                "Open a sequence to browse its clips.",
            );
            return;
        };
        let active = self.ui.get_selected_clip_index();
        let clips = sequence
            .tracks
            .iter()
            .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
            .collect::<Vec<_>>();
        let (header, list, _, _) = list_frame(
            ui,
            body,
            &format!("{} clips · {}", clips.len(), sequence.name),
            0.0,
        );
        column_header(ui, header, "Clip", "Track");
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("project_sequence-index")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                for (index, (track, clip)) in clips.iter().enumerate() {
                    let selected = i32::try_from(index).ok() == Some(active);
                    let (rect, response) = list_row(ui, 28.0, selected);
                    let media_name = project
                        .as_ref()
                        .and_then(|p| p.media.get(&clip.media_id))
                        .map_or("Offline media", |media| {
                            media
                                .source_path
                                .rsplit('/')
                                .next()
                                .unwrap_or(&media.source_path)
                        });
                    text_elided(
                        ui.painter(),
                        rect.left() + 8.0,
                        rect.center().y,
                        media_name,
                        theme::font(11.0),
                        theme::TEXT,
                        rect.width() - 65.0,
                    );
                    ui.painter().text(
                        pos2(rect.right() - 8.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        format!(
                            "{}{}",
                            if track.kind == prism_project::TrackKind::Audio {
                                "A"
                            } else {
                                "V"
                            },
                            track
                                .clips
                                .iter()
                                .position(|candidate| candidate.id == clip.id)
                                .map_or(0, |row| row + 1)
                        ),
                        theme::font(10.0),
                        theme::TEXT_DIM,
                    );
                    if response.clicked() {
                        self.ui
                            .invoke_command_invoked(format!("timeline.select_clip.{index}").into());
                    }
                }
            });
    }
}
