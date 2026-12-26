//! Multicam in the window (`docs/QUESTIONS.md`, "Multicam (#508)"): the
//! New Multicam Source dialog, and the multicam sources listed at the top
//! of the Project panel, which drag onto the timeline like media.

use super::overlays::submitted;
use super::project_panel::list_row_sensing;
use super::widgets::field;
use super::{Studio, theme};
use crate::i18n::{tr, tr_args, tr_with};
use crate::native_ui::multicam_ui::{MULTICAM_DRAG, MulticamSync, angle_candidates, media_name};
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use prism_core::MediaAssetId;
use prism_project::MAX_ANGLES;

/// The height of one multicam source row in the Project panel.
const ROW: f32 = 26.0;

/// The most rows shown before the list scrolls.
const SHOWN: usize = 4;

impl Studio {
    /// New Multicam Source: a name, the angles ticked in order and how to
    /// line them up.
    pub(super) fn multicam_dialog(&self, ui: &mut Ui) {
        let Some(mut draft) = self.runtime.multicam.draft.borrow().clone() else {
            return;
        };
        let Some(inner) = Self::dialog_box(ui, 460.0, 470.0, "New Multicam Source") else {
            self.runtime.multicam.draft.borrow_mut().take();
            return;
        };
        let (candidates, names): (Vec<_>, Vec<_>) = {
            let project = self.runtime.project.borrow();
            let Some(project) = project.as_ref() else {
                return;
            };
            angle_candidates(project)
                .into_iter()
                .map(|media| (media, media_name(project, media)))
                .unzip()
        };
        let text = |ui: &Ui, y: f32, label: &str| {
            ui.painter().text(
                pos2(inner.left(), y),
                Align2::LEFT_CENTER,
                label,
                theme::font(12.0),
                theme::TEXT,
            );
        };
        // Name.
        text(ui, inner.top() + 40.0, &tr("Name"));
        let slot = Rect::from_min_size(
            pos2(inner.left() + 70.0, inner.top() + 26.0),
            vec2(inner.width() - 70.0, 28.0),
        );
        let response = field(
            &mut ui.new_child(egui::UiBuilder::new().max_rect(slot)),
            &self.icons,
            &mut draft.name,
            "Multicam source name",
            false,
            slot.width(),
        );
        let mut create = submitted(ui, &response);
        // Angles, numbered in the order they are ticked.
        text(
            ui,
            inner.top() + 72.0,
            &tr_with(
                "Angles: tick 2 to {} camera files in order",
                &MAX_ANGLES.to_string(),
            ),
        );
        let list = Rect::from_min_size(
            pos2(inner.left(), inner.top() + 86.0),
            vec2(inner.width(), 170.0),
        );
        ui.painter().rect_filled(list, 3.0, theme::WELL);
        Self::multicam_angle_list(ui, list, &candidates, &names, &mut draft.angles);
        Self::multicam_sync_choice(ui, inner, &mut draft.sync, &draft.error);
        let ready = (2..=MAX_ANGLES).contains(&draft.angles.len()) && !draft.name.trim().is_empty();
        let (cancel, ok) = self.dialog_buttons(ui, inner, ready);
        create |= ok;
        if cancel {
            self.runtime.multicam.draft.borrow_mut().take();
            return;
        }
        if let Some(open) = self.runtime.multicam.draft.borrow_mut().as_mut() {
            let changed = open.angles != draft.angles || open.sync != draft.sync;
            open.name = draft.name;
            open.angles = draft.angles;
            open.sync = draft.sync;
            if changed {
                open.error.clear();
            }
        }
        if create && ready {
            self.ui.invoke_command_invoked("multicam.create".into());
        }
    }

