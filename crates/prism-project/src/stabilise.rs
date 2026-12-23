//! Stabilise (`docs/QUESTIONS.md`, "Stabilise"). A source is analysed once
//! (its camera path, stored with the project and tied to the source's
//! fingerprint); a clip's Stabilise effect turns that path into a
//! correction for each frame, which goes on top of the clip's Motion as one
//! transform, so every renderer draws it with no new code.

use crate::{Clip, ClipTransform, Project, VideoEffectKind};
use prism_core::{ClipId, MediaAssetId};
use prism_effects::stabilise::{FrameMotion, corrections, crop_zoom};
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The most frames one analysis holds: ten hours at 120 frames a second.
pub const MAX_ANALYSED_FRAMES: usize = 4_320_000;

/// Smoothing 1 spreads the camera's movement over this many seconds (the
/// Gaussian's sigma).
const FULL_SMOOTHING_SECONDS: f64 = 2.0;

/// How one source's camera moves, measured once.
#[derive(Clone, Debug, PartialEq)]
pub struct StabilisationAnalysis {
    /// The source's fingerprint when it was analysed (`<sha256>:<bytes>`);
    /// a different file needs analysing again.
    pub source_fingerprint: String,
    /// The analysed picture's size in pixels, the source's shape.
    pub width: u32,
    /// See `width`.
    pub height: u32,
    /// How long each source frame lasts.
    pub frame_duration: RationalTime,
    /// Where each source frame's content sits relative to the first, in
    /// analysed pixels and clockwise radians: x, y and angle.
    pub path: Vec<[f32; 3]>,
}

impl StabilisationAnalysis {
    /// Whether the analysis is usable: a picture, a positive frame length,
    /// at least one frame and no more than [`MAX_ANALYSED_FRAMES`], and
    /// finite numbers.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.frame_duration.is_positive()
            && !self.path.is_empty()
            && self.path.len() <= MAX_ANALYSED_FRAMES
            && !self.source_fingerprint.is_empty()
            && self.path.iter().flatten().all(|value| value.is_finite())
    }

    /// The source frame showing at `source_time`, kept within the path.
    #[must_use]
    pub fn frame_at(&self, source_time: RationalTime) -> usize {
        let frame = self.frame_duration.as_seconds_f64();
        let index = (source_time.as_seconds_f64() / frame + 1e-6).floor();
        if index <= 0.0 {
            return 0;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let index = index as usize;
        index.min(self.path.len() - 1)
    }
}

/// A clip's Stabilise settings: its first enabled Stabilise effect's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StabiliseSettings {
    /// 0 to 1, as the effect stores it.
    pub smoothing: f32,
    /// Whether the picture zooms in to hide its edges.
    pub crop: bool,
}

/// One clip's corrections over the source frames it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipStabilisation {
    /// The source frame the first correction is for.
    first: usize,
    corrections: Vec<FrameMotion>,
    /// The zoom that hides the edges, or 1 without crop.
    zoom: f32,
    frame_duration: RationalTime,
    analysed: (f32, f32),
    path_frames: usize,
}

impl ClipStabilisation {
    /// The zoom every frame of the clip gets.
    #[must_use]
    pub const fn zoom(&self) -> f32 {
        self.zoom
    }

    /// The correction for the source frame at `source_time`, in analysed
    /// pixels and clockwise radians.
    #[must_use]
    pub fn correction_at(&self, source_time: RationalTime) -> FrameMotion {
        let frame = self.frame_duration.as_seconds_f64();
        let index = (source_time.as_seconds_f64() / frame + 1e-6).floor();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let index = if index <= 0.0 { 0 } else { index as usize };
        let index = index.min(self.path_frames - 1);
        let offset = index.saturating_sub(self.first);
        self.corrections
            .get(offset)
            .or_else(|| self.corrections.last())
            .copied()
            .unwrap_or_default()
    }

