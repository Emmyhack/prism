//! The Captions panel's Style editor (`docs/QUESTIONS.md`, "Caption
//! styles"): presets, font, size, weight, colour, outline, box, shadow, alignment
//! and placement for the active sequence's captions. A change is saved with
//! the sequence as one undoable step once the pointer is released, so a
//! drag on a slider is one step, not many.

use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::captions_ui::StyleScope;
use crate::native_ui::toolkit::Model as _;
use egui::{Grid, Id, Slider, Ui};
use prism_project::{
    CaptionOutline, CaptionPlacement, CaptionStyle, FontFamily, RgbaColor, TitleAlignment,
};

/// The colours a caption's text, outline and box can take; each keeps the
/// opacity it had.
pub(super) const SWATCHES: [(&str, RgbaColor); 5] = [
    (en("White"), rgb(1.0, 1.0, 1.0)),
    (en("Yellow"), rgb(1.0, 0.86, 0.2)),
    (en("Cyan"), rgb(0.3, 0.9, 1.0)),
    (en("Violet"), rgb(0.545, 0.361, 0.965)),
    (en("Black"), rgb(0.0, 0.0, 0.0)),
];

const fn rgb(red: f32, green: f32, blue: f32) -> RgbaColor {
    RgbaColor {
        red,
        green,
        blue,
        alpha: 1.0,
    }
}

/// Where a slider's value lives while it is dragged, before it is saved.
fn draft_id() -> Id {
    Id::new("caption-style-draft")
}

/// A swatch button showing the colour; true when clicked.
fn swatch(ui: &mut Ui, name: &str, colour: RgbaColor, chosen: bool) -> bool {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let fill = egui::Color32::from_rgb(byte(colour.red), byte(colour.green), byte(colour.blue));
    let stroke = if chosen {
        egui::Stroke::new(2.0, theme::ACCENT)
    } else {
        egui::Stroke::new(1.0, theme::border())
    };
    ui.add(
        egui::Button::new("")
            .fill(fill)
            .stroke(stroke)
            .min_size(egui::vec2(18.0, 18.0)),
    )
    .on_hover_text(tr(name))
    .clicked()
}

/// A row of swatches for one colour, keeping its opacity.
fn colour_row(ui: &mut Ui, colour: &mut RgbaColor) {
    ui.horizontal(|ui| {
        for (name, choice) in SWATCHES {
            let same =
                (choice.red, choice.green, choice.blue) == (colour.red, colour.green, colour.blue);
            if swatch(ui, name, choice, same) {
                *colour = RgbaColor {
                    alpha: colour.alpha,
                    ..choice
                };
            }
        }
    });
}

/// A slider editing a fraction shown as a percentage. It clamps and
/// rounds only what is dragged or typed, so drawing it never rounds a
/// preset's value (Broadcast's 4.5% size stays 4.5%).
fn percent(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>) {
    let mut shown = *value * 100.0;
    if ui
        .add(
            Slider::new(&mut shown, range)
                .suffix("%")
                .fixed_decimals(0)
                .clamping(egui::SliderClamping::Edits),
        )
        .changed()
    {
        *value = shown / 100.0;
    }
}

