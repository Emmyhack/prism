//! Studio's SVG icons (`assets/icons`, white strokes tinted when drawn) and
//! the Prism mark, rasterized with resvg at the screen's pixel density and
//! cached as textures.

use std::cell::RefCell;
use std::collections::HashMap;

/// Every icon in `assets/icons`, by file name.
const ICONS: &[(&str, &[u8])] = &[
    (
        "append",
        include_bytes!("../../../../../assets/icons/append.svg"),
    ),
    (
        "arrow-right",
        include_bytes!("../../../../../assets/icons/arrow-right.svg"),
    ),
    (
        "camera",
        include_bytes!("../../../../../assets/icons/camera.svg"),
    ),
    (
        "chevron-down",
        include_bytes!("../../../../../assets/icons/chevron-down.svg"),
    ),
    (
        "chevron-right",
        include_bytes!("../../../../../assets/icons/chevron-right.svg"),
    ),
    (
        "close",
        include_bytes!("../../../../../assets/icons/close.svg"),
    ),
    (
        "delete",
        include_bytes!("../../../../../assets/icons/delete.svg"),
    ),
    (
        "duplicate",
        include_bytes!("../../../../../assets/icons/duplicate.svg"),
    ),
    (
        "export",
        include_bytes!("../../../../../assets/icons/export.svg"),
    ),
    (
        "extract",
        include_bytes!("../../../../../assets/icons/extract.svg"),
    ),
    ("eye", include_bytes!("../../../../../assets/icons/eye.svg")),
    (
        "eye-off",
        include_bytes!("../../../../../assets/icons/eye-off.svg"),
    ),
    (
        "file",
        include_bytes!("../../../../../assets/icons/file.svg"),
    ),
    ("fit", include_bytes!("../../../../../assets/icons/fit.svg")),
    (
        "folder-open",
        include_bytes!("../../../../../assets/icons/folder-open.svg"),
    ),
    (
        "hand",
        include_bytes!("../../../../../assets/icons/hand.svg"),
    ),
    (
        "home",
        include_bytes!("../../../../../assets/icons/home.svg"),
    ),
    (
        "import",
        include_bytes!("../../../../../assets/icons/import.svg"),
    ),
    (
        "insert",
        include_bytes!("../../../../../assets/icons/insert.svg"),
    ),
    (
        "lift",
        include_bytes!("../../../../../assets/icons/lift.svg"),
    ),
    (
        "group",
        include_bytes!("../../../../../assets/icons/group.svg"),
    ),
    (
        "link",
        include_bytes!("../../../../../assets/icons/link.svg"),
    ),
    (
        "lock",
        include_bytes!("../../../../../assets/icons/lock.svg"),
    ),
    (
        "magnet",
        include_bytes!("../../../../../assets/icons/magnet.svg"),
    ),
    (
        "mark-in",
        include_bytes!("../../../../../assets/icons/mark-in.svg"),
    ),
    (
        "mark-out",
        include_bytes!("../../../../../assets/icons/mark-out.svg"),
    ),
    (
        "marker",
        include_bytes!("../../../../../assets/icons/marker.svg"),
    ),
    (
        "new-project",
        include_bytes!("../../../../../assets/icons/new-project.svg"),
    ),
    (
        "next-edit",
        include_bytes!("../../../../../assets/icons/next-edit.svg"),
    ),
    (
        "next-frame",
        include_bytes!("../../../../../assets/icons/next-frame.svg"),
    ),
    (
        "overwrite",
        include_bytes!("../../../../../assets/icons/overwrite.svg"),
    ),
    ("pen", include_bytes!("../../../../../assets/icons/pen.svg")),
    (
        "play",
        include_bytes!("../../../../../assets/icons/play.svg"),
    ),
    (
        "previous-edit",
        include_bytes!("../../../../../assets/icons/previous-edit.svg"),
    ),
    (
        "previous-frame",
        include_bytes!("../../../../../assets/icons/previous-frame.svg"),
    ),
    (
        "progress",
        include_bytes!("../../../../../assets/icons/progress.svg"),
    ),
    (
        "rate-stretch",
        include_bytes!("../../../../../assets/icons/rate-stretch.svg"),
    ),
    (
        "razor",
        include_bytes!("../../../../../assets/icons/razor.svg"),
    ),
    (
        "redo",
        include_bytes!("../../../../../assets/icons/redo.svg"),
    ),
    (
        "retry",
        include_bytes!("../../../../../assets/icons/retry.svg"),
    ),
    (
        "ripple",
        include_bytes!("../../../../../assets/icons/ripple.svg"),
    ),
    (
        "rolling",
        include_bytes!("../../../../../assets/icons/rolling.svg"),
    ),
    (
        "safe-guides",
        include_bytes!("../../../../../assets/icons/safe-guides.svg"),
    ),
    (
        "save",
        include_bytes!("../../../../../assets/icons/save.svg"),
    ),
    (
        "save-as",
        include_bytes!("../../../../../assets/icons/save-as.svg"),
    ),
    (
        "search",
        include_bytes!("../../../../../assets/icons/search.svg"),
    ),
    (
        "selection",
        include_bytes!("../../../../../assets/icons/selection.svg"),
    ),
    (
        "slide",
        include_bytes!("../../../../../assets/icons/slide.svg"),
    ),
    (
        "slip",
        include_bytes!("../../../../../assets/icons/slip.svg"),
    ),
    (
        "stop",
        include_bytes!("../../../../../assets/icons/stop.svg"),
    ),
    (
        "sync-lock",
        include_bytes!("../../../../../assets/icons/sync-lock.svg"),
    ),
    (
        "track-select",
        include_bytes!("../../../../../assets/icons/track-select.svg"),
    ),
    (
        "text",
        include_bytes!("../../../../../assets/icons/text.svg"),
    ),
    (
        "trim",
        include_bytes!("../../../../../assets/icons/trim.svg"),
    ),
    (
        "undo",
        include_bytes!("../../../../../assets/icons/undo.svg"),
    ),
    (
        "unlink",
        include_bytes!("../../../../../assets/icons/unlink.svg"),
    ),
    (
        "unlock",
        include_bytes!("../../../../../assets/icons/unlock.svg"),
    ),
    (
        "workspaces",
        include_bytes!("../../../../../assets/icons/workspaces.svg"),
    ),
    (
        "zoom-in",
        include_bytes!("../../../../../assets/icons/zoom-in.svg"),
    ),
    (
        "zoom-out",
        include_bytes!("../../../../../assets/icons/zoom-out.svg"),
    ),
    (
        "prism",
        include_bytes!("../../../../../assets/brand/prism-icon.svg"),
    ),
];

