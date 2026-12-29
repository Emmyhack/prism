//! Source transcripts (`docs/QUESTIONS.md`, "Source transcripts (#718)"):
//! a media file's speech, recognised on this machine, kept as captions
//! timed in the file's own time so its words can mark a source range to
//! edit into any sequence.

use super::{Caption, Project, ProjectError, ProjectValidationError};
use prism_core::MediaAssetId;

impl Project {
    /// The transcript of `media_id`, empty when it has none.
    #[must_use]
    pub fn media_transcript(&self, media_id: MediaAssetId) -> &[Caption] {
        self.media_transcripts
            .get(&media_id)
            .map_or(&[], Vec::as_slice)
    }

    /// Every source transcript.
    #[must_use]
    pub const fn media_transcripts(
        &self,
    ) -> &std::collections::BTreeMap<MediaAssetId, Vec<Caption>> {
        &self.media_transcripts
    }

    /// Replaces `media_id`'s transcript; an empty one removes it. Commands
    /// validate first.
    pub fn set_media_transcript(&mut self, media_id: MediaAssetId, captions: Vec<Caption>) {
        if captions.is_empty() {
            self.media_transcripts.remove(&media_id);
        } else {
            self.media_transcripts.insert(media_id, captions);
        }
    }

    /// Whether `captions` could be `media_id`'s transcript: the media is
    /// held, and the captions are valid, in order and apart.
    #[must_use]
    pub fn media_transcript_fits(&self, media_id: MediaAssetId, captions: &[Caption]) -> bool {
        self.media.contains_key(&media_id)
            && captions.iter().all(Caption::is_valid)
            && captions.windows(2).all(|pair| {
                pair[0].end().is_ok_and(|end| end <= pair[1].start) && pair[0].id != pair[1].id
            })
    }

    pub(super) fn validate_media_transcripts(&self) -> Result<(), ProjectError> {
        for (media_id, captions) in &self.media_transcripts {
            if captions.is_empty() || !self.media_transcript_fits(*media_id, captions) {
                return Err(ProjectValidationError::InvalidCaption {
                    reason: "a source transcript is out of order or its media is missing",
                }
                .into());
            }
        }
        Ok(())
    }
}
