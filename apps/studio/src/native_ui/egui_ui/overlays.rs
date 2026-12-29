//! Windows drawn over the screen: Commands (the action
//! palette), Clip Speed / Duration, Detect Scene Cuts
//! (`scene_dialog.rs`), Paste Attributes, Rename or Delete
//! Sequence and New Multicam Source (`multicam.rs`). Each dims the screen
//! behind it; clicking the dimmed area closes it.

use super::widgets::{Action, empty_state, field, text_elided};
use super::{Studio, theme};
use crate::i18n::{en, ident, tr, tr_args};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

const BACKDROP: Color32 = Color32::from_rgba_premultiplied(0x06, 0x06, 0x09, 0xbb);
const ITEM: f32 = 49.0;

/// A Paste Attributes check box's getter and setter.
type Toggle = (
    fn(&crate::native_ui::PrismStudio) -> bool,
    fn(&crate::native_ui::PrismStudio, bool),
);
const PALETTE_FOCUSED: &str = "prism-palette-focused";

/// Whether a one-line field was submitted with Return this frame (egui may
/// keep or drop the field's focus on Return).
pub(super) fn submitted(ui: &Ui, response: &egui::Response) -> bool {
    (response.has_focus() || response.lost_focus())
        && ui.input(|input| input.key_pressed(egui::Key::Enter))
}

/// -1 or 1 when Up or Down was pressed in a focused field, consuming it.
fn navigation(ui: &Ui, response: &egui::Response) -> i32 {
    if !response.has_focus() {
        return 0;
    }
    ui.input_mut(|input| {
        let up = input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
        let down = input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
        i32::from(down) - i32::from(up)
    })
}

/// Dims the whole window over everything drawn so far; true if the dimmed
/// area (not `dialog`) was clicked.
fn backdrop(ui: &mut Ui, dialog: Rect) -> bool {
    let screen = ui.ctx().content_rect();
    let response = ui.interact(screen, ui.id().with("backdrop"), Sense::click());
    ui.painter().rect_filled(screen, 0.0, BACKDROP);
    // The dialog swallows clicks so they do not reach the backdrop.
    let inside = ui.interact(dialog, ui.id().with("dialog"), Sense::click());
    response.clicked() && !inside.hovered()
}