/// Rasterized icons, by name and pixel size.
#[derive(Default)]
pub(super) struct Icons {
    textures: RefCell<HashMap<(&'static str, u32), egui::TextureHandle>>,
}

impl Icons {
    /// Icon `name` as a texture for drawing `points` across, or `None` for an
    /// unknown name or unreadable SVG.
    pub(super) fn get(
        &self,
        ctx: &egui::Context,
        name: &'static str,
        points: f32,
    ) -> Option<egui::TextureHandle> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let pixels = (points * ctx.pixels_per_point()).ceil().max(1.0) as u32;
        if let Some(texture) = self.textures.borrow().get(&(name, pixels)) {
            return Some(texture.clone());
        }
        let svg = ICONS.iter().find(|(icon, _)| *icon == name)?.1;
        let image = rasterize(svg, pixels)?;
        let texture = ctx.load_texture(
            format!("icon:{name}:{pixels}"),
            image,
            egui::TextureOptions::LINEAR,
        );
        self.textures
            .borrow_mut()
            .insert((name, pixels), texture.clone());
        Some(texture)
    }
}

fn rasterize(svg: &[u8], pixels: u32) -> Option<egui::ColorImage> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(pixels, pixels)?;
    let size = tree.size();
    #[allow(clippy::cast_precision_loss)]
    let scale = pixels as f32 / size.width().max(size.height());
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let edge = usize::try_from(pixels).ok()?;
    Some(egui::ColorImage::from_rgba_premultiplied(
        [edge, edge],
        pixmap.data(),
    ))
}

#[cfg(test)]
mod tests {
    use super::{ICONS, rasterize};

    #[test]
    fn every_icon_rasterizes_with_visible_pixels() -> Result<(), String> {
        for (name, svg) in ICONS {
            let image = rasterize(svg, 32).ok_or(format!("{name} does not rasterize"))?;
            assert_eq!(image.size, [32, 32], "{name}");
            assert!(
                image.pixels.iter().any(|pixel| pixel.a() > 0),
                "{name} is blank"
            );
        }
        Ok(())
    }
}
