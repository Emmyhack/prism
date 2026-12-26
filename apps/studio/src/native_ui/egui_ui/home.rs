//! Home: a welcome, start tiles for New project, Open project and Import
//! footage, the open project with Continue editing, autosave recovery, and
//! the recent projects as a filterable list, centred in one column.

use super::widgets::{Action, empty_state, field, text_elided};
use super::{Studio, theme};
use crate::i18n::en;
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Widest the column grows.
const MAX_WIDTH: f32 = 960.0;
/// Height of a start tile.
const TILE: f32 = 76.0;
/// Height of a recent project row.
const ROW: f32 = 54.0;
/// Corner radius of cards.
const RADIUS: u8 = 6;
const RECOVERY_FILL: Color32 = Color32::from_rgb(0x2e, 0x29, 0x22);
const RECOVERY_BORDER: Color32 = Color32::from_rgb(0x5e, 0x4c, 0x35);

/// One start tile: label, description, shortcut, icon and command.
struct Tile {
    title: &'static str,
    detail: &'static str,
    shortcut: &'static str,
    icon: &'static str,
    command: &'static str,
}

const TILES: [Tile; 3] = [
    Tile {
        title: en("New project"),
        detail: en("Start from an empty timeline"),
        shortcut: "",
        icon: "new-project",
        command: "project.new",
    },
    Tile {
        title: en("Open project"),
        detail: en("Open a .prism file"),
        shortcut: "⌘ O",
        icon: "folder-open",
        command: "project.open",
    },
    Tile {
        title: en("Import footage"),
        detail: en("Bring in clips to start editing"),
        shortcut: "⌘ I",
        icon: "import",
        command: "project.import_media",
    },
];

