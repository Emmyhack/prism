//! Removing media nothing uses, for Project Manager's "leave out unused
//! media" (`docs/QUESTIONS.md`, "Project Manager"). The media goes along
//! with everything kept about it: its log, its bin place, its stabilisation
//! analysis and its source markers.

use super::{MediaAsset, Project};
use prism_core::{MarkerId, MediaAssetId};

impl Project {
    /// Whether a clip or a multicam angle uses `media_id`.
    #[must_use]
    pub fn media_referenced(&self, media_id: MediaAssetId) -> bool {
        self.media_in_use(media_id)
            || self
                .multicam_sources
                .values()
                .any(|source| source.angles.iter().any(|angle| angle.media_id == media_id))
    }

    /// Removes `media_id` and what is kept about it, unless something uses
    /// it or it is a nested sequence. Returns whether it was removed.
    pub fn remove_unused_media(&mut self, media_id: MediaAssetId) -> bool {
        if self.media_referenced(media_id)
            || self
                .media
                .get(&media_id)
                .is_none_or(MediaAsset::is_nested_sequence)
        {
            return false;
        }
        self.media.remove(&media_id);
        self.media_logs.remove(&media_id);
        self.media_field_orders.remove(&media_id);
        self.media_pixel_aspects.remove(&media_id);
        self.media_frame_rates.remove(&media_id);
        self.media_transcripts.remove(&media_id);
        self.stabilisation_analyses.remove(&media_id);
        self.media_bins.members.remove(&media_id);
        let markers: Vec<MarkerId> = self
            .source_markers
            .iter()
            .filter(|(_, marker)| marker.media_id == media_id)
            .map(|(id, _)| *id)
            .collect();
        for marker in markers {
            self.source_markers.remove(&marker);
            self.marker_colors.remove(&marker);
            self.marker_durations.remove(&marker);
            self.marker_comments.remove(&marker);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::{MediaAsset, MediaLog, Project, SourceMarker};
    use prism_core::{MarkerId, MediaAssetId};
    use prism_timeline::RationalTime;

    #[test]
    fn unused_media_goes_with_its_log_bin_and_markers() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Manager");
        let id = MediaAssetId::new();
        project.media.insert(
            id,
            MediaAsset {
                id,
                source_path: "/footage/a.mov".into(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
        project.set_media_log(
            id,
            MediaLog {
                description: "wide".into(),
                ..MediaLog::default()
            },
        );
        project.set_media_bin(id, None);
        project.insert_source_marker(SourceMarker {
            id: MarkerId::new(),
            media_id: id,
            time: RationalTime::from_integer(1),
            label: "take".into(),
        });
        assert!(!project.media_referenced(id));
        assert!(project.remove_unused_media(id));
        assert!(project.media.is_empty());
        assert!(project.source_markers().is_empty());
        assert!(project.media_log(id).is_none());
        project.validate()?;
        assert!(!project.remove_unused_media(id), "already gone");
        Ok(())
    }
}