    /// How to line the angles up, what that needs, and why Create did not
    /// work.
    fn multicam_sync_choice(ui: &mut Ui, inner: Rect, sync: &mut MulticamSync, error: &str) {
        ui.painter().text(
            pos2(inner.left(), inner.top() + 278.0),
            Align2::LEFT_CENTER,
            tr("Line up by"),
            theme::font(12.0),
            theme::TEXT,
        );
        let mut choice = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            pos2(inner.left() + 90.0, inner.top() + 266.0),
            vec2(inner.width() - 90.0, 24.0),
        )));
        choice.horizontal(|ui| {
            for method in MulticamSync::ALL {
                ui.radio_value(sync, method, method.label());
            }
        });
        for (text, colour, top) in [
            (sync.hint(), theme::text_dim(), 300.0),
            (error, theme::WARNING, 344.0),
        ] {
            if text.is_empty() {
                continue;
            }
            let galley =
                ui.painter()
                    .layout(text.to_owned(), theme::font(11.0), colour, inner.width());
            ui.painter()
                .galley(pos2(inner.left(), inner.top() + top), galley, colour);
        }
    }

    /// The media files to tick as angles, numbered in the order ticked.
    fn multicam_angle_list(
        ui: &mut Ui,
        list: Rect,
        candidates: &[MediaAssetId],
        names: &[String],
        angles: &mut Vec<MediaAssetId>,
    ) {
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(6.0)));
        egui::ScrollArea::vertical()
            .id_salt("multicam-angles")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                for (media, name) in candidates.iter().zip(names) {
                    let position = angles.iter().position(|angle| angle == media);
                    let mut ticked = position.is_some();
                    let label = position.map_or_else(
                        || name.clone(),
                        |index| tr_args("Angle {} · {}", &[&(index + 1).to_string(), name]),
                    );
                    let full = angles.len() >= MAX_ANGLES;
                    if ui
                        .add_enabled(ticked || !full, egui::Checkbox::new(&mut ticked, label))
                        .changed()
                    {
                        if ticked {
                            angles.push(*media);
                        } else {
                            angles.retain(|angle| angle != media);
                        }
                    }
                }
            });
    }

    /// The height of the multicam sources' rows above the media list: none
    /// when the project has no multicam source.
    pub(super) fn multicam_rows_height(&self) -> f32 {
        let count = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map_or(0, |project| project.multicam_sources().count());
        if count == 0 {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let rows = count.min(SHOWN) as f32;
        rows * ROW + 1.0
    }

    /// The project's multicam sources, one row each: drag one onto the
    /// timeline, or use its menu to place it, choose its sound or remove it.
    pub(super) fn multicam_rows(&self, ui: &mut Ui, area: Rect) {
        let sources: Vec<(String, usize, Option<usize>)> = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |project| {
                project
                    .multicam_sources()
                    .map(|source| (source.name.clone(), source.angles.len(), source.sound_angle))
                    .collect()
            });
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(area));
        egui::ScrollArea::vertical()
            .id_salt("multicam-sources")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (index, (name, angles, sound)) in sources.iter().enumerate() {
                    let (rect, response) =
                        list_row_sensing(ui, ROW, false, Sense::click_and_drag());
                    let painter = ui.painter();
                    if let Some(icon) = self.icons.get(ui.ctx(), "camera", 14.0) {
                        painter.image(
                            icon.id(),
                            Rect::from_center_size(
                                pos2(rect.left() + 17.0, rect.center().y),
                                vec2(14.0, 14.0),
                            ),
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            theme::ACCENT_TEXT,
                        );
                    }
                    painter.text(
                        pos2(rect.left() + 32.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        theme::font(12.0),
                        theme::TEXT_STRONG,
                    );
                    let detail = sound.map_or_else(
                        || tr_with("{} angles", &angles.to_string()),
                        |sound| {
                            tr_args(
                                "{} angles · sound on {}",
                                &[&angles.to_string(), &(sound + 1).to_string()],
                            )
                        },
                    );
                    painter.text(
                        pos2(rect.right() - 8.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        detail,
                        theme::font(11.0),
                        theme::text_dim(),
                    );
                    let index_i32 = i32::try_from(index).unwrap_or(i32::MAX - MULTICAM_DRAG);
                    if response.drag_started() {
                        self.ui.set_dragging_media(MULTICAM_DRAG + index_i32);
                        self.ui.set_drag_label(name.as_str().into());
                    }
                    if response.double_clicked() {
                        self.ui
                            .invoke_command_invoked(format!("multicam.insert.{index}").into());
                    }
                    let response = response.on_hover_text(
                        tr("Multicam source: drag it to the timeline, or double-click to place it at the playhead"),
                    );
                    response.context_menu(|ui| self.multicam_menu(ui, index, *angles, *sound));
                }
            });
        ui.painter().hline(
            area.x_range(),
            area.bottom(),
            egui::Stroke::new(1.0, theme::divider()),
        );
    }

    fn multicam_menu(&self, ui: &mut Ui, index: usize, angles: usize, sound: Option<usize>) {
        let run = |ui: &mut Ui, command: String| {
            self.ui.invoke_command_invoked(command.into());
            ui.close();
        };
        if ui.button(tr("Insert at Playhead")).clicked() {
            run(ui, format!("multicam.insert.{index}"));
        }
        ui.separator();
        if ui
            .radio(sound.is_none(), tr("Sound Follows the Picture"))
            .clicked()
        {
            run(ui, format!("multicam.sound.{index}.0"));
        }
        for angle in 0..angles {
            if ui
                .radio(
                    sound == Some(angle),
                    tr_with("Keep Sound on Angle {}", &(angle + 1).to_string()),
                )
                .clicked()
            {
                run(ui, format!("multicam.sound.{index}.{}", angle + 1));
            }
        }
        ui.separator();
        if ui.button(tr("Remove Multicam Source")).clicked() {
            run(ui, format!("multicam.remove.{index}"));
        }
    }
}
