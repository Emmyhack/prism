//! Adjustment layers (`docs/QUESTIONS.md`, "Adjustment layers"): a clip
//! with no picture of its own whose effects and opacity apply to the tracks
//! beneath it during its span. Like a nested sequence, it is a media asset
//! whose source path names what it is rather than a file, so clips, edits,
//! storage and scripting treat it like any other media.

use super::{MediaAsset, Project, ProjectValidationError};
use prism_core::MediaAssetId;
use uuid::Uuid;

/// Source-path prefix of a media asset that is an adjustment layer.
pub const ADJUSTMENT_LAYER_SCHEME: &str = "prism-adjustment:";

/// The source path of the adjustment layer asset `id`; each asset's path
/// is its own, as media paths are unique.
#[must_use]
pub fn adjustment_layer_path(id: MediaAssetId) -> String {
    format!("{ADJUSTMENT_LAYER_SCHEME}{}", id.as_uuid())
}

impl MediaAsset {
    /// Whether this asset is an adjustment layer.
    #[must_use]
    pub fn is_adjustment_layer(&self) -> bool {
        self.source_path.starts_with(ADJUSTMENT_LAYER_SCHEME)
    }
}

impl Project {
    /// Whether `media_id` names an adjustment layer.
    #[must_use]
    pub fn is_adjustment_media(&self, media_id: MediaAssetId) -> bool {
        self.media
            .get(&media_id)
            .is_some_and(MediaAsset::is_adjustment_layer)
    }

    pub(super) fn validate_adjustment_layers(&self) -> Result<(), ProjectValidationError> {
        let invalid = |reason| Err(ProjectValidationError::InvalidAdjustmentLayer { reason });
        for asset in self
            .media
            .values()
            .filter(|asset| asset.is_adjustment_layer())
        {
            let named = asset
                .source_path
                .strip_prefix(ADJUSTMENT_LAYER_SCHEME)
                .and_then(|value| Uuid::parse_str(value).ok());
            if named != Some(asset.id.as_uuid()) {
                return invalid("an adjustment layer's source must name the layer itself");
            }
            if asset.proxy_path.is_some() {
                return invalid("an adjustment layer has no proxy");
            }
        }
        let on_audio = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == super::TrackKind::Audio)
            .flat_map(|track| &track.clips)
            .any(|clip| self.is_adjustment_media(clip.media_id));
        if on_audio {
            return invalid("an adjustment layer goes on a video track");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{ADJUSTMENT_LAYER_SCHEME, adjustment_layer_path};
    use crate::{MediaAsset, Project, ProjectError, ProjectValidationError};
    use prism_core::MediaAssetId;

    #[test]
    fn an_adjustment_layer_names_itself() {
        let id = MediaAssetId::new();
        let mut project = Project::new("Adjust");
        let asset = MediaAsset {
            id,
            source_path: adjustment_layer_path(id),
            proxy_path: None,
            proxy_source_fingerprint: None,
        };
        assert!(asset.is_adjustment_layer());
        project.media.insert(id, asset.clone());
        assert!(project.is_adjustment_media(id));
        assert!(project.validate().is_ok());
        let other = MediaAsset {
            source_path: format!("{ADJUSTMENT_LAYER_SCHEME}{}", MediaAssetId::new().as_uuid()),
            ..asset
        };
        project.media.insert(id, other);
        assert!(matches!(
            project.validate(),
            Err(ProjectError::InvalidState(
                ProjectValidationError::InvalidAdjustmentLayer { .. }
            ))
        ));
    }
}