    /// `transform` with the correction for `source_time` on top: the
    /// picture fitted in a `canvas` of `width` × `height` pixels is first
    /// steadied about its centre, then placed by Motion. Exact when the
    /// clip's scale is the same across and down; otherwise the turn is
    /// applied as if it were.
    #[must_use]
    pub fn apply(
        &self,
        transform: ClipTransform,
        source_time: RationalTime,
        canvas: (u32, u32),
    ) -> ClipTransform {
        let correction = self.correction_at(source_time);
        let (fitted_width, fitted_height, per_pixel) = self.fitted(transform, canvas);
        let (dx, dy) = (correction.dx * per_pixel, correction.dy * per_pixel);
        let (sin, cos) = correction.angle.sin_cos();
        // The anchor, from the picture's centre, in fitted pixels.
        let (ax, ay) = (
            (transform.anchor_x - 0.5) * fitted_width,
            (transform.anchor_y - 0.5) * fitted_height,
        );
        // Where the steadied picture puts the anchor, less where it was.
        let moved = (
            dx + self.zoom * (cos * ax - sin * ay) - ax,
            dy + self.zoom * (sin * ax + cos * ay) - ay,
        );
        // Through Motion's scale and turn into output pixels.
        let (scaled_x, scaled_y) = (moved.0 * transform.scale_x, moved.1 * transform.scale_y);
        let (motion_sin, motion_cos) = transform.rotation_degrees.to_radians().sin_cos();
        ClipTransform {
            position_x: transform.position_x + motion_cos * scaled_x - motion_sin * scaled_y,
            position_y: transform.position_y + motion_sin * scaled_x + motion_cos * scaled_y,
            scale_x: transform.scale_x * self.zoom,
            scale_y: transform.scale_y * self.zoom,
            rotation_degrees: transform.rotation_degrees + correction.angle.to_degrees(),
            ..transform
        }
    }

    /// The cropped picture's size once fitted in `canvas`, and fitted
    /// pixels per analysed pixel.
    #[allow(clippy::cast_precision_loss)]
    fn fitted(&self, transform: ClipTransform, (width, height): (u32, u32)) -> (f32, f32, f32) {
        let shown_width =
            self.analysed.0 * (1.0 - transform.crop_left - transform.crop_right).max(1e-3);
        let shown_height =
            self.analysed.1 * (1.0 - transform.crop_top - transform.crop_bottom).max(1e-3);
        let fit = (width as f32 / shown_width).min(height as f32 / shown_height);
        (shown_width * fit, shown_height * fit, fit)
    }
}

/// Recently made corrections, so a renderer asking frame by frame does not
/// smooth the whole path each time.
type Recent = Vec<(StabiliseKey, Arc<ClipStabilisation>)>;
static RECENT: Mutex<Recent> = Mutex::new(Vec::new());
const RECENT_LIMIT: usize = 16;

/// What a clip's corrections depend on.
#[derive(Clone, Debug, PartialEq)]
struct StabiliseKey {
    media: MediaAssetId,
    fingerprint: String,
    frames: usize,
    smoothing: u32,
    crop: bool,
    range: (usize, usize),
}

impl Project {
    /// Every stored analysis, by source.
    #[must_use]
    pub const fn stabilisation_analyses(&self) -> &BTreeMap<MediaAssetId, StabilisationAnalysis> {
        &self.stabilisation_analyses
    }

    /// The analysis of `media`, if it has one.
    #[must_use]
    pub fn stabilisation_analysis(&self, media: MediaAssetId) -> Option<&StabilisationAnalysis> {
        self.stabilisation_analyses.get(&media)
    }

    /// Stores or, with `None`, forgets the analysis of `media`.
    pub fn set_stabilisation_analysis(
        &mut self,
        media: MediaAssetId,
        analysis: Option<StabilisationAnalysis>,
    ) {
        match analysis {
            Some(analysis) => {
                self.stabilisation_analyses.insert(media, analysis);
            }
            None => {
                self.stabilisation_analyses.remove(&media);
            }
        }
    }

    /// The clip's Stabilise settings: its first enabled Stabilise effect,
    /// keyframes ignored.
    #[must_use]
    pub fn clip_stabilise(&self, clip: ClipId) -> Option<StabiliseSettings> {
        self.clip_effects(clip)
            .iter()
            .filter(|effect| effect.enabled)
            .find_map(|effect| match effect.kind {
                VideoEffectKind::Stabilise { smoothing, crop } => Some(StabiliseSettings {
                    smoothing,
                    crop: crop >= 0.5,
                }),
                _ => None,
            })
    }