impl Studio {
    /// The Style popup's editor for the active sequence's captions.
    pub(super) fn caption_style_editor(&self, ui: &mut Ui) {
        let saved = self.runtime.caption_style(&self.ui);
        let mut style = ui
            .ctx()
            .data(|data| data.get_temp::<CaptionStyle>(draft_id()))
            .unwrap_or(saved);
        let mut reset = false;
        ui.set_min_width(300.0);
        let scope = self.caption_style_scope(ui);
        ui.horizontal(|ui| {
            for (name, preset) in CaptionStyle::PRESETS {
                // A preset changes the look but keeps the chosen font.
                let preset = CaptionStyle {
                    font: style.font,
                    ..preset
                };
                let button = Action::new(name)
                    .quiet()
                    .active(style == preset)
                    .hint(tr_with("Use the {} caption style", &tr(name)))
                    .show(ui, &self.icons);
                #[cfg(test)]
                {
                    self.probe
                        .borrow_mut()
                        .caption_presets
                        .push((name, button.rect));
                }
                if button.clicked() {
                    style = preset;
                }
            }
        });
        ui.separator();
        Grid::new("caption-style-grid")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                #[cfg_attr(not(test), allow(unused_variables))]
                let fonts = caption_text_rows(ui, &mut style);
                #[cfg(test)]
                {
                    self.probe.borrow_mut().caption_fonts = fonts;
                }
                caption_look_rows(ui, &mut style);
                caption_place_rows(ui, &mut style);
            });
        ui.separator();
        ui.horizontal(|ui| {
            let hint = match scope {
                StyleScope::Caption => en("Give this caption the standard look"),
                StyleScope::Track => en("Give this track the standard look"),
                StyleScope::Sequence => en("Clear this sequence's caption style"),
            };
            if ui
                .button(tr("Use Standard"))
                .on_hover_text(tr(hint))
                .clicked()
            {
                reset = true;
            }
            let note = match scope {
                StyleScope::Caption => en("Saved with this caption; Program and burn-in use it."),
                StyleScope::Track => en("Saved with this track; Program and burn-in use it."),
                StyleScope::Sequence => en("Saved with the sequence; Program and burn-in use it."),
            };
            ui.label(
                egui::RichText::new(tr(note))
                    .size(11.0)
                    .color(theme::text_faint()),
            );
        });
        self.finish_caption_style(ui, saved, style, reset);
    }

    /// Whether the style applies to all caption tracks, only the active
    /// one or only the selected caption. The track choice shows once the
    /// sequence has more than one track or the track has a style of its
    /// own; the caption choice once a caption is selected. Returns which
    /// style is edited.
    fn caption_style_scope(&self, ui: &mut Ui) -> StyleScope {
        let Some((name, _)) = self.runtime.active_track_style() else {
            return StyleScope::Sequence;
        };
        let scope = self.runtime.style_scope(&self.ui);
        let track = self.ui.caption_tracks().0.len() > 1 || scope == StyleScope::Track;
        let caption = usize::try_from(self.ui.get_selected_caption())
            .is_ok_and(|index| index < self.ui.get_captions().row_count());
        if !track && !caption {
            return scope;
        }
        let mut choices = vec![(StyleScope::Sequence, tr("All Tracks").into_owned())];
        if track {
            choices.push((StyleScope::Track, tr_with("{} Only", &name)));
        }
        if caption {
            choices.push((StyleScope::Caption, tr("This Caption").into_owned()));
        }
        let responses = ui
            .horizontal(|ui| {
                ui.label(
                    egui::RichText::new(tr("Applies to"))
                        .size(11.0)
                        .color(theme::text_dim()),
                );
                choices
                    .iter()
                    .map(|(choice, label)| (*choice, ui.selectable_label(scope == *choice, label)))
                    .collect::<Vec<_>>()
            })
            .inner;
        ui.separator();
        #[cfg(test)]
        {
            self.probe.borrow_mut().caption_style_scope = responses
                .iter()
                .map(|(_, response)| response.rect)
                .collect();
        }
        let change = responses
            .iter()
            .find(|(_, response)| response.clicked())
            .map(|(choice, _)| *choice);
        if let Some(choice) = change {
            ui.ctx()
                .data_mut(|data| data.remove::<CaptionStyle>(draft_id()));
            if let Err(error) = self.runtime.set_style_scope(&self.ui, choice) {
                self.ui.set_feedback(error.into());
            }
        }
        scope
    }

    /// Saves the edited style once the pointer is up; keeps it as a draft
    /// while a slider is dragged.
    fn finish_caption_style(&self, ui: &Ui, saved: CaptionStyle, style: CaptionStyle, reset: bool) {
        let pointer_down = ui.input(|input| input.pointer.any_down());
        if !reset && style != saved && pointer_down {
            ui.ctx()
                .data_mut(|data| data.insert_temp(draft_id(), style));
            return;
        }
        ui.ctx()
            .data_mut(|data| data.remove::<CaptionStyle>(draft_id()));
        if !reset && style == saved {
            return;
        }
        let change = if reset { None } else { Some(style) };
        if let Err(error) = self.runtime.set_caption_style(&self.ui, change) {
            self.ui.set_feedback(error.into());
        }
    }
}

