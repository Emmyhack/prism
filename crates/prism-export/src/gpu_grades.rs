//! Adjustment layers in the GPU export (`docs/QUESTIONS.md`, "Colour
//! adjustment layers on the GPU (#556)", and "Wider colour grades (#560)").
//! An adjustment clip whose enabled effects only map each colour to another
//! reaches the GPU as a colour
//! table: `FFmpeg` runs the clip's effects once over every colour, as the
//! export graph runs them over the picture beneath, and the GPU looks each
//! pixel of the stack up. A keyframed clip has a window, and so a table, per
//! frame; the tables the next frames need are built ahead on a few threads,
//! and a table is kept while frames still use it.

use super::adjustment_export::AdjustmentWindow;
use super::{ExportError, SequenceExportPlan};
use prism_core::LutId;
use prism_gpu::ColourTable;
use prism_project::{VideoEffect, VideoEffectKind};
use prism_timeline::RationalTime;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;

/// The `FFmpeg` filters of `effects` as a colour grade the GPU can apply, or
/// `None` when an enabled effect is not one [`maps_colours`] accepts. An
/// empty string when no effect is enabled.
#[must_use]
pub fn adjustment_grade(effects: &[VideoEffect], luts: &BTreeMap<LutId, String>) -> Option<String> {
    let enabled: Vec<VideoEffect> = effects
        .iter()
        .filter(|effect| effect.enabled)
        .copied()
        .collect();
    if !enabled.iter().all(|effect| maps_colours(&effect.kind)) {
        return None;
    }
    Some(prism_render::ffmpeg_effect_filters(
        &enabled, 1.0, luts, "fx",
    ))
}

/// Whether `kind`, run by `FFmpeg` on RGBA as an adjustment layer's effects
/// run over the stack, changes each pixel by its colour alone and keeps its
/// alpha, so a colour table carries it exactly (`docs/QUESTIONS.md`, "Wider
/// colour grades (#560)"; checked in `tests/grades.rs`). Masks are not:
/// they, and so whatever they limit, are declined.
const fn maps_colours(kind: &VideoEffectKind) -> bool {
    matches!(
        kind,
        VideoEffectKind::BasicColor { .. }
            | VideoEffectKind::Curves { .. }
            | VideoEffectKind::Tone { .. }
            | VideoEffectKind::ColorWheels { .. }
            | VideoEffectKind::BlackAndWhite
            | VideoEffectKind::ColourMatch { .. }
            | VideoEffectKind::HslSecondary { .. }
            | VideoEffectKind::HueSaturation { .. }
            | VideoEffectKind::Lut { .. }
            | VideoEffectKind::Invert { .. }
            | VideoEffectKind::Posterize { .. }
            | VideoEffectKind::Tint { .. }
            | VideoEffectKind::Gamma { .. }
            | VideoEffectKind::Vibrance { .. }
    )
}

/// The colour table of `grade` (from [`adjustment_grade`]): its filters run
/// by `ffmpeg` over every colour, in RGBA as the export graph runs them over
/// the stack.
///
/// `FFmpeg` writes the table and its diagnostics to files, not pipes: on
/// macOS a pipe is made close-on-exec only after it is opened, so a decoder
/// or encoder started meanwhile on another thread can inherit its write end
/// and hold it open for the whole export, and reading the pipe to its end
/// would then never finish.
///
/// # Errors
///
/// [`ExportError`] when `FFmpeg` cannot be run or fails.
pub fn adjustment_colour_table(ffmpeg: &Path, grade: &str) -> Result<ColourTable, ExportError> {
    static BUILT: AtomicU64 = AtomicU64::new(0);
    let stem = std::env::temp_dir().join(format!(
        "prism-grade-{}-{}",
        std::process::id(),
        BUILT.fetch_add(1, Ordering::Relaxed)
    ));
    let (table, diagnostics) = (stem.with_extension("rgb"), stem.with_extension("log"));
    let built = (|| -> Result<ColourTable, ExportError> {
        let status = Command::new(ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .arg(ColourTable::FFMPEG_SOURCE)
            .arg("-filter_complex")
            .arg(format!("[0:v:0]format=rgba{grade},format=rgb24[out]"))
            .args([
                "-map",
                "[out]",
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
            ])
            .arg(&table)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&diagnostics)?)
            .status()?;
        if !status.success() {
            return Err(ExportError::Encoder {
                status: status.code().unwrap_or(-1),
                stderr: std::fs::read_to_string(&diagnostics).unwrap_or_default(),
            });
        }
        ColourTable::from_rgb24(std::fs::read(&table)?).ok_or(ExportError::InvalidOutput(
            "a colour table is the wrong size",
        ))
    })();
    let _ = std::fs::remove_file(&table);
    let _ = std::fs::remove_file(&diagnostics);
    built
}

/// Whether every adjustment window in `plan` is a colour grade.
pub(super) fn all_colour(plan: &SequenceExportPlan) -> bool {
    plan.video_tracks
        .iter()
        .flat_map(|track| &track.adjustments)
        .all(|window| adjustment_grade(&window.effects, &plan.luts).is_some())
}

/// One window that changes the picture.
struct Grade {
    start: RationalTime,
    end: RationalTime,
    opacity: f32,
    filters: String,
}

/// The adjustment windows of each track and the tables they need.
pub(super) struct Grades {
    ffmpeg: PathBuf,
    tracks: Vec<Vec<Grade>>,
    ready: HashMap<String, ColourTable>,
    building: HashMap<String, Receiver<Result<ColourTable, ExportError>>>,
}

