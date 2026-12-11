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
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

#[derive(Clone, Default)]
struct CommonsItem {
    title: String,
    download_url: String,
    page_url: String,
    creator: String,
    license: String,
    license_url: String,
    thumbnail: crate::native_ui::toolkit::Image,
}
enum CommonsMessage {
    Search(Result<CommonsSearch, String>, bool),
    Download(Result<PathBuf, String>, CommonsItem),
}
#[derive(Default)]
pub(super) struct CommonsState {
    query: String,
    items: Vec<CommonsItem>,
    receiver: Option<Receiver<CommonsMessage>>,
    status: String,
    continuation: Option<Vec<(String, String)>>,
}
struct CommonsSearch {
    items: Vec<CommonsItem>,
    continuation: Option<Vec<(String, String)>>,
}
#[derive(Clone)]
struct DavEntry {
    name: String,
    href: String,
    folder: bool,
    size: u64,
}
enum LibraryMessage {
    Listed(Result<Vec<DavEntry>, String>),
    Downloaded(Result<PathBuf, String>),
}
#[derive(Default)]
pub(super) struct LibrariesState {
    server: String,
    username: String,
    password: String,
    current_url: String,
    entries: Vec<DavEntry>,
    receiver: Option<Receiver<LibraryMessage>>,
    status: String,
}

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

fn media_columns_menu(response: &Response, current: &mut MediaColumns) {
    response.context_menu(|ui| {
        for (label, columns) in [
            ("Compact Columns", MediaColumns::Compact),
            ("Log Columns", MediaColumns::Logging),
            ("File Columns", MediaColumns::File),
        ] {
            if ui.selectable_label(*current == columns, label).clicked() {
                *current = columns;
                ui.close();
            }
        }
    });
}

