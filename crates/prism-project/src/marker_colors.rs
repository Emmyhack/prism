//! Marker colours (`docs/QUESTIONS.md`, "Marker navigation and colours"):
//! one of a small fixed set for each sequence or clip marker, defaulting to
//! amber. Colours live in a map beside the markers, keyed by marker ID, so
//! they survive the delete-and-add a rename uses; only colours of markers
//! that still exist are reported or saved.

use super::Project;
use prism_core::MarkerId;
use prism_timeline::RationalTime;

/// A marker's colour.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum MarkerColor {
    /// The default.
    #[default]
    Amber,
    /// Red.
    Red,
    /// Rose.
    Rose,
    /// Violet.
    Violet,
    /// Blue.
    Blue,
    /// Cyan.
    Cyan,
    /// Green.
    Green,
    /// Yellow.
    Yellow,
}

impl MarkerColor {
    /// Every colour, in the order Studio offers them.
    pub const ALL: [Self; 8] = [
        Self::Amber,
        Self::Red,
        Self::Rose,
        Self::Violet,
        Self::Blue,
        Self::Cyan,
        Self::Green,
        Self::Yellow,
    ];

    /// The stable lowercase name used in storage and the protocol.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Amber => "amber",
            Self::Red => "red",
            Self::Rose => "rose",
            Self::Violet => "violet",
            Self::Blue => "blue",
            Self::Cyan => "cyan",
            Self::Green => "green",
            Self::Yellow => "yellow",
        }
    }

    /// The colour with stable name `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|color| color.name() == name)
    }
}

/// Whether a comment fits the marker storage limit. Empty clears the comment.
#[must_use]
pub fn is_valid_marker_comment(comment: &str) -> bool {
    comment.len() <= 4096 && !comment.contains('\0')
}

impl Project {
    /// The comment on either kind of marker, empty by default.
    #[must_use]
    pub fn marker_comment(&self, id: MarkerId) -> &str {
        self.marker_comments.get(&id).map_or("", String::as_str)
    }

    /// Replaces the marker comment. An empty string clears it.
    pub fn set_marker_comment(&mut self, id: MarkerId, comment: String) {
        if comment.is_empty() {
            self.marker_comments.remove(&id);
        } else {
            self.marker_comments.insert(id, comment);
        }
    }

    /// Nonempty comments for markers that are still present.
    pub fn marker_comments(&self) -> impl Iterator<Item = (MarkerId, &str)> + '_ {
        self.marker_comments
            .iter()
            .filter(|(id, _)| self.marker_exists(**id))
            .map(|(&id, text)| (id, text.as_str()))
    }

    pub(super) fn validate_marker_comments(&self) -> Result<(), crate::ProjectError> {
        if self
            .marker_comments
            .values()
            .any(|comment| comment.is_empty() || !is_valid_marker_comment(comment))
        {
            return Err(crate::ProjectValidationError::InvalidMarkerComment.into());
        }
        Ok(())
    }
}

impl Project {
    /// Whether a sequence or clip marker with `id` exists.
    #[must_use]
    pub fn marker_exists(&self, id: MarkerId) -> bool {
        self.source_markers.contains_key(&id)
            || self
                .sequences
                .values()
                .any(|sequence| sequence.markers.iter().any(|marker| marker.id == id))
    }

    /// Marker `id`'s colour (amber unless set).
    #[must_use]
    pub fn marker_color(&self, id: MarkerId) -> MarkerColor {
        self.marker_colors.get(&id).copied().unwrap_or_default()
    }

    /// Sets marker `id`'s colour; amber removes the entry. Commands check
    /// the marker exists.
    pub fn set_marker_color(&mut self, id: MarkerId, color: MarkerColor) {
        if color == MarkerColor::default() {
            self.marker_colors.remove(&id);
        } else {
            self.marker_colors.insert(id, color);
        }
    }

    /// The marker's duration. Zero means a point marker.
    #[must_use]
    pub fn marker_duration(&self, id: MarkerId) -> RationalTime {
        self.marker_durations
            .get(&id)
            .copied()
            .unwrap_or(RationalTime::ZERO)
    }

    /// Updates the marker's duration. Zero removes the stored range.
    pub fn set_marker_duration(&mut self, id: MarkerId, duration: RationalTime) {
        if duration == RationalTime::ZERO {
            self.marker_durations.remove(&id);
        } else {
            self.marker_durations.insert(id, duration);
        }
    }

    /// The nonzero durations of markers that still exist.
    pub fn marker_durations(&self) -> impl Iterator<Item = (MarkerId, RationalTime)> + '_ {
        self.marker_durations
            .iter()
            .filter(|(id, _)| self.marker_exists(**id))
            .map(|(&id, &duration)| (id, duration))
    }

    /// The non-default colours of markers that exist, by marker ID.
    #[must_use]
    pub fn marker_colors(&self) -> Vec<(MarkerId, MarkerColor)> {
        self.marker_colors
            .iter()
            .filter(|(id, _)| self.marker_exists(**id))
            .map(|(id, color)| (*id, *color))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::MarkerColor;
    use crate::{Marker, Project, Sequence};
    use prism_core::{MarkerId, SequenceId};
    use prism_timeline::RationalTime;

    #[test]
    fn colours_default_to_amber_and_survive_a_rename_but_not_a_delete() -> Result<(), &'static str>
    {
        assert!(
            MarkerColor::ALL
                .iter()
                .all(|color| MarkerColor::from_name(color.name()) == Some(*color))
        );
        let mut project = Project::new("Colours");
        let (sequence_id, id) = (SequenceId::new(), MarkerId::new());
        let marker = Marker {
            id,
            time: RationalTime::ZERO,
            label: "Intro".to_owned(),
        };
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                markers: vec![marker.clone()],
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: Vec::new(),
            },
        );
        assert_eq!(project.marker_color(id), MarkerColor::Amber);
        project.set_marker_color(id, MarkerColor::Green);
        assert_eq!(project.marker_colors(), [(id, MarkerColor::Green)]);
        // A rename deletes and re-adds the same ID: the colour stays.
        let markers = &mut project
            .sequences
            .get_mut(&sequence_id)
            .ok_or("sequence")?
            .markers;
        markers.clear();
        markers.push(Marker {
            label: "Opening".to_owned(),
            ..marker
        });
        assert_eq!(project.marker_color(id), MarkerColor::Green);
        // Deleted for good: no longer reported.
        project
            .sequences
            .values_mut()
            .for_each(|sequence| sequence.markers.clear());
        assert!(project.marker_colors().is_empty());
        project.set_marker_color(id, MarkerColor::Amber);
        assert!(project.marker_colors.is_empty(), "amber is not stored");
        Ok(())
    }
}
