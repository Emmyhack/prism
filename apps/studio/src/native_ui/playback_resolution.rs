//! Pixel scale for Program playback preview. Project geometry stays in canvas pixels.

use prism_project::{ClipTransform, SequenceCanvas, Title};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum PlaybackResolution {
    #[default]
    Full,
    Half,
    Quarter,
}

impl PlaybackResolution {
    pub(super) const CHOICES: [(Self, &'static str, &'static str); 3] = [
        (
            Self::Full,
            crate::i18n::en("Full"),
            "playback.resolution.full",
        ),
        (Self::Half, "1/2", "playback.resolution.half"),
        (Self::Quarter, "1/4", "playback.resolution.quarter"),
    ];

    pub(super) fn canvas(self, original: SequenceCanvas) -> SequenceCanvas {
        let divisor = match self {
            Self::Full => 1,
            Self::Half => 2,
            Self::Quarter => 4,
        };
        let dimension = |pixels: u32| {
            if pixels < divisor {
                1
            } else {
                pixels / divisor
            }
        };
        SequenceCanvas {
            width: dimension(original.width),
            height: dimension(original.height),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct PreviewScale {
    x: f64,
    y: f64,
}

impl PreviewScale {
    pub(super) const FULL: Self = Self { x: 1.0, y: 1.0 };

    pub(super) fn between(original: SequenceCanvas, preview: SequenceCanvas) -> Self {
        Self {
            x: f64::from(preview.width) / f64::from(original.width),
            y: f64::from(preview.height) / f64::from(original.height),
        }
    }

    pub(super) const fn effect_scale(self) -> f64 {
        self.y
    }

    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn transform(self, mut transform: ClipTransform) -> ClipTransform {
        transform.position_x *= self.x as f32;
        transform.position_y *= self.y as f32;
        transform
    }

    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn title(self, mut title: Title) -> Title {
        title.font_size *= self.y as f32;
        if let Some(stroke) = &mut title.stroke {
            stroke.width *= self.y as f32;
        }
        title
    }

    /// A title style at this scale: the shadow's distance and softness and
    /// the shapes' stroke widths are in output pixels.
    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn title_style(
        self,
        mut style: prism_project::TitleStyle,
    ) -> prism_project::TitleStyle {
        if let Some(shadow) = &mut style.shadow {
            shadow.distance *= self.y as f32;
            shadow.softness *= self.y as f32;
        }
        for stroke in style
            .shapes
            .iter_mut()
            .filter_map(|shape| shape.stroke.as_mut())
        {
            stroke.width *= self.y as f32;
        }
        style
    }
}

#[cfg(test)]
mod tests {
    use super::{ClipTransform, PlaybackResolution, PreviewScale, SequenceCanvas};

    #[test]
    fn reduced_resolution_scales_pixel_geometry_and_keeps_small_canvases_valid() {
        let canvas = SequenceCanvas {
            width: 1080,
            height: 1920,
        };
        let reduced = PlaybackResolution::Quarter.canvas(canvas);
        assert_eq!(
            reduced,
            SequenceCanvas {
                width: 270,
                height: 480
            }
        );
        let scale = PreviewScale::between(canvas, reduced);
        let transform = scale.transform(ClipTransform {
            position_x: 80.0,
            position_y: -48.0,
            rotation_degrees: 17.0,
            ..ClipTransform::default()
        });
        assert!((transform.position_x - 20.0).abs() < f32::EPSILON);
        assert!((transform.position_y + 12.0).abs() < f32::EPSILON);
        assert!((transform.rotation_degrees - 17.0).abs() < f32::EPSILON);
        assert!((scale.effect_scale() - 0.25).abs() < f64::EPSILON);
        let tiny = SequenceCanvas {
            width: 1,
            height: 2,
        };
        assert!(PlaybackResolution::Quarter.canvas(tiny).is_valid());
    }
}
