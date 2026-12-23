//! Path masks as `FFmpeg` filters (`docs/QUESTIONS.md`, "Masks", step 2).
//! The path is drawn once into a small grey picture of the mask's coverage,
//! in picture fractions, saved under the temporary folder by a hash of the
//! shape. The filter graph reads that picture with `movie`, scales it to the
//! clip's picture and multiplies it into the clip's alpha. A one-frame input
//! is held for the whole clip, so the picture is drawn once per shape, not
//! once per frame.
//!
//! A path of several shapes (step 10) is drawn shape by shape, each with
//! the mask's feather and expansion on its own edge, and the shapes are
//! combined in order by their modes before the whole is inverted.
//!
//! Each point's own feather adds to the mask's at that point and blends
//! along the edge to the next point's, so one stretch of the edge can be
//! soft while the rest stays sharp (`docs/QUESTIONS.md`, "Compositing
//! (#505)").

use super::effects::filter_path;
use prism_project::{MaskPoint, MaskShapes, ShapeMode, VideoEffectKind, flatten_feathered_path};
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

/// Width and height of the coverage picture. It is stretched to the clip's
/// picture, as the path's fractions are.
const RASTER: usize = 400;

/// Straight pieces per bezier curve.
const CURVE_STEPS: u32 = 12;

/// A path mask's shapes and edge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PathMaskShape<'a> {
    pub(crate) points: &'a [MaskPoint],
    /// How the points form shapes; they must use every point.
    pub(crate) shapes: MaskShapes,
    pub(crate) feather: f32,
    pub(crate) expansion: f32,
    pub(crate) invert: f32,
}

impl PathMaskShape<'_> {
    fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        "prism-path-mask-2".hash(&mut hasher);
        self.shapes.hash(&mut hasher);
        for value in self
            .points
            .iter()
            .flat_map(|point| point.values().into_iter().chain([point.feather]))
            .chain([self.feather, self.expansion, self.invert])
        {
            value.to_bits().hash(&mut hasher);
        }
        hasher.finish()
    }
}

/// One corner of a shape's outline: x and y in picture fractions, and the
/// point feather there.
type Corner = (f64, f64, f64);

/// A shape's closed outline.
type Outline = [Corner];

/// Whether picture point (`x`, `y`) is inside the closed `outline` (even-odd).
fn inside(outline: &Outline, x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut previous = outline.last().copied().unwrap_or_default();
    for &point in outline {
        if (point.1 > y) != (previous.1 > y) {
            let crossing =
                point.0 + (y - point.1) * (previous.0 - point.0) / (previous.1 - point.1);
            if x < crossing {
                inside = !inside;
            }
        }
        previous = point;
    }
    inside
}

