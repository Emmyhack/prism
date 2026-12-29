//! Custom guides on the Program picture (`docs/QUESTIONS.md`, "Custom
//! guides (#712)"): each guide a line across it; unlocked, a guide drags
//! along the picture, and dragging it off the picture removes it.

use super::{Studio, theme};
use crate::view_preferences::Guide;
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2};

/// How close to a guide, in points, the pointer must be to grab it.
const GRAB: f32 = 4.0;

/// The guides' colour: Prism's accent.
const GUIDE: Color32 = theme::ACCENT;

/// `guide` placed at `pos` on `picture`, or `None` when `pos` is off it.
fn moved(guide: Guide, picture: Rect, pos: egui::Pos2) -> Option<Guide> {
    if !picture.expand(GRAB).contains(pos) {
        return None;
    }
    let at = if guide.vertical {
        (pos.x - picture.left()) / picture.width()
    } else {
        (pos.y - picture.top()) / picture.height()
    };
    Some(Guide {
        vertical: guide.vertical,
        at: at.clamp(0.0, 1.0),
    })
}

fn line(guide: Guide, picture: Rect) -> [egui::Pos2; 2] {
    if guide.vertical {
        let x = picture.left() + guide.at * picture.width();
        [pos2(x, picture.top()), pos2(x, picture.bottom())]
    } else {
        let y = picture.top() + guide.at * picture.height();
        [pos2(picture.left(), y), pos2(picture.right(), y)]
    }
}

impl Studio {
    /// Draws the guides over `picture` and lets unlocked ones be dragged.
    pub(super) fn program_guides(&self, ui: &Ui, picture: Rect) {
        if !self.ui.get_custom_guides_shown() || picture.width() < 8.0 || picture.height() < 8.0 {
            return;
        }
        let guides = self.ui.get_custom_guides();
        if guides.is_empty() {
            return;
        }
        #[cfg(test)]
        {
            self.probe.borrow_mut().guide_picture = Some(picture);
        }
        let locked = self.ui.get_custom_guides_locked();
        let painter = ui.painter().with_clip_rect(picture);
        let mut changed: Option<Vec<Guide>> = None;
        for (index, guide) in guides.iter().enumerate() {
            let [from, to] = line(*guide, picture);
            let mut shown = *guide;
            let mut active = false;
            if !locked {
                let hit = Rect::from_two_pos(from, to).expand(GRAB);
                let response = ui
                    .interact(hit, ui.id().with(("program-guide", index)), Sense::drag())
                    .on_hover_cursor(if guide.vertical {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::ResizeVertical
                    });
                let latest = ui.input(|input| input.pointer.latest_pos());
                active = response.hovered() || response.dragged();
                if response.dragged()
                    && let Some(pos) = latest
                    && let Some(place) = moved(*guide, picture, pos)
                {
                    shown = place;
                }
                if response.drag_stopped() {
                    let mut next = guides.clone();
                    match latest.and_then(|pos| moved(*guide, picture, pos)) {
                        Some(place) => next[index] = place,
                        None => {
                            next.remove(index);
                        }
                    }
                    changed = Some(next);
                }
                let place = format!("{:.1}%", shown.at * 100.0);
                response.on_hover_text(format!(
                    "{}\n{}",
                    crate::i18n::tr_with(
                        if shown.vertical {
                            "Vertical guide {}"
                        } else {
                            "Horizontal guide {}"
                        },
                        &place,
                    ),
                    crate::i18n::tr("Drag to move · drag off the picture to remove")
                ));
            }
            let [from, to] = line(shown, picture);
            painter.line_segment(
                [from, to],
                Stroke::new(
                    if active { 1.5 } else { 1.0 },
                    if active { theme::TEXT_STRONG } else { GUIDE },
                ),
            );
        }
        if let Some(next) = changed {
            let removed = next.len() < guides.len();
            self.ui.set_custom_guides(next);
            if removed {
                self.ui.set_feedback("Removed the guide".into());
            }
        }
    }
}
