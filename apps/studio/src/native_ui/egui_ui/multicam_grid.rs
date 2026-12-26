//! The Program monitor's multicam angle grid (`docs/QUESTIONS.md`,
//! "Multicam (#508)"): over a multicam clip, every angle at the playhead
//! fills the left of the monitor and the picture the right. Clicking an
//! angle switches to it, or during playback cuts to it, like keys 1 to 9.

use super::{Studio, theme};
use crate::i18n::{tr, tr_with};
use crate::native_ui::multicam_grid::AngleTile;
use crate::native_ui::multicam_ui::ANGLE_COMMANDS;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// The tile's picture shape.
const ASPECT: f32 = 16.0 / 9.0;

/// Columns and rows for `count` angles: 2 × 2 up to four, else 3 × 3.
pub(super) const fn grid_shape(count: usize) -> (usize, usize) {
    if count <= 4 { (2, 2) } else { (3, 3) }
}

impl Studio {
    /// Draws the angle grid in the left half of `well` when a multicam clip
    /// is under the playhead; returns the room left for the picture.
    pub(super) fn program_angle_grid(&self, ui: &mut Ui, well: Rect) -> Rect {
        self.probe.borrow_mut().angle_tiles.clear();
        let (Some(tiles), Some((names, current))) = (
            self.runtime.angle_tiles(),
            self.runtime.switch_angle_menu(&self.ui),
        ) else {
            return well;
        };
        if tiles.len() != names.len() {
            return well;
        }
        let split = well.left() + well.width() / 2.0;
        let grid = Rect::from_min_max(well.min, pos2(split, well.bottom())).shrink(6.0);
        let (columns, rows) = grid_shape(tiles.len());
        #[allow(clippy::cast_precision_loss)]
        let cell = vec2(grid.width() / columns as f32, grid.height() / rows as f32);
        let playing = self.runtime.playing.get();
        for (index, (tile, name)) in tiles.iter().zip(&names).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let origin = pos2(
                grid.left() + (index % columns) as f32 * cell.x,
                grid.top() + (index / columns) as f32 * cell.y,
            );
            let area = Rect::from_min_size(origin, cell).shrink(3.0);
            let size = if area.width() / area.height() > ASPECT {
                vec2(area.height() * ASPECT, area.height())
            } else {
                vec2(area.width(), area.width() / ASPECT)
            };
            let rect = Rect::from_center_size(area.center(), size);
            self.probe.borrow_mut().angle_tiles.push(rect);
            let response = ui
                .interact(rect, ui.id().with(("angle", index)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if playing {
                    tr_with("Cut to angle {} at the playhead", &(index + 1).to_string())
                } else {
                    tr_with("Switch to angle {}", &(index + 1).to_string())
                });
            let painter = ui.painter();
            painter.rect_filled(rect, 2.0, Color32::BLACK);
            match tile {
                AngleTile::Frame(image) => {
                    self.textures.contain(ui, image, rect);
                }
                AngleTile::NotRecording | AngleTile::Unavailable => {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        if matches!(tile, AngleTile::NotRecording) {
                            tr("Not recording")
                        } else {
                            tr("No frame")
                        },
                        theme::font(11.0),
                        theme::text_dim(),
                    );
                }
            }
            let band = Rect::from_min_size(rect.min, vec2(rect.width(), 18.0));
            painter.rect_filled(band, 0.0, Color32::from_black_alpha(150));
            super::widgets::text_elided(
                painter,
                band.left() + 6.0,
                band.center().y,
                &format!("{} · {name}", index + 1),
                theme::font(11.0),
                theme::TEXT_STRONG,
                band.width() - 12.0,
            );
            let stroke = if index == current {
                Stroke::new(2.0, theme::ACCENT)
            } else if response.hovered() {
                Stroke::new(1.0, theme::ACCENT_TEXT)
            } else {
                Stroke::new(1.0, theme::border())
            };
            painter.rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
            if response.clicked()
                && let Some(command) = ANGLE_COMMANDS.get(index)
            {
                self.ui.set_focused_panel("program".into());
                self.ui.invoke_command_invoked((*command).into());
            }
        }
        ui.painter()
            .vline(split, well.y_range(), Stroke::new(1.0, theme::divider()));
        Rect::from_min_max(pos2(split, well.top()), well.max)
    }
}

#[cfg(test)]
mod tests {
    use super::grid_shape;

    #[test]
    fn up_to_four_angles_make_two_by_two_and_more_three_by_three() {
        assert_eq!(grid_shape(2), (2, 2));
        assert_eq!(grid_shape(4), (2, 2));
        assert_eq!(grid_shape(5), (3, 3));
        assert_eq!(grid_shape(9), (3, 3));
    }
}
