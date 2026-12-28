//! Removing and duplicating whole sequences (`docs/QUESTIONS.md`, "Sequence
//! tabs").

use super::{Caption, ClipLink, Project, Sequence};
use prism_core::{ClipId, Id, MarkerId, SequenceId};
use std::collections::BTreeSet;
use uuid::Uuid;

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
        self.drop_frame_sequences.remove(&sequence_id);
        self.captions.remove(&sequence_id);
        self.caption_tracks.remove(&sequence_id);
        self.caption_styles.remove(&sequence_id);
        self.audio.master_gains.remove(&sequence_id);
        for track in &sequence.tracks {
            self.clear_track_audio_state(track.id);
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

/// Why a sequence could not be duplicated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DuplicateSequenceError {
    /// The sequence to copy does not exist.
    NotFound,
    /// The new sequence ID, or an ID derived from it, is already in use.
    IdTaken,
}

/// The copy's ID for `id`: the original ID mixed with the new sequence's
/// ID. Deterministic, so replaying the command gives the same IDs, and
/// distinct for distinct originals.
fn derived<T>(id: Id<T>, key: Uuid) -> Id<T> {
    Id::from_uuid(Uuid::from_u128(id.as_uuid().as_u128() ^ key.as_u128()))
}

/// Every ID the copy of `original` would take, as raw values.
fn derived_ids(
    original: &Sequence,
    captions: &[Caption],
    links: &[ClipLink],
    key: Uuid,
) -> Vec<u128> {
    let mut fresh = vec![key.as_u128()];
    fresh.extend(
        original
            .markers
            .iter()
            .map(|m| derived(m.id, key).as_uuid().as_u128()),
    );
    fresh.extend(
        original
            .transitions
            .iter()
            .map(|t| derived(t.id, key).as_uuid().as_u128()),
    );
    fresh.extend(
        original
            .titles
            .iter()
            .map(|t| derived(t.id, key).as_uuid().as_u128()),
    );
    fresh.extend(
        captions
            .iter()
            .map(|c| derived(c.id, key).as_uuid().as_u128()),
    );
    fresh.extend(links.iter().map(|l| derived(l.id, key).as_uuid().as_u128()));
    for track in &original.tracks {
        fresh.push(derived(track.id, key).as_uuid().as_u128());
        fresh.extend(
            track
                .clips
                .iter()
                .map(|c| derived(c.id, key).as_uuid().as_u128()),
        );
    }
    fresh
}

impl Project {
    /// Every ID used by a sequence's contents, of any kind.
    fn used_ids(&self) -> BTreeSet<u128> {
        let mut used = BTreeSet::new();
        for sequence in self.sequences.values() {
            used.insert(sequence.id.as_uuid().as_u128());
            used.extend(sequence.markers.iter().map(|m| m.id.as_uuid().as_u128()));
            used.extend(
                sequence
                    .transitions
                    .iter()
                    .map(|t| t.id.as_uuid().as_u128()),
            );
            used.extend(sequence.titles.iter().map(|t| t.id.as_uuid().as_u128()));
            for track in &sequence.tracks {
                used.insert(track.id.as_uuid().as_u128());
                used.extend(track.clips.iter().map(|c| c.id.as_uuid().as_u128()));
            }
        }
        for captions in self.captions.values() {
            used.extend(captions.iter().map(|c| c.id.as_uuid().as_u128()));
        }
        used.extend(
            self.other_track_captions()
                .map(|c| c.id.as_uuid().as_u128()),
        );
        used.extend(self.clip_links.keys().map(|id| id.as_uuid().as_u128()));
        used.extend(self.clip_groups.keys().map(|id| id.as_uuid().as_u128()));
        used
    }

