//! The Shots panel (`docs/QUESTIONS.md`, "Shots panel (#729)"): a card per
//! shot of the active sequence with its graded frame; a click goes to the
//! shot, and the right-click menu holds it as the reference or copies and
//! pastes its grade.

use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{tr, tr_with};
use crate::native_ui::shots::Shot;
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// A card's picture size, 16:9.
const PICTURE: egui::Vec2 = egui::Vec2::new(160.0, 90.0);

impl Studio {
    pub(super) fn shots_panel(&self, ui: &mut Ui, body: Rect) {
        let shots = self.runtime.current_shots();
        if self.runtime.poll_shot_pictures(&shots) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        let header = Rect::from_min_max(body.min, pos2(body.right(), body.top() + 34.0));
        let mut top = ui.new_child(egui::UiBuilder::new().max_rect(header.shrink2(vec2(8.0, 5.0))));
        top.horizontal(|ui| {
            ui.label(
                egui::RichText::new(tr_with("{} shots", &shots.len().to_string()))
                    .color(theme::text_dim()),
            );
            if self.runtime.shot_pictures.borrow().busy() {
                ui.label(egui::RichText::new(tr("Rendering…")).color(theme::text_faint()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Action::new("Refresh")
                    .quiet()
                    .height(24.0)
                    .hint("Render every shot's picture again")
                    .show(ui, &self.icons)
                    .clicked()
                {
                    self.ui.invoke_command_invoked("shots.refresh".into());
                }
            });
        });
        let list = Rect::from_min_max(pos2(body.left(), header.bottom()), body.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink2(vec2(8.0, 4.0))));
        if shots.is_empty() {
            child.label(
                egui::RichText::new(tr("No shots: put video clips in the sequence."))
                    .color(theme::text_faint()),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("shots")
            .auto_shrink(false)
            .show(&mut child, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    for shot in &shots {
                        self.shot_card(ui, shot);
                    }
                });
            });
    }

    /// One shot: its picture, name, timecode and whether it is graded.
    fn shot_card(&self, ui: &mut Ui, shot: &Shot) {
        let (rect, response) =
            ui.allocate_exact_size(vec2(PICTURE.x, PICTURE.y + 34.0), Sense::click());
        super::widgets::describe_as(&response, egui::WidgetType::Button, &shot.name);
        #[cfg(test)]
        {
            self.probe.borrow_mut().shot_cards.push((shot.index, rect));
        }
        let picture = Rect::from_min_size(rect.min, PICTURE);
        let painter = ui.painter();
        painter.rect_filled(picture, 3.0, theme::WELL);
        let pictures = self.runtime.shot_pictures.borrow();
        let drawn = pictures
            .picture(&shot.key)
            .is_some_and(|image| self.textures.contain(ui, &image, picture));
        if !drawn {
            let note = if pictures.failure(&shot.key).is_some() {
                tr("Could not render")
            } else {
                tr("Rendering…")
            };
            painter.text(
                picture.center(),
                Align2::CENTER_CENTER,
                note,
                theme::font(10.0),
                theme::text_faint(),
            );
        }
        drop(pictures);
        let selected = self.ui.get_selected_clip_index() == shot.index;
        let outline = if selected {
            Stroke::new(2.0, theme::ACCENT)
        } else if response.hovered() {
            Stroke::new(1.0, theme::text_dim())
        } else {
            Stroke::new(1.0, theme::border())
        };
        painter.rect_stroke(picture, 3.0, outline, egui::StrokeKind::Inside);
        if shot.graded {
            // The brand violet marks a graded shot.
            painter.circle_filled(picture.right_top() + vec2(-9.0, 9.0), 4.5, theme::ACCENT);
        }
        let time = self.runtime.display_timecode(shot.start);
        painter.text(
            pos2(rect.left() + 2.0, picture.bottom() + 4.0),
            Align2::LEFT_TOP,
            &shot.name,
            theme::font(11.0),
            theme::TEXT,
        );
        painter.text(
            pos2(rect.left() + 2.0, picture.bottom() + 19.0),
            Align2::LEFT_TOP,
            if shot.graded {
                format!("{time} · {}", tr("Graded"))
            } else {
                time
            },
            theme::font(10.0),
            theme::text_dim(),
        );
        let response = response.on_hover_text(tr(
            "Click to grade this shot; right-click to use it as the reference or copy its grade",
        ));
        if response.clicked() {
            self.ui
                .invoke_command_invoked(format!("shots.go.{}", shot.index).into());
        }
        response.context_menu(|ui| self.shot_menu(ui, shot));
    }

    fn shot_menu(&self, ui: &mut Ui, shot: &Shot) {
        let rendered = self
            .runtime
            .shot_pictures
            .borrow()
            .picture(&shot.key)
            .is_some();
        if ui
            .add_enabled(rendered, egui::Button::new(tr("Use as Reference")))
            .on_hover_text(tr(
                "Hold this shot's frame for Compare and Match to Reference",
            ))
            .clicked()
        {
            if let Some(frame) = self.runtime.shot_frame(&shot.key) {
                self.hold_reference(ui, frame);
                self.ui
                    .set_feedback(tr_with("Holding {} as the reference", &shot.name).into());
            }
            ui.close();
        }
        ui.separator();
        if ui.button(tr("Copy Grade")).clicked() {
            self.ui
                .invoke_command_invoked(format!("shots.copy_grade.{}", shot.index).into());
            ui.close();
        }
        if ui
            .add_enabled(
                self.runtime.has_copied_grade(),
                egui::Button::new(tr("Paste Grade")),
            )
            .on_hover_text(tr(
                "Replace this shot's colour effects (or every selected shot's) with the copied grade",
            ))
            .clicked()
        {
            self.ui
                .invoke_command_invoked(format!("shots.paste_grade.{}", shot.index).into());
            ui.close();
        }
    }
}
