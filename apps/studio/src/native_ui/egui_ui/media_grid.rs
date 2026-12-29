//! Thumbnail cards shared by Import and the Project panel.
use super::widgets::text_elided;
use super::{Studio, theme};
use crate::i18n::{tr, tr_args};
use crate::native_ui::MediaCard;
use crate::native_ui::toolkit::Model;
use egui::{Align2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

pub(super) const DEFAULT_CARD_HEIGHT: f32 = 156.0;

impl Studio {
    /// Selects media `index` and runs `command` on it.
    pub(super) fn media_command(&self, index: i32, name: &str, command: &str) {
        if self.ui.get_selected_media_index() != index {
            self.ui.set_selected_media_index(index);
            self.ui.set_selected_media(name.into());
            self.ui.invoke_media_selected(index);
        }
        if !command.is_empty() {
            self.ui.invoke_command_invoked(command.into());
        }
    }

    /// The grid of media cards, scrolling inside the current rectangle.
    pub(super) fn media_grid(&self, ui: &mut Ui, project_height: Option<f32>) {
        let project = project_height.is_some();
        let card_height = project_height.unwrap_or(DEFAULT_CARD_HEIGHT);
        let row_height = card_height + 12.0;
        let cards = self.ui.get_media_cards();
        egui::ScrollArea::vertical()
            .id_salt(("media-grid", project))
            .auto_shrink(false)
            .show(ui, |ui| {
                let width = ui.available_width();
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    clippy::cast_precision_loss
                )]
                let columns = ((width / (card_height + 44.0)).floor() as usize).max(if project {
                    1
                } else {
                    2
                });
                let rows = cards.row_count().div_ceil(columns);
                #[allow(clippy::cast_precision_loss)]
                let height = (rows as f32 * row_height + 12.0).max(200.0);
                let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                if cards.row_count() == 0 {
                    ui.painter().text(
                        pos2(area.center().x, area.top() + 40.0),
                        Align2::CENTER_TOP,
                        tr("No matching media"),
                        theme::font(12.0),
                        theme::text_dim(),
                    );
                }
                #[allow(clippy::cast_precision_loss)]
                let pitch = (width - 12.0) / columns as f32;
                for (slot, card) in cards.iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let rect = Rect::from_min_size(
                        pos2(
                            area.left() + 12.0 + (slot % columns) as f32 * pitch,
                            area.top() + 12.0 + (slot / columns) as f32 * row_height,
                        ),
                        vec2(pitch - 12.0, card_height),
                    );
                    let sense = if project {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    };
                    let response = ui.interact(rect, ui.id().with(card.index), sense);
                    self.media_card(ui, rect, &card, &response, project);
                }
            });
    }

    pub(super) fn media_card(
        &self,
        ui: &mut Ui,
        rect: Rect,
        card: &MediaCard,
        response: &Response,
        project: bool,
    ) {
        if project {
            self.probe.borrow_mut().media_rows.push(rect);
            self.scroll_to_revealed(response, card.index);
        }
        let selected = self.ui.get_selected_media_index() == card.index;
        super::widgets::describe_row(response, selected, &card.name);
        let painter = ui.painter();
        if selected || response.hovered() {
            painter.rect_filled(rect, 3.0, theme::RAISED);
        }
        if selected {
            painter.rect_stroke(
                rect,
                3.0,
                Stroke::new(2.0, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        let well = Rect::from_min_size(
            rect.min + vec2(6.0, 6.0),
            vec2(rect.width() - 12.0, rect.height() - 46.0),
        );
        painter.rect_filled(well, 0.0, theme::WELL);
        if let Some(label) = super::media_labels::label_colour(card) {
            painter.rect_filled(
                egui::Rect::from_min_size(
                    well.left_bottom() + vec2(0.0, 2.0),
                    vec2(well.width(), 3.0),
                ),
                0.0,
                label,
            );
        }
        if !(card.has_frame && self.textures.contain(ui, &card.frame, well)) {
            painter.text(
                well.center(),
                Align2::CENTER_CENTER,
                card.status.as_str(),
                theme::font(10.0),
                theme::text_faint(),
            );
        }
        text_elided(
            painter,
            rect.left() + 8.0,
            rect.bottom() - 26.0,
            &card.name,
            theme::font(12.0),
            theme::TEXT,
            rect.width() - 16.0,
        );
        let (detail, colour) = if card.offline {
            (tr("Offline · relink source").into_owned(), theme::WARNING)
        } else {
            (
                tr_args("{} · {} uses", &[&card.file_size, &card.uses.to_string()]),
                theme::text_dim(),
            )
        };
        text_elided(
            painter,
            rect.left() + 8.0,
            rect.bottom() - 10.0,
            &detail,
            theme::font(10.0),
            colour,
            rect.width() - 16.0,
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                card.name.as_str(),
            )
        });
        if response.clicked() {
            self.media_command(card.index, &card.name, "");
        }
        if project {
            if response.clicked() {
                self.ui.set_focused_panel("lower".into());
            }
            self.drag_project_media(response, card);
        }
        self.media_menu(response, card);
    }

    /// Scrolls a Project item into view once after Reveal in Project (#686).
    pub(super) fn scroll_to_revealed(&self, response: &Response, index: i32) {
        if self.runtime.reveal_media.get() == Some(index) {
            response.scroll_to_me(Some(egui::Align::Center));
            self.runtime.reveal_media.set(None);
        }
    }

    /// The media right-click menu, as the old `MediaMenu`.
    pub(super) fn media_menu(&self, response: &egui::Response, card: &MediaCard) {
        response.context_menu(|ui| {
            let item = |ui: &mut Ui, label: &str, enabled: bool, command: &str| {
                if ui
                    .add_enabled(enabled, egui::Button::new(crate::i18n::tr(label)))
                    .clicked()
                {
                    self.media_command(card.index, &card.name, command);
                    ui.close();
                }
            };
            item(ui, "Insert at Playhead", !card.offline, "source.insert");
            item(
                ui,
                "Overwrite at Playhead",
                !card.offline,
                "source.overwrite",
            );
            item(ui, "Append to Sequence", !card.offline, "source.append");
            ui.separator();
            item(ui, "Find in Timeline", card.uses > 0, "media.find_timeline");
            item(
                ui,
                crate::native_ui::reveal_ui::reveal_label(),
                !card.offline,
                "media.reveal_file",
            );
            item(ui, "Relink Media…", true, "media.relink_source");
            self.move_to_bin_menu(ui, card.index);
            self.media_label_menu(ui, card);
            item(ui, "Generate Proxy", !card.offline, "media.generate_proxy");
            item(ui, "Conform Frame Rate", !card.offline, "media.conform");
            item(ui, "Interpret Footage…", true, "media.interpret");
            item(ui, "Analyse Media", !card.offline, "media.analyse");
            item(
                ui,
                "Find Similar Visuals",
                !card.offline,
                "media.find_similar",
            );
            ui.separator();
            item(ui, "Import…", true, "project.import_media");
        });
    }
}
