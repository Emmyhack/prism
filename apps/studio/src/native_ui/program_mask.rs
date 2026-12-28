//! Masks on the Program monitor (`docs/QUESTIONS.md`, "Masks"). The
//! selected clip's Mask effect is drawn over the paused picture where the
//! render puts it, and its handles move and size it. One drag is one undoable
//! edit, saved when the pointer is released.
//!
//! A mask's settings are fractions of the clip's fitted picture: the source
//! frame, cropped and then fitted into the sequence frame. Motion then
//! anchors, scales, rotates and positions that picture.
//! [`PictureMap`] follows the same steps as the renderer's transform filter, so
//! the outline lands on the masked edge.

#[path = "mask_follow.rs"]
mod follow;

use super::effects_ui::{first_sequence, is_video};
use super::{NativeExportRuntime, PrismStudio, media_tool, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::ClipRef;
use prism_project::{
    AnimatedProperty, Clip, ClipTransform, MediaAsset, Project, SequenceCanvas, VideoEffectKind,
};
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, channel};

/// The settings a drag changes: centre X, centre Y, width and height.
const SHAPE_SETTINGS: [usize; 4] = [0, 1, 2, 3];

/// A mask's position and size, as fractions of the fitted picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MaskShape {
    pub(super) center_x: f32,
    pub(super) center_y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl MaskShape {
    /// The shape kept within the effect's ranges.
    #[must_use]
    pub(super) fn clamped(self) -> Self {
        Self {
            center_x: self.center_x.clamp(0.0, 1.0),
            center_y: self.center_y.clamp(0.0, 1.0),
            width: self.width.clamp(0.0, 2.0),
            height: self.height.clamp(0.0, 2.0),
        }
    }
}

/// Where a point of a clip's fitted picture lands on the sequence frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PictureMap {
    /// The fitted picture's size in sequence pixels.
    picture: (f64, f64),
    canvas: (f64, f64),
    transform: ClipTransform,
}

impl PictureMap {
    /// The map for a `source` frame (width, height) under `transform` in a
    /// sequence of `canvas`; `None` for an empty frame.
    #[must_use]
    pub(super) fn new(
        source: (u32, u32),
        canvas: SequenceCanvas,
        transform: ClipTransform,
    ) -> Option<Self> {
        let cropped_width =
            f64::from(source.0) * f64::from(1.0 - transform.crop_left - transform.crop_right);
        let cropped_height =
            f64::from(source.1) * f64::from(1.0 - transform.crop_top - transform.crop_bottom);
        let (width, height) = (f64::from(canvas.width), f64::from(canvas.height));
        if cropped_width <= 0.0 || cropped_height <= 0.0 || width <= 0.0 || height <= 0.0 {
            return None;
        }
        // Fit inside the frame, keeping the picture's shape.
        let picture = if cropped_width / cropped_height > width / height {
            (width, width * cropped_height / cropped_width)
        } else {
            (height * cropped_width / cropped_height, height)
        };
        Some(Self {
            picture,
            canvas: (width, height),
            transform,
        })
    }

    /// The fitted picture's size in sequence pixels.
    #[must_use]
    pub(super) const fn picture(self) -> (f64, f64) {
        self.picture
    }

    /// The sequence frame's size in pixels.
    #[must_use]
    pub(super) const fn canvas(self) -> (f64, f64) {
        self.canvas
    }

    fn scale(self) -> (f64, f64) {
        (
            self.picture.0 * f64::from(self.transform.scale_x),
            self.picture.1 * f64::from(self.transform.scale_y),
        )
    }

    fn origin(self) -> (f64, f64) {
        (
            self.canvas.0 / 2.0 + f64::from(self.transform.position_x),
            self.canvas.1 / 2.0 + f64::from(self.transform.position_y),
        )
    }

