use super::{Studio, theme};
use crate::i18n::tr;
use egui::{Key, Rect, Ui, UiBuilder, pos2};

impl Studio {
    pub(super) fn program_title_editor(&self, ui: &mut Ui, well: Rect) {
        let draft = self.runtime.program_title_draft.borrow().clone();
        if let Some(draft) = draft {
            if self.ui.get_playing() || !self.runtime.title_draft_available(&draft) {
                self.runtime.program_title_draft.borrow_mut().take();
                if !self.ui.get_playing() {
                    self.runtime
                        .seek_time(&self.ui, self.runtime.playhead.get());
                }
            } else {
                self.draw_program_title_draft(ui, well, draft);
            }
        } else if !self.ui.get_playing()
            && let Some(draft) = self.runtime.visible_selected_title(&self.ui)
        {
            let rect = Rect::from_min_max(well.min + egui::vec2(8.0, 8.0), well.max);
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                let edit = ui.button(tr("Edit Title"));
                self.probe.borrow_mut().program_title_edit = Some(edit.rect);
                if edit.clicked() {
                    *self.runtime.program_title_draft.borrow_mut() = Some(draft);
                    self.ui.set_focused_panel("program".into());
                    ui.memory_mut(|memory| {
                        memory.request_focus(egui::Id::new("program-title-text"));
                    });
                }
            });
        }
    }

    fn draw_program_title_draft(
        &self,
        ui: &mut Ui,
        well: Rect,
        mut draft: crate::native_ui::program_titles::ProgramTitleDraft,
    ) {
        let rect = Rect::from_min_max(
            pos2(well.left() + 8.0, (well.bottom() - 90.0).max(well.top())),
            well.max,
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            egui::Frame::new()
                .fill(theme::PANEL)
                .inner_margin(6)
                .show(ui, |ui| {
                    let edit = ui.add(
                        egui::TextEdit::multiline(&mut draft.text)
                            .id(egui::Id::new("program-title-text"))
                            .hint_text(tr("Title text"))
                            .desired_rows(2)
                            .desired_width((ui.available_width() - 12.0).clamp(80.0, 440.0)),
                    );
                    let cancel = ui.input(|input| input.key_pressed(Key::Escape));
                    let apply = ui
                        .horizontal(|ui| {
                            let apply = ui.add_enabled(
                                !draft.text.trim().is_empty(),
                                egui::Button::new(tr("Apply")),
                            );
                            self.probe.borrow_mut().program_title_apply = Some(apply.rect);
                            (apply.clicked(), ui.button(tr("Cancel")).clicked())
                        })
                        .inner;
                    if cancel || apply.1 {
                        self.runtime.program_title_draft.borrow_mut().take();
                        self.runtime
                            .seek_time(&self.ui, self.runtime.playhead.get());
                    } else if apply.0 {
                        self.runtime.program_title_draft.borrow_mut().take();
                        if let Err(error) = self.runtime.apply_program_title(&self.ui, &draft) {
                            *self.runtime.program_title_draft.borrow_mut() = Some(draft);
                            self.ui.set_feedback(error.into());
                        }
                    } else if edit.changed() {
                        *self.runtime.program_title_draft.borrow_mut() = Some(draft);
                        self.runtime
                            .seek_time(&self.ui, self.runtime.playhead.get());
                    }
                });
        });
    }
}