impl Studio {
    pub(super) fn project_group(&self, ui: &mut Ui, rect: Rect) {
        let project = if self.ui.get_has_project() {
            self.ui.get_project_name().to_string()
        } else {
            "Untitled".to_owned()
        };
        let mut tabs = vec![
            Tab {
                id: "Media",
                label: format!("Project: {project}"),
                hint: "Media in this project",
            },
            Tab {
                id: "Markers",
                label: "Markers".into(),
                hint: "Sequence markers",
            },
            Tab {
                id: "Captions",
                label: "Captions".into(),
                hint: "Timed text; import and export SRT",
            },
            Tab {
                id: "Text",
                label: "Text".into(),
                hint: "Every title and caption: find, edit and replace",
            },
            Tab {
                id: "Effects",
                label: "Effects".into(),
                hint: "Video effects to apply to clips",
            },
            Tab {
                id: "Metadata",
                label: "Metadata".into(),
                hint: "File, video and audio details of the selected media",
            },
            Tab {
                id: "Info",
                label: "Info".into(),
                hint: "Project details",
            },
            Tab {
                id: "History",
                label: "History".into(),
                hint: "Every edit, reversible",
            },
            Tab {
                id: "Events",
                label: "Events".into(),
                hint: "Warnings, errors and information events",
            },
            Tab {
                id: "Sequence Index",
                label: "Sequence Index".into(),
                hint: "Navigate clips in the active timeline sequence",
            },
            Tab {
                id: "Prism Stock",
                label: "Prism Stock".into(),
                hint: "Find free media on Wikimedia Commons with item-level licenses",
            },
            Tab {
                id: "Libraries",
                label: "Libraries".into(),
                hint: "Browse local, NAS, or synced shared asset folders",
            },
            Tab {
                id: "Jobs",
                label: "Progress".into(),
                hint: "Autosave, media preparation, cache and exports",
            },
        ];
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
        let arrow = match sort {
            1 => "  ▲",
            2 => "  ▼",
            _ => "",
        };
        ui.painter().rect_filled(header, 0.0, theme::RAISED);
        ui.painter().text(
            pos2(header.left() + 30.0, header.center().y),
            Align2::LEFT_CENTER,
            format!("Name{arrow}"),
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
            .on_hover_text("Sort by name. Right-click to choose columns.");
        media_columns_menu(
            &sort_header,
            &mut self.runtime.project_panel.borrow_mut().media_columns,
        );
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
                media_columns_menu(
                    &header_click,
                    &mut self.runtime.project_panel.borrow_mut().media_columns,
                );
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
                VIDEO_CLIP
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
                let visible_markers = markers
                    .iter()
                    .filter(|marker| {
                        query.is_empty()
                            || marker.label.to_lowercase().contains(&query.to_lowercase())
                            || marker
                                .comment
                                .to_lowercase()
                                .contains(&query.to_lowercase())
                    })
                    .collect::<Vec<_>>();
                if visible_markers.is_empty() && clip_markers.row_count() == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
                    empty_state(
                        ui,
                        rect,
                        "No markers",
                        "Press M to add a marker at the playhead, or on the selected clip.",
                    );
                }
                for (index, marker) in markers.iter().enumerate().filter(|(_, marker)| {
                    query.is_empty()
                        || marker.label.to_lowercase().contains(&query.to_lowercase())
                        || marker
                            .comment
                            .to_lowercase()
                            .contains(&query.to_lowercase())
                }) {
                    let index = i32::try_from(index).unwrap_or(-1);
                    let (rect, response) = list_row(ui, 28.0, selected == index);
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

    fn prism_stock(&self, ui: &mut Ui, body: Rect) {
        let rect = body.shrink(12.0);
        let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        panel.label(
            egui::RichText::new("Free media from Wikimedia Commons").font(theme::bold(13.0)),
        );
        let mut state = self.stock.borrow_mut();
        if let Some(message) = state
            .receiver
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        {
            state.receiver = None;
            match message {
                CommonsMessage::Search(Ok(result), append) => {
                    if append {
                        state.items.extend(result.items);
                    } else {
                        state.items = result.items;
                    }
                    state.continuation = result.continuation;
                    state.status = format!("{} results", state.items.len());
                }
                CommonsMessage::Search(Err(error), _) => {
                    state.status = format!("Search failed: {error}")
                }
                CommonsMessage::Download(Ok(path), item) => {
                    state.status = format!("Imported {}", item.title);
                    drop(state);
                    match self
                        .runtime
                        .import_selected_paths(&self.ui, &[path.clone()])
                    {
                        Ok(()) => {
                            let media_id =
                                self.runtime.project.borrow().as_ref().and_then(|project| {
                                    project
                                        .media
                                        .values()
                                        .find(|asset| asset.source_path == path.to_string_lossy())
                                        .map(|asset| asset.id)
                                });
                            if let Some(id) = media_id {
                                let mut log = self
                                    .runtime
                                    .project
                                    .borrow()
                                    .as_ref()
                                    .and_then(|project| project.media_log(id))
                                    .cloned()
                                    .unwrap_or_default();
                                log.custom_fields
                                    .insert("stock:provider".into(), "Wikimedia Commons".into());
                                log.custom_fields
                                    .insert("stock:creator".into(), item.creator.clone());
                                log.custom_fields
                                    .insert("stock:license".into(), item.license.clone());
                                log.custom_fields
                                    .insert("stock:license_url".into(), item.license_url.clone());
                                log.custom_fields
                                    .insert("stock:source_url".into(), item.page_url.clone());
                                if let Err(error) = self.runtime.commit(
                                    &self.ui,
                                    prism_commands::Command::SetMediaLog { id, log },
                                    "Record stock attribution",
                                ) {
                                    self.ui.set_feedback(error.into());
                                }
                            }
                        }
                        Err(error) => self.ui.set_feedback(error.into()),
                    }
                    return;
                }
                CommonsMessage::Download(Err(error), _) => {
                    state.status = format!("Download failed: {error}")
                }
            }
        }
        panel.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.query)
                    .hint_text("Search images, video, or audio")
                    .desired_width(ui.available_width() - 90.0),
            );
            if ui
                .add_enabled(
                    state.receiver.is_none() && !state.query.trim().is_empty(),
                    egui::Button::new("Search"),
                )
                .clicked()
            {
                let query = state.query.trim().to_owned();
                let (sender, receiver) = std::sync::mpsc::channel();
                state.receiver = Some(receiver);
                state.status = "Searching Wikimedia Commons…".into();
                state.items.clear();
                state.continuation = None;
                std::thread::spawn(move || {
                    let _ =
                        sender.send(CommonsMessage::Search(search_commons(&query, None), false));
                });
            }
        });
        if state.receiver.is_some() {
            panel.spinner();
            panel
                .ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
        }
        if !state.status.is_empty() {
            panel.label(&state.status);
        }
        let results_height = (panel.available_height() - 60.0).max(100.0);
        egui::ScrollArea::vertical()
            .id_salt("commons-results")
            .auto_shrink(false)
            .max_height(results_height)
            .show(&mut panel, |ui| {
                for item in state.items.clone() {
                    ui.group(|ui| {
                        ui.horizontal_top(|ui| {
                            let (preview, _) =
                                ui.allocate_exact_size(vec2(132.0, 76.0), Sense::hover());
                            if !self.textures.contain(ui, &item.thumbnail, preview) {
                                ui.painter().rect_filled(preview, 2.0, theme::RAISED);
                            }
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new(&item.title).font(theme::bold(11.0)));
                                ui.label(format!("Creator: {}", item.creator));
                                ui.label(format!("License: {}", item.license));
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.hyperlink_to("Source", &item.page_url);
                            if !item.license_url.is_empty() {
                                ui.hyperlink_to("License", &item.license_url);
                            }
                            if ui
                                .add_enabled(
                                    state.receiver.is_none(),
                                    egui::Button::new("Download and Import"),
                                )
                                .clicked()
                            {
                                let name = item.title.strip_prefix("File:").unwrap_or(&item.title);
                                if let Some(path) =
                                    rfd::FileDialog::new().set_file_name(name).save_file()
                                {
                                    let (sender, receiver) = std::sync::mpsc::channel();
                                    state.receiver = Some(receiver);
                                    state.status = format!("Downloading {}…", item.title);
                                    std::thread::spawn(move || {
                                        let _ = sender.send(CommonsMessage::Download(
                                            download_commons(&item.download_url, &path)
                                                .map(|()| path),
                                            item,
                                        ));
                                    });
                                }
                            }
                        });
                    });
                }
            });
        if state.continuation.is_some() {
            panel.horizontal(|ui| {
                if ui
                    .add_enabled(
                        state.receiver.is_none(),
                        egui::Button::new("Load more results"),
                    )
                    .clicked()
                {
                    let query = state.query.trim().to_owned();
                    let continuation = state.continuation.clone();
                    let (sender, receiver) = std::sync::mpsc::channel();
                    state.receiver = Some(receiver);
                    state.status = "Loading more Commons results…".into();
                    std::thread::spawn(move || {
                        let _ = sender.send(CommonsMessage::Search(
                            search_commons(&query, continuation.as_deref()),
                            true,
                        ));
                    });
                }
            });
        }
        if panel.button("Export attribution report…").clicked() {
            let csv = commons_attribution_csv(&self.runtime);
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("prism-stock-attribution.csv")
                .save_file()
            {
                match std::fs::write(path, csv) {
                    Ok(()) => self
                        .ui
                        .set_feedback("Exported stock attribution report".into()),
                    Err(error) => self.ui.set_feedback(
                        format!("Could not export attribution report: {error}").into(),
                    ),
                }
            }
        }
        panel.label("License and creator are recorded in custom metadata when imported. Check each item’s terms before use.");
    }

    fn shared_libraries(&self, ui: &mut Ui, body: Rect) {
        let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(8.0)));
        egui::CollapsingHeader::new("Connect to a Nextcloud or WebDAV library").default_open(true).show(&mut panel, |ui| {
            let mut state = self.libraries.borrow_mut();
            if let Some(message) = state.receiver.as_ref().and_then(|receiver| receiver.try_recv().ok()) {
                state.receiver = None;
                match message {
                    LibraryMessage::Listed(Ok(entries)) => { state.entries = entries; state.status = format!("{} items · encrypted WebDAV", state.entries.len()); }
                    LibraryMessage::Listed(Err(error)) => state.status = format!("Could not browse library: {error}"),
                    LibraryMessage::Downloaded(Ok(path)) => {
                        state.status = format!("Downloaded {}", path.file_name().and_then(|name| name.to_str()).unwrap_or("asset"));
                        drop(state);
                        if let Err(error) = self.runtime.import_selected_paths(&self.ui, &[path]) { self.ui.set_feedback(error.into()); }
                        return;
                    }
                    LibraryMessage::Downloaded(Err(error)) => state.status = format!("Download failed: {error}"),
                }
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut state.server).hint_text("https://cloud.example/remote.php/dav/files/user/").desired_width(ui.available_width() - 90.0));
                if ui.add_enabled(state.receiver.is_none() && state.server.starts_with("https://"), egui::Button::new("Connect")).clicked() {
                    state.current_url = ensure_trailing_slash(&state.server);
                    spawn_dav_list(&mut state);
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut state.username).hint_text("Username").desired_width(120.0));
                ui.add(egui::TextEdit::singleline(&mut state.password).password(true).hint_text("App password").desired_width(170.0));
                if state.receiver.is_some() { ui.spinner(); }
            });
            ui.small("Uses a free self-hosted Nextcloud/WebDAV server. Credentials stay in memory and are sent only over HTTPS.");
            if !state.status.is_empty() { ui.label(&state.status); }
            if !state.current_url.is_empty() {
                ui.horizontal(|ui| {
                    if ui.add_enabled(state.receiver.is_none() && state.current_url != ensure_trailing_slash(&state.server), egui::Button::new("Up")).clicked() {
                        if let Some(parent) = dav_parent(&state.current_url) { state.current_url = parent; spawn_dav_list(&mut state); }
                    }
                    ui.label(&state.current_url);
                    if ui.add_enabled(state.receiver.is_none(), egui::Button::new("Refresh")).clicked() { spawn_dav_list(&mut state); }
                });
                egui::ScrollArea::vertical().max_height(220.0).id_salt("webdav-library").show(ui, |ui| {
                    for entry in state.entries.clone() {
                        ui.horizontal(|ui| {
                            if entry.folder {
                                if ui.button(format!("📁 {}", entry.name)).clicked() { state.current_url = entry.href.clone(); spawn_dav_list(&mut state); }
                            } else {
                                ui.label(format!("{} · {} bytes", entry.name, entry.size));
                                if ui.add_enabled(state.receiver.is_none(), egui::Button::new("Download and Import")).clicked() {
                                    if let Some(path) = rfd::FileDialog::new().set_file_name(&entry.name).save_file() {
                                        let (sender, receiver) = std::sync::mpsc::channel();
                                        let url = entry.href.clone(); let username = state.username.clone(); let password = state.password.clone();
                                        state.receiver = Some(receiver); state.status = format!("Downloading {}…", entry.name);
                                        std::thread::spawn(move || { let result = download_webdav(&url, &username, &password, &path).map(|()| path); let _ = sender.send(LibraryMessage::Downloaded(result)); });
                                    }
                                }
                            }
                        });
                    }
                });
            }
        });
        egui::CollapsingHeader::new("Browse local, NAS, or synced folders")
            .default_open(false)
            .show(&mut panel, |ui| {
                let rect = ui.available_rect_before_wrap();
                self.media_browser(ui, rect);
                ui.allocate_rect(rect, Sense::hover());
            });
    }
}