impl Studio {
    pub(super) fn home(&self, ui: &mut Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, theme::PANEL);
        let width = (rect.width() - 64.0).clamp(0.0, MAX_WIDTH);
        let left = rect.center().x - width / 2.0;
        let main = Rect::from_min_max(
            pos2(left, rect.top() + 40.0),
            pos2(left + width, rect.bottom() - 24.0),
        );
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(main));
        self.home_main(&mut content, width);
    }

    fn home_main(&self, ui: &mut Ui, width: f32) {
        ui.spacing_mut().item_spacing.y = 0.0;
        self.welcome(ui, width);
        ui.add_space(24.0);
        self.start_tiles(ui, width);
        ui.add_space(28.0);
        if self.ui.get_has_project() {
            self.continue_card(ui, width);
            ui.add_space(12.0);
        }
        if self.ui.get_recovery_count() > 0 {
            self.recovery_card(ui, width);
            ui.add_space(12.0);
        }
        ui.add_space(16.0);
        self.recent_bar(ui, width);
        ui.add_space(10.0);
        self.recent_list(ui, width);
    }

    /// The Prism mark, a greeting and one line on what Home is for.
    fn welcome(&self, ui: &mut Ui, width: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 52.0), Sense::hover());
        let painter = ui.painter();
        if let Some(mark) = self.icons.get(ui.ctx(), "prism", 40.0) {
            painter.image(
                mark.id(),
                Rect::from_min_size(rect.min + vec2(0.0, 6.0), vec2(40.0, 40.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let returning = self.ui.get_has_project() || self.ui.get_recent_projects().row_count() > 0;
        painter.text(
            pos2(rect.left() + 56.0, rect.top() + 16.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr(if returning {
                "Welcome back"
            } else {
                "Welcome to Prism"
            }),
            theme::bold(24.0),
            theme::TEXT_STRONG,
        );
        painter.text(
            pos2(rect.left() + 56.0, rect.top() + 42.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr(if returning {
                "Pick up where you left off, or start something new."
            } else {
                "Start a project, open one, or bring in footage to begin."
            }),
            theme::font(13.0),
            theme::text_dim(),
        );
    }

    /// New project, Open project and Import footage side by side.
    fn start_tiles(&self, ui: &mut Ui, width: f32) {
        let gap = 12.0;
        let (row, _) = ui.allocate_exact_size(vec2(width, TILE), Sense::hover());
        let tile_width = (width - gap * 2.0) / 3.0;
        for (index, tile) in TILES.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let rect = Rect::from_min_size(
                pos2(row.left() + (tile_width + gap) * index as f32, row.top()),
                vec2(tile_width, TILE),
            );
            let response = ui
                .interact(rect, ui.id().with(("home-tile", index)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    crate::i18n::tr(tile.title),
                )
            });
            self.draw_tile(ui, rect, tile, index == 0, response.hovered());
            if response.clicked() {
                self.ui.invoke_command_invoked(tile.command.into());
            }
        }
    }

    fn draw_tile(&self, ui: &Ui, rect: Rect, tile: &Tile, primary: bool, hovered: bool) {
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            RADIUS,
            if hovered { theme::HOVER } else { theme::RAISED },
        );
        painter.rect_stroke(
            rect,
            RADIUS,
            Stroke::new(
                1.0,
                if hovered {
                    theme::ACCENT
                } else {
                    theme::divider()
                },
            ),
            StrokeKind::Inside,
        );
        let badge =
            Rect::from_center_size(pos2(rect.left() + 34.0, rect.center().y), vec2(36.0, 36.0));
        painter.rect_filled(
            badge,
            8,
            if primary {
                theme::ACCENT
            } else {
                theme::SELECTED
            },
        );
        if let Some(icon) = self.icons.get(ui.ctx(), tile.icon, 18.0) {
            painter.image(
                icon.id(),
                Rect::from_center_size(badge.center(), vec2(18.0, 18.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                if primary {
                    theme::ON_ACCENT
                } else {
                    theme::ACCENT_TEXT
                },
            );
        }
        let text_left = badge.right() + 14.0;
        let text_width = rect.right() - text_left - 16.0;
        text_elided(
            painter,
            text_left,
            rect.center().y - 9.0,
            &crate::i18n::tr(tile.title),
            theme::bold(14.0),
            theme::TEXT_STRONG,
            text_width - 36.0,
        );
        text_elided(
            painter,
            text_left,
            rect.center().y + 11.0,
            &crate::i18n::tr(tile.detail),
            theme::font(12.0),
            theme::text_dim(),
            text_width,
        );
        if !tile.shortcut.is_empty() {
            painter.text(
                pos2(rect.right() - 14.0, rect.center().y - 9.0),
                Align2::RIGHT_CENTER,
                tile.shortcut,
                theme::font(11.0),
                theme::text_faint(),
            );
        }
    }

    /// The open project with its contents and Continue editing.
    fn continue_card(&self, ui: &mut Ui, width: f32) {
        let (card, _) = ui.allocate_exact_size(vec2(width, 116.0), Sense::hover());
        let painter = ui.painter().clone();
        painter.rect_filled(card, RADIUS, theme::RAISED);
        painter.rect_stroke(
            card,
            RADIUS,
            Stroke::new(1.0, theme::divider()),
            StrokeKind::Inside,
        );
        painter.rect_filled(
            Rect::from_min_size(card.min, vec2(3.0, card.height())),
            CornerRadius {
                nw: RADIUS,
                sw: RADIUS,
                ne: 0,
                se: 0,
            },
            theme::ACCENT,
        );
        let left = card.left() + 22.0;
        let text_width = card.width() - 230.0;
        painter.text(
            pos2(left, card.top() + 20.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("CURRENT PROJECT"),
            theme::bold(10.0),
            theme::ACCENT_TEXT,
        );
        text_elided(
            &painter,
            left,
            card.top() + 43.0,
            &self.ui.get_project_name(),
            theme::bold(18.0),
            theme::TEXT_STRONG,
            text_width,
        );
        text_elided(
            &painter,
            left,
            card.top() + 66.0,
            &self.ui.get_project_path(),
            theme::font(11.0),
            theme::text_dim(),
            text_width,
        );
        let summary = self.ui.get_project_summary().to_string();
        let mut x = left;
        for part in summary.split(" · ").filter(|part| !part.is_empty()) {
            x += chip(&painter, pos2(x, card.top() + 84.0), part) + 6.0;
        }
        let action = Action::new("Continue editing")
            .icon("arrow-right")
            .trailing()
            .primary();
        // As wide as the label needs, so a longer translation still fits.
        let width = action.natural_size(ui).x.max(162.0);
        let button = Rect::from_min_size(
            pos2(card.right() - 20.0 - width, card.center().y - 17.0),
            vec2(width, 34.0),
        );
        if action.show_at(ui, &self.icons, button).clicked() {
            self.ui.set_active_workspace("EDIT".into());
        }
    }

    /// The newest autosave, with Recover as….
    fn recovery_card(&self, ui: &mut Ui, width: f32) {
        let (card, _) = ui.allocate_exact_size(vec2(width, 60.0), Sense::hover());
        let painter = ui.painter().clone();
        painter.rect_filled(card, RADIUS, RECOVERY_FILL);
        painter.rect_stroke(
            card,
            RADIUS,
            Stroke::new(1.0, RECOVERY_BORDER),
            StrokeKind::Inside,
        );
        painter.circle_filled(
            pos2(card.left() + 22.0, card.top() + 21.0),
            4.0,
            theme::WARNING,
        );
        painter.text(
            pos2(card.left() + 36.0, card.top() + 21.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr_with(
                "Unsaved work can be recovered · revision {}",
                self.ui.get_recovery_revision().as_ref(),
            ),
            theme::font(12.5),
            theme::WARNING,
        );
        text_elided(
            &painter,
            card.left() + 36.0,
            card.top() + 41.0,
            &self.ui.get_recovery_path(),
            theme::font(11.0),
            Color32::from_rgb(0xa8, 0x9b, 0x88),
            card.width() - 200.0,
        );
        let button = Rect::from_min_size(
            pos2(card.right() - 150.0, card.center().y - 15.0),
            vec2(134.0, 30.0),
        );
        if Action::new("Recover as…")
            .show_at(ui, &self.icons, button)
            .clicked()
        {
            self.ui
                .invoke_command_invoked("recovery.recover_latest".into());
        }
    }

    /// "Recent projects", how many, and the filter field.
    fn recent_bar(&self, ui: &mut Ui, width: f32) {
        let count = self.ui.get_recent_projects().row_count();
        ui.allocate_ui_with_layout(
            vec2(width, 32.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::tr("Recent projects"))
                        .font(theme::bold(16.0))
                        .color(theme::TEXT_STRONG),
                );
                if count > 0 {
                    let label = count.to_string();
                    let (pill, _) = ui.allocate_exact_size(
                        vec2(text_width(ui.painter(), &label) + 16.0, 20.0),
                        Sense::hover(),
                    );
                    chip(ui.painter(), pill.left_top(), &label);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut filter = self.ui.get_home_filter().to_string();
                    field(
                        ui,
                        &self.icons,
                        &mut filter,
                        &crate::i18n::tr("Filter recent projects"),
                        true,
                        240.0,
                    );
                    if filter != self.ui.get_home_filter().as_str() {
                        self.ui.set_home_filter(filter.into());
                    }
                });
            },
        );
    }

    /// The recent projects matching the filter, one row each.
    fn recent_list(&self, ui: &mut Ui, width: f32) {
        let recent = self.ui.get_recent_projects();
        let filter = self.ui.get_home_filter();
        let shown: Vec<_> = recent
            .iter()
            .enumerate()
            .filter(|(_, project)| {
                filter.is_empty()
                    || self
                        .ui
                        .invoke_media_matches(project.name.clone(), filter.clone())
                    || self
                        .ui
                        .invoke_media_matches(project.path.clone(), filter.clone())
            })
            .collect();
        let Some(last) = shown.len().checked_sub(1) else {
            let (rect, _) = ui.allocate_exact_size(vec2(width, 120.0), Sense::hover());
            ui.painter().rect_filled(rect, RADIUS, theme::SUNKEN);
            let (heading, detail) = if recent.row_count() == 0 {
                (
                    en("No recent projects"),
                    en("Projects you create, open or save appear here."),
                )
            } else {
                (
                    en("No matches"),
                    en("No recent project matches the filter."),
                )
            };
            empty_state(
                ui,
                rect,
                &crate::i18n::tr(heading),
                &crate::i18n::tr(detail),
            );
            return;
        };
        let open_path = self
            .ui
            .get_has_project()
            .then(|| self.ui.get_project_path().to_string());
        egui::ScrollArea::vertical()
            .id_salt("home-1")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (position, (index, project)) in shown.iter().enumerate() {
                    let current = open_path.as_deref() == Some(project.path.as_str());
                    let corners = (position == 0, position == last);
                    self.recent_row(ui, width, (*index, project), current, corners);
                }
            });
    }

    /// One recent project; clicking it opens it unless the file is missing.
    fn recent_row(
        &self,
        ui: &mut Ui,
        width: f32,
        (index, project): (usize, &super::super::RecentProjectItem),
        current: bool,
        (first, last): (bool, bool),
    ) {
        let sense = if project.missing {
            Sense::hover()
        } else {
            Sense::click()
        };
        let (row, response) = ui.allocate_exact_size(vec2(width, ROW), sense);
        let response = response.on_hover_cursor(if project.missing {
            egui::CursorIcon::Default
        } else {
            egui::CursorIcon::PointingHand
        });
        let hovered = response.hovered() && !project.missing;
        let painter = ui.painter();
        let round = |edge: bool| if edge { RADIUS } else { 0 };
        painter.rect_filled(
            row,
            CornerRadius {
                nw: round(first),
                ne: round(first),
                sw: round(last),
                se: round(last),
            },
            if hovered { theme::HOVER } else { theme::RAISED },
        );
        if !last {
            painter.hline(
                (row.left() + 60.0)..=row.right(),
                row.bottom() - 0.5,
                Stroke::new(1.0, theme::divider()),
            );
        }
        self.recent_row_text(ui, row, project);
        self.recent_row_status(ui, row, project, current, hovered);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                !project.missing,
                crate::i18n::tr_with("Open {}", &project.name),
            )
        });
        if response.clicked() {
            self.ui
                .invoke_open_recent(i32::try_from(index).unwrap_or(-1));
        }
    }

    /// A recent row's file badge, name and location.
    fn recent_row_text(&self, ui: &Ui, row: Rect, project: &super::super::RecentProjectItem) {
        let painter = ui.painter();
        let badge =
            Rect::from_center_size(pos2(row.left() + 30.0, row.center().y), vec2(32.0, 32.0));
        painter.rect_filled(badge, 6, theme::SUNKEN);
        if let Some(icon) = self.icons.get(ui.ctx(), "file", 16.0) {
            painter.image(
                icon.id(),
                Rect::from_center_size(badge.center(), vec2(16.0, 16.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                if project.missing {
                    theme::text_faint()
                } else {
                    theme::ACCENT_TEXT
                },
            );
        }
        let width = row.width() - 60.0 - 220.0;
        text_elided(
            painter,
            row.left() + 60.0,
            row.center().y - 9.0,
            &project.name,
            theme::font(13.0),
            if project.missing {
                theme::text_faint()
            } else {
                theme::TEXT_STRONG
            },
            width,
        );
        text_elided(
            painter,
            row.left() + 60.0,
            row.center().y + 10.0,
            &project.path,
            theme::font(11.0),
            theme::text_faint(),
            width,
        );
    }

    /// A recent row's right side: Missing, or Open now, when it was last
    /// saved and an arrow on hover.
    fn recent_row_status(
        &self,
        ui: &Ui,
        row: Rect,
        project: &super::super::RecentProjectItem,
        current: bool,
        hovered: bool,
    ) {
        let painter = ui.painter();
        let y = row.center().y;
        if project.missing {
            pill(
                painter,
                row.right() - 16.0,
                y,
                &crate::i18n::tr("Missing"),
                RECOVERY_FILL,
                theme::WARNING,
            );
            return;
        }
        if hovered && let Some(icon) = self.icons.get(ui.ctx(), "arrow-right", 14.0) {
            painter.image(
                icon.id(),
                Rect::from_center_size(pos2(row.right() - 22.0, y), vec2(14.0, 14.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                theme::ACCENT_TEXT,
            );
        }
        let mut right = row.right() - 40.0;
        if !project.modified.is_empty() {
            painter.text(
                pos2(right, y),
                Align2::RIGHT_CENTER,
                project.modified.as_str(),
                theme::font(11.0),
                theme::text_dim(),
            );
            right -= text_width(painter, &project.modified) + 12.0;
        }
        if current {
            pill(
                painter,
                right,
                y,
                &crate::i18n::tr("Open now"),
                theme::SELECTED,
                theme::ACCENT_TEXT,
            );
        }
    }
}

/// Width of `text` in the 11-point font.
fn text_width(painter: &egui::Painter, text: &str) -> f32 {
    painter
        .layout_no_wrap(text.to_owned(), theme::font(11.0), theme::TEXT)
        .size()
        .x
}

/// A rounded label ending at `right`, centred on `y`.
fn pill(painter: &egui::Painter, right: f32, y: f32, text: &str, fill: Color32, colour: Color32) {
    let width = text_width(painter, text) + 16.0;
    let rect = Rect::from_min_size(pos2(right - width, y - 10.0), vec2(width, 20.0));
    painter.rect_filled(rect, 10, fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::font(11.0),
        colour,
    );
}

/// A small rounded label with its top left at `at`; returns its width.
fn chip(painter: &egui::Painter, at: egui::Pos2, text: &str) -> f32 {
    let width = text_width(painter, text) + 16.0;
    let rect = Rect::from_min_size(at, vec2(width, 20.0));
    painter.rect_filled(rect, 10, theme::SUNKEN);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::font(11.0),
        theme::text_dim(),
    );
    width
}