    /// Sequence pixel for picture point (`u`, `v`), each 0 to 1 across it.
    #[must_use]
    pub(super) fn to_canvas(self, u: f64, v: f64) -> (f64, f64) {
        let (scale_x, scale_y) = self.scale();
        let x = (u - f64::from(self.transform.anchor_x)) * scale_x;
        let y = (v - f64::from(self.transform.anchor_y)) * scale_y;
        let (sin, cos) = f64::from(self.transform.rotation_degrees)
            .to_radians()
            .sin_cos();
        let (origin_x, origin_y) = self.origin();
        (origin_x + x * cos - y * sin, origin_y + x * sin + y * cos)
    }

    /// Picture point for sequence pixel (`x`, `y`); `None` when the picture
    /// is scaled to nothing.
    #[must_use]
    pub(super) fn to_picture(self, x: f64, y: f64) -> Option<(f64, f64)> {
        let (scale_x, scale_y) = self.scale();
        if scale_x.abs() < 1e-9 || scale_y.abs() < 1e-9 {
            return None;
        }
        let (origin_x, origin_y) = self.origin();
        let (x, y) = (x - origin_x, y - origin_y);
        let (sin, cos) = f64::from(self.transform.rotation_degrees)
            .to_radians()
            .sin_cos();
        Some((
            (x * cos + y * sin) / scale_x + f64::from(self.transform.anchor_x),
            (y * cos - x * sin) / scale_y + f64::from(self.transform.anchor_y),
        ))
    }
}

/// Points around a mask's edge, in picture fractions, at `size` times its
/// half sizes (1 is the edge, below 1 the inside of the feather). The mask
/// is the superellipse the renderer draws.
#[must_use]
pub(super) fn outline(shape: MaskShape, roundness: f32, size: f32) -> Vec<(f64, f64)> {
    const POINTS: u32 = 96;
    let exponent = 2.0 + (1.0 - f64::from(roundness.clamp(0.0, 1.0))) * 30.0;
    let half_width = f64::from(shape.width) / 2.0 * f64::from(size);
    let half_height = f64::from(shape.height) / 2.0 * f64::from(size);
    (0..POINTS)
        .map(|step| {
            let angle = std::f64::consts::TAU * f64::from(step) / f64::from(POINTS);
            let (sin, cos) = angle.sin_cos();
            let bend = |value: f64| value.signum() * value.abs().powf(2.0 / exponent);
            (
                f64::from(shape.center_x) + half_width * bend(cos),
                f64::from(shape.center_y) + half_height * bend(sin),
            )
        })
        .collect()
}

/// The selected clip's mask at the playhead.
#[derive(Clone, Debug)]
pub(super) struct MaskOverlay {
    clip: ClipRef,
    /// The mask's place in the clip's effect stack.
    effect: usize,
    /// The shape as the playhead shows it (keyframes evaluated).
    pub(super) shape: MaskShape,
    pub(super) roundness: f32,
    pub(super) feather: f32,
    pub(super) map: PictureMap,
    /// A shape setting is keyframed, so a drag sets keyframes at the
    /// playhead.
    pub(super) keyframed: bool,
}

/// A frame size looked up in the background: none when the file has no
/// picture or cannot be read.
type SizeLookup = Receiver<Option<(u32, u32)>>;

/// Source frame sizes by path, and the one being inspected.
#[derive(Default)]
pub(super) struct FrameSizes {
    sizes: BTreeMap<String, Option<(u32, u32)>>,
    pending: Option<(String, SizeLookup)>,
}

fn shape_of(kind: &VideoEffectKind) -> Option<(MaskShape, f32, f32)> {
    match *kind {
        VideoEffectKind::Mask {
            center_x,
            center_y,
            width,
            height,
            roundness,
            feather,
            ..
        } => Some((
            MaskShape {
                center_x,
                center_y,
                width,
                height,
            },
            roundness,
            feather,
        )),
        _ => None,
    }
}

/// The clip `reference` names in the active sequence.
fn find_clip(project: &Project, reference: ClipRef) -> Option<&Clip> {
    project
        .active_sequence_key()
        .and_then(|id| project.sequences.get(id))?
        .tracks
        .iter()
        .find(|track| track.id == reference.track_id)?
        .clips
        .iter()
        .find(|clip| clip.id == reference.clip_id)
}