    /// Copies sequence `from` as a new sequence `id` called `name`, with
    /// everything stored for it: frame rate, frame size, captions, master
    /// gain, markers and their colours, lengths and comments, titles,
    /// transitions, tracks with their mix and sync-lock settings, and clips
    /// with their keyframes, effects, fades, holds, time remaps, blend
    /// modes, audio types and links. Media is shared, not copied. Returns
    /// the number of clips copied.
    ///
    /// # Errors
    ///
    /// [`DuplicateSequenceError::NotFound`] when `from` does not exist;
    /// [`DuplicateSequenceError::IdTaken`] when `id` or a derived ID is in
    /// use.
    pub fn duplicate_sequence(
        &mut self,
        from: SequenceId,
        id: SequenceId,
        name: String,
    ) -> Result<usize, DuplicateSequenceError> {
        let original = self
            .sequences
            .get(&from)
            .ok_or(DuplicateSequenceError::NotFound)?
            .clone();
        let key = id.as_uuid();
        let used = self.used_ids();
        let links: Vec<ClipLink> = self
            .clip_links
            .values()
            .filter(|link| link.sequence_id == from)
            .cloned()
            .collect();
        let tracks = self.caption_tracks(from);
        let captions: Vec<Caption> = tracks
            .tracks
            .iter()
            .flat_map(|track| track.captions.iter().cloned())
            .collect();
        let groups = self.groups_of(from);
        let mut fresh = derived_ids(&original, &captions, &links, key);
        fresh.extend(
            groups
                .iter()
                .map(|g| derived(g.id, key).as_uuid().as_u128()),
        );
        if fresh.iter().any(|value| used.contains(value)) {
            return Err(DuplicateSequenceError::IdTaken);
        }

        let mut copy = original.clone();
        copy.id = id;
        copy.name = name;
        for marker in &mut copy.markers {
            let new = derived(marker.id, key);
            self.copy_marker_settings(marker.id, new);
            marker.id = new;
        }
        for transition in &mut copy.transitions {
            transition.id = derived(transition.id, key);
            transition.outgoing_clip = derived(transition.outgoing_clip, key);
            transition.incoming_clip = derived(transition.incoming_clip, key);
        }
        for title in &mut copy.titles {
            title.id = derived(title.id, key);
        }
        let mut clips = 0;
        for track in &mut copy.tracks {
            let new = derived(track.id, key);
            if let Some(name) = self.track_names.get(&track.id).cloned() {
                self.track_names.insert(new, name);
            }
            let controls = self.track_audio(track.id);
            self.set_track_audio(new, controls);
            if let Some(submix) = self.track_submix(track.id) {
                self.set_track_submix(new, Some(submix));
            }
            let mode = self.track_automation_mode(track.id);
            self.set_track_automation_mode(new, mode);
            for point in self.track_gain_keyframes(track.id).to_vec() {
                self.set_track_gain_keyframe(new, point);
            }
            let mut inserts = self.track_audio_effects(track.id).to_vec();
            self.copy_audio_plugins(new.as_uuid(), &mut inserts);
            self.set_track_audio_effects(new, inserts);
            let locked = self.is_sync_locked(track.id);
            self.set_sync_locked(new, locked);
            track.id = new;
            for clip in &mut track.clips {
                let new = derived(clip.id, key);
                self.copy_clip_settings(clip.id, new);
                clip.id = new;
                clips += 1;
            }
        }
        self.copy_sequence_settings(from, id);
        let mut tracks = tracks;
        for track in &mut tracks.tracks {
            for caption in &mut track.captions {
                caption.id = derived(caption.id, key);
            }
        }
        self.set_caption_tracks(id, tracks);
        if let Some(style) = self.caption_styles.get(&from).copied() {
            self.caption_styles.insert(id, style);
        }
        self.copy_groups(groups, id, key);
        for link in links {
            let new = derived(link.id, key);
            self.clip_links.insert(
                new,
                ClipLink {
                    id: new,
                    sequence_id: id,
                    clips: link.clips.iter().map(|clip| derived(*clip, key)).collect(),
                },
            );
        }
        self.sequences.insert(id, copy);
        Ok(clips)
    }

    /// The groups of sequence `from`.
    fn groups_of(&self, from: SequenceId) -> Vec<super::ClipGroup> {
        self.clip_groups
            .values()
            .filter(|group| group.sequence_id == from)
            .cloned()
            .collect()
    }

    /// Adds copies of `groups` to sequence `to`, every ID derived with `key`.
    fn copy_groups(&mut self, groups: Vec<super::ClipGroup>, to: SequenceId, key: Uuid) {
        for group in groups {
            let new = derived(group.id, key);
            self.clip_groups.insert(
                new,
                super::ClipGroup {
                    id: new,
                    sequence_id: to,
                    clips: group.clips.iter().map(|clip| derived(*clip, key)).collect(),
                },
            );
        }
    }

    fn copy_sequence_settings(&mut self, from: SequenceId, to: SequenceId) {
        if let Some(rate) = self.sequence_frame_rates.get(&from).copied() {
            self.sequence_frame_rates.insert(to, rate);
        }
        if let Some(canvas) = self.sequence_canvases.get(&from).copied() {
            self.sequence_canvases.insert(to, canvas);
        }
        if self.drop_frame_sequences.contains(&from) {
            self.drop_frame_sequences.insert(to);
        }
        if let Some(gain) = self.audio.master_gains.get(&from).copied() {
            self.audio.master_gains.insert(to, gain);
        }
    }

    fn copy_marker_settings(&mut self, from: MarkerId, to: MarkerId) {
        if let Some(color) = self.marker_colors.get(&from).copied() {
            self.marker_colors.insert(to, color);
        }
        if let Some(duration) = self.marker_durations.get(&from).copied() {
            self.marker_durations.insert(to, duration);
        }
        if let Some(comment) = self.marker_comments.get(&from).cloned() {
            self.marker_comments.insert(to, comment);
        }
    }

    fn copy_clip_settings(&mut self, from: ClipId, to: ClipId) {
        if let Some(keyframes) = self.clip_keyframes.get(&from).cloned() {
            self.clip_keyframes.insert(to, keyframes);
        }
        if let Some(fades) = self.audio.clip_fades.get(&from).copied() {
            self.audio.clip_fades.insert(to, fades);
        }
        self.copy_clip_hold(from, to);
        self.copy_clip_angle(from, to);
        self.copy_clip_time_remap(from, to);
        self.copy_clip_effects(from, to);
        if let Some(mode) = self.clip_blend_modes.get(&from).copied() {
            self.clip_blend_modes.insert(to, mode);
        }
        if let Some(sampling) = self.clip_frame_sampling.get(&from).copied() {
            self.clip_frame_sampling.insert(to, sampling);
        }
        if self.clip_pitch_follows_speed.contains(&from) {
            self.clip_pitch_follows_speed.insert(to);
        }
        if self.clip_disabled.contains(&from) {
            self.clip_disabled.insert(to);
        }
        if let Some(kind) = self.clip_audio_types.get(&from).copied() {
            self.clip_audio_types.insert(to, kind);
        }
    }
}
