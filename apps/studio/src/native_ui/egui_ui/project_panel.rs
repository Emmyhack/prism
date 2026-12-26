//! The Project group: tabs for Project media, Markers, Captions,
//! Effects, Info, History and Progress. Media, Markers, Info and History are
//! here; Captions, Effects and Progress in `project_panel_more.rs`.

use super::panels::{Tab, panel_group};
use super::widgets::{Action, empty_state, field, text_elided};
use super::{Studio, theme};
use crate::i18n::{en, ident, tr, tr_args, tr_with};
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
        theme::text_dim(),
    );
    painter.text(
        pos2(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        right,
        theme::font(11.0),
        theme::text_dim(),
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
        Stroke::new(1.0, theme::divider()),
    );
    painter.text(
        pos2(footer.left() + 8.0, footer.center().y),
        Align2::LEFT_CENTER,
        summary,
        theme::font(11.0),
        theme::text_dim(),
    );
    (header, list, editor, footer)
}

fn thumbnail_size(ui: &mut Ui, header: Rect, selected: &mut ThumbnailSize) -> f32 {
    use super::media_grid::DEFAULT_CARD_HEIGHT;

    let sizes = [
        (ThumbnailSize::Small, en("Small")),
        (ThumbnailSize::Medium, en("Medium")),
        (ThumbnailSize::Large, en("Large")),
    ];
    ui.painter().rect_filled(header, 0.0, theme::RAISED);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(header.shrink2(vec2(6.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.label(tr("Thumbnails"));
            for (size, label) in sizes {
                if ui.selectable_label(*selected == size, tr(label)).clicked() {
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

/// (heading, left, width) of the Logging and File column sets.
const LOGGING_COLUMNS: &[(&str, f32, f32)] = &[
    (en("Description"), 210.0, 130.0),
    (en("Scene"), 350.0, 60.0),
    (en("Take"), 420.0, 45.0),
    (en("Notes"), 475.0, 145.0),
];
const FILE_COLUMNS: &[(&str, f32, f32)] = &[
    (en("Size"), 210.0, 80.0),
    (en("Availability"), 300.0, 90.0),
    (en("Proxy"), 400.0, 80.0),
    (en("Source location"), 490.0, 270.0),
];

impl MediaColumns {
    const fn layout(self) -> (f32, &'static [(&'static str, f32, f32)]) {
        match self {
            Self::Compact => (0.0, &[]),
            Self::Logging => (690.0, LOGGING_COLUMNS),
            Self::File => (840.0, FILE_COLUMNS),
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
            theme::text_dim(),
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
            if ui.selectable_label(by_label, tr("Sort by Label")).clicked() {
                self.ui.set_media_sort(if by_label { 0 } else { 3 });
                self.ui.invoke_filter_changed();
                ui.close();
            }
            ui.separator();
            for (label, choice) in [
                (en("Compact Columns"), MediaColumns::Compact),
                (en("Log Columns"), MediaColumns::Logging),
                (en("File Columns"), MediaColumns::File),
            ] {
                if ui.selectable_label(columns == choice, tr(label)).clicked() {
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
    (ident("Markers"), en("Markers"), en("Sequence markers")),
    (
        ident("Captions"),
        en("Captions"),
        en("Timed text; import and export SRT"),
    ),
    (
        ident("Text"),
        en("Text"),
        en("Every title and caption: find, edit and replace"),
    ),
    (
        ident("Effects"),
        en("Effects"),
        en("Video effects to apply to clips"),
    ),
    (
        ident("Metadata"),
        en("Metadata"),
        en("File, video and audio details of the selected media"),
    ),
    (ident("Info"), en("Info"), en("Project details")),
    (
        ident("History"),
        en("History"),
        en("Every edit, reversible"),
    ),
    (
        ident("Events"),
        en("Events"),
        en("Warnings, errors and information events"),
    ),
    (
        ident("Sequence Index"),
        en("Sequence Index"),
        en("Navigate clips in the active timeline sequence"),
    ),
    (
        ident("Prism Stock"),
        en("Prism Stock"),
        en("Find free media on Wikimedia Commons with item-level licenses"),
    ),
    (
        ident("Libraries"),
        en("Libraries"),
        en("Browse local, NAS, or synced shared asset folders"),
    ),
    (
        ident("Jobs"),
        en("Progress"),
        en("Autosave, media preparation, cache and exports"),
    ),
];

impl Studio {
    pub(super) fn project_group(&self, ui: &mut Ui, rect: Rect) {
        let project = if self.ui.get_has_project() {
            self.ui.get_project_name().to_string()
        } else {
            tr("Untitled").into_owned()
        };
        let mut tabs = vec![Tab {
            id: ident("Media"),
            label: tr_with("Project: {}", &project),
            hint: en("Media in this project"),
        }];
        tabs.extend(BROWSER_TABS.iter().map(|&(id, label, hint)| Tab {
            id,
            label: tr(label).into_owned(),
            hint,
        }));
        let current = self.ui.get_browser_tab().to_string();
        if current == "Media Browser" {
            tabs.push(Tab {
                id: ident("Media Browser"),
                label: tr("Media Browser").into_owned(),
                hint: en("Browse folders and import media"),
            });
        }
        if current == "Graphics" {
            tabs.push(Tab {
                id: ident("Graphics"),
                label: tr("Graphics").into_owned(),
                hint: en("Sequence title overlays"),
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
        // Multicam sources sit above the media.
        let band = self.multicam_rows_height();
        if band > 0.0 {
            self.multicam_rows(
                ui,
                Rect::from_min_size(inner.min, vec2(inner.width(), band)),
            );
        }
        let inner = Rect::from_min_max(pos2(inner.left(), inner.top() + band), inner.max);
        let (header, list, _, footer) = list_frame(
            ui,
            inner,
            &tr_args(
                "{} of {} items",
                &[&cards.row_count().to_string(), &count.to_string()],
            ),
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
                        tr("No matches"),
                        theme::font(12.0),
                        theme::text_dim(),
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
            1 => tr("Name  ▲"),
            2 => tr("Name  ▼"),
            3 => tr("Name  · by label"),
            _ => tr("Name"),
        };
        ui.painter().rect_filled(header, 0.0, theme::RAISED);
        ui.painter().text(
            pos2(header.left() + 30.0, header.center().y),
            Align2::LEFT_CENTER,
            heading,
            theme::font(11.0),
            theme::text_dim(),
        );
        ui.painter().text(
            pos2(header.right() - 8.0, header.center().y),
            Align2::RIGHT_CENTER,
            tr("Uses"),
            theme::font(11.0),
            theme::text_dim(),
        );
        let sort_header = ui
            .interact(header, ui.id().with("media-sort"), Sense::click())
            .on_hover_text(tr(
                "Sort by name. Right-click to sort by label or choose columns.",
            ));
        super::widgets::describe(&sort_header, egui::WidgetType::Button, "Sort media");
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
        let similar = self.runtime.insights.borrow().similar_to.clone();
        if let Some((_, name)) = similar {
            // Find Similar replaces the search until Show All.
            let width = bar.width() - 268.0;
            bar_ui.add_sized(
                [width.max(40.0), 26.0],
                egui::Label::new(
                    egui::RichText::new(tr_with("Looks like {}", &name))
                        .font(theme::font(12.0))
                        .color(theme::ACCENT_TEXT),
                )
                .truncate(),
            );
            if Action::new("Show All")
                .hint("Show all media again")
                .quiet()
                .size(76.0, 26.0)
                .show(&mut bar_ui, &self.icons)
                .clicked()
            {
                self.ui.invoke_command_invoked("media.clear_similar".into());
            }
        } else {
            field(
                &mut bar_ui,
                &self.icons,
                &mut search,
                "Search names, logs, words and looks",
                true,
                bar.width() - 184.0,
            );
        }
        if search != self.ui.get_search().as_str() {
            self.ui.set_search(search.into());
            self.ui.invoke_filter_changed();
        }
        let filter = self.ui.get_media_filter();
        let label = [en("All"), en("In sequence"), en("Unused"), en("Offline")]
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
            ProjectMediaView::List => (en("Icon View"), ProjectMediaView::Icons),
            ProjectMediaView::Icons => (en("Freeform"), ProjectMediaView::Freeform),
            ProjectMediaView::Freeform => (en("List View"), ProjectMediaView::List),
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
            .hint(tr_with(
                "Find in Timeline: cycle this source's {} uses",
                &uses.to_string(),
            ))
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
                super::widgets::describe(&header_click, egui::WidgetType::Button, "Sort media");
                column_header(ui, header, &tr("Name"), &tr("Uses"));
                paint_media_columns(
                    ui.painter(),
                    header,
                    columns,
                    headers.iter().map(|(label, _, _)| tr(label)),
                );
                self.media_columns_menu(&header_click);
                if header_click.clicked() {
                    self.ui.set_media_sort((self.ui.get_media_sort() + 1) % 3);
                    self.ui.invoke_filter_changed();
                }
                if cards.row_count() == 0 {
                    ui.label(tr("No matching media"));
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
        super::widgets::describe_row(
            &response,
            self.ui.get_selected_media_index() == card.index,
            &card.name,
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
                &tr(if card.offline { "Offline" } else { "Online" }),
                &tr(if card.proxy_assigned {
                    "Assigned"
                } else {
                    "None"
                }),
                card.source_path.as_str(),
            ],
        };
        paint_media_columns(&painter, rect, columns, detail);
        let uses = if card.offline {
            tr("Offline").into_owned()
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
                theme::text_dim()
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
            theme::text_dim(),
        );
        wrap(
            &mut ui,
            &tr_with("Workspace: {}", &self.ui.get_workspace_status()),
            11.0,
            theme::text_dim(),
        );
        wrap(&mut ui, &tr("Location"), 11.0, theme::TEXT);
        wrap(
            &mut ui,
            &self.ui.get_project_path(),
            11.0,
            theme::text_dim(),
        );
        if self.ui.get_selected_clip_index() >= 0 {
            ui.add_space(8.0);
            wrap(&mut ui, &tr("Selected clip"), 12.0, theme::TEXT_STRONG);
            for line in [
                tr_with("Name: {}", &self.ui.get_inspector_name()),
                tr_with("Track: {}", &self.ui.get_inspector_track()),
                tr_with("Timeline start: {}", &self.ui.get_clip_start()),
                tr_with("Source in: {}", &self.ui.get_clip_source_in()),
                tr_with("Duration: {}", &self.ui.get_clip_duration()),
                tr_with("Speed: {}", &self.ui.get_clip_speed()),
                tr_with("Source: {}", &self.ui.get_inspector_path()),
            ] {
                wrap(&mut ui, &line, 11.0, theme::text_dim());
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
            Stroke::new(1.0, theme::divider()),
        );
        ui.painter().text(
            pos2(footer.left() + 8.0, footer.center().y),
            Align2::LEFT_CENTER,
            tr("Up to 50 edits this session"),
            theme::font(11.0),
            theme::text_dim(),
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
                    super::widgets::describe_row(&response, item.applied, &item.label);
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
                        theme::text_faint()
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
            Stroke::new(1.0, theme::divider()),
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
                        theme::text_dim()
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
            &tr_args("{} clips · {}", &[&clips.len().to_string(), &sequence.name]),
            0.0,
        );
        column_header(ui, header, &tr("Clip"), &tr("Track"));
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
                        .map_or_else(
                            || tr("Offline media"),
                            |media| {
                                std::borrow::Cow::Borrowed(
                                    media
                                        .source_path
                                        .rsplit('/')
                                        .next()
                                        .unwrap_or(&media.source_path),
                                )
                            },
                        );
                    super::widgets::describe_row(&response, selected, &media_name);
                    text_elided(
                        ui.painter(),
                        rect.left() + 8.0,
                        rect.center().y,
                        &media_name,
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
                        theme::text_dim(),
                    );
                    if response.clicked() {
                        self.ui
                            .invoke_command_invoked(format!("timeline.select_clip.{index}").into());
                    }
                }
            });
    }
}
