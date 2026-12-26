//! Adjustment layers on the GPU (`docs/QUESTIONS.md`, "Colour adjustment
//! layers on the GPU (#556)", "Wider colour grades (#560)" and "Masked
//! colour grades (#562)"). An adjustment clip whose enabled effects only
//! map each colour to another, perhaps within masks, reaches the GPU as a
//! colour table and a coverage picture: `FFmpeg` runs the clip's colour
//! effects once over every colour, as the export graph runs them over the
//! picture beneath, and draws its masks once on a white frame; the GPU
//! looks each pixel of the stack up and lays the result back through the
//! coverage. A keyframed clip has a window, and so a table and a mask, per
//! frame; the parts the next frames need are built ahead on a few threads,
//! and a part is kept while frames still use it.

use super::adjustment_export::AdjustmentWindow;
use super::{ExportError, SequenceExportPlan};
use prism_core::LutId;
use prism_gpu::{ColourTable, Picture};
use prism_project::{VideoEffect, VideoEffectKind};
use prism_timeline::RationalTime;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;

/// An adjustment layer's effects as the GPU applies them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdjustmentGrade {
    /// The colour effects' `FFmpeg` filters, for
    /// [`adjustment_colour_table`]; empty when none is enabled.
    pub filters: String,
    /// The layer's whole `FFmpeg` stack, whose alpha [`adjustment_mask`]
    /// draws as the masks' coverage, or `None` when the layer has no mask
    /// and covers the whole frame.
    pub mask: Option<String>,
}

