//! The 40-point header across every screen: the Prism mark, Home, the
//! Import / Edit / Export modes, the project name, and Commands, Workspaces
//! and Progress at the right.

use super::widgets::Action;
use super::{Studio, theme};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// Height of the header.
pub(super) const HEIGHT: f32 = 40.0;

impl Studio {
    pub(super) fn header(&self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, theme::HEADER);
        painter.hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, theme::GUTTER),
        );
        let at =
            |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h));
        if let Some(mark) = self.icons.get(ui.ctx(), "prism", 20.0) {
            painter.image(
                mark.id(),
                at(12.0, 10.0, 20.0, 20.0),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        let workspace = self.ui.get_active_workspace();
        if Action::new("Home")
            .icon_only("home")
            .quiet()
            .active(workspace.as_str() == "HOME")
            .show_at(ui, &self.icons, at(42.0, 6.0, 28.0, 28.0))
            .clicked()
        {
            self.ui.set_active_workspace("HOME".into());
        }
        self.mode_tabs(ui, &painter, rect);
        if self.ui.get_has_project() {
            let name = at(290.0, 0.0, (rect.width() - 580.0).max(0.0), HEIGHT);
            let galley = painter.layout(
                self.ui.get_project_name().to_string(),
                theme::font(12.0),
                theme::TEXT_DIM,
                name.width(),
            );
            painter.galley(
                pos2(
                    name.center().x - galley.size().x / 2.0,
                    name.center().y - galley.size().y / 2.0,
                ),
                galley,
                theme::TEXT_DIM,
            );
        }
        self.header_tools(ui, rect);
    }

    /// The Import, Edit, Colour and Export tabs, underlined when current.
    fn mode_tabs(&self, ui: &mut Ui, painter: &egui::Painter, rect: Rect) {
        let at =
            |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h));
        let workspace = self.ui.get_active_workspace();
        // Each tab is as wide as its label in bold, so a longer translation
        // is not cut off.
        let mut x = 80.0;
        for (id, label) in [
            ("IMPORT", "Import"),
            ("EDIT", "Edit"),
            ("COLOUR", "Colour"),
            ("EXPORT", "Export"),
        ] {
            let label = crate::i18n::tr(label);
            let label = label.as_ref();
            let text = ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(label.to_owned(), theme::bold(13.0), egui::Color32::WHITE)
                    .size()
                    .x
            });
            let width = (text + 16.0).max(60.0);
            let tab = at(x, 0.0, width, HEIGHT);
            x += width + 4.0;
            let response = ui.allocate_rect(tab, Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    workspace.as_str() == id,
                    label,
                )
            });
            let current = workspace.as_str() == id;
            let colour = if current {
                theme::TEXT_STRONG
            } else if response.hovered() {
                theme::TEXT
            } else {
                theme::TEXT_DIM
            };
            let font = if current {
                theme::bold(13.0)
            } else {
                theme::font(13.0)
            };
            painter.text(tab.center(), Align2::CENTER_CENTER, label, font, colour);
            if current {
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(tab.left() + 10.0, tab.bottom() - 3.0),
                        vec2(tab.width() - 20.0, 2.0),
                    ),
                    0.0,
                    theme::TEXT_STRONG,
                );
            }
            if response.has_focus() {
                painter.rect_stroke(
                    tab.shrink(4.0),
                    3.0,
                    Stroke::new(2.0, theme::ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            if response.clicked() {
                self.ui.set_active_workspace(id.into());
            }
        }
    }

    /// Commands, Workspaces and Progress at the right.
    fn header_tools(&self, ui: &mut Ui, rect: Rect) {
        let at =
            |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h));
        let right = rect.width();
        if Action::new("Commands")
            .icon_only("search")
            .hint("Find an action · Ctrl / Cmd Shift P")
            .quiet()
            .show_at(ui, &self.icons, at(right - 104.0, 6.0, 28.0, 28.0))
            .clicked()
        {
            self.open_palette();
        }
        let workspaces = Action::new("Workspaces")
            .icon_only("workspaces")
            .hint(format!(
                "{} · {}",
                crate::i18n::tr("Workspaces"),
                crate::i18n::tr(&self.ui.get_workspace_name())
            ))
            .quiet()
            .show_at(ui, &self.icons, at(right - 70.0, 6.0, 28.0, 28.0));
        egui::Popup::menu(&workspaces).show(|ui| {
            ui.set_min_width(160.0);
            let current = self.ui.get_workspace_name();
            for preset in crate::native_ui::workspaces::PRESETS {
                if ui
                    .selectable_label(
                        current.as_str() == preset.name,
                        crate::i18n::tr(preset.name),
                    )
                    .clicked()
                {
                    self.ui
                        .invoke_command_invoked(format!("workspace.{}", preset.id).into());
                    ui.close();
                }
            }
            let saved = self.ui.get_custom_workspaces();
            if saved.row_count() > 0 {
                ui.separator();
            }
            for (index, name) in saved.iter().enumerate() {
                if ui
                    .selectable_label(current.as_str() == name.as_str(), name.as_str())
                    .clicked()
                {
                    self.ui
                        .invoke_command_invoked(format!("workspace.saved.{index}").into());
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Save as New Workspace…").clicked() {
                self.ui
                    .invoke_command_invoked("workspace.save_dialog".into());
                ui.close();
            }
            for (label, command) in [
                ("Import Workspace…", "workspace.import"),
                ("Export Current Workspace…", "workspace.export"),
            ] {
                if ui.button(label).clicked() {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
            if ui
                .add_enabled(self.ui.get_has_project(), egui::Button::new("Save Layout"))
                .clicked()
            {
                self.ui.invoke_command_invoked("view.save_layout".into());
                ui.close();
            }
            if ui.button("Reset Layout").clicked() {
                self.ui.invoke_command_invoked("view.reset".into());
                ui.close();
            }
        });
        if Action::new("Progress")
            .icon_only("progress")
            .hint("Progress: autosave, media preparation and exports")
            .quiet()
            .active(self.ui.get_export_can_cancel() || self.ui.get_proxy_generating())
            .show_at(ui, &self.icons, at(right - 36.0, 6.0, 28.0, 28.0))
            .clicked()
        {
            self.show_browser("Jobs");
        }
    }
}