/// The mask to show: the effect selected in Effect Controls when it is an
/// enabled Mask or Path Mask, otherwise the clip's first enabled one.
fn pick_mask(project: &Project, clip: &Clip, selected: i32) -> Option<usize> {
    let effects = project.clip_effects(clip.id);
    let usable = |index: &usize| {
        effects.get(*index).is_some_and(|effect| {
            effect.enabled
                && matches!(
                    effect.kind,
                    VideoEffectKind::Mask { .. } | VideoEffectKind::PathMask { .. }
                )
        })
    };
    usize::try_from(selected)
        .ok()
        .filter(usable)
        .or_else(|| (0..effects.len()).find(usable))
}

/// The selected clip's mask effect at the playhead, of either kind.
pub(super) struct MaskTarget {
    pub(super) clip: ClipRef,
    /// The mask's place in the clip's effect stack.
    pub(super) effect: usize,
    /// The effect with keyframes evaluated at the playhead.
    pub(super) kind: VideoEffectKind,
    /// The effect's settings that have keyframes, by index.
    pub(super) keyed: Vec<usize>,
    pub(super) map: PictureMap,
}

impl NativeExportRuntime {
    /// The selected video clip's Mask, when the paused playhead is on the
    /// clip and its frame size is known; the size of a new file is looked
    /// up in the background, so this is `None` until then.
    pub(super) fn program_mask(&self, ui: &PrismStudio) -> Option<MaskOverlay> {
        let target = self.mask_target(ui)?;
        let (shape, roundness, feather) = shape_of(&target.kind)?;
        Some(MaskOverlay {
            clip: target.clip,
            effect: target.effect,
            shape,
            roundness,
            feather,
            map: target.map,
            keyframed: target
                .keyed
                .iter()
                .any(|setting| SHAPE_SETTINGS.contains(setting)),
        })
    }

    /// The selected video clip's mask effect of either kind, under the same
    /// conditions as [`Self::program_mask`].
    pub(super) fn mask_target(&self, ui: &PrismStudio) -> Option<MaskTarget> {
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let (reference, clip, local_time, map) = self.selected_picture(project, ui)?;
        let effect = pick_mask(project, clip, ui.get_selected_effect())?;
        let kind = project
            .evaluate_clip_effects(clip, local_time)
            .get(effect)?
            .kind;
        let position = u8::try_from(effect).ok()?;
        let keyed = project
            .clip_keyframes(clip.id)
            .iter()
            .filter_map(|keyframe| match keyframe.property {
                AnimatedProperty::Effect { effect, setting } if effect == position => {
                    Some(usize::from(setting))
                }
                _ => None,
            })
            .collect();
        Some(MaskTarget {
            clip: reference,
            effect,
            kind,
            keyed,
            map,
        })
    }