impl Studio {
    /// Draws whichever overlay is open, above the screen.
    pub(super) fn overlays(&self, ctx: &egui::Context) {
        if !self.ui.get_palette_open() {
            // The next time Commands opens, its search takes focus again.
            ctx.data_mut(|data| data.remove::<bool>(egui::Id::new(PALETTE_FOCUSED)));
        }
        let open = self.ui.get_palette_open()
            || self.ui.get_speed_dialog_open()
            || self.ui.get_scene_dialog_open()
            || self.ui.get_paste_attributes_open()
            || self.ui.get_workspace_save_open()
            || !self.ui.get_sequence_dialog().is_empty()
            || self.runtime.multicam.draft.borrow().is_some()
            || self.runtime.manager_open.get()
            || self.ui.get_interpret_open()
            || self.ui.get_preferences_open();
        if !open {
            return;
        }
        egui::Area::new(egui::Id::new("prism-overlay"))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(pos2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_size(ctx.content_rect().size());
                if self.ui.get_palette_open() {
                    self.palette(ui);
                } else if self.ui.get_speed_dialog_open() {
                    self.speed_dialog(ui);
                } else if self.ui.get_scene_dialog_open() {
                    self.scene_dialog(ui);
                } else if self.ui.get_workspace_save_open() {
                    self.workspace_save_dialog(ui);
                } else if !self.ui.get_sequence_dialog().is_empty() {
                    self.sequence_dialog(ui);
                } else if self.runtime.multicam.draft.borrow().is_some() {
                    self.multicam_dialog(ui);
                } else if self.runtime.manager_open.get() {
                    self.project_manager_dialog(ui);
                } else if self.ui.get_interpret_open() {
                    self.interpret_dialog(ui);
                } else if self.ui.get_preferences_open() {
                    self.preferences_dialog(ui);
                } else {
                    self.paste_attributes_dialog(ui);
                }
            });
    }

    /// The palette's rows for its query: the curated actions, then every
    /// other menu item that matches, by label or menu path (#680), then the
    /// selected clip's and Project item's right-click commands (#690).
    fn palette_rows(&self) -> Vec<PaletteRow> {
        let mut rows: Vec<PaletteRow> = self
            .ui
            .get_command_items()
            .iter()
            .map(|item| PaletteRow {
                label: item.label.to_string(),
                detail: item.detail.to_string(),
                shortcut: item.shortcut.to_string(),
                enabled: item.enabled,
                run: PaletteRun::Curated(item.id),
            })
            .collect();
        let curated = crate::native_ui::launcher::launcher_actions(&self.ui);
        let terms: Vec<String> = self
            .ui
            .get_palette_query()
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let menus = self.menu_commands();
        // Right-click menu commands follow, unless the menu bar has the
        // same command (#690).
        let in_menus: Vec<&str> = menus
            .iter()
            .filter_map(|command| match command.act {
                super::menu_bar::Act::Command(id) => Some(id),
                _ => None,
            })
            .collect();
        let context: Vec<_> = self
            .context_commands()
            .into_iter()
            .filter(|command| {
                !matches!(command.act, super::menu_bar::Act::Command(id) if in_menus.contains(&id))
            })
            .collect();
        for command in menus.into_iter().chain(context) {
            let repeated = curated.iter().any(|item| {
                matches!(command.act, super::menu_bar::Act::Command(id) if item.id.as_str() == id)
                    || item.label.to_lowercase() == command.label.to_lowercase()
            });
            let searchable = format!("{} {}", command.label, command.path).to_lowercase();
            if repeated || !terms.iter().all(|term| searchable.contains(term)) {
                continue;
            }
            let detail = match (command.enabled, command.checked) {
                (false, _) => format!("{} · {}", command.path, tr("Not available now")),
                (true, Some(true)) => format!("{} · {}", command.path, tr("On")),
                (true, _) => command.path,
            };
            rows.push(PaletteRow {
                label: command.label,
                detail,
                shortcut: command.shortcut,
                enabled: command.enabled,
                run: PaletteRun::Menu(command.act),
            });
        }
        rows
    }

    /// Runs `row`, as Return or a click in the palette does.
    fn run_palette_row(&self, ctx: &egui::Context, row: &PaletteRow) {
        match &row.run {
            PaletteRun::Curated(id) => self.ui.invoke_palette_run(id.clone()),
            PaletteRun::Menu(act) if row.enabled => {
                self.ui.set_palette_open(false);
                self.run_menu_act(ctx, *act);
            }
            PaletteRun::Menu(_) => {}
        }
    }

    fn palette(&self, ui: &mut Ui) {
        let screen = ui.ctx().content_rect();
        let rows = self.palette_rows();
        #[allow(clippy::cast_precision_loss)]
        let wanted = (rows.len() as f32 * 52.0 + 150.0).clamp(320.0, 510.0);
        let dialog = Rect::from_min_size(
            pos2(screen.center().x - 310.0, 82.0),
            vec2(620.0, wanted.min(screen.height() - 130.0)),
        );
        if backdrop(ui, dialog) {
            self.ui.set_palette_open(false);
            return;
        }
        let painter = ui.painter();
        painter.rect_filled(dialog, 9.0, Color32::from_rgb(0x23, 0x21, 0x2a));
        painter.rect_stroke(
            dialog,
            9.0,
            Stroke::new(1.0, Color32::from_rgb(0x66, 0x57, 0x79)),
            StrokeKind::Inside,
        );
        let inner = dialog.shrink(18.0);
        painter.text(
            pos2(inner.left(), inner.top() + 12.5),
            Align2::LEFT_CENTER,
            tr("PRISM / COMMANDS"),
            theme::bold(11.0),
            Color32::from_rgb(0xc4, 0xb2, 0xe0),
        );
        let close = Rect::from_min_size(pos2(inner.right() - 40.0, inner.top()), vec2(40.0, 25.0));
        if Action::new("Esc")
            .quiet()
            .show_at(ui, &self.icons, close)
            .clicked()
        {
            self.ui.set_palette_open(false);
            return;
        }
        let search = Rect::from_min_size(
            pos2(inner.left(), inner.top() + 37.0),
            vec2(inner.width(), 38.0),
        );
        let mut query = self.ui.get_palette_query().to_string();
        let response = super::widgets::field_locked(
            &mut ui.new_child(egui::UiBuilder::new().max_rect(search)),
            &self.icons,
            &mut query,
            "Find an action, panel, or editing tool…",
            false,
            inner.width(),
        );
        let opened_key = egui::Id::new(PALETTE_FOCUSED);
        if !ui
            .ctx()
            .data(|data| data.get_temp::<bool>(opened_key).unwrap_or(false))
        {
            response.request_focus();
            ui.ctx().data_mut(|data| data.insert_temp(opened_key, true));
        }
        if query != self.ui.get_palette_query().as_str() {
            self.ui.set_palette_query(query.into());
            self.ui.set_palette_index(0);
            self.ui.invoke_palette_filter();
        }
        let rows = self.palette_rows();
        let count = i32::try_from(rows.len()).unwrap_or(0);
        let step = navigation(ui, &response);
        if step != 0 && count > 0 {
            self.ui
                .set_palette_index((self.ui.get_palette_index() + step).clamp(0, count - 1));
        }
        if submitted(ui, &response) {
            let index = usize::try_from(self.ui.get_palette_index()).unwrap_or(0);
            if let Some(row) = rows.get(index) {
                self.run_palette_row(ui.ctx(), row);
            }
        }
        let results = Rect::from_min_max(
            pos2(inner.left(), search.bottom() + 12.0),
            pos2(inner.right(), inner.bottom() - 30.0),
        );
        self.palette_results(
            &mut ui.new_child(egui::UiBuilder::new().max_rect(results)),
            &rows,
            step != 0,
        );
        ui.painter().text(
            pos2(inner.left(), inner.bottom() - 9.0),
            Align2::LEFT_CENTER,
            tr("↑ ↓  Choose an action     Return  Run     Esc  Close"),
            theme::font(10.0),
            Color32::from_rgb(0x86, 0x77, 0x8f),
        );
    }

    fn palette_results(&self, ui: &mut Ui, items: &[PaletteRow], scroll_to_current: bool) {
        if items.is_empty() {
            empty_state(
                ui,
                Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), 160.0)),
                "No matching actions",
                "Try a tool name, a panel, or an editing action.",
            );
            return;
        }
        let current = usize::try_from(self.ui.get_palette_index()).unwrap_or(0);
        egui::ScrollArea::vertical()
            .id_salt("overlays-1")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let width = ui.available_width();
                for (index, item) in items.iter().enumerate() {
                    let sense = if item.enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    };
                    let (row, response) = ui.allocate_exact_size(vec2(width, ITEM), sense);
                    if index == current && scroll_to_current {
                        response.scroll_to_me(None);
                    }
                    let painter = ui.painter();
                    let fill = if index == current {
                        Color32::from_rgb(0x3b, 0x30, 0x4c)
                    } else {
                        Color32::from_rgb(0x28, 0x25, 0x2f)
                    };
                    painter.rect_filled(row, 4.0, fill);
                    let label = if item.enabled {
                        Color32::from_rgb(0xe2, 0xd7, 0xee)
                    } else {
                        Color32::from_rgb(0x79, 0x70, 0x80)
                    };
                    text_elided(
                        painter,
                        row.left() + 12.0,
                        row.top() + 15.0,
                        &item.label,
                        theme::font(12.0),
                        label,
                        row.width() - 140.0,
                    );
                    text_elided(
                        painter,
                        row.left() + 12.0,
                        row.top() + 35.0,
                        &item.detail,
                        theme::font(9.0),
                        Color32::from_rgb(0x8d, 0x80, 0x9a),
                        row.width() - 110.0,
                    );
                    painter.text(
                        pos2(row.right() - 12.0, row.top() + 21.0),
                        Align2::RIGHT_CENTER,
                        item.shortcut.as_str(),
                        theme::font(10.0),
                        Color32::from_rgb(0xb6, 0xa1, 0xcb),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            item.enabled,
                            item.label.as_str(),
                        )
                    });
                    if response.clicked() {
                        self.run_palette_row(ui.ctx(), item);
                    }
                }
            });
    }

    /// A dialog box at the top centre, `width` × `height`; `None` if the
    /// backdrop was clicked (the caller cancels).
    pub(super) fn dialog_box(ui: &mut Ui, width: f32, height: f32, title: &str) -> Option<Rect> {
        let screen = ui.ctx().content_rect();
        let dialog = Rect::from_min_size(
            pos2(screen.center().x - width / 2.0, 120.0),
            vec2(width, height),
        );
        if backdrop(ui, dialog) {
            return None;
        }
        let painter = ui.painter();
        painter.rect_filled(dialog, 6.0, theme::PANEL);
        painter.rect_stroke(
            dialog,
            6.0,
            Stroke::new(1.0, theme::border()),
            StrokeKind::Inside,
        );
        let inner = dialog.shrink(16.0);
        painter.text(
            inner.min,
            Align2::LEFT_TOP,
            crate::i18n::tr(title),
            theme::bold(13.0),
            theme::TEXT_STRONG,
        );
        Some(inner)
    }

    /// Cancel and OK at the bottom right of `inner`; returns (cancel, ok).
    pub(super) fn dialog_buttons(
        &self,
        ui: &mut Ui,
        inner: Rect,
        ok_enabled: bool,
    ) -> (bool, bool) {
        let at = |x: f32| {
            Rect::from_min_size(
                pos2(inner.right() - x, inner.bottom() - 30.0),
                vec2(84.0, 30.0),
            )
        };
        let cancel = Action::new("Cancel")
            .show_at(ui, &self.icons, at(176.0))
            .clicked();
        let ok = Action::new("OK")
            .primary()
            .enabled(ok_enabled)
            .show_at(ui, &self.icons, at(84.0))
            .clicked();
        (cancel, ok)
    }

    fn speed_dialog(&self, ui: &mut Ui) {
        let video = self.ui.get_speed_dialog_video();
        // A video clip has a third row: how its frames are made (#565).
        let sampling_row = if video { 38.0 } else { 0.0 };
        // Audio, or a video clip's linked audio, has Maintain Audio Pitch (#572).
        let audio = self.ui.get_speed_dialog_audio();
        let pitch_row = if audio { 28.0 } else { 0.0 };
        let Some(inner) = Self::dialog_box(
            ui,
            380.0,
            236.0 + sampling_row + pitch_row,
            "Clip Speed / Duration",
        ) else {
            self.ui.set_speed_dialog_open(false);
            return;
        };
        let mut apply = false;
        for (row, label, placeholder, by_duration) in [
            (0, en("Speed"), "100%", false),
            (1, en("Duration"), en("Seconds, or 3/2"), true),
        ] {
            #[allow(clippy::cast_precision_loss)]
            let top = inner.top() + 26.0 + row as f32 * 38.0;
            ui.painter().text(
                pos2(inner.left(), top + 14.0),
                Align2::LEFT_CENTER,
                tr(label),
                theme::font(12.0),
                theme::TEXT,
            );
            let slot = Rect::from_min_size(
                pos2(inner.left() + 98.0, top),
                vec2(inner.width() - 98.0, 28.0),
            );
            let mut text = if by_duration {
                self.ui.get_speed_dialog_duration()
            } else {
                self.ui.get_speed_dialog_speed()
            }
            .to_string();
            let response = field(
                &mut ui.new_child(egui::UiBuilder::new().max_rect(slot)),
                &self.icons,
                &mut text,
                placeholder,
                false,
                slot.width(),
            );
            if row == 0 && ui.ctx().memory(|memory| memory.focused().is_none()) {
                response.request_focus();
            }
            if response.changed() {
                self.ui.set_speed_dialog_by_duration(by_duration);
                if by_duration {
                    self.ui.set_speed_dialog_duration(text.into());
                } else {
                    self.ui.set_speed_dialog_speed(text.into());
                }
            }
            apply |= submitted(ui, &response);
        }
        if video {
            self.frame_sampling_row(ui, inner.top() + 102.0, inner);
        }
        let mut check = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            pos2(inner.left(), inner.top() + 102.0 + sampling_row),
            vec2(inner.width(), 24.0),
        )));
        let mut ripple = self.ui.get_speed_dialog_ripple();
        if check
            .checkbox(&mut ripple, tr("Ripple edit, shifting trailing clips"))
            .changed()
        {
            self.ui.set_speed_dialog_ripple(ripple);
        }
        if audio {
            self.maintain_pitch_row(ui, inner.top() + 130.0 + sampling_row, inner);
        }
        let detail = ui.painter().layout(
            self.ui.get_speed_dialog_detail().to_string(),
            theme::font(10.0),
            theme::text_dim(),
            inner.width(),
        );
        ui.painter().galley(
            pos2(inner.left(), inner.top() + 134.0 + sampling_row + pitch_row),
            detail,
            theme::text_dim(),
        );
        let (cancel, ok) = self.dialog_buttons(ui, inner, true);
        if cancel {
            self.ui.set_speed_dialog_open(false);
        } else if ok || apply {
            self.ui.invoke_command_invoked("clip.speed_apply".into());
        }
    }

    /// The Speed/Duration dialog's Maintain Audio Pitch check box, at `top`
    /// (#572).
    fn maintain_pitch_row(&self, ui: &mut Ui, top: f32, inner: Rect) {
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            pos2(inner.left(), top),
            vec2(inner.width(), 24.0),
        )));
        let mut pitch = self.ui.get_speed_dialog_pitch();
        if row
            .checkbox(&mut pitch, tr("Maintain Audio Pitch"))
            .on_hover_text(tr(
                "Off: the sound plays like tape, its pitch rising and falling with the speed",
            ))
            .changed()
        {
            self.ui.set_speed_dialog_pitch(pitch);
        }
    }

    /// The Speed/Duration dialog's Frame Sampling choice, at `top`: how a
    /// clip played faster or slower makes the frames between its source
    /// frames (#565).
    fn frame_sampling_row(&self, ui: &mut Ui, top: f32, inner: Rect) {
        ui.painter().text(
            pos2(inner.left(), top + 14.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Frame Sampling"),
            theme::font(12.0),
            theme::TEXT,
        );
        let current = self.ui.get_speed_dialog_sampling();
        let shown = prism_project::FrameSampling::from_name(current.as_str()).unwrap_or_default();
        let slot = Rect::from_min_size(
            pos2(inner.left() + 98.0, top),
            vec2(inner.width() - 98.0, 28.0),
        );
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(slot));
        egui::ComboBox::from_id_salt("speed-frame-sampling")
            .selected_text(crate::i18n::tr(sampling_label(shown)))
            .width(slot.width())
            .show_ui(&mut row, |ui| {
                for sampling in prism_project::FrameSampling::ALL {
                    if ui
                        .selectable_label(
                            sampling == shown,
                            crate::i18n::tr(sampling_label(sampling)),
                        )
                        .clicked()
                    {
                        self.ui.set_speed_dialog_sampling(sampling.name().into());
                    }
                }
            })
            .response
            .on_hover_text(crate::i18n::tr(
                "How frames between the source's own are made when the clip is slowed or sped up: \
                 repeated, blended, or drawn along the motion (slower to export)",
            ));
    }

    /// Rename Sequence or Rename Track (a name field), or Delete Sequence
    /// (a confirmation).
    fn sequence_dialog(&self, ui: &mut Ui) {
        let deleting = self.ui.get_sequence_dialog().as_str() == "delete";
        // Rename Track (#629): a blank name clears the track's name.
        let track = self.ui.get_sequence_dialog().as_str() == "rename-track";
        // Save Guide Set (#712): a name for the guides.
        let guides = self.ui.get_sequence_dialog().as_str() == "save-guides";
        let title = if deleting {
            en("Delete Sequence")
        } else if guides {
            en("Save Guide Set")
        } else if track {
            en("Rename Track")
        } else {
            en("Rename Sequence")
        };
        let close = |studio: &Self| studio.ui.set_sequence_dialog("".into());
        let Some(inner) = Self::dialog_box(ui, 380.0, if deleting { 170.0 } else { 150.0 }, title)
        else {
            close(self);
            return;
        };
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            close(self);
            return;
        }
        if deleting {
            let text = tr_args(
                "Delete \u{201c}{}\u{201d}? {}",
                &[
                    &self.ui.get_sequence_dialog_name(),
                    &tr(&self.ui.get_sequence_dialog_detail()),
                ],
            );
            let galley = ui
                .painter()
                .layout(text, theme::font(12.0), theme::TEXT, inner.width());
            ui.painter()
                .galley(pos2(inner.left(), inner.top() + 28.0), galley, theme::TEXT);
            let (cancel, ok) = self.dialog_buttons(ui, inner, true);
            if cancel {
                close(self);
            } else if ok {
                self.ui.invoke_command_invoked("sequence.delete".into());
            }
            return;
        }
        let slot = Rect::from_min_size(
            pos2(inner.left(), inner.top() + 28.0),
            vec2(inner.width(), 28.0),
        );
        let mut text = self.ui.get_sequence_dialog_name().to_string();
        let response = field(
            &mut ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("prism-sequence-name")
                    .max_rect(slot),
            ),
            &self.icons,
            &mut text,
            if guides {
                "Guide set name"
            } else if track {
                "Track name"
            } else {
                "Sequence name"
            },
            false,
            slot.width(),
        );
        if ui.ctx().memory(|memory| memory.focused().is_none()) {
            response.request_focus();
        }
        if response.changed() {
            self.ui.set_sequence_dialog_name(text.as_str().into());
        }
        let named = track || !text.trim().is_empty();
        let (cancel, ok) = self.dialog_buttons(ui, inner, named);
        if cancel {
            close(self);
        } else if named && (ok || submitted(ui, &response)) {
            self.ui.invoke_command_invoked(
                if guides {
                    "guides.save_set"
                } else if track {
                    "track.rename"
                } else {
                    "sequence.rename"
                }
                .into(),
            );
        }
    }

    /// Save as New Workspace: a name for the current arrangement.
    /// Interpret Footage (#652): the field order for the selected source.
    fn interpret_dialog(&self, ui: &mut Ui) {
        use crate::native_ui::interpret_footage::{
            ASPECTS, CHOICES, file_aspect_label, file_label, label,
        };
        let Some(inner) = Self::dialog_box(ui, 600.0, 340.0, en("Interpret Footage")) else {
            self.ui.set_interpret_open(false);
            return;
        };
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.ui.set_interpret_open(false);
            return;
        }
        let source = self.ui.get_selected_media().to_string();
        let path = self.runtime.selected_media_path(&self.ui);
        let file = path.as_deref().map_or(en("not stated"), |path| {
            file_label(std::path::Path::new(path))
        });
        let column = (inner.width() - 20.0) / 2.0;
        let aspects_left = inner.left() + column + 20.0;
        ui.painter().text(
            pos2(inner.left(), inner.top() + 30.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr_with("Field order of {}", &source),
            theme::font(12.0),
            theme::TEXT,
        );
        ui.painter().text(
            pos2(aspects_left, inner.top() + 30.0),
            Align2::LEFT_CENTER,
            tr("Pixel Aspect Ratio"),
            theme::font(12.0),
            theme::TEXT,
        );
        let mut chosen = self.ui.get_interpret_choice();
        for ((index, row), order) in (0_i32..).zip(0_u8..).zip(CHOICES) {
            let slot = Rect::from_min_size(
                pos2(inner.left(), inner.top() + 46.0 + 26.0 * f32::from(row)),
                vec2(column, 24.0),
            );
            let text = if order.is_none() {
                crate::i18n::tr_args("As in File ({})", &[&tr(file)])
            } else {
                tr(label(order)).into_owned()
            };
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slot));
            if child.radio(chosen == index, text).clicked() {
                chosen = index;
            }
        }
        self.ui.set_interpret_choice(chosen);
        let assume = self.interpret_rate_section(ui, inner, column);
        let file_aspect = path.as_deref().map_or_else(
            || tr("not stated").into_owned(),
            |path| file_aspect_label(std::path::Path::new(path)),
        );
        let mut aspect = self.ui.get_interpret_aspect_choice();
        let labels = std::iter::once(crate::i18n::tr_args("As in File ({})", &[&file_aspect]))
            .chain(ASPECTS.iter().map(|(_, _, name)| tr(name).into_owned()));
        for ((index, row), text) in (0_i32..).zip(0_u8..).zip(labels) {
            let slot = Rect::from_min_size(
                pos2(aspects_left, inner.top() + 46.0 + 26.0 * f32::from(row)),
                vec2(column, 24.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slot));
            if child.radio(aspect == index, text).clicked() {
                aspect = index;
            }
        }
        self.ui.set_interpret_aspect_choice(aspect);
        let (cancel, ok) = self.dialog_buttons(ui, inner, true);
        if cancel {
            self.ui.set_interpret_open(false);
        } else if ok || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            let rate = if assume {
                self.ui.get_interpret_rate()
            } else {
                ident("file").to_owned()
            };
            self.ui
                .invoke_command_invoked(format!("media.interpret.{chosen}.{aspect}.{rate}").into());
        }
    }

    /// Interpret Footage's frame rate (#668), under the field orders: the
    /// file's own, or a rate typed to assume. Returns whether to assume.
    fn interpret_rate_section(&self, ui: &mut Ui, inner: Rect, column: f32) -> bool {
        let top = inner.top() + 46.0 + 26.0 * 4.0 + 14.0;
        ui.painter().text(
            pos2(inner.left(), top),
            Align2::LEFT_CENTER,
            tr("Frame Rate"),
            theme::font(12.0),
            theme::TEXT,
        );
        let file_rate = self.ui.get_interpret_file_rate();
        let file_rate = if file_rate.is_empty() {
            tr("not stated").into_owned()
        } else {
            file_rate
        };
        let mut assume = self.ui.get_interpret_assume_rate();
        let from_file = Rect::from_min_size(pos2(inner.left(), top + 16.0), vec2(column, 24.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(from_file));
        if child
            .radio(
                !assume,
                crate::i18n::tr_args("Use Frame Rate from File ({})", &[&file_rate]),
            )
            .clicked()
        {
            assume = false;
        }
        let assumed = Rect::from_min_size(pos2(inner.left(), top + 42.0), vec2(170.0, 24.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(assumed));
        if child.radio(assume, tr("Assume this frame rate:")).clicked() {
            assume = true;
        }
        let slot = Rect::from_min_size(pos2(inner.left() + 176.0, top + 40.0), vec2(80.0, 26.0));
        let mut text = self.ui.get_interpret_rate();
        let response = field(
            &mut ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("prism-interpret-rate")
                    .max_rect(slot),
            ),
            &self.icons,
            &mut text,
            en("fps"),
            false,
            slot.width(),
        );
        if response.changed() {
            self.ui.set_interpret_rate(text);
            assume = true;
        }
        self.ui.set_interpret_assume_rate(assume);
        assume
    }

    fn workspace_save_dialog(&self, ui: &mut Ui) {
        let Some(inner) = Self::dialog_box(ui, 360.0, 150.0, "Save as New Workspace") else {
            self.ui.set_workspace_save_open(false);
            return;
        };
        // Before the field, which would otherwise take Escape.
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.ui.set_workspace_save_open(false);
            return;
        }
        let slot = Rect::from_min_size(
            pos2(inner.left(), inner.top() + 28.0),
            vec2(inner.width(), 28.0),
        );
        let mut text = self.ui.get_workspace_save_name().to_string();
        // Its own id, so no other dialog's cursor carries over.
        let response = field(
            &mut ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("prism-workspace-name")
                    .max_rect(slot),
            ),
            &self.icons,
            &mut text,
            "Workspace name",
            false,
            slot.width(),
        );
        if ui.ctx().memory(|memory| memory.focused().is_none()) {
            // Focused with the cursor after the suggested name.
            response.request_focus();
            let mut state = egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
            let end = egui::text::CCursor::new(text.chars().count());
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), response.id);
        }
        if response.changed() {
            self.ui.set_workspace_save_name(text.as_str().into());
        }
        let named = !text.trim().is_empty();
        let (cancel, ok) = self.dialog_buttons(ui, inner, named);
        if cancel {
            self.ui.set_workspace_save_open(false);
        } else if named && (ok || submitted(ui, &response)) {
            self.ui.invoke_command_invoked("workspace.save".into());
        }
    }

    fn paste_attributes_dialog(&self, ui: &mut Ui) {
        let removing = self.ui.get_paste_attributes_removing();
        let title = if removing {
            en("Remove Attributes")
        } else {
            en("Paste Attributes")
        };
        let Some(inner) = Self::dialog_box(ui, 360.0, 252.0, title) else {
            self.ui.set_paste_attributes_open(false);
            return;
        };
        ui.painter().text(
            pos2(inner.left(), inner.top() + 32.0),
            Align2::LEFT_CENTER,
            tr(if removing {
                en("Return to the defaults on the selected clips:")
            } else {
                en("From the copied clip onto the selected clips:")
            }),
            theme::font(12.0),
            theme::TEXT,
        );
        let mut boxes = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
            pos2(inner.left(), inner.top() + 46.0),
            pos2(inner.right(), inner.bottom() - 38.0),
        )));
        let labels = if removing {
            [
                en("Motion (default position, scale, rotation, opacity)"),
                en("Keyframes (remove them all)"),
                en("Speed (back to 100%)"),
                en("Audio fades (remove them)"),
                en("Video effects (remove them all)"),
            ]
        } else {
            [
                en("Motion (position, scale, rotation, opacity)"),
                en("Keyframes (replace the clip's own)"),
                en("Speed"),
                en("Audio fades"),
                en("Video effects (replace the clip’s stack)"),
            ]
        };
        let toggles: [Toggle; 5] = [
            (
                |s| s.get_paste_attributes_motion(),
                |s, v| s.set_paste_attributes_motion(v),
            ),
            (
                |s| s.get_paste_attributes_keyframes(),
                |s, v| s.set_paste_attributes_keyframes(v),
            ),
            (
                |s| s.get_paste_attributes_speed(),
                |s, v| s.set_paste_attributes_speed(v),
            ),
            (
                |s| s.get_paste_attributes_fades(),
                |s, v| s.set_paste_attributes_fades(v),
            ),
            (
                |s| s.get_paste_attributes_effects(),
                |s, v| s.set_paste_attributes_effects(v),
            ),
        ];
        let rows = labels
            .into_iter()
            .zip(toggles)
            .map(|(label, (get, set))| (label, get, set));
        let mut any = false;
        for (label, get, set) in rows {
            let mut value = get(&self.ui);
            if boxes.checkbox(&mut value, tr(label)).changed() {
                set(&self.ui, value);
            }
            any |= value;
        }
        let (cancel, ok) = self.dialog_buttons(ui, inner, any);
        if cancel {
            self.ui.set_paste_attributes_open(false);
        } else if ok {
            self.ui.invoke_command_invoked(
                if removing {
                    "edit.remove_attributes_apply"
                } else {
                    "edit.paste_attributes_apply"
                }
                .into(),
            );
        }
    }
}

/// The name Studio shows for a frame sampling setting (#565).
fn sampling_label(sampling: prism_project::FrameSampling) -> &'static str {
    match sampling {
        prism_project::FrameSampling::Nearest => en("Nearest Frame"),
        prism_project::FrameSampling::Blend => en("Frame Blend"),
        prism_project::FrameSampling::OpticalFlow => en("Optical Flow"),
    }
}

/// One row of the command palette (#680).
struct PaletteRow {
    label: String,
    detail: String,
    shortcut: String,
    enabled: bool,
    run: PaletteRun,
}

/// What a palette row runs: a curated action by id, or a menu item.
enum PaletteRun {
    Curated(crate::native_ui::toolkit::SharedString),
    Menu(super::menu_bar::Act),
}