fn search_commons(
    query: &str,
    continuation: Option<&[(String, String)]>,
) -> Result<CommonsSearch, String> {
    let mut command = std::process::Command::new("curl");
    command
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "20",
            "--get",
            "-A",
            "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
        ])
        .arg("https://commons.wikimedia.org/w/api.php")
        .args([
            "--data-urlencode",
            "action=query",
            "--data-urlencode",
            "generator=search",
            "--data-urlencode",
        ])
        .arg(format!("gsrsearch={query}"))
        .args([
            "--data-urlencode",
            "gsrnamespace=6",
            "--data-urlencode",
            "gsrlimit=24",
            "--data-urlencode",
            "prop=imageinfo",
            "--data-urlencode",
            "iiprop=url|extmetadata",
            "--data-urlencode",
            "iiurlwidth=180",
            "--data-urlencode",
            "iiextmetadatafilter=Artist|LicenseShortName|LicenseUrl",
            "--data-urlencode",
            "format=json",
            "--data-urlencode",
            "formatversion=2",
        ]);
    if let Some(continuation) = continuation {
        for (key, value) in continuation {
            command.args(["--data-urlencode", key]).arg(value);
        }
    }
    let output = command
        .output()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let root: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Invalid Commons response: {error}"))?;
    let pages = root
        .pointer("/query/pages")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "Commons returned no file results".to_owned())?;
    let mut items = Vec::new();
    for page in pages {
        let Some(info) = page.pointer("/imageinfo/0") else {
            continue;
        };
        let metadata = &info["extmetadata"];
        let read = |key: &str| {
            metadata[key]["value"]
                .as_str()
                .map(clean_html)
                .unwrap_or_default()
        };
        let thumbnail = info["thumburl"]
            .as_str()
            .map(download_commons_thumbnail)
            .unwrap_or_default();
        let item = CommonsItem {
            title: page["title"]
                .as_str()
                .unwrap_or("Untitled media")
                .to_owned(),
            download_url: info["url"].as_str().unwrap_or_default().to_owned(),
            page_url: info["descriptionurl"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            creator: read("Artist"),
            license: read("LicenseShortName"),
            license_url: metadata["LicenseUrl"]["value"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            thumbnail,
        };
        if !item.download_url.is_empty() && !item.page_url.is_empty() {
            items.push(item);
        }
    }
    let continuation = root
        .get("continue")
        .and_then(serde_json::Value::as_object)
        .map(|values| {
            values
                .iter()
                .filter(|(key, _)| key.as_str() != "continue")
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_owned()))
                })
                .collect::<Vec<_>>()
        })
        .filter(|values| !values.is_empty());
    Ok(CommonsSearch {
        items,
        continuation,
    })
}

