//! Custom keyframe easing: a cubic bezier from (0, 0) to (1, 1) through two
//! handles, as in CSS `cubic-bezier` and other editors' graph editors
//! (`docs/QUESTIONS.md`, "Keyframe graphs").

/// The steps used to find the curve parameter for a time; each halves the
/// error, so 40 reach far below one sample.
const STEPS: u32 = 40;

/// A custom ease between two keyframes. The handles are in thousandths of
/// the segment, so keyframes stay exactly comparable and storable. Both
/// handles' times and values lie in 0 to 1, so time only moves forward and
/// the value stays between the two keyframes' values.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct BezierEase {
    handles: [u16; 4],
}

impl BezierEase {
    /// Thousandths of the segment that make up its whole length.
    pub const SCALE: u16 = 1000;

    /// The ease that matches Ease In/Out closely: both handles flat.
    pub const SMOOTH: Self = Self {
        handles: [420, 0, 580, 1000],
    };

    /// An ease leaving the first keyframe through `(out_x, out_y)` and
    /// arriving at the next through `(in_x, in_y)`, each in thousandths of
    /// the segment's time and value change; `None` above 1000.
    #[must_use]
    pub const fn new(out_x: u16, out_y: u16, in_x: u16, in_y: u16) -> Option<Self> {
        if out_x > Self::SCALE || out_y > Self::SCALE || in_x > Self::SCALE || in_y > Self::SCALE {
            return None;
        }
        Some(Self {
            handles: [out_x, out_y, in_x, in_y],
        })
    }

    /// The ease from handles given as fractions, each clamped to 0 to 1 and
    /// rounded to thousandths.
    #[must_use]
    pub fn from_fractions(handles: [f64; 4]) -> Self {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let handles = handles.map(|value| {
            let value = if value.is_finite() { value } else { 0.0 };
            (value.clamp(0.0, 1.0) * f64::from(Self::SCALE)).round() as u16
        });
        Self { handles }
    }

    /// The handles in thousandths: out x, out y, in x, in y.
    #[must_use]
    pub const fn thousandths(self) -> [u16; 4] {
        self.handles
    }

    /// The handles as fractions: out x, out y, in x, in y.
    #[must_use]
    pub fn fractions(self) -> [f64; 4] {
        self.handles
            .map(|value| f64::from(value) / f64::from(Self::SCALE))
    }

    /// How far the value has moved, 0 to 1, at `progress` (0 to 1) through
    /// the segment's time.
    #[must_use]
    pub fn progress(self, progress: f64) -> f64 {
        let [out_x, out_y, in_x, in_y] = self.fractions();
        let along = |a: f64, b: f64, t: f64| {
            let rest = 1.0 - t;
            3.0 * rest * rest * t * a + 3.0 * rest * t * t * b + t * t * t
        };
        if progress <= 0.0 || progress >= 1.0 {
            return progress.clamp(0.0, 1.0);
        }
        // x(t) never decreases, since both handle times are within 0 to 1.
        let (mut low, mut high) = (0.0_f64, 1.0_f64);
        for _ in 0..STEPS {
            let middle = f64::midpoint(low, high);
            if along(out_x, in_x, middle) < progress {
                low = middle;
            } else {
                high = middle;
            }
        }
        along(out_y, in_y, f64::midpoint(low, high)).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_handles_are_linear_and_flat_ones_ease() -> Result<(), &'static str> {
        let straight = BezierEase::new(333, 333, 667, 667).ok_or("straight")?;
        for step in 0..=10 {
            let progress = f64::from(step) / 10.0;
            assert!((straight.progress(progress) - progress).abs() < 2e-3);
        }
        let smooth = BezierEase::SMOOTH;
        assert!(smooth.progress(0.1) < 0.05, "slow out");
        assert!((smooth.progress(0.5) - 0.5).abs() < 1e-6, "symmetric");
        assert!(smooth.progress(0.9) > 0.95, "slow in");
        assert_eq!(smooth.progress(0.0).to_bits(), 0.0_f64.to_bits());
        assert_eq!(smooth.progress(1.0).to_bits(), 1.0_f64.to_bits());
        Ok(())
    }

    #[test]
    fn handles_are_checked_and_clamped() {
        assert!(BezierEase::new(1001, 0, 0, 0).is_none());
        let clamped = BezierEase::from_fractions([-1.0, 0.25, 2.0, f64::NAN]);
        assert_eq!(clamped.thousandths(), [0, 250, 1000, 0]);
        let ease = BezierEase::from_fractions([0.9, 0.0, 1.0, 0.1]);
        for step in 0..=20 {
            let value = ease.progress(f64::from(step) / 20.0);
            assert!((0.0..=1.0).contains(&value));
        }
    }
}