/// Font, size, weight and text colour.
fn caption_text_rows(ui: &mut Ui, style: &mut CaptionStyle) -> Vec<(FontFamily, egui::Rect)> {
    // Two rows of buttons, as one wrapped row would overlap the next.
    let mut rects = Vec::new();
    for (row, families) in FontFamily::ALL.chunks(3).enumerate() {
        if row == 0 {
            ui.label(tr("Font"));
        } else {
            ui.label("");
        }
        ui.horizontal(|ui| {
            for &family in families {
                let button = ui.selectable_value(&mut style.font, family, family.name());
                rects.push((family, button.rect));
            }
        });
        ui.end_row();
    }
    ui.label(tr("Size"));
    percent(ui, &mut style.size, 2.0..=12.0);
    ui.end_row();
    ui.label(tr("Text"));
    ui.horizontal(|ui| {
        ui.toggle_value(&mut style.bold, tr("Bold"));
        ui.toggle_value(&mut style.italic, tr("Italic"));
        ui.toggle_value(&mut style.all_caps, tr("Caps"));
    });
    ui.end_row();
    ui.label(tr("Colour"));
    colour_row(ui, &mut style.fill);
    ui.end_row();
    rects
}

/// Outline, box and shadow.
fn caption_look_rows(ui: &mut Ui, style: &mut CaptionStyle) {
    ui.label(tr("Outline"));
    ui.horizontal(|ui| {
        let mut on = style.outline.is_some();
        if ui.checkbox(&mut on, "").changed() {
            style.outline = on.then_some(CaptionOutline {
                color: rgb(0.0, 0.0, 0.0),
                width: 0.12,
            });
        }
        if let Some(outline) = &mut style.outline {
            colour_row(ui, &mut outline.color);
        }
    });
    ui.end_row();
    if let Some(outline) = &mut style.outline {
        ui.label(tr("Width"));
        percent(ui, &mut outline.width, 1.0..=30.0);
        ui.end_row();
    }
    ui.label(tr("Box"));
    ui.horizontal(|ui| {
        let mut on = style.background.is_some();
        if ui.checkbox(&mut on, "").changed() {
            style.background = if on {
                CaptionStyle::STANDARD.background
            } else {
                None
            };
        }
        if let Some(background) = &mut style.background {
            colour_row(ui, background);
        }
    });
    ui.end_row();
    if let Some(background) = &mut style.background {
        ui.label(tr("Opacity"));
        percent(ui, &mut background.alpha, 10.0..=100.0);
        ui.end_row();
    }
    ui.label(tr("Shadow"));
    let mut shadow = style.shadow.is_some();
    if ui.checkbox(&mut shadow, tr("Soft drop shadow")).changed() {
        style.shadow = shadow.then_some(RgbaColor {
            alpha: 0.6,
            ..rgb(0.0, 0.0, 0.0)
        });
    }
    ui.end_row();
}

/// Alignment and placement.
fn caption_place_rows(ui: &mut Ui, style: &mut CaptionStyle) {
    ui.label(tr("Align"));
    ui.horizontal(|ui| {
        for (alignment, label) in [
            (TitleAlignment::Left, en("Left")),
            (TitleAlignment::Center, en("Center")),
            (TitleAlignment::Right, en("Right")),
        ] {
            ui.selectable_value(&mut style.alignment, alignment, tr(label));
        }
    });
    ui.end_row();
    ui.label(tr("Place"));
    ui.horizontal(|ui| {
        for (placement, label) in [
            (CaptionPlacement::Top, en("Top")),
            (CaptionPlacement::Middle, en("Middle")),
            (CaptionPlacement::Bottom, en("Bottom")),
        ] {
            ui.selectable_value(&mut style.placement, placement, tr(label));
        }
    });
    ui.end_row();
}
