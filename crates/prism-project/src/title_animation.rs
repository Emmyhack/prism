//! Title animation (`docs/QUESTIONS.md`, "Animated titles and credit
//! rolls"): a move in at the title's start, a move out at its end, and an
//! optional roll or crawl across its whole duration. Kept in the title's
//! style, so Apply Title, Duplicate, templates and undo carry it with the
//! rest. [`TitleAnimation::state_at`] says how the title looks at a moment;
//! the renderer draws that, for preview and export alike.

use prism_timeline::RationalTime;

/// The longest a move in or out may last, in seconds.
pub const MAX_TITLE_MOVE_SECONDS: i64 = 60;

/// A side of the frame a title slides in from or out to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TitleEdge {
    /// The left side.
    Left,
    /// The right side.
    Right,
    /// The top.
    Top,
    /// The bottom.
    Bottom,
}

/// What a typewriter move reveals at a time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TitleRevealUnit {
    /// One letter (or space) at a time.
    Character,
    /// One word at a time.
    Word,
}

/// How a title moves in or out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TitleMoveKind {
    /// Fades from or to transparent.
    Fade,
    /// Slides one frame's width or height from or to an edge.
    Slide(TitleEdge),
    /// Grows from or shrinks to nothing about the text's centre.
    Scale,
    /// Types the text on, or takes it back off from the end; shapes and
    /// backgrounds stay.
    Typewriter(TitleRevealUnit),
}

impl TitleMoveKind {
    /// Every kind, in menu order.
    pub const ALL: [Self; 8] = [
        Self::Fade,
        Self::Slide(TitleEdge::Left),
        Self::Slide(TitleEdge::Right),
        Self::Slide(TitleEdge::Top),
        Self::Slide(TitleEdge::Bottom),
        Self::Scale,
        Self::Typewriter(TitleRevealUnit::Character),
        Self::Typewriter(TitleRevealUnit::Word),
    ];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fade => "fade",
            Self::Slide(TitleEdge::Left) => "slide_left",
            Self::Slide(TitleEdge::Right) => "slide_right",
            Self::Slide(TitleEdge::Top) => "slide_top",
            Self::Slide(TitleEdge::Bottom) => "slide_bottom",
            Self::Scale => "scale",
            Self::Typewriter(TitleRevealUnit::Character) => "typewriter_character",
            Self::Typewriter(TitleRevealUnit::Word) => "typewriter_word",
        }
    }

    /// The kind called `name` by [`Self::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// How a move's pace changes over its duration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TitleEase {
    /// An even pace.
    Linear,
    /// Starts slowly.
    EaseIn,
    /// Ends slowly.
    EaseOut,
    /// Starts and ends slowly.
    EaseInOut,
}

impl TitleEase {
    /// Every ease, in menu order.
    pub const ALL: [Self; 4] = [Self::Linear, Self::EaseIn, Self::EaseOut, Self::EaseInOut];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseIn => "ease_in",
            Self::EaseOut => "ease_out",
            Self::EaseInOut => "ease_in_out",
        }
    }

    /// The ease called `name` by [`Self::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ease| ease.name() == name)
    }

    /// `progress` (0 to 1) at this pace: cubic curves for the eases.
    #[must_use]
    pub fn apply(self, progress: f32) -> f32 {
        let p = progress.clamp(0.0, 1.0);
        match self {
            Self::Linear => p,
            Self::EaseIn => p * p * p,
            Self::EaseOut => 1.0 - (1.0 - p).powi(3),
            Self::EaseInOut => {
                if p < 0.5 {
                    4.0 * p * p * p
                } else {
                    1.0 - (-2.0 * p + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

/// A move in or out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TitleMove {
    /// What the move does.
    pub kind: TitleMoveKind,
    /// How long it lasts: above 0 and at most 60 seconds. When the moves in
    /// and out together outlast the title, both shorten in proportion.
    pub duration: RationalTime,
    /// Its pace.
    pub ease: TitleEase,
}

impl TitleMove {
    /// Whether the duration is in range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.duration.is_positive()
            && self.duration <= RationalTime::from_integer(MAX_TITLE_MOVE_SECONDS)
    }
}

/// Movement across a title's whole duration, at a speed set by it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TitleMotion {
    /// Stays where it is.
    Still,
    /// Rolls up, as credits do: the text starts just below the frame and
    /// ends just above it.
    Roll,
    /// Crawls left, as a ticker does: the text starts just past the right
    /// edge and ends just past the left.
    Crawl,
}

impl TitleMotion {
    /// Every motion, in menu order.
    pub const ALL: [Self; 3] = [Self::Still, Self::Roll, Self::Crawl];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Still => "still",
            Self::Roll => "roll",
            Self::Crawl => "crawl",
        }
    }

    /// The motion called `name` by [`Self::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|motion| motion.name() == name)
    }
}