/// Distance from (`x`, `y`) to the nearest edge of the closed `outline`,
/// and the point feather at that nearest place.
fn distance(outline: &Outline, x: f64, y: f64) -> (f64, f64) {
    let mut nearest = (f64::INFINITY, 0.0);
    let mut previous = outline.last().copied().unwrap_or_default();
    for &point in outline {
        let (dx, dy) = (point.0 - previous.0, point.1 - previous.1);
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            (((x - previous.0) * dx + (y - previous.1) * dy) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let away = (x - previous.0 - t * dx).hypot(y - previous.1 - t * dy);
        if away < nearest.0 {
            nearest = (away, previous.2 + (point.2 - previous.2) * t);
        }
        previous = point;
    }
    nearest
}

/// How much of one shape's `outline` covers (`x`, `y`), 0 to 1, with the
/// edge grown by `expansion` and softened over `feather` plus the point
/// feather nearest.
fn shape_amount(outline: &Outline, (x, y): (f64, f64), feather: f64, expansion: f64) -> f64 {
    let within = inside(outline, x, y);
    let feathered = outline.iter().any(|corner| corner.2 > 0.0);
    if feather <= 0.0 && expansion == 0.0 && !feathered {
        return if within { 1.0 } else { 0.0 };
    }
    // Signed: positive inside the grown or shrunk edge.
    let (edge, own) = distance(outline, x, y);
    let feather = feather + own.max(0.0);
    let signed = if within { edge } else { -edge } + expansion;
    if feather > 0.0 {
        0.5 - 0.5 * (std::f64::consts::PI * (signed / feather).clamp(0.0, 1.0)).cos()
    } else if signed >= 0.0 {
        1.0
    } else {
        0.0
    }
}

/// The mask's coverage, 0 to 255, row by row over a [`RASTER`]-square grid.
pub(crate) fn coverage(shape: &PathMaskShape<'_>) -> Vec<u8> {
    let outlines: Vec<(Vec<Corner>, ShapeMode)> = shape
        .shapes
        .shapes()
        .into_iter()
        .filter_map(|(range, mode)| {
            shape
                .points
                .get(range)
                .map(|points| (flatten_feathered_path(points, CURVE_STEPS), mode))
        })
        .collect();
    let feather = f64::from(shape.feather.max(0.0));
    let expansion = f64::from(shape.expansion);
    let invert = f64::from(shape.invert.clamp(0.0, 1.0));
    #[allow(clippy::cast_precision_loss)]
    let size = RASTER as f64;
    let mut pixels = Vec::with_capacity(RASTER * RASTER);
    for row in 0..RASTER {
        #[allow(clippy::cast_precision_loss)]
        let y = (row as f64 + 0.5) / size;
        for column in 0..RASTER {
            #[allow(clippy::cast_precision_loss)]
            let x = (column as f64 + 0.5) / size;
            // The first shape adds to nothing, so it is the start.
            let amount = outlines.iter().fold(0.0, |kept, (outline, mode)| {
                mode.combine(kept, shape_amount(outline, (x, y), feather, expansion))
            });
            let kept = amount * (1.0 - invert) + (1.0 - amount) * invert;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            pixels.push((kept * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    pixels
}

/// The coverage picture for `shape` in `folder`, drawn if it is not there
/// yet; `None` when it cannot be written.
fn coverage_file(folder: &Path, shape: &PathMaskShape<'_>) -> Option<PathBuf> {
    let file = folder.join(format!("{:016x}.pgm", shape.key()));
    if file.is_file() {
        return Some(file);
    }
    std::fs::create_dir_all(folder).ok()?;
    let mut bytes = format!("P5\n{RASTER} {RASTER}\n255\n").into_bytes();
    bytes.extend(coverage(shape));
    // Written whole, then renamed, so a reader never sees half a file.
    let partial = folder.join(format!(
        "{:016x}.{}.partial",
        shape.key(),
        std::process::id()
    ));
    std::fs::write(&partial, bytes).ok()?;
    std::fs::rename(&partial, &file).ok()?;
    Some(file)
}

/// Appends `kind`, when it is a path mask, to `chain`; `labels` prefixes
/// its graph links.
pub(crate) fn path_mask_effect(chain: &mut String, labels: &str, kind: &VideoEffectKind) {
    if let VideoEffectKind::PathMask {
        points,
        count,
        feather,
        expansion,
        invert,
        shapes,
    } = *kind
    {
        path_mask(
            chain,
            labels,
            &PathMaskShape {
                points: &points[..usize::from(count).min(points.len())],
                shapes,
                feather,
                expansion,
                invert,
            },
        );
    }
}

/// Appends the path mask to `chain`; `labels` prefixes its graph links.
/// Nothing is added when the coverage picture cannot be written.
pub(crate) fn path_mask(chain: &mut String, labels: &str, shape: &PathMaskShape<'_>) {
    let folder = std::env::temp_dir().join("prism-masks");
    let Some(file) = coverage_file(&folder, shape) else {
        return;
    };
    let _ = write!(
        chain,
        ",format=rgba,split=3[{labels}a][{labels}r][{labels}c];\
         movie=filename={},format=gray[{labels}m];\
         [{labels}m][{labels}r]scale=rw:rh[{labels}s];\
         [{labels}a]alphaextract[{labels}k];\
         [{labels}k][{labels}s]blend=all_mode=multiply[{labels}n];\
         [{labels}c][{labels}n]alphamerge",
        filter_path(&file.to_string_lossy())
    );
}

#[cfg(test)]
mod tests {
    use super::{PathMaskShape, RASTER, coverage, coverage_file};
    use prism_project::{DEFAULT_PATH_POINTS, MaskPoint, MaskShapes, ShapeMode};

    fn at(pixels: &[u8], x: f64, y: f64) -> u8 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (column, row) = ((x * 400.0) as usize, (y * 400.0) as usize);
        pixels[row * RASTER + column]
    }

    #[test]
    fn coverage_fills_the_path_with_a_soft_edge() {
        let square = [
            MaskPoint::corner(0.25, 0.25),
            MaskPoint::corner(0.75, 0.25),
            MaskPoint::corner(0.75, 0.75),
            MaskPoint::corner(0.25, 0.75),
        ];
        let hard = PathMaskShape {
            points: &square,
            shapes: MaskShapes::one(4),
            feather: 0.0,
            expansion: 0.0,
            invert: 0.0,
        };
        let pixels = coverage(&hard);
        assert_eq!(pixels.len(), RASTER * RASTER);
        assert_eq!((at(&pixels, 0.5, 0.5), at(&pixels, 0.1, 0.1)), (255, 0));
        assert_eq!(at(&pixels, 0.26, 0.5), 255);
        let inverted = coverage(&PathMaskShape {
            invert: 1.0,
            ..hard
        });
        assert_eq!((at(&inverted, 0.5, 0.5), at(&inverted, 0.1, 0.1)), (0, 255));
        // The feather fades in from the edge.
        let soft = coverage(&PathMaskShape {
            feather: 0.1,
            ..hard
        });
        let (edge, middle, deep) = (
            at(&soft, 0.255, 0.5),
            at(&soft, 0.3, 0.5),
            at(&soft, 0.4, 0.5),
        );
        assert!(edge < 20 && middle > 100 && middle < 155 && deep == 255);
        // Expansion grows the shape past its points.
        let grown = coverage(&PathMaskShape {
            expansion: 0.1,
            ..hard
        });
        assert_eq!((at(&grown, 0.2, 0.5), at(&grown, 0.1, 0.5)), (255, 0));
    }

    #[test]
    fn point_feathers_soften_their_stretch_of_the_edge() {
        // The two left corners feather 0.1; the right ones none. The left
        // edge is soft, the right edge sharp, and the top edge blends.
        let feathered = |x: f32, y: f32, feather: f32| MaskPoint {
            feather,
            ..MaskPoint::corner(x, y)
        };
        let square = [
            feathered(0.25, 0.25, 0.1),
            feathered(0.75, 0.25, 0.0),
            feathered(0.75, 0.75, 0.0),
            feathered(0.25, 0.75, 0.1),
        ];
        let pixels = coverage(&PathMaskShape {
            points: &square,
            shapes: MaskShapes::one(4),
            feather: 0.0,
            expansion: 0.0,
            invert: 0.0,
        });
        let left = at(&pixels, 0.3, 0.5);
        let right = at(&pixels, 0.74, 0.5);
        assert!(
            left > 100 && left < 155,
            "half way in the left feather: {left}"
        );
        assert_eq!(right, 255, "the right edge is sharp");
        // Along the top edge, 0.02 inside: softer toward the left.
        let (near_left, near_right) = (at(&pixels, 0.35, 0.27), at(&pixels, 0.65, 0.27));
        assert!(near_left < near_right, "{near_left} < {near_right}");
        // With the mask's own feather added on top, the left is softer still.
        let both = coverage(&PathMaskShape {
            points: &square,
            shapes: MaskShapes::one(4),
            feather: 0.1,
            expansion: 0.0,
            invert: 0.0,
        });
        assert!(at(&both, 0.3, 0.5) < left);
    }

    /// Two squares side by side, then a small one in the middle of the
    /// left, as points of one path.
    fn three_squares() -> Vec<MaskPoint> {
        let square = |left: f32, top: f32, side: f32| {
            [
                MaskPoint::corner(left, top),
                MaskPoint::corner(left + side, top),
                MaskPoint::corner(left + side, top + side),
                MaskPoint::corner(left, top + side),
            ]
        };
        [
            square(0.1, 0.1, 0.4),
            square(0.4, 0.3, 0.4),
            square(0.2, 0.2, 0.1),
        ]
        .concat()
    }

    #[test]
    fn shapes_add_subtract_and_intersect() {
        let points = three_squares();
        let draw = |modes: [ShapeMode; 3]| {
            let shapes = MaskShapes::new(&[(4, modes[0]), (4, modes[1]), (4, modes[2])]);
            coverage(&PathMaskShape {
                points: &points,
                shapes: shapes.unwrap_or(MaskShapes::one(12)),
                feather: 0.0,
                expansion: 0.0,
                invert: 0.0,
            })
        };
        // In the first only, in both, in the second only, in the small one.
        let spots = |pixels: &[u8]| {
            [
                at(pixels, 0.15, 0.15),
                at(pixels, 0.45, 0.45),
                at(pixels, 0.75, 0.6),
                at(pixels, 0.25, 0.25),
            ]
        };
        let added = draw([ShapeMode::Add, ShapeMode::Add, ShapeMode::Subtract]);
        assert_eq!(spots(&added), [255, 255, 255, 0], "a hole in the union");
        let cut = draw([ShapeMode::Add, ShapeMode::Subtract, ShapeMode::Add]);
        assert_eq!(spots(&cut), [255, 0, 0, 255], "the second cut away");
        let overlap = draw([ShapeMode::Add, ShapeMode::Intersect, ShapeMode::Add]);
        assert_eq!(
            spots(&overlap),
            [0, 255, 0, 255],
            "only the overlap, then the small one"
        );
        // Inverting turns the whole around.
        let shapes = MaskShapes::new(&[
            (4, ShapeMode::Add),
            (4, ShapeMode::Add),
            (4, ShapeMode::Subtract),
        ]);
        let inverted = coverage(&PathMaskShape {
            points: &points,
            shapes: shapes.unwrap_or(MaskShapes::one(12)),
            feather: 0.0,
            expansion: 0.0,
            invert: 1.0,
        });
        assert_eq!(spots(&inverted), [0, 0, 0, 255]);
    }

    #[test]
    fn a_shape_is_drawn_once() -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-mask-test-{}", std::process::id()));
        let shape = PathMaskShape {
            points: &DEFAULT_PATH_POINTS,
            shapes: MaskShapes::one(4),
            feather: 0.02,
            expansion: 0.0,
            invert: 0.0,
        };
        let file = coverage_file(&folder, &shape).ok_or("not written")?;
        let bytes = std::fs::read(&file)?;
        assert!(bytes.starts_with(b"P5\n400 400\n255\n"));
        assert_eq!(coverage_file(&folder, &shape), Some(file));
        let other = coverage_file(
            &folder,
            &PathMaskShape {
                invert: 1.0,
                ..shape
            },
        );
        assert_eq!(std::fs::read_dir(&folder)?.count(), 2);
        assert!(other.is_some());
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
