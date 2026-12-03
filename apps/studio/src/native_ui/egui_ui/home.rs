//! Home: New and Open on the left; on the right a welcome, Continue for the
//! open project, autosave recovery, and the recent projects as a filterable
//! table. Laid out as in the Slint Home screen.

use super::widgets::{Action, empty_state, field, text_elided};
use super::{Studio, theme};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Width of the left column.
const SIDEBAR: f32 = 220.0;
const ROW: f32 = 36.0;

impl Studio {
    pub(super) fn home(&self, ui: &mut Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, theme::PANEL);
        let sidebar = Rect::from_min_size(rect.min, vec2(SIDEBAR, rect.height()));
        self.home_sidebar(ui, sidebar);
        let main = Rect::from_min_max(
            pos2(rect.left() + SIDEBAR + 36.0, rect.top() + 28.0),
            pos2(rect.right() - 36.0, rect.bottom() - 20.0),
        );
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(main));
        self.home_main(&mut content);
    }

    fn home_sidebar(&self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, theme::HEADER);
        let width = rect.width() - 32.0;
        let row = |y: f32, height: f32| {
            Rect::from_min_size(
                pos2(rect.left() + 16.0, rect.top() + y),
                vec2(width, height),
            )
        };
        if Action::new("New project")
            .icon("new-project")
            .primary()
            .show_at(ui, &self.icons, row(16.0, 32.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("project.new".into());
        }
        if Action::new("Open project")
            .icon("folder-open")
            .show_at(ui, &self.icons, row(58.0, 32.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("project.open".into());
        }
        let home = row(124.0, 32.0);
        painter.rect_filled(home, 4.0, theme::RAISED);
        if let Some(icon) = self.icons.get(ui.ctx(), "home", 16.0) {
            painter.image(
                icon.id(),
                Rect::from_min_size(home.min + vec2(10.0, 8.0), vec2(16.0, 16.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                theme::TEXT_STRONG,
            );
        }
        painter.text(
            pos2(home.left() + 34.0, home.center().y),
            Align2::LEFT_CENTER,
            "Home",
            theme::font(13.0),
            theme::TEXT_STRONG,
        );
        painter.text(
            pos2(rect.left() + 16.0, rect.bottom() - 16.0),
            Align2::LEFT_BOTTOM,
            "Prism Studio",
            theme::font(11.0),
            theme::TEXT_FAINT,
        );
    }

    fn home_main(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 14.0;
        let width = ui.max_rect().width();
        let (title, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
        ui.painter().text(
            title.left_center(),
            Align2::LEFT_CENTER,
            "Welcome to Prism",
            theme::bold(24.0),
            theme::TEXT_STRONG,
        );
        if self.ui.get_has_project() {
            self.continue_card(ui, width);
        }
        if self.ui.get_recovery_count() > 0 {
            self.recovery_card(ui, width);
        }
        self.recent_bar(ui, width);
        self.recent_table(ui, width);
    }

    /// The open project, with Continue.
    fn continue_card(&self, ui: &mut Ui, width: f32) {
        let card = Self::card(ui, width, theme::RAISED, None);
        text_elided(
            ui.painter(),
            card.left() + 16.0,
            card.top() + 17.0,
            &self.ui.get_project_name(),
            theme::font(13.0),
            theme::TEXT_STRONG,
            card.width() - 150.0,
        );
        text_elided(
            ui.painter(),
            card.left() + 16.0,
            card.top() + 36.0,
            &self.ui.get_project_path(),
            theme::font(11.0),
            theme::TEXT_DIM,
            card.width() - 150.0,
        );
        let button = Rect::from_min_size(
            pos2(card.right() - 122.0, card.top() + 13.0),
            vec2(108.0, 28.0),
        );
        if Action::new("Continue")
            .icon("arrow-right")
            .trailing()
            .show_at(ui, &self.icons, button)
            .clicked()
        {
            self.ui.set_active_workspace("EDIT".into());
        }
    }

    /// The newest autosave, with Recover as….
    fn recovery_card(&self, ui: &mut Ui, width: f32) {
        let card = Self::card(
            ui,
            width,
            Color32::from_rgb(0x30, 0x2a, 0x22),
            Some(Color32::from_rgb(0x66, 0x52, 0x38)),
        );
        ui.painter().text(
            pos2(card.left() + 16.0, card.top() + 17.0),
            Align2::LEFT_CENTER,
            format!(
                "Recovery available · revision {}",
                self.ui.get_recovery_revision()
            ),
            theme::font(12.0),
            theme::WARNING,
        );
        text_elided(
            ui.painter(),
            card.left() + 16.0,
            card.top() + 36.0,
            &self.ui.get_recovery_path(),
            theme::font(11.0),
            Color32::from_rgb(0xa8, 0x9b, 0x88),
            card.width() - 180.0,
        );
        let button = Rect::from_min_size(
            pos2(card.right() - 152.0, card.top() + 13.0),
            vec2(138.0, 28.0),
        );
        if Action::new("Recover as…")
            .show_at(ui, &self.icons, button)
            .clicked()
        {
            self.ui
                .invoke_command_invoked("recovery.recover_latest".into());
        }
    }

    /// "Recent" and the filter field.
    fn recent_bar(&self, ui: &mut Ui, width: f32) {
        ui.allocate_ui_with_layout(
            vec2(width, 32.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new("Recent")
                        .font(theme::bold(16.0))
                        .color(theme::TEXT_STRONG),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut filter = self.ui.get_home_filter().to_string();
                    field(
                        ui,
                        &self.icons,
                        &mut filter,
                        "Filter recent files",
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

    /// The recent projects: column heads, then one row each.
    fn recent_table(&self, ui: &mut Ui, width: f32) {
        let recent = self.ui.get_recent_projects();
        let location = (width * 0.35).max(220.0);
        let (head, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(head, 2.0, theme::RAISED);
        painter.text(
            pos2(head.left() + 12.0, head.center().y),
            Align2::LEFT_CENTER,
            "Name",
            theme::font(11.0),
            theme::TEXT_DIM,
        );
        painter.text(
            pos2(head.left() + location, head.center().y),
            Align2::LEFT_CENTER,
            "Location",
            theme::font(11.0),
            theme::TEXT_DIM,
        );
        painter.text(
            pos2(head.right() - 12.0, head.center().y),
            Align2::RIGHT_CENTER,
            format!("{} of 10", recent.row_count()),
            theme::font(11.0),
            theme::TEXT_FAINT,
        );
        if recent.row_count() == 0 {
            let rest = Rect::from_min_max(ui.cursor().min, ui.max_rect().max);
            empty_state(
                ui,
                rest,
                "No recent projects",
                "Projects you create, open or save appear here.",
            );
            return;
        }
        let filter = self.ui.get_home_filter();
        egui::ScrollArea::vertical()
            .id_salt("home-1")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (index, project) in recent.iter().enumerate() {
                    let shown = filter.is_empty()
                        || self
                            .ui
                            .invoke_media_matches(project.name.clone(), filter.clone())
                        || self
                            .ui
                            .invoke_media_matches(project.path.clone(), filter.clone());
                    if !shown {
                        continue;
                    }
                    self.recent_row(ui, width, location, index, &project);
                }
            });
    }

    /// One recent project; clicking it opens it unless the file is missing.
    fn recent_row(
        &self,
        ui: &mut Ui,
        width: f32,
        location: f32,
        index: usize,
        project: &super::super::RecentProjectItem,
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
        let painter = ui.painter();
        if response.hovered() && !project.missing {
            painter.rect_filled(row, 2.0, theme::HOVER);
        }
        painter.hline(
            row.x_range(),
            row.bottom() - 0.5,
            Stroke::new(1.0, theme::DIVIDER),
        );
        if let Some(icon) = self.icons.get(ui.ctx(), "file", 16.0) {
            painter.image(
                icon.id(),
                Rect::from_min_size(row.min + vec2(12.0, 10.0), vec2(16.0, 16.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                if project.missing {
                    theme::TEXT_FAINT
                } else {
                    theme::ACCENT_TEXT
                },
            );
        }
        text_elided(
            painter,
            row.left() + 36.0,
            row.center().y,
            &project.name,
            theme::font(12.0),
            if project.missing {
                theme::TEXT_FAINT
            } else {
                theme::TEXT_STRONG
            },
            location - 48.0,
        );
        text_elided(
            painter,
            row.left() + location,
            row.center().y,
            &project.path,
            theme::font(11.0),
            theme::TEXT_DIM,
            width - location - 96.0,
        );
        if project.missing {
            painter.text(
                pos2(row.right() - 12.0, row.center().y),
                Align2::RIGHT_CENTER,
                "Missing",
                theme::font(11.0),
                theme::WARNING,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                !project.missing,
                format!("Open {}", project.name),
            )
        });
        if response.clicked() {
            self.ui
                .invoke_open_recent(i32::try_from(index).unwrap_or(-1));
        }
    }

    /// A 54-point card across `width`, returning its rectangle.
    fn card(ui: &mut Ui, width: f32, fill: Color32, border: Option<Color32>) -> Rect {
        let (card, _) = ui.allocate_exact_size(vec2(width, 54.0), Sense::hover());
        ui.painter().rect_filled(card, 4.0, fill);
        if let Some(border) = border {
            ui.painter()
                .rect_stroke(card, 4.0, Stroke::new(1.0, border), StrokeKind::Inside);
        }
        card
    }
}
