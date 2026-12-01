//! How tracks are named and stacked on screen, following the convention other
//! editors share: V1, V2… and A1, A2… numbered per kind; video tracks stacked
//! upward from V1 (a higher track composites on top, so it is drawn higher);
//! audio tracks below the video, A1 first.

use prism_project::{Track, TrackKind};

/// One track's display name and screen row, in sequence track order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TrackPlacement {
    pub name: String,
    pub row: usize,
}

/// Names and screen rows for `tracks`, indexed like `tracks`.
pub(super) fn placements(tracks: &[Track]) -> Vec<TrackPlacement> {
    let videos = video_count(tracks);
    let (mut video, mut audio) = (0, 0);
    tracks
        .iter()
        .map(|track| {
            if track.kind == TrackKind::Audio {
                audio += 1;
                TrackPlacement {
                    name: format!("A{audio}"),
                    row: videos + audio - 1,
                }
            } else {
                video += 1;
                TrackPlacement {
                    name: format!("V{video}"),
                    row: videos - video,
                }
            }
        })
        .collect()
}

/// The number of video tracks, which is also the row where audio starts.
pub(super) fn video_count(tracks: &[Track]) -> usize {
    tracks
        .iter()
        .filter(|track| track.kind != TrackKind::Audio)
        .count()
}

/// The sequence index to move track `index` to so it moves one place up
/// (`raise`) or down on screen: past the nearest track of its own kind.
/// `None` when it is already at the top or bottom of its group.
pub(super) fn screen_neighbour(tracks: &[Track], index: usize, raise: bool) -> Option<usize> {
    let kind = tracks.get(index)?.kind;
    // Video is drawn with higher indexes on top; audio in index order.
    let toward_higher_index = raise == (kind != TrackKind::Audio);
    if toward_higher_index {
        tracks
            .iter()
            .enumerate()
            .skip(index + 1)
            .find(|(_, track)| track.kind == kind)
            .map(|(position, _)| position)
    } else {
        tracks
            .iter()
            .enumerate()
            .take(index)
            .rev()
            .find(|(_, track)| track.kind == kind)
            .map(|(position, _)| position)
    }
}

/// Where `action` moves track `index`: "up" and "down" by one place in
/// sequence order; "raise" and "lower" by one place on screen.
pub(super) fn destination(tracks: &[Track], index: usize, action: &str) -> Result<usize, String> {
    match action {
        "up" => index
            .checked_sub(1)
            .ok_or_else(|| "Track is already first".to_owned()),
        "down" if index + 1 < tracks.len() => Ok(index + 1),
        "down" => Err("Track is already last".to_owned()),
        "raise" => screen_neighbour(tracks, index, true)
            .ok_or_else(|| "Track is already at the top".to_owned()),
        "lower" => screen_neighbour(tracks, index, false)
            .ok_or_else(|| "Track is already at the bottom".to_owned()),
        _ => Err("Unknown track action".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::{TrackPlacement, destination, placements, screen_neighbour, video_count};
    use prism_core::TrackId;
    use prism_project::{Track, TrackKind};

    fn track(kind: TrackKind) -> Track {
        Track {
            id: TrackId::new(),
            kind,
            clips: Vec::new(),
            locked: false,
            visible: true,
            muted: false,
        }
    }

    fn placed(name: &str, row: usize) -> TrackPlacement {
        TrackPlacement {
            name: name.into(),
            row,
        }
    }

    #[test]
    fn tracks_are_numbered_per_kind_and_video_stacks_upward() {
        // Creation order mixes kinds, as projects built by import do.
        let tracks = [
            track(TrackKind::Video),
            track(TrackKind::Audio),
            track(TrackKind::Video),
            track(TrackKind::Audio),
        ];
        assert_eq!(
            placements(&tracks),
            [
                placed("V1", 1),
                placed("A1", 2),
                placed("V2", 0),
                placed("A2", 3)
            ]
        );
        assert_eq!(video_count(&tracks), 2);
        let audio_only = [track(TrackKind::Audio)];
        assert_eq!(placements(&audio_only), [placed("A1", 0)]);
        assert_eq!(video_count(&audio_only), 0);
    }

    #[test]
    fn raising_and_lowering_follow_the_screen_within_a_kind() {
        let tracks = [
            track(TrackKind::Video),
            track(TrackKind::Audio),
            track(TrackKind::Video),
            track(TrackKind::Audio),
        ];
        // V1 (index 0) raises above V2 (index 2); V2 is already on top.
        assert_eq!(screen_neighbour(&tracks, 0, true), Some(2));
        assert_eq!(screen_neighbour(&tracks, 2, true), None);
        assert_eq!(screen_neighbour(&tracks, 2, false), Some(0));
        assert_eq!(screen_neighbour(&tracks, 0, false), None);
        // A1 (index 1) lowers below A2 (index 3); A1 is already first.
        assert_eq!(screen_neighbour(&tracks, 1, false), Some(3));
        assert_eq!(screen_neighbour(&tracks, 1, true), None);
        assert_eq!(screen_neighbour(&tracks, 3, true), Some(1));
        assert_eq!(screen_neighbour(&tracks, 9, true), None);
        assert_eq!(destination(&tracks, 0, "raise"), Ok(2));
        assert_eq!(
            destination(&tracks, 3, "down"),
            Err("Track is already last".to_owned())
        );
        assert_eq!(
            destination(&tracks, 0, "up"),
            Err("Track is already first".to_owned())
        );
        assert_eq!(destination(&tracks, 1, "down"), Ok(2));
        assert!(destination(&tracks, 0, "sideways").is_err());
    }
}
