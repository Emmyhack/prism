//! Pixel aspect ratio (`docs/QUESTIONS.md`, "Pixel aspect ratio (#656)"):
//! the shape a file declares for its pixels, hand-set overrides from
//! Interpret Footage, and the filter that makes a source's pixels square
//! where it enters preview and export. HDV's 1440×1080 at 4:3 pixels
//! becomes 1920×1080; DV's 720×480 at 10:11 becomes 654×480.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The width of a pixel against its height, as a reduced fraction.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PixelAspect {
    num: u32,
    den: u32,
}

impl PixelAspect {
    /// Square pixels.
    pub const SQUARE: Self = Self { num: 1, den: 1 };

    /// `num/den`, reduced; `None` when either is zero.
    #[must_use]
    pub const fn new(num: u32, den: u32) -> Option<Self> {
        if num == 0 || den == 0 {
            return None;
        }
        let (mut a, mut b) = (num, den);
        while b != 0 {
            let rest = a % b;
            a = b;
            b = rest;
        }
        Some(Self {
            num: num / a,
            den: den / a,
        })
    }

    /// The numerator.
    #[must_use]
    pub const fn num(self) -> u32 {
        self.num
    }

    /// The denominator.
    #[must_use]
    pub const fn den(self) -> u32 {
        self.den
    }

    /// Whether the pixels are square.
    #[must_use]
    pub const fn is_square(self) -> bool {
        self.num == self.den
    }

    /// The ratio as a number, for display.
    #[must_use]
    pub fn value(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// Reads `FFmpeg`'s `sample_aspect_ratio` (`4:3`) or a stored `4/3`.
    /// `0:1` and `N/A` (unstated) are `None`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let (num, den) = value.split_once([':', '/'])?;
        Self::new(num.trim().parse().ok()?, den.trim().parse().ok()?)
    }

    /// The width, in square pixels, of a picture `width` of these pixels
    /// wide: rounded to an even number, as encoders need.
    #[must_use]
    pub fn square_width(self, width: u32) -> u32 {
        let scaled = u64::from(width) * u64::from(self.num) / u64::from(self.den);
        let even = (scaled / 2 * 2).max(2);
        u32::try_from(even).unwrap_or(!1)
    }

    /// The filter, with a trailing comma, that makes these pixels square
    /// by rescaling the width and keeping the height; empty when they are
    /// square already.
    #[must_use]
    pub fn square_filter(self) -> String {
        if self.is_square() {
            return String::new();
        }
        format!("scale=trunc(iw*{}/{}/2)*2:ih,setsar=1,", self.num, self.den)
    }

    /// `num/den`, as stored in projects and scripts.
    #[must_use]
    pub fn name(self) -> String {
        format!("{}/{}", self.num, self.den)
    }
}

/// Pixel aspects read so far, by file.
static KNOWN: Mutex<Option<HashMap<PathBuf, PixelAspect>>> = Mutex::new(None);

/// Pixel aspects the project sets by hand (Interpret Footage), by file.
static OVERRIDES: Mutex<Option<HashMap<PathBuf, PixelAspect>>> = Mutex::new(None);

fn lookup(map: &Mutex<Option<HashMap<PathBuf, PixelAspect>>>, path: &Path) -> Option<PixelAspect> {
    map.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|map| map.get(path).copied())
}

/// Sets, or with `None` clears, the hand-set pixel aspect of each file.
/// Files not named keep theirs, so one project's export never changes
/// another's.
pub fn set_pixel_aspect_overrides(
    overrides: impl IntoIterator<Item = (PathBuf, Option<PixelAspect>)>,
) {
    let mut guard = OVERRIDES.lock().unwrap_or_else(PoisonError::into_inner);
    let map = guard.get_or_insert_with(HashMap::new);
    for (path, aspect) in overrides {
        match aspect {
            Some(aspect) => map.insert(path, aspect),
            None => map.remove(&path),
        };
    }
}

/// Records what inspecting `path` found.
pub(crate) fn remember_pixel_aspect(path: &Path, aspect: PixelAspect) {
    KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(path.to_path_buf(), aspect);
}

/// The pixel aspect set by hand for `path`, else what inspecting it
/// found, if it has been inspected and says.
#[must_use]
pub fn known_pixel_aspect(path: &Path) -> Option<PixelAspect> {
    lookup(&OVERRIDES, path).or_else(|| lookup(&KNOWN, path))
}

/// What inspecting `path` found, ignoring any aspect set by hand.
#[must_use]
pub fn inspected_pixel_aspect(path: &Path) -> Option<PixelAspect> {
    lookup(&KNOWN, path)
}

/// The filters, each with a trailing comma, that a picture from `path`
/// passes through first: the deinterlacer, then the rescale to square
/// pixels. Empty when neither is needed or the file is not inspected.
#[must_use]
pub fn input_filter(path: &Path) -> String {
    let square = known_pixel_aspect(path).map_or_else(String::new, PixelAspect::square_filter);
    format!("{}{square}", crate::deinterlace_filter(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspects_read_reduce_and_square_the_width() {
        let hdv = PixelAspect::parse("4:3");
        assert_eq!(hdv, PixelAspect::new(4, 3));
        assert_eq!(PixelAspect::parse("0:1"), None);
        assert_eq!(PixelAspect::parse("N/A"), None);
        assert_eq!(PixelAspect::parse("20/22"), PixelAspect::new(10, 11));
        let hdv = hdv.unwrap_or(PixelAspect::SQUARE);
        assert_eq!(hdv.square_width(1440), 1920);
        assert_eq!(hdv.name(), "4/3");
        assert_eq!(hdv.square_filter(), "scale=trunc(iw*4/3/2)*2:ih,setsar=1,");
        assert_eq!(
            PixelAspect::new(10, 11).map(|dv| dv.square_width(720)),
            Some(654)
        );
        assert_eq!(PixelAspect::SQUARE.square_filter(), "");
    }

    #[test]
    fn a_hand_set_aspect_comes_before_the_file() {
        let path = Path::new("/nowhere/anamorphic.mov");
        assert_eq!(input_filter(path), "");
        remember_pixel_aspect(path, PixelAspect::SQUARE);
        assert_eq!(input_filter(path), "");
        let wide = PixelAspect::new(2, 1);
        set_pixel_aspect_overrides([(path.to_path_buf(), wide)]);
        assert_eq!(known_pixel_aspect(path), wide);
        assert_eq!(inspected_pixel_aspect(path), Some(PixelAspect::SQUARE));
        assert_eq!(input_filter(path), "scale=trunc(iw*2/1/2)*2:ih,setsar=1,");
        set_pixel_aspect_overrides([(path.to_path_buf(), None)]);
        assert_eq!(input_filter(path), "");
    }
}