/// `effects` as a grade the GPU can apply, or `None` when an enabled effect
/// is neither one [`maps_colours`] accepts nor a mask over the whole layer.
/// A mask that limits the next effect changes only that effect's area,
/// which a single table and coverage cannot carry, so it is declined unless
/// nothing follows it (it then limits nothing).
#[must_use]
pub fn adjustment_grade(
    effects: &[VideoEffect],
    luts: &BTreeMap<LutId, String>,
) -> Option<AdjustmentGrade> {
    let enabled: Vec<VideoEffect> = effects
        .iter()
        .filter(|effect| effect.enabled)
        .copied()
        .collect();
    // The colour filters keep each mask's place as the conversion to RGBA
    // it starts with: between two colour effects that convert to YUV, that
    // round trip changes the colours, so the table must make it too.
    let (mut filters, mut masks, mut colours) = (String::new(), Vec::new(), false);
    for (index, effect) in enabled.iter().enumerate() {
        if effect.kind.can_limit_next() {
            if effect.limits_next {
                if index + 1 < enabled.len() {
                    return None;
                }
            } else {
                masks.push(*effect);
                filters.push_str(",format=rgba");
            }
        } else if maps_colours(&effect.kind) {
            let compiled =
                prism_render::ffmpeg_effect_filters(&[*effect], 1.0, luts, &format!("fx{index}"));
            colours |= !compiled.is_empty();
            filters.push_str(&compiled);
        } else {
            return None;
        }
    }
    // The coverage is drawn through the whole stack, so the alpha takes the
    // colour effects' own conversions as the export graph's does; only the
    // masks change it, and the same way whatever the picture.
    let mask = (!masks.is_empty())
        .then(|| prism_render::ffmpeg_effect_filters(&enabled, 1.0, luts, "fx"))
        .filter(|filters| !filters.is_empty());
    Some(AdjustmentGrade {
        filters: if colours { filters } else { String::new() },
        mask,
    })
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
    let (table, diagnostics) = scratch_files("grade");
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

/// What [`adjustment_mask`] draws: a layer's stack and the canvas size.
pub type MaskKey = (String, u32, u32);

/// The coverage of an adjustment layer's masks on a `key`-sized canvas:
/// `key`'s stack (from [`adjustment_grade`]) run by `ffmpeg` on an opaque
/// white frame, whose alpha only the masks change and the same way over any
/// picture, as the export graph runs the stack. Written to a file, not a
/// pipe, for the reason [`adjustment_colour_table`] gives.
///
/// # Errors
///
/// [`ExportError`] when `FFmpeg` cannot be run or fails.
pub fn adjustment_mask(ffmpeg: &Path, key: &MaskKey) -> Result<Picture, ExportError> {
    let (filters, width, height) = key;
    let (picture, diagnostics) = scratch_files("mask");
    let built = (|| -> Result<Picture, ExportError> {
        let status = Command::new(ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .arg(format!("color=c=white:s={width}x{height}:r=1"))
            .arg("-filter_complex")
            .arg(format!("[0:v:0]format=rgba{filters},format=rgba[out]"))
            .args([
                "-map",
                "[out]",
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
            ])
            .arg(&picture)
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
        Picture::new(*width, *height, std::fs::read(&picture)?)
            .ok_or(ExportError::InvalidOutput("a mask is the wrong size"))
    })();
    let _ = std::fs::remove_file(&picture);
    let _ = std::fs::remove_file(&diagnostics);
    built
}

/// A fresh pair of temporary paths for one `FFmpeg` run's output and
/// diagnostics.
pub(super) fn scratch_files(kind: &str) -> (PathBuf, PathBuf) {
    static MADE: AtomicU64 = AtomicU64::new(0);
    let stem = std::env::temp_dir().join(format!(
        "prism-{kind}-{}-{}",
        std::process::id(),
        MADE.fetch_add(1, Ordering::Relaxed)
    ));
    (stem.with_extension("raw"), stem.with_extension("log"))
}

/// Parts of grades (colour tables or masks) built by `FFmpeg` on threads of
/// their own: those the coming frames need are started ahead, at most
/// [`ahead`] at once, and a part is kept while frames still need it.
pub struct GradeBuilds<K, T> {
    ffmpeg: PathBuf,
    build: fn(&Path, &K) -> Result<T, ExportError>,
    ready: HashMap<K, T>,
    building: HashMap<K, Receiver<Result<T, ExportError>>>,
}

impl<K, T> GradeBuilds<K, T>
where
    K: Clone + Eq + Hash + Send + 'static,
    T: Clone + Send + 'static,
{
    /// No parts yet; `build` makes one with `ffmpeg`.
    #[must_use]
    pub fn new(ffmpeg: &Path, build: fn(&Path, &K) -> Result<T, ExportError>) -> Self {
        Self {
            ffmpeg: ffmpeg.to_owned(),
            build,
            ready: HashMap::new(),
            building: HashMap::new(),
        }
    }

    /// Keeps only the parts `wanted` lists and starts building those not
    /// yet made, in order.
    pub fn prepare(&mut self, wanted: &[K]) {
        self.ready.retain(|key, _| wanted.contains(key));
        // A build no longer wanted finishes on its own; its part is dropped.
        self.building.retain(|key, _| wanted.contains(key));
        for key in wanted {
            if self.building.len() >= ahead() {
                break;
            }
            if self.ready.contains_key(key) || self.building.contains_key(key) {
                continue;
            }
            let (sender, receiver) = std::sync::mpsc::channel();
            let (ffmpeg, build, job) = (self.ffmpeg.clone(), self.build, key.clone());
            std::thread::spawn(move || {
                let _ = sender.send(build(&ffmpeg, &job));
            });
            self.building.insert(key.clone(), receiver);
        }
    }

    /// The part for `key`, waiting for its build, or building it now.
    ///
    /// # Errors
    ///
    /// [`ExportError`] when the build fails.
    pub fn get(&mut self, key: &K) -> Result<T, ExportError> {
        if let Some(part) = self.ready.get(key) {
            return Ok(part.clone());
        }
        let part = match self.building.remove(key) {
            Some(building) => building
                .recv()
                .map_err(|_| ExportError::InvalidOutput("a grade part was never built"))??,
            None => (self.build)(&self.ffmpeg, key)?,
        };
        self.ready.insert(key.clone(), part.clone());
        Ok(part)
    }
}

/// Whether every adjustment window in `plan` is a grade the GPU can apply.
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
    effects: AdjustmentGrade,
}

/// The adjustment windows of each track and the parts they need.
pub(super) struct Grades {
    tracks: Vec<Vec<Grade>>,
    size: (u32, u32),
    tables: GradeBuilds<String, ColourTable>,
    masks: GradeBuilds<MaskKey, Picture>,
}

impl Grades {
    /// The grades of `plan`'s tracks on a `size` canvas; windows that change
    /// nothing (no enabled colour effect, or transparent) are left out.
    pub(super) fn new(
        ffmpeg: &Path,
        plan: &SequenceExportPlan,
        size: (u32, u32),
    ) -> Result<Self, ExportError> {
        let grade = |window: &AdjustmentWindow| -> Result<Option<Grade>, ExportError> {
            let grade = adjustment_grade(&window.effects, &plan.luts).ok_or(
                ExportError::InvalidOutput("an adjustment the GPU cannot apply"),
            )?;
            if grade.filters.is_empty() || window.opacity <= 0.0 {
                return Ok(None);
            }
            Ok(Some(Grade {
                start: window.timeline_start,
                end: window.timeline_start.checked_add(window.duration)?,
                opacity: window.opacity,
                effects: grade,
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
            tracks,
            size,
            tables: GradeBuilds::new(ffmpeg, |ffmpeg, filters: &String| {
                adjustment_colour_table(ffmpeg, filters)
            }),
            masks: GradeBuilds::new(ffmpeg, adjustment_mask),
        })
    }

    fn at(&self, track: usize, time: RationalTime) -> Option<&Grade> {
        self.tracks
            .get(track)?
            .iter()
            .find(|grade| grade.start <= time && time < grade.end)
    }

    fn mask_key(&self, mask: &str) -> MaskKey {
        (mask.to_owned(), self.size.0, self.size.1)
    }

    /// Starts building the parts `times` need and lets go of those they no
    /// longer need.
    pub(super) fn prepare(&mut self, times: &[RationalTime]) {
        let (mut tables, mut masks) = (Vec::new(), Vec::new());
        for &time in times {
            for track in 0..self.tracks.len() {
                let Some(grade) = self.at(track, time).map(|grade| grade.effects.clone()) else {
                    continue;
                };
                if !tables.contains(&grade.filters) {
                    tables.push(grade.filters);
                }
                if let Some(mask) = grade.mask.map(|mask| self.mask_key(&mask))
                    && !masks.contains(&mask)
                {
                    masks.push(mask);
                }
            }
        }
        self.tables.prepare(&tables);
        self.masks.prepare(&masks);
    }

    /// Track `track`'s grade at `time`: its table, opacity and mask.
    pub(super) fn grade(
        &mut self,
        track: usize,
        time: RationalTime,
    ) -> Result<Option<(ColourTable, f32, Option<Picture>)>, ExportError> {
        let Some((grade, opacity)) = self
            .at(track, time)
            .map(|grade| (grade.effects.clone(), grade.opacity))
        else {
            return Ok(None);
        };
        let table = self.tables.get(&grade.filters)?;
        let mask = match grade.mask {
            Some(mask) => Some(self.masks.get(&self.mask_key(&mask))?),
            None => None,
        };
        Ok(Some((table, opacity, mask)))
    }
}

/// How many parts are built at once, and how many frames ahead: half the
/// cores, from two to six (a table build is one `FFmpeg` and 48 MiB).
#[must_use]
pub fn ahead() -> usize {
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
    fn only_effects_that_map_colours_make_a_grade() -> Result<(), &'static str> {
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
        let filters =
            |effects: &[VideoEffect]| adjustment_grade(effects, &luts).map(|grade| grade.filters);
        assert_eq!(filters(&[]).as_deref(), Some(""));
        assert!(filters(&[warm]).is_some_and(|grade| !grade.is_empty()));
        // A bypassed effect is left out.
        assert_eq!(filters(&[bypassed, warm]), filters(&[warm]));
        assert_eq!(filters(&[warm, blur]), None);
        // On the RGBA stack, exposure and Black & White map colours too
        // (#560).
        let grey = VideoEffect::new(VideoEffectKind::BlackAndWhite);
        assert!(filters(&[brighter, grey]).is_some());
        // A mask over the whole layer is its coverage, apart from the
        // colours (#562).
        let mask = VideoEffect::new(VideoEffectKind::Mask {
            center_x: 0.5,
            center_y: 0.5,
            width: 0.5,
            height: 0.5,
            roundness: 1.0,
            feather: 0.1,
            invert: 0.0,
        });
        let masked = adjustment_grade(&[mask, grey], &luts).ok_or("a masked grade")?;
        assert_eq!(
            Some(masked.filters),
            filters(&[grey]).map(|grey| format!(",format=rgba{grey}"))
        );
        assert!(masked.mask.is_some_and(|mask| mask.contains("alphamerge")));
        assert_eq!(
            adjustment_grade(&[grey], &luts).and_then(|grade| grade.mask),
            None
        );
        // A mask limiting the next effect is not, unless it limits nothing.
        let mut limiting = mask;
        limiting.limits_next = true;
        assert_eq!(adjustment_grade(&[limiting, grey], &luts), None);
        assert!(
            adjustment_grade(&[grey, limiting], &luts).is_some_and(|grade| grade.mask.is_none())
        );
        Ok(())
    }
}