/// A title's animation; the default has none.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TitleAnimation {
    /// The move in at the title's start.
    pub entrance: Option<TitleMove>,
    /// The move out at the title's end.
    pub exit: Option<TitleMove>,
    /// Movement across the whole title.
    pub motion: TitleMotion,
}

/// How an animated title looks at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleAnimationState {
    /// Opacity of the whole title, 0 to 1.
    pub opacity: f32,
    /// Size of the whole title about its text's centre, 0 to 1.
    pub scale: f32,
    /// Shift of the whole title, in frame widths and heights.
    pub slide: [f32; 2],
    /// The share of the text's characters or words shown, 0 to 1; none
    /// shows all of it.
    pub reveal: Option<(TitleRevealUnit, f32)>,
    /// How far a roll or crawl has gone, 0 to 1.
    pub motion: f32,
}

impl TitleAnimationState {
    /// The title as it rests, with nothing moving.
    pub const REST: Self = Self {
        opacity: 1.0,
        scale: 1.0,
        slide: [0.0, 0.0],
        reveal: None,
        motion: 0.0,
    };
}

impl TitleAnimation {
    /// No animation.
    pub const NONE: Self = Self {
        entrance: None,
        exit: None,
        motion: TitleMotion::Still,
    };

    /// Whether the title changes over time at all.
    #[must_use]
    pub fn is_animated(&self) -> bool {
        *self != Self::NONE
    }

    /// Whether both moves are in range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.entrance.is_none_or(|entrance| entrance.is_valid())
            && self.exit.is_none_or(|exit| exit.is_valid())
    }

    /// How a title starting at `start` and lasting `duration` looks at
    /// `time` (inside it or not; times outside are clamped).
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn state_at(
        &self,
        start: RationalTime,
        duration: RationalTime,
        time: RationalTime,
    ) -> TitleAnimationState {
        if !self.is_animated() {
            return TitleAnimationState::REST;
        }
        let total = duration.as_seconds_f64().max(0.0);
        let elapsed = (time.as_seconds_f64() - start.as_seconds_f64()).clamp(0.0, total);
        let seconds = |movement: Option<TitleMove>| {
            movement.map_or(0.0, |movement| movement.duration.as_seconds_f64())
        };
        let (mut entering, mut leaving) = (seconds(self.entrance), seconds(self.exit));
        if entering + leaving > total && entering + leaving > 0.0 {
            let fit = total / (entering + leaving);
            entering *= fit;
            leaving *= fit;
        }
        let mut state = TitleAnimationState::REST;
        if let Some(entrance) = self.entrance {
            let progress = if entering > 0.0 {
                (elapsed / entering) as f32
            } else {
                1.0
            };
            apply_move(&mut state, entrance, entrance.ease.apply(progress), true);
        }
        if let Some(exit) = self.exit {
            let progress = if leaving > 0.0 {
                ((elapsed - (total - leaving)) / leaving) as f32
            } else {
                0.0
            };
            apply_move(&mut state, exit, exit.ease.apply(progress), false);
        }
        if self.motion != TitleMotion::Still && total > 0.0 {
            state.motion = (elapsed / total) as f32;
        }
        state
    }
}

