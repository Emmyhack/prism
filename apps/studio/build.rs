//! Build-time compilation for the Slint interface; the egui build
//! (`docs/decisions/ADR-015-egui.md`) has nothing to compile here.

#[allow(clippy::unnecessary_wraps)] // Fallible only in the Slint build.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "slint-ui")]
    slint_build::compile("ui/studio.slint")?;
    Ok(())
}