    /// The clip's corrections, when it has an enabled Stabilise effect and
    /// its source has been analysed. The crop zoom covers the source frames
    /// the clip shows.
    #[must_use]
    pub fn clip_stabilisation(&self, clip: &Clip) -> Option<Arc<ClipStabilisation>> {
        let settings = self.clip_stabilise(clip.id)?;
        let analysis = self.stabilisation_analysis(clip.media_id)?;
        let first = analysis.frame_at(clip.source_start);
        let last = clip
            .source_start
            .checked_add(clip.source_duration)
            .ok()
            .and_then(|end| end.checked_sub(analysis.frame_duration).ok())
            .map_or(first, |end| analysis.frame_at(end))
            .max(first);
        let key = StabiliseKey {
            media: clip.media_id,
            fingerprint: analysis.source_fingerprint.clone(),
            frames: analysis.path.len(),
            smoothing: settings.smoothing.to_bits(),
            crop: settings.crop,
            range: (first, last),
        };
        if let Ok(recent) = RECENT.lock()
            && let Some((_, found)) = recent.iter().find(|(known, _)| *known == key)
        {
            return Some(Arc::clone(found));
        }
        let made = Arc::new(make(analysis, settings, first, last));
        if let Ok(mut recent) = RECENT.lock() {
            if recent.len() >= RECENT_LIMIT {
                recent.remove(0);
            }
            recent.push((key, Arc::clone(&made)));
        }
        Some(made)
    }

    /// `transform` with the clip's stabilisation for `source_time` on top,
    /// for a sequence `canvas` of width × height pixels; `transform`
    /// unchanged without one.
    #[must_use]
    pub fn stabilised_transform(
        &self,
        clip: &Clip,
        transform: ClipTransform,
        source_time: RationalTime,
        canvas: (u32, u32),
    ) -> ClipTransform {
        self.clip_stabilisation(clip)
            .map_or(transform, |stabilisation| {
                stabilisation.apply(transform, source_time, canvas)
            })
    }

    pub(crate) fn validate_stabilisation(&self) -> Result<(), crate::ProjectValidationError> {
        for (media, analysis) in &self.stabilisation_analyses {
            if !self.media.contains_key(media) || !analysis.is_valid() {
                return Err(crate::ProjectValidationError::InvalidStabilisation);
            }
        }
        Ok(())
    }
}

