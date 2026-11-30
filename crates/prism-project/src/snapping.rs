//! Snap targets derived from a sequence. The snapping rule itself is
//! [`prism_timeline::snap_to_nearest`]; the playhead is added by the caller.

use super::Sequence;
use prism_core::ClipId;
use prism_timeline::{RationalTime, TimeError};
use std::collections::BTreeSet;

impl Sequence {
    /// Exact snap targets: sequence start, clip edges on every track, marker
    /// times, and title start and end times. Clips in `exclude` (typically the
    /// clips being dragged) contribute no edges. Sorted and deduplicated.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] when an end time is not representable.
    pub fn snap_targets(&self, exclude: &BTreeSet<ClipId>) -> Result<Vec<RationalTime>, TimeError> {
        let mut targets = BTreeSet::from([RationalTime::ZERO]);
        for clip in self
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .filter(|clip| !exclude.contains(&clip.id))
        {
            targets.insert(clip.timeline_start);
            targets.insert(clip.timeline_start.checked_add(clip.source_duration)?);
        }
        targets.extend(self.markers.iter().map(|marker| marker.time));
        for title in &self.titles {
            targets.insert(title.start);
            targets.insert(title.start.checked_add(title.duration)?);
        }
        Ok(targets.into_iter().collect())
    }
}