/// Applies `movement` at eased `progress`: for a move in, 0 is hidden and
/// 1 at rest; for a move out, 0 is at rest and 1 gone.
fn apply_move(state: &mut TitleAnimationState, movement: TitleMove, progress: f32, entering: bool) {
    let away = if entering { 1.0 - progress } else { progress };
    if away <= 0.0 {
        return;
    }
    match movement.kind {
        TitleMoveKind::Fade => state.opacity *= 1.0 - away,
        TitleMoveKind::Scale => state.scale *= 1.0 - away,
        TitleMoveKind::Slide(edge) => match edge {
            TitleEdge::Left => state.slide[0] -= away,
            TitleEdge::Right => state.slide[0] += away,
            TitleEdge::Top => state.slide[1] -= away,
            TitleEdge::Bottom => state.slide[1] += away,
        },
        TitleMoveKind::Typewriter(unit) => {
            let shown = 1.0 - away;
            state.reveal = Some(match state.reveal {
                Some((_, already)) if already < shown => (unit, already),
                _ => (unit, shown),
            });
        }
    }
}

impl Default for TitleAnimation {
    fn default() -> Self {
        Self::NONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: i64, timescale: u32) -> RationalTime {
        RationalTime::new(value, timescale).unwrap_or(RationalTime::ZERO)
    }

    fn movement(kind: TitleMoveKind, tenths: i64) -> TitleMove {
        TitleMove {
            kind,
            duration: seconds(tenths, 10),
            ease: TitleEase::Linear,
        }
    }

    #[test]
    fn names_round_trip_and_ranges_hold() {
        for kind in TitleMoveKind::ALL {
            assert_eq!(TitleMoveKind::from_name(kind.name()), Some(kind));
        }
        for ease in TitleEase::ALL {
            assert_eq!(TitleEase::from_name(ease.name()), Some(ease));
            assert!(ease.apply(0.0).abs() < 1e-6 && (ease.apply(1.0) - 1.0).abs() < 1e-6);
        }
        for motion in TitleMotion::ALL {
            assert_eq!(TitleMotion::from_name(motion.name()), Some(motion));
        }
        assert_eq!(TitleMoveKind::from_name("spin"), None);
        assert!(movement(TitleMoveKind::Fade, 5).is_valid());
        assert!(!movement(TitleMoveKind::Fade, 0).is_valid());
        assert!(!movement(TitleMoveKind::Fade, 601).is_valid());
        assert!(TitleEase::EaseOut.apply(0.5) > 0.5 && TitleEase::EaseIn.apply(0.5) < 0.5);
    }

    #[test]
    fn moves_in_and_out_follow_the_clock() {
        let animation = TitleAnimation {
            entrance: Some(movement(TitleMoveKind::Fade, 10)),
            exit: Some(movement(TitleMoveKind::Slide(TitleEdge::Left), 10)),
            motion: TitleMotion::Still,
        };
        let start = seconds(2, 1);
        let duration = seconds(4, 1);
        let at = |tenths| animation.state_at(start, duration, seconds(tenths, 10));
        assert!(at(20).opacity.abs() < 1e-6, "hidden at the start");
        assert!((at(25).opacity - 0.5).abs() < 1e-6, "half faded in");
        assert_eq!(at(35), TitleAnimationState::REST, "at rest in the middle");
        assert!(
            (at(55).slide[0] + 0.5).abs() < 1e-6,
            "half gone to the left"
        );
        assert!((at(60).slide[0] + 1.0).abs() < 1e-6, "gone at the end");
    }

    #[test]
    fn long_moves_share_a_short_title_and_reveal_and_motion_progress() {
        let animation = TitleAnimation {
            entrance: Some(movement(
                TitleMoveKind::Typewriter(TitleRevealUnit::Word),
                30,
            )),
            exit: Some(movement(TitleMoveKind::Scale, 10)),
            motion: TitleMotion::Roll,
        };
        // A 2 s title: the moves shorten to 1.5 s in and 0.5 s out.
        let duration = seconds(2, 1);
        let state = animation.state_at(RationalTime::ZERO, duration, seconds(75, 100));
        assert_eq!(state.reveal, Some((TitleRevealUnit::Word, 0.5)));
        assert!((state.motion - 0.375).abs() < 1e-6);
        let state = animation.state_at(RationalTime::ZERO, duration, seconds(175, 100));
        assert_eq!(state.reveal, None);
        assert!((state.scale - 0.5).abs() < 1e-6);
        assert!(!TitleAnimation::NONE.is_animated());
        assert_eq!(
            TitleAnimation::NONE.state_at(RationalTime::ZERO, duration, seconds(1, 1)),
            TitleAnimationState::REST
        );
    }
}