fn clean_html(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut in_tag = false;
    for character in value.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => output.push(character),
            _ => {}
        }
    }
    output
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .trim()
        .to_owned()
}

fn download_commons_thumbnail(url: &str) -> crate::native_ui::toolkit::Image {
    if !url.starts_with("https://upload.wikimedia.org/") {
        return Default::default();
    }
    let Ok(output) = std::process::Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "8",
            "--max-filesize",
            "1048576",
            "-A",
            "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
        ])
        .arg(url)
        .output()
    else {
        return Default::default();
    };
    if !output.status.success() {
        return Default::default();
    }
    let Ok(decoded) = image::load_from_memory(&output.stdout) else {
        return Default::default();
    };
    let rgba = decoded.to_rgba8();
    crate::native_ui::toolkit::Image::from_rgba(&rgba, rgba.width(), rgba.height())
}

fn commons_attribution_csv(runtime: &super::NativeExportRuntime) -> String {
    let mut csv = String::from("file,creator,license,license_url,source_url\n");
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return csv;
    };
    for asset in project.media.values() {
        let Some(log) = project.media_log(asset.id) else {
            continue;
        };
        let fields = &log.custom_fields;
        if fields.get("stock:provider").map(String::as_str) != Some("Wikimedia Commons") {
            continue;
        }
        let values = [
            asset.source_path.as_str(),
            fields.get("stock:creator").map_or("", String::as_str),
            fields.get("stock:license").map_or("", String::as_str),
            fields.get("stock:license_url").map_or("", String::as_str),
            fields.get("stock:source_url").map_or("", String::as_str),
        ];
        csv.push_str(&values.map(csv_cell).join(","));
        csv.push('\n');
    }
    csv
}