impl Grades {
    /// The grades of `plan`'s tracks; windows that change nothing (no
    /// enabled effect, or transparent) are left out.
    pub(super) fn new(ffmpeg: &Path, plan: &SequenceExportPlan) -> Result<Self, ExportError> {
        let grade = |window: &AdjustmentWindow| -> Result<Option<Grade>, ExportError> {
            let filters = adjustment_grade(&window.effects, &plan.luts).ok_or(
                ExportError::InvalidOutput("an adjustment that is not a colour grade"),
            )?;
            if filters.is_empty() || window.opacity <= 0.0 {
                return Ok(None);
            }
            Ok(Some(Grade {
                start: window.timeline_start,
                end: window.timeline_start.checked_add(window.duration)?,
                opacity: window.opacity,
                filters,
            }))
        };
        let tracks = plan
            .video_tracks
            .iter()
            .map(|track| {
                track
                    .adjustments
                    .iter()
                    .filter_map(|window| grade(window).transpose())
                    .collect()
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            ffmpeg: ffmpeg.to_owned(),
            tracks,
            ready: HashMap::new(),
            building: HashMap::new(),
        })
    }

    fn at(&self, track: usize, time: RationalTime) -> Option<&Grade> {
        self.tracks
            .get(track)?
            .iter()
            .find(|grade| grade.start <= time && time < grade.end)
    }

    /// Starts building the tables `times` need, at most [`ahead`] at once,
    /// and lets go of tables they no longer need.
    pub(super) fn prepare(&mut self, times: &[RationalTime]) {
        let mut needed: Vec<String> = Vec::new();
        for &time in times {
            for track in 0..self.tracks.len() {
                if let Some(grade) = self.at(track, time)
                    && !needed.contains(&grade.filters)
                {
                    needed.push(grade.filters.clone());
                }
            }
        }
        self.ready.retain(|filters, _| needed.contains(filters));
        for filters in needed {
            if self.building.len() >= ahead() {
                break;
            }
            if self.ready.contains_key(&filters) || self.building.contains_key(&filters) {
                continue;
            }
            let (sender, receiver) = std::sync::mpsc::channel();
            let (ffmpeg, grade) = (self.ffmpeg.clone(), filters.clone());
            std::thread::spawn(move || {
                let _ = sender.send(adjustment_colour_table(&ffmpeg, &grade));
            });
            self.building.insert(filters, receiver);
        }
    }

    /// Track `track`'s grade at `time`: its table and opacity.
    pub(super) fn grade(
        &mut self,
        track: usize,
        time: RationalTime,
    ) -> Result<Option<(ColourTable, f32)>, ExportError> {
        let Some((filters, opacity)) = self
            .at(track, time)
            .map(|grade| (grade.filters.clone(), grade.opacity))
        else {
            return Ok(None);
        };
        if let Some(table) = self.ready.get(&filters) {
            return Ok(Some((table.clone(), opacity)));
        }
        let table = match self.building.remove(&filters) {
            Some(building) => building
                .recv()
                .map_err(|_| ExportError::InvalidOutput("a colour table was never built"))??,
            None => adjustment_colour_table(&self.ffmpeg, &filters)?,
        };
        self.ready.insert(filters, table.clone());
        Ok(Some((table, opacity)))
    }
}

/// How many tables are built at once, and how many frames ahead: half the
/// cores, from two to six (each build is one `FFmpeg` and 48 MiB).
pub(super) fn ahead() -> usize {
    std::thread::available_parallelism()
        .map_or(2, |cores| cores.get() / 2)
        .clamp(2, 6)
}

#[cfg(test)]
mod tests {
    use super::adjustment_grade;
    use prism_project::{VideoEffect, VideoEffectKind};
    use std::collections::BTreeMap;

    #[test]
    fn only_effects_that_map_colours_make_a_grade() {
        let luts = BTreeMap::new();
        let warm = VideoEffect::new(VideoEffectKind::BasicColor {
            exposure: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.5,
            tint: 0.0,
        });
        let brighter = VideoEffect::new(VideoEffectKind::BasicColor {
            exposure: 0.5,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
            tint: 0.0,
        });
        let blur = VideoEffect::new(VideoEffectKind::GaussianBlur { radius: 4.0 });
        let mut bypassed = blur;
        bypassed.enabled = false;
        assert_eq!(adjustment_grade(&[], &luts).as_deref(), Some(""));
        assert!(adjustment_grade(&[warm], &luts).is_some_and(|grade| !grade.is_empty()));
        // A bypassed effect is left out.
        assert_eq!(
            adjustment_grade(&[bypassed, warm], &luts),
            adjustment_grade(&[warm], &luts)
        );
        assert_eq!(adjustment_grade(&[warm, blur], &luts), None);
        // On the RGBA stack, exposure and Black & White map colours too
        // (#560).
        let grey = VideoEffect::new(VideoEffectKind::BlackAndWhite);
        assert!(adjustment_grade(&[brighter, grey], &luts).is_some());
        // A mask, and so what it limits, is not a grade.
        let mut mask = VideoEffect::new(VideoEffectKind::Mask {
            center_x: 0.5,
            center_y: 0.5,
            width: 0.5,
            height: 0.5,
            roundness: 1.0,
            feather: 0.1,
            invert: 0.0,
        });
        assert_eq!(adjustment_grade(&[mask, grey], &luts), None);
        mask.limits_next = true;
        assert_eq!(adjustment_grade(&[mask, grey], &luts), None);
    }
}
