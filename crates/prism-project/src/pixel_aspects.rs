//! Interpret Footage: pixel aspect ratio (`docs/QUESTIONS.md`, "Pixel
//! aspect ratio (#656)"). A source's pixel shape set by hand, which preview
//! and export use instead of what the file says. Sources left as the file
//! says are not stored.

use prism_core::MediaAssetId;
use std::collections::BTreeMap;

use super::Project;

/// The width of a source's pixels against their height, as a reduced
/// fraction.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct MediaPixelAspect {
    num: u32,
    den: u32,
}

impl MediaPixelAspect {
    /// `num/den`, reduced; `None` when either is zero or the ratio is
    /// beyond 1:4 to 4:1.
    #[must_use]
    pub const fn new(num: u32, den: u32) -> Option<Self> {
        if num == 0 || den == 0 || num > den.saturating_mul(4) || den > num.saturating_mul(4) {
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

    /// `num/den`, as stored in project files and scripts.
    #[must_use]
    pub fn name(self) -> String {
        format!("{}/{}", self.num, self.den)
    }

    /// The aspect written as `num/den`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let (num, den) = name.split_once('/')?;
        Self::new(num.trim().parse().ok()?, den.trim().parse().ok()?)
    }
}

impl Project {
    /// The pixel aspect set by hand for `media_id`, if any.
    #[must_use]
    pub fn media_pixel_aspect(&self, media_id: MediaAssetId) -> Option<MediaPixelAspect> {
        self.media_pixel_aspects.get(&media_id).copied()
    }

    /// Every pixel aspect set by hand.
    #[must_use]
    pub const fn media_pixel_aspects(&self) -> &BTreeMap<MediaAssetId, MediaPixelAspect> {
        &self.media_pixel_aspects
    }

    /// Sets `media_id`'s pixel aspect, or `None` to read it from the file.
    /// Commands validate first.
    pub fn set_media_pixel_aspect(
        &mut self,
        media_id: MediaAssetId,
        aspect: Option<MediaPixelAspect>,
    ) {
        match aspect {
            Some(aspect) => self.media_pixel_aspects.insert(media_id, aspect),
            None => self.media_pixel_aspects.remove(&media_id),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::MediaPixelAspect;

    #[test]
    fn aspects_reduce_and_refuse_nonsense() {
        assert_eq!(
            MediaPixelAspect::from_name("8/6"),
            MediaPixelAspect::new(4, 3)
        );
        assert_eq!(
            MediaPixelAspect::new(4, 3).map(MediaPixelAspect::name),
            Some("4/3".to_owned())
        );
        assert_eq!(MediaPixelAspect::from_name("0/1"), None);
        assert_eq!(MediaPixelAspect::from_name("9/1"), None);
        assert_eq!(MediaPixelAspect::from_name("wide"), None);
    }
}