/// The corrections for source frames `first` to `last`, smoothing over a
/// window around them so the ends of the clip are smoothed as its middle.
fn make(
    analysis: &StabilisationAnalysis,
    settings: StabiliseSettings,
    first: usize,
    last: usize,
) -> ClipStabilisation {
    let sigma = settings.smoothing.clamp(0.0, 1.0) * {
        #[allow(clippy::cast_possible_truncation)]
        let frames = (FULL_SMOOTHING_SECONDS / analysis.frame_duration.as_seconds_f64()) as f32;
        frames
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let reach = (sigma * 3.0).ceil() as usize + 1;
    let start = first.saturating_sub(reach);
    let end = (last + reach).min(analysis.path.len() - 1);
    let window = &analysis.path[start..=end];
    let all = corrections(window, sigma);
    let kept: Vec<FrameMotion> = all[first - start..=last - start].to_vec();
    #[allow(clippy::cast_precision_loss)]
    let analysed = (analysis.width as f32, analysis.height as f32);
    ClipStabilisation {
        first,
        zoom: if settings.crop {
            crop_zoom(&kept, analysed.0, analysed.1)
        } else {
            1.0
        },
        corrections: kept,
        frame_duration: analysis.frame_duration,
        analysed,
        path_frames: analysis.path.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MediaAsset, VideoEffect};

    fn analysis(path: Vec<[f32; 3]>) -> StabilisationAnalysis {
        StabilisationAnalysis {
            source_fingerprint: "abc:1".to_owned(),
            width: 320,
            height: 180,
            frame_duration: RationalTime::new(1, 30).unwrap_or(RationalTime::ZERO),
            path,
        }
    }

    fn clip(media: MediaAssetId, start: i64, frames: i64) -> Clip {
        Clip {
            id: ClipId::new(),
            media_id: media,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::new(start, 30).unwrap_or(RationalTime::ZERO),
            source_duration: RationalTime::new(frames, 30).unwrap_or(RationalTime::ZERO),
            speed: crate::NORMAL_SPEED,
            transform: ClipTransform::default(),
        }
    }

    fn project_with(path: Vec<[f32; 3]>, kind: &VideoEffectKind) -> (Project, Clip) {
        let mut project = Project::new("Steady");
        let media = MediaAssetId::new();
        project.media.insert(
            media,
            MediaAsset {
                id: media,
                source_path: "/shaky.mp4".to_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
        project.set_stabilisation_analysis(media, Some(analysis(path)));
        let clip = clip(media, 10, 60);
        project.set_clip_effects(clip.id, vec![VideoEffect::new(*kind)]);
        (project, clip)
    }

    /// A path that shakes 4 analysed pixels left and right every frame.
    fn shaky() -> Vec<[f32; 3]> {
        (0..120)
            .map(|index| [if index % 2 == 0 { 4.0 } else { -4.0 }, 0.0, 0.0])
            .collect()
    }

    #[test]
    fn a_shake_is_corrected_and_the_edges_hidden() -> Result<(), &'static str> {
        let (project, clip) = project_with(
            shaky(),
            &VideoEffectKind::Stabilise {
                smoothing: 0.5,
                crop: 1.0,
            },
        );
        let stabilisation = project
            .clip_stabilisation(&clip)
            .ok_or("no stabilisation")?;
        // Frame 20 sits 4 pixels right, so it moves back about 4.
        let at = |frame| RationalTime::new(frame, 30).unwrap_or(RationalTime::ZERO);
        let fix = stabilisation.correction_at(at(20));
        assert!((fix.dx + 4.0).abs() < 0.2, "{fix:?}");
        assert!((stabilisation.correction_at(at(21)).dx - 4.0).abs() < 0.2);
        // A 4-pixel correction of a 320-wide picture needs 164 / 160 zoom.
        assert!(
            (stabilisation.zoom() - 164.0 / 160.0).abs() < 0.01,
            "{}",
            stabilisation.zoom()
        );
        // On a 1920 × 1080 canvas the picture is fitted 6 times larger, so
        // the move is about 24 output pixels.
        let moved =
            project.stabilised_transform(&clip, ClipTransform::default(), at(20), (1920, 1080));
        assert!((moved.position_x + 24.0).abs() < 1.5, "{moved:?}");
        assert!((moved.scale_x - stabilisation.zoom()).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn without_smoothing_crop_or_the_effect_nothing_moves() {
        let (still, clip) = project_with(
            shaky(),
            &VideoEffectKind::Stabilise {
                smoothing: 0.0,
                crop: 0.0,
            },
        );
        let time = RationalTime::new(20, 30).unwrap_or(RationalTime::ZERO);
        let transform = ClipTransform::default();
        assert_eq!(
            still.stabilised_transform(&clip, transform, time, (1920, 1080)),
            transform
        );
        let (none, clip) = project_with(shaky(), &VideoEffectKind::BlackAndWhite);
        assert!(none.clip_stabilisation(&clip).is_none());
        assert_eq!(
            none.stabilised_transform(&clip, transform, time, (1920, 1080)),
            transform
        );
    }

    #[test]
    fn the_correction_follows_motion() {
        // A correction of 10 pixels right, under a clip turned a quarter
        // turn and doubled, moves the picture 20 pixels down.
        let stabilisation = ClipStabilisation {
            first: 0,
            corrections: vec![FrameMotion {
                dx: 10.0,
                dy: 0.0,
                angle: 0.0,
            }],
            zoom: 1.0,
            frame_duration: RationalTime::new(1, 30).unwrap_or(RationalTime::ZERO),
            analysed: (100.0, 100.0),
            path_frames: 1,
        };
        let motion = ClipTransform {
            scale_x: 2.0,
            scale_y: 2.0,
            rotation_degrees: 90.0,
            ..ClipTransform::default()
        };
        let moved = stabilisation.apply(motion, RationalTime::ZERO, (100, 100));
        assert!(
            moved.position_x.abs() < 1e-3 && (moved.position_y - 20.0).abs() < 1e-3,
            "{moved:?}"
        );
        // With the anchor off-centre a zoom moves the anchor too.
        let zoomed = ClipStabilisation {
            zoom: 1.5,
            corrections: vec![FrameMotion::default()],
            ..stabilisation
        };
        let corner = ClipTransform {
            anchor_x: 1.0,
            ..ClipTransform::default()
        };
        let moved = zoomed.apply(corner, RationalTime::ZERO, (100, 100));
        assert!((moved.position_x - 25.0).abs() < 1e-3, "{moved:?}");
    }

    #[test]
    fn an_analysis_must_be_whole() {
        let mut bad = analysis(vec![[0.0, f32::NAN, 0.0]]);
        assert!(!bad.is_valid());
        bad.path = Vec::new();
        assert!(!bad.is_valid());
        assert!(analysis(vec![[0.0; 3]]).is_valid());
        // An analysis of media the project does not hold is refused.
        let mut project = Project::new("Orphan");
        project.set_stabilisation_analysis(MediaAssetId::new(), Some(analysis(vec![[0.0; 3]])));
        assert!(project.validate().is_err());
    }
}
