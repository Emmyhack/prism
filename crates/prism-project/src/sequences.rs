//! Removing a whole sequence (`docs/QUESTIONS.md`, "Sequence tabs").

use super::{Project, Sequence, TrackAudio};
use prism_core::SequenceId;

impl Project {
    /// Removes a sequence with everything stored only for it: its frame
    /// rate, frame size, captions and master gain, its tracks' mix and
    /// sync-lock settings, its clips' keyframes and links, and its markers'
    /// comments. Data keyed by clip (effects, fades, holds, blend modes and
    /// audio types) is pruned when the command engine validates the edit.
    /// Returns the removed sequence.
    pub fn remove_sequence(&mut self, sequence_id: SequenceId) -> Option<Sequence> {
        let sequence = self.sequences.remove(&sequence_id)?;
        self.sequence_frame_rates.remove(&sequence_id);
        self.sequence_canvases.remove(&sequence_id);
        self.captions.remove(&sequence_id);
        self.audio.master_gains.remove(&sequence_id);
        for track in &sequence.tracks {
            self.set_track_audio(track.id, TrackAudio::default());
            self.set_sync_locked(track.id, true);
            for clip in &track.clips {
                self.remove_clip_keyframes(clip.id);
                self.detach_clip_from_link(clip.id);
            }
        }
        for marker in &sequence.markers {
            self.set_marker_comment(marker.id, String::new());
        }
        Some(sequence)
    }
}
