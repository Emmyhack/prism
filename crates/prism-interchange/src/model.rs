//! The neutral timeline every format is written from and read into.

use prism_project::{MarkerColor, TrackKind, TransitionKind};
use prism_timeline::RationalTime;

/// One sequence as other editors see it.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    /// The sequence's name.
    pub name: String,
    /// Frames per second.
    pub frame_rate: RationalTime,
    /// Whether its timecode is drop-frame (29.97 and 59.94 fps only).
    pub drop_frame: bool,
    /// The picture's width and height, when the file gives them.
    pub canvas: Option<(u32, u32)>,
    /// Sequence markers, at sequence times.
    pub markers: Vec<Marker>,
    /// Tracks, video and audio, each kind bottom to top.
    pub tracks: Vec<Track>,
}

/// One track: its items play one after another from time zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Video or audio.
    pub kind: TrackKind,
    /// The track's name, such as V1.
    pub name: String,
    /// Shown (video) or heard (audio).
    pub enabled: bool,
    /// Locked against edits.
    pub locked: bool,
    /// Clips and gaps in order, with dissolves between neighbours.
    pub items: Vec<Item>,
}

/// One thing on a track.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Media playing for a while.
    Clip(Clip),
    /// Nothing, for a while.
    Gap(RationalTime),
    /// A dissolve between the clips either side; it takes no track time.
    Transition(Transition),
}

impl Item {
    /// How much track time the item takes.
    #[must_use]
    pub const fn duration(&self) -> RationalTime {
        match self {
            Self::Clip(clip) => clip.duration,
            Self::Gap(duration) => *duration,
            Self::Transition(_) => RationalTime::ZERO,
        }
    }
}

/// A clip of media.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// What editors show for it: the media's file name.
    pub name: String,
    /// The media file's path.
    pub path: String,
    /// The first source time shown (the held frame for a held clip).
    pub source_start: RationalTime,
    /// How long it lasts on the track.
    pub duration: RationalTime,
    /// Source time per track time; 1 is normal speed.
    pub speed: RationalTime,
    /// Shows `source_start` throughout.
    pub held: bool,
    /// Markers on the media within the clip, at source times.
    pub markers: Vec<Marker>,
    /// Clips with the same number move together (picture with its sound).
    pub link: Option<u32>,
    /// Shown and heard; a disabled clip stays in place but plays nothing
    /// (`docs/QUESTIONS.md`, "Clip Enable in interchange (#684)").
    pub enabled: bool,
}

/// A transition between two neighbouring clips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    /// How long it runs before the cut, over the outgoing clip.
    pub before_cut: RationalTime,
    /// How long it runs after the cut, over the incoming clip.
    pub after_cut: RationalTime,
    /// A dissolve on picture, or an audio crossfade.
    pub kind: TransitionKind,
}

/// A marker.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    /// Where it is.
    pub time: RationalTime,
    /// How long it lasts; zero for a point.
    pub duration: RationalTime,
    /// Its name.
    pub label: String,
    /// Its note.
    pub comment: String,
    /// Its colour.
    pub color: MarkerColor,
}
