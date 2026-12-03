//! A development aid for the egui port (`docs/decisions/ADR-015-egui.md`):
//! with `PRISM_EGUI_SCREENSHOT=<file.ppm>` set, Studio captures its own
//! window once the interface has settled, writes it as a binary PPM (no image
//! library needed; `sips -s format png` converts it on macOS) and quits.
//! `PRISM_EGUI_WORKSPACE` (HOME, IMPORT, EDIT or EXPORT) picks the screen.

use std::io::Write;
use std::path::PathBuf;

/// Frames to draw before capturing, so fonts and layout have settled.
const SETTLE_FRAMES: u32 = 10;

pub(super) struct Capture {
    path: PathBuf,
    frames: u32,
    requested: bool,
}

impl Capture {
    /// The capture asked for by the environment, if any.
    pub(super) fn from_env() -> Option<Self> {
        std::env::var_os("PRISM_EGUI_SCREENSHOT").map(|path| Self {
            path: PathBuf::from(path),
            frames: 0,
            requested: false,
        })
    }

    /// The workspace to show first, if the environment names one.
    pub(super) fn workspace() -> Option<String> {
        std::env::var("PRISM_EGUI_WORKSPACE").ok()
    }

    /// Call once per frame: requests the screenshot when settled, then writes
    /// it and closes the window.
    pub(super) fn step(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        ctx.request_repaint();
        if !self.requested && self.frames >= SETTLE_FRAMES {
            self.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let image = ctx.input(|input| {
            input.raw.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            if let Err(error) = write_ppm(&self.path, &image) {
                eprintln!("Prism Studio: could not write the screenshot: {error}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn write_ppm(path: &std::path::Path, image: &egui::ColorImage) -> std::io::Result<()> {
    let [width, height] = image.size;
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    write!(file, "P6\n{width} {height}\n255\n")?;
    for pixel in &image.pixels {
        file.write_all(&[pixel.r(), pixel.g(), pixel.b()])?;
    }
    file.flush()
}