fn csv_cell(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn download_commons(url: &str, path: &std::path::Path) -> Result<(), String> {
    if !(url.starts_with("https://upload.wikimedia.org/")
        || url.starts_with("https://commons.wikimedia.org/"))
    {
        return Err("Commons returned an unexpected download host".to_owned());
    }
    let output = std::process::Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--max-time",
            "300",
            "--max-filesize",
            "2147483648",
            "-A",
            "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
            "--output",
        ])
        .arg(path)
        .arg(url)
        .output()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if output.status.success() && path.metadata().is_ok_and(|metadata| metadata.len() > 0) {
        Ok(())
    } else {
        let _ = std::fs::remove_file(path);
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

fn ensure_trailing_slash(value: &str) -> String {
    format!("{}/", value.trim().trim_end_matches('/'))
}

fn spawn_dav_list(state: &mut LibrariesState) {
    let url = state.current_url.clone();
    let username = state.username.clone();
    let password = state.password.clone();
    let (sender, receiver) = std::sync::mpsc::channel();
    state.receiver = Some(receiver);
    state.status = "Loading shared library…".into();
    std::thread::spawn(move || {
        let _ = sender.send(LibraryMessage::Listed(webdav_list(
            &url, &username, &password,
        )));
    });
}

fn dav_parent(current: &str) -> Option<String> {
    let trimmed = current.trim_end_matches('/');
    let parent = trimmed.rsplit_once('/')?.0;
    let origin_and_path = current.split_once("//")?.1;
    let origin = format!(
        "{}//{}",
        &current[..current.find("://")?],
        origin_and_path.split('/').next()?
    );
    (parent.starts_with(&origin)).then(|| ensure_trailing_slash(parent))
}

fn curl_config(username: &str, password: &str) -> String {
    let escape = |value: &str| {
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace(['\r', '\n'], "")
    };
    format!("user = \"{}:{}\"\n", escape(username), escape(password))
}

fn webdav_list(url: &str, username: &str, password: &str) -> Result<Vec<DavEntry>, String> {
    if !url.starts_with("https://") {
        return Err("WebDAV requires HTTPS".into());
    }
    let body = "<?xml version=\"1.0\"?><d:propfind xmlns:d=\"DAV:\"><d:prop><d:resourcetype/><d:getcontentlength/></d:prop></d:propfind>";
    let mut child = std::process::Command::new("curl")
        .args([
            "--config",
            "-",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "30",
            "--request",
            "PROPFIND",
            "--header",
            "Depth: 1",
            "--header",
            "Content-Type: application/xml",
            "--data",
            body,
            "-A",
            "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
        ])
        .arg(url)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        std::io::Write::write_all(&mut stdin, curl_config(username, password).as_bytes())
            .map_err(|error| error.to_string())?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let xml = std::str::from_utf8(&output.stdout).map_err(|error| error.to_string())?;
    let document = roxmltree::Document::parse(xml)
        .map_err(|error| format!("Invalid WebDAV response: {error}"))?;
    let origin = url
        .split_once("//")
        .map(|(_, rest)| {
            format!(
                "{}//{}",
                &url[..url.find("://").unwrap_or(0)],
                rest.split('/').next().unwrap_or_default()
            )
        })
        .unwrap_or_default();
    let mut entries = Vec::new();
    for response in document
        .descendants()
        .filter(|node| node.tag_name().name() == "response")
    {
        let Some(href) = response
            .children()
            .find(|node| node.tag_name().name() == "href")
            .and_then(|node| node.text())
        else {
            continue;
        };
        let full_href = if href.starts_with("https://") {
            href.to_owned()
        } else {
            format!("{origin}{href}")
        };
        if full_href.trim_end_matches('/') == url.trim_end_matches('/') {
            continue;
        }
        if !full_href.starts_with(&origin) {
            continue;
        }
        let folder = response
            .descendants()
            .any(|node| node.tag_name().name() == "collection");
        let size = response
            .descendants()
            .find(|node| node.tag_name().name() == "getcontentlength")
            .and_then(|node| node.text())
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let name = full_href
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .replace("%20", " ");
        entries.push(DavEntry {
            name,
            href: if folder {
                ensure_trailing_slash(&full_href)
            } else {
                full_href
            },
            folder,
            size,
        });
    }
    entries.sort_by(|left, right| {
        right
            .folder
            .cmp(&left.folder)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(entries)
}

fn download_webdav(
    url: &str,
    username: &str,
    password: &str,
    path: &std::path::Path,
) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("WebDAV downloads require HTTPS".into());
    }
    let mut child = std::process::Command::new("curl")
        .args([
            "--config",
            "-",
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--max-time",
            "300",
            "--max-filesize",
            "2147483648",
            "--output",
        ])
        .arg(path)
        .arg(url)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        std::io::Write::write_all(&mut stdin, curl_config(username, password).as_bytes())
            .map_err(|error| error.to_string())?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if output.status.success() && path.metadata().is_ok_and(|metadata| metadata.len() > 0) {
        Ok(())
    } else {
        let _ = std::fs::remove_file(path);
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}