    /// The selected video clip when the paused playhead is on it and its
    /// frame size is known, with the clip-local time and where its picture
    /// sits on the canvas.
    fn selected_picture<'a>(
        &self,
        project: &'a Project,
        ui: &PrismStudio,
    ) -> Option<(ClipRef, &'a Clip, RationalTime, PictureMap)> {
        if self.playing.get() {
            return None;
        }
        let sequence_id = first_sequence(project).ok()?;
        let reference = selection::clip_at(project, ui.get_selected_clip_index())
            .filter(|clip| is_video(project, sequence_id, *clip))?;
        let clip = find_clip(project, reference)?;
        let time = self.playhead.get();
        let end = clip.timeline_end().ok()?;
        if time < clip.timeline_start || time >= end {
            return None;
        }
        let local_time = time.checked_sub(clip.timeline_start).ok()?;
        let asset = project.media.get(&clip.media_id)?;
        // The mask moves with the picture, so its outline follows Stabilise.
        let source_time = project.clip_hold(clip.id).or_else(|| {
            project
                .clip_source_offset(clip, local_time)
                .and_then(|span| clip.source_start.checked_add(span).ok())
        })?;
        let map = PictureMap::new(
            self.frame_size(project, asset)?,
            project.sequence_canvas(sequence_id)?,
            super::preview::picture_transform(project, sequence_id, clip, local_time, source_time),
        )?;
        Some((reference, clip, local_time, map))
    }

    /// The selected video clip and where its picture sits, under the same
    /// conditions as [`Self::mask_target`] but with or without a mask.
    pub(super) fn selected_clip_picture(&self, ui: &PrismStudio) -> Option<(ClipRef, PictureMap)> {
        let project = self.project.borrow();
        let project = project.as_ref()?;
        self.selected_picture(project, ui)
            .map(|(reference, _, _, map)| (reference, map))
    }

    /// Saves a dragged mask `shape` as one undoable edit: a keyframe at
    /// the playhead for each keyframed setting, the stored value otherwise.
    pub(super) fn apply_program_mask(
        &self,
        ui: &PrismStudio,
        overlay: &MaskOverlay,
        shape: MaskShape,
    ) -> Result<(), String> {
        let shape = shape.clamped();
        self.save_mask_values(
            ui,
            (overlay.clip, overlay.effect),
            |shown| {
                let mut values = shown.to_vec();
                for (setting, value) in SHAPE_SETTINGS.into_iter().zip([
                    shape.center_x,
                    shape.center_y,
                    shape.width,
                    shape.height,
                ]) {
                    if let Some(slot) = values.get_mut(setting) {
                        *slot = value;
                    }
                }
                values
            },
            "Adjust mask",
        )
    }

    /// The width and height `asset` shows at: a nest's sequence frame, or
    /// the file's first video stream turned upright.
    /// The size of `asset`'s picture as preview and export draw it: in
    /// square pixels, its stored width times the pixel aspect in use
    /// (#656, #664). `None` until the file has been inspected.
    pub(super) fn frame_size(&self, project: &Project, asset: &MediaAsset) -> Option<(u32, u32)> {
        let (width, height) = self.stored_frame_size(project, asset)?;
        let aspect = prism_media::known_pixel_aspect(std::path::Path::new(&asset.source_path));
        Some((
            aspect.map_or(width, |aspect| aspect.square_width(width)),
            height,
        ))
    }

    /// The size of `asset`'s picture as stored in the file.
    fn stored_frame_size(&self, project: &Project, asset: &MediaAsset) -> Option<(u32, u32)> {
        if let Some(inner) = asset.nested_sequence() {
            let canvas = project.sequence_canvas(inner)?;
            return Some((canvas.width, canvas.height));
        }
        let mut sizes = self.frame_sizes.borrow_mut();
        if let Some((path, receiver)) = &sizes.pending
            && let Ok(size) = receiver.try_recv()
        {
            let path = path.clone();
            sizes.sizes.insert(path, size);
            sizes.pending = None;
        }
        if let Some(size) = sizes.sizes.get(&asset.source_path) {
            return *size;
        }
        if sizes.pending.is_none() {
            let (sender, receiver) = channel();
            let path = asset.source_path.clone();
            std::thread::spawn(move || {
                let _ = sender.send(probe_size(&path));
            });
            sizes.pending = Some((asset.source_path.clone(), receiver));
        }
        None
    }
}

