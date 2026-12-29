//! The Properties panel's Keyframes section for the chosen title
//! (`docs/QUESTIONS.md`, "Title keyframes (#714)"): its position, scale and
//! opacity at the playhead. Changing a value keys it there; Key adds or
//! removes the keyframe at the playhead. Like the rest of the title, the
//! keyframes are saved by Apply Title.

use super::property_list::{Open, note, row, section};
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::en;
use egui::{DragValue, Ui};
use prism_project::{
    KeyframeInterpolation, TitleKeyframe, TitleProperty, title_keyframe_value, with_title_keyframe,
};
use prism_timeline::RationalTime;

/// A property's row label, shown scale and suffix, and drag speed.
const fn shown(property: TitleProperty) -> (&'static str, f32, &'static str, f64) {
    match property {
        TitleProperty::PositionX => (en("Position X"), 100.0, "%", 0.5),
        TitleProperty::PositionY => (en("Position Y"), 100.0, "%", 0.5),
        TitleProperty::Scale => (en("Scale"), 100.0, "%", 1.0),
        TitleProperty::Opacity => (en("Opacity"), 100.0, "%", 1.0),
    }
}

/// `keyframes` with `property` keyed to `value` at `time`, or with the
/// keyframe there removed when `value` is `None`.
pub(in crate::native_ui) fn keyed(
    keyframes: &[TitleKeyframe],
    property: TitleProperty,
    time: RationalTime,
    value: Option<f32>,
) -> Vec<TitleKeyframe> {
    match value {
        Some(value) => {
            let (low, high) = property.range();
            with_title_keyframe(
                keyframes,
                TitleKeyframe {
                    property,
                    time,
                    value: value.clamp(low, high),
                    interpolation: KeyframeInterpolation::Linear,
                },
            )
        }
        None => keyframes
            .iter()
            .copied()
            .filter(|key| !(key.property == property && key.time == time))
            .collect(),
    }
}

impl Studio {
    pub(super) fn title_keyframe_controls(&self, ui: &mut Ui) {
        if !section(
            ui,
            &self.icons,
            "Keyframes",
            &Open::Local(true),
            false,
            None,
        )
        .0
        {
            return;
        }
        let Some(time) = self.runtime.title_keyframe_time(&self.ui) else {
            note(
                ui,
                "Move the playhead into the title to key its position, scale and opacity.",
                11.0,
                theme::text_faint(),
            );
            return;
        };
        let mut style = self.ui.title_style_draft();
        for property in TitleProperty::ALL {
            let (label, factor, suffix, speed) = shown(property);
            let value = title_keyframe_value(&style.keyframes, property, time);
            let at_playhead = style
                .keyframes
                .iter()
                .any(|key| key.property == property && key.time == time);
            row(ui, label, |ui| {
                let (low, high) = property.range();
                let mut percent = value * factor;
                if ui
                    .add(
                        DragValue::new(&mut percent)
                            .range(low * factor..=high * factor)
                            .speed(speed)
                            .suffix(suffix),
                    )
                    .changed()
                {
                    style.keyframes =
                        keyed(&style.keyframes, property, time, Some(percent / factor));
                }
                let key = Action::new(en("Key"))
                    .quiet()
                    .active(at_playhead)
                    .size(44.0, 24.0)
                    .hint(en("Add or remove a keyframe at the playhead"))
                    .show(ui, &self.icons);
                #[cfg(test)]
                if property == TitleProperty::Scale {
                    self.probe.borrow_mut().title_scale_key = Some(key.rect);
                }
                if key.clicked() {
                    style.keyframes = keyed(
                        &style.keyframes,
                        property,
                        time,
                        (!at_playhead).then_some(value),
                    );
                }
            });
        }
        if !style.keyframes.is_empty() {
            row(ui, "", |ui| {
                if Action::new(en("Clear Keyframes"))
                    .quiet()
                    .height(24.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    style.keyframes.clear();
                }
            });
        }
        note(
            ui,
            "Keyframes count from the title's start and add to its moves in and out. Apply Title saves them.",
            11.0,
            theme::text_faint(),
        );
        if style != self.ui.title_style_draft() {
            self.ui.set_title_style_draft(style);
        }
    }
}
