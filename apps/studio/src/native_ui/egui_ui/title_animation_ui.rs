//! The Properties panel's Animation section for the chosen title
//! (`docs/QUESTIONS.md`, "Animated titles and credit rolls"): a move in, a
//! move out, each with its length and pace, and a roll or crawl. Like Text
//! Style and Shapes, it is applied with the rest of the title by Apply
//! Title.

use super::property_list::{Open, note, row, section};
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr};
use egui::{DragValue, Ui};
use prism_project::{TitleEase, TitleEdge, TitleMotion, TitleMove, TitleMoveKind, TitleRevealUnit};
use prism_timeline::RationalTime;

/// A move's name in the In or Out menu.
fn move_label(kind: TitleMoveKind, entering: bool) -> &'static str {
    match (kind, entering) {
        (TitleMoveKind::Fade, true) => en("Fade In"),
        (TitleMoveKind::Fade, false) => en("Fade Out"),
        (TitleMoveKind::Slide(TitleEdge::Left), true) => en("Slide from Left"),
        (TitleMoveKind::Slide(TitleEdge::Right), true) => en("Slide from Right"),
        (TitleMoveKind::Slide(TitleEdge::Top), true) => en("Slide from Top"),
        (TitleMoveKind::Slide(TitleEdge::Bottom), true) => en("Slide from Bottom"),
        (TitleMoveKind::Slide(TitleEdge::Left), false) => en("Slide to Left"),
        (TitleMoveKind::Slide(TitleEdge::Right), false) => en("Slide to Right"),
        (TitleMoveKind::Slide(TitleEdge::Top), false) => en("Slide to Top"),
        (TitleMoveKind::Slide(TitleEdge::Bottom), false) => en("Slide to Bottom"),
        (TitleMoveKind::Scale, true) => en("Grow"),
        (TitleMoveKind::Scale, false) => en("Shrink"),
        (TitleMoveKind::Typewriter(TitleRevealUnit::Character), true) => en("Type by Letter"),
        (TitleMoveKind::Typewriter(TitleRevealUnit::Word), true) => en("Type by Word"),
        (TitleMoveKind::Typewriter(TitleRevealUnit::Character), false) => en("Untype by Letter"),
        (TitleMoveKind::Typewriter(TitleRevealUnit::Word), false) => en("Untype by Word"),
    }
}

const fn ease_label(ease: TitleEase) -> &'static str {
    match ease {
        TitleEase::Linear => en("Linear"),
        TitleEase::EaseIn => en("Ease In"),
        TitleEase::EaseOut => en("Ease Out"),
        TitleEase::EaseInOut => en("Ease In and Out"),
    }
}

/// `seconds` as exact milliseconds, within a move's range.
#[allow(clippy::cast_possible_truncation)]
fn milliseconds(seconds: f64) -> RationalTime {
    let ticks = (seconds.clamp(0.001, 60.0) * 1000.0).round() as i64;
    RationalTime::new(ticks, 1000).unwrap_or(RationalTime::ZERO)
}

/// A new move: half a second, easing to rest on the way in and away on
/// the way out.
fn new_move(kind: TitleMoveKind, entering: bool) -> TitleMove {
    TitleMove {
        kind,
        duration: milliseconds(0.5),
        ease: if entering {
            TitleEase::EaseOut
        } else {
            TitleEase::EaseIn
        },
    }
}

/// The In or Out row: its move, then the move's length and pace.
fn move_row(ui: &mut Ui, label: &str, movement: &mut Option<TitleMove>, entering: bool) {
    row(ui, label, |ui| {
        let shown = movement.map_or(en("None"), |movement| move_label(movement.kind, entering));
        egui::ComboBox::from_id_salt(("title-move", entering))
            .selected_text(tr(shown))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(movement.is_none(), tr("None"))
                    .clicked()
                {
                    *movement = None;
                }
                for kind in TitleMoveKind::ALL {
                    let chosen = movement.is_some_and(|movement| movement.kind == kind);
                    if ui
                        .selectable_label(chosen, tr(move_label(kind, entering)))
                        .clicked()
                    {
                        *movement = Some(movement.map_or_else(
                            || new_move(kind, entering),
                            |movement| TitleMove { kind, ..movement },
                        ));
                    }
                }
            });
    });
    let Some(chosen) = movement else {
        return;
    };
    row(ui, "", |ui| {
        let mut seconds = chosen.duration.as_seconds_f64();
        if ui
            .add(
                DragValue::new(&mut seconds)
                    .range(0.05..=60.0)
                    .speed(0.02)
                    .max_decimals(2)
                    .suffix(" s"),
            )
            .changed()
        {
            chosen.duration = milliseconds(seconds);
        }
        egui::ComboBox::from_id_salt(("title-ease", entering))
            .selected_text(tr(ease_label(chosen.ease)))
            .show_ui(ui, |ui| {
                for ease in TitleEase::ALL {
                    if ui
                        .selectable_label(chosen.ease == ease, tr(ease_label(ease)))
                        .clicked()
                    {
                        chosen.ease = ease;
                    }
                }
            });
    });
}

impl Studio {
    /// How the chosen title moves in, out and across.
    pub(super) fn title_animation_controls(&self, ui: &mut Ui) {
        if !section(
            ui,
            &self.icons,
            "Animation",
            &Open::Local(true),
            false,
            None,
        )
        .0
        {
            return;
        }
        let mut style = self.ui.title_style_draft();
        let animation = &mut style.animation;
        move_row(ui, "In", &mut animation.entrance, true);
        move_row(ui, "Out", &mut animation.exit, false);
        row(ui, "Motion", |ui| {
            for (label, motion, hint) in [
                (en("Still"), TitleMotion::Still, en("Stays in place")),
                (
                    en("Roll Up"),
                    TitleMotion::Roll,
                    en("Rolls up from below the frame to above it, as credits do"),
                ),
                (
                    en("Crawl"),
                    TitleMotion::Crawl,
                    en("Crawls from the right edge to the left, as a ticker does"),
                ),
            ] {
                let button = Action::new(label)
                    .quiet()
                    .active(animation.motion == motion)
                    .height(24.0)
                    .hint(hint)
                    .show(ui, &self.icons);
                #[cfg(test)]
                if motion == TitleMotion::Roll {
                    self.probe.borrow_mut().title_roll = Some(button.rect);
                }
                if button.clicked() {
                    animation.motion = motion;
                }
            }
        });
        note(
            ui,
            "A roll or crawl takes the whole title, so a longer title moves more slowly. Moves in and out shorten to fit a short title.",
            11.0,
            theme::text_faint(),
        );
        if style != self.ui.title_style_draft() {
            self.ui.set_title_style_draft(style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_move_has_a_name_and_new_moves_are_in_range() -> Result<(), prism_timeline::TimeError> {
        for kind in TitleMoveKind::ALL {
            assert_ne!(move_label(kind, true), move_label(kind, false));
            assert!(new_move(kind, true).is_valid());
        }
        assert_eq!(milliseconds(0.25), RationalTime::new(250, 1000)?);
        assert!(milliseconds(99.0) <= RationalTime::from_integer(60));
        assert_eq!(ease_label(TitleEase::EaseOut), "Ease Out");
        Ok(())
    }
}