/// The upright size of the file's first video stream.
fn probe_size(path: &str) -> Option<(u32, u32)> {
    let metadata = prism_media::FfprobeInspector::new(media_tool("ffprobe"))
        .inspect(std::path::Path::new(path))
        .ok()?;
    metadata
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            prism_media::StreamKind::Video(video) => {
                let size = (video.width?, video.height?);
                let quarter_turn = video
                    .rotation_degrees
                    .is_some_and(|degrees| degrees.rem_euclid(180) == 90);
                Some(if quarter_turn { (size.1, size.0) } else { size })
            }
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::{MaskShape, PictureMap, outline};
    use prism_project::{ClipTransform, SequenceCanvas};

    #[test]
    fn overlays_size_a_source_in_square_pixels() -> Result<(), Box<dyn std::error::Error>> {
        use crate::native_ui::NativeExportRuntime;
        let path = "/nowhere/overlay-hdv.m2t";
        let mut project = prism_project::Project::new("Overlay");
        let media_id = prism_core::MediaAssetId::new();
        prism_commands::CommandEngine::execute(
            &mut project,
            prism_commands::Command::ImportMedia {
                id: media_id,
                source_path: path.to_owned(),
            },
        )?;
        let asset = project.media.get(&media_id).ok_or("no asset")?.clone();
        let runtime = NativeExportRuntime::new(None, None);
        runtime
            .frame_sizes
            .borrow_mut()
            .sizes
            .insert(path.to_owned(), Some((1440, 1080)));
        assert_eq!(runtime.frame_size(&project, &asset), Some((1440, 1080)));
        // HDV's 4:3 pixels: the picture is 1920 wide, as preview draws it,
        // so it fills a 16:9 frame and a mask's corner lands at its edge.
        let hdv = prism_media::PixelAspect::new(4, 3);
        prism_media::set_pixel_aspect_overrides([(std::path::PathBuf::from(path), hdv)]);
        let size = runtime.frame_size(&project, &asset);
        prism_media::set_pixel_aspect_overrides([(std::path::PathBuf::from(path), None)]);
        assert_eq!(size, Some((1920, 1080)));
        let map = PictureMap::new(
            size.ok_or("no size")?,
            SequenceCanvas::new(1920, 1080)?,
            ClipTransform::default(),
        )
        .ok_or("no map")?;
        assert!(close(map.to_canvas(0.0, 0.0), (0.0, 0.0)));
        assert!(close(map.to_canvas(1.0, 1.0), (1920.0, 1080.0)));
        Ok(())
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    #[test]
    fn a_picture_fits_and_follows_its_motion() -> Result<(), Box<dyn std::error::Error>> {
        let canvas = SequenceCanvas::new(1920, 1080)?;
        // A 4:3 source fits by height: 1440 x 1080, centred.
        let map = PictureMap::new((640, 480), canvas, ClipTransform::default()).ok_or("no map")?;
        assert!(close(map.to_canvas(0.0, 0.0), (240.0, 0.0)));
        assert!(close(map.to_canvas(1.0, 1.0), (1680.0, 1080.0)));
        // Cropping top and bottom leaves a wide picture: it fits by width,
        // centred top to bottom.
        let cropped = ClipTransform {
            crop_top: 0.25,
            crop_bottom: 0.25,
            ..ClipTransform::default()
        };
        let map = PictureMap::new((1920, 1080), canvas, cropped).ok_or("no map")?;
        assert!(close(map.to_canvas(0.5, 0.0), (960.0, 270.0)));
        // Half size, a quarter turn clockwise, moved right 100 pixels.
        let moved = ClipTransform {
            scale_x: 0.5,
            scale_y: 0.5,
            rotation_degrees: 90.0,
            position_x: 100.0,
            ..ClipTransform::default()
        };
        let map = PictureMap::new((1920, 1080), canvas, moved).ok_or("no map")?;
        // The right edge's middle turns to below the centre.
        assert!(close(map.to_canvas(1.0, 0.5), (1060.0, 540.0 + 480.0)));
        let back = map.to_picture(1060.0, 1020.0).ok_or("no inverse")?;
        assert!(close(back, (1.0, 0.5)));
        Ok(())
    }

    #[test]
    fn the_outline_is_the_rendered_shape() {
        let shape = MaskShape {
            center_x: 0.5,
            center_y: 0.5,
            width: 0.4,
            height: 0.2,
        };
        let ellipse = outline(shape, 1.0, 1.0);
        assert!(close(ellipse[0], (0.7, 0.5)));
        assert!(close(ellipse[24], (0.5, 0.6)));
        // Halfway round the corner a rectangle reaches the corner.
        let rectangle = outline(shape, 0.0, 1.0);
        let (x, y) = rectangle[12];
        assert!(x > 0.69 && y > 0.59);
        // The feather's inner edge is the same shape, smaller.
        assert!(close(outline(shape, 1.0, 0.5)[0], (0.6, 0.5)));
        assert_eq!(
            MaskShape {
                center_x: -0.2,
                center_y: 1.5,
                width: 3.0,
                height: -1.0,
            }
            .clamped(),
            MaskShape {
                center_x: 0.0,
                center_y: 1.0,
                width: 2.0,
                height: 0.0,
            }
        );
    }
}
