//! Protocol shape for title animation (`docs/QUESTIONS.md`, "Animated
//! titles and credit rolls"): a move in, a move out and a roll or crawl.

use super::clipboard_dtos::time;
use super::protocol::{ProtocolError, RationalTimeDto};
use super::{Deserialize, Serialize};
use prism_project::{
    TitleAnimation, TitleEase, TitleEdge, TitleMotion, TitleMove, TitleMoveKind, TitleRevealUnit,
};

/// What a move does on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleMoveKindDto {
    /// Fades from or to transparent.
    Fade,
    /// Slides from or to an `edge`.
    Slide,
    /// Grows from or shrinks to nothing.
    Scale,
    /// Types on or off by `unit`.
    Typewriter,
}

/// A frame edge on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleEdgeDto {
    /// The left side.
    Left,
    /// The right side.
    Right,
    /// The top.
    Top,
    /// The bottom.
    Bottom,
}

/// What a typewriter reveals at a time, on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleRevealUnitDto {
    /// A letter at a time.
    Character,
    /// A word at a time.
    Word,
}

/// A move's pace on the wire.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleEaseDto {
    /// Even.
    #[default]
    Linear,
    /// Starts slowly.
    EaseIn,
    /// Ends slowly.
    EaseOut,
    /// Starts and ends slowly.
    EaseInOut,
}

/// A roll or crawl on the wire.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleMotionDto {
    /// No movement.
    #[default]
    Still,
    /// Rolls up across the frame over the title.
    Roll,
    /// Crawls left across the frame over the title.
    Crawl,
}

/// A move in or out on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleMoveDto {
    /// What it does.
    pub kind: TitleMoveKindDto,
    /// The edge, for a slide only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<TitleEdgeDto>,
    /// Characters or words, for a typewriter only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<TitleRevealUnitDto>,
    /// How long it lasts, above 0 and at most 60 seconds.
    pub duration: RationalTimeDto,
    /// Its pace; linear when left out.
    #[serde(default)]
    pub ease: TitleEaseDto,
}

/// A title's animation on the wire; everything may be left out.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleAnimationDto {
    /// The move in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrance: Option<TitleMoveDto>,
    /// The move out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<TitleMoveDto>,
    /// A roll or crawl across the title.
    #[serde(default)]
    pub motion: TitleMotionDto,
}

impl TryFrom<TitleMoveDto> for TitleMove {
    type Error = ProtocolError;

    fn try_from(value: TitleMoveDto) -> Result<Self, Self::Error> {
        let kind = match (value.kind, value.edge, value.unit) {
            (TitleMoveKindDto::Fade, None, None) => TitleMoveKind::Fade,
            (TitleMoveKindDto::Scale, None, None) => TitleMoveKind::Scale,
            (TitleMoveKindDto::Slide, Some(edge), None) => TitleMoveKind::Slide(match edge {
                TitleEdgeDto::Left => TitleEdge::Left,
                TitleEdgeDto::Right => TitleEdge::Right,
                TitleEdgeDto::Top => TitleEdge::Top,
                TitleEdgeDto::Bottom => TitleEdge::Bottom,
            }),
            (TitleMoveKindDto::Typewriter, None, Some(unit)) => {
                TitleMoveKind::Typewriter(match unit {
                    TitleRevealUnitDto::Character => TitleRevealUnit::Character,
                    TitleRevealUnitDto::Word => TitleRevealUnit::Word,
                })
            }
            _ => return Err(ProtocolError::InvalidTitleAnimation),
        };
        Ok(Self {
            kind,
            duration: value.duration.try_into()?,
            ease: match value.ease {
                TitleEaseDto::Linear => TitleEase::Linear,
                TitleEaseDto::EaseIn => TitleEase::EaseIn,
                TitleEaseDto::EaseOut => TitleEase::EaseOut,
                TitleEaseDto::EaseInOut => TitleEase::EaseInOut,
            },
        })
    }
}

impl From<TitleMove> for TitleMoveDto {
    fn from(movement: TitleMove) -> Self {
        let (kind, edge, unit) = match movement.kind {
            TitleMoveKind::Fade => (TitleMoveKindDto::Fade, None, None),
            TitleMoveKind::Scale => (TitleMoveKindDto::Scale, None, None),
            TitleMoveKind::Slide(edge) => (
                TitleMoveKindDto::Slide,
                Some(match edge {
                    TitleEdge::Left => TitleEdgeDto::Left,
                    TitleEdge::Right => TitleEdgeDto::Right,
                    TitleEdge::Top => TitleEdgeDto::Top,
                    TitleEdge::Bottom => TitleEdgeDto::Bottom,
                }),
                None,
            ),
            TitleMoveKind::Typewriter(unit) => (
                TitleMoveKindDto::Typewriter,
                None,
                Some(match unit {
                    TitleRevealUnit::Character => TitleRevealUnitDto::Character,
                    TitleRevealUnit::Word => TitleRevealUnitDto::Word,
                }),
            ),
        };
        Self {
            kind,
            edge,
            unit,
            duration: time(movement.duration),
            ease: match movement.ease {
                TitleEase::Linear => TitleEaseDto::Linear,
                TitleEase::EaseIn => TitleEaseDto::EaseIn,
                TitleEase::EaseOut => TitleEaseDto::EaseOut,
                TitleEase::EaseInOut => TitleEaseDto::EaseInOut,
            },
        }
    }
}

impl TryFrom<TitleAnimationDto> for TitleAnimation {
    type Error = ProtocolError;

    fn try_from(value: TitleAnimationDto) -> Result<Self, Self::Error> {
        Ok(Self {
            entrance: value.entrance.map(TryInto::try_into).transpose()?,
            exit: value.exit.map(TryInto::try_into).transpose()?,
            motion: match value.motion {
                TitleMotionDto::Still => TitleMotion::Still,
                TitleMotionDto::Roll => TitleMotion::Roll,
                TitleMotionDto::Crawl => TitleMotion::Crawl,
            },
        })
    }
}

impl From<TitleAnimation> for TitleAnimationDto {
    fn from(animation: TitleAnimation) -> Self {
        Self {
            entrance: animation.entrance.map(Into::into),
            exit: animation.exit.map(Into::into),
            motion: match animation.motion {
                TitleMotion::Still => TitleMotionDto::Still,
                TitleMotion::Roll => TitleMotionDto::Roll,
                TitleMotion::Crawl => TitleMotionDto::Crawl,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animations_read_check_their_parts_and_round_trip() -> Result<(), Box<dyn std::error::Error>>
    {
        let dto: TitleAnimationDto = serde_json::from_str(
            r#"{"entrance": {"kind": "slide", "edge": "left",
                             "duration": {"value": 1, "timescale": 2}, "ease": "easeOut"},
                "exit": {"kind": "typewriter", "unit": "word",
                         "duration": {"value": 1, "timescale": 1}},
                "motion": "roll"}"#,
        )?;
        let animation = TitleAnimation::try_from(dto)?;
        assert_eq!(
            animation
                .entrance
                .map(|entrance| (entrance.kind, entrance.ease)),
            Some((TitleMoveKind::Slide(TitleEdge::Left), TitleEase::EaseOut))
        );
        assert_eq!(
            animation.exit.map(|exit| (exit.kind, exit.ease)),
            Some((
                TitleMoveKind::Typewriter(TitleRevealUnit::Word),
                TitleEase::Linear
            ))
        );
        assert_eq!(animation.motion, TitleMotion::Roll);
        assert_eq!(
            TitleAnimation::try_from(TitleAnimationDto::from(animation))?,
            animation
        );
        let bare: TitleAnimationDto = serde_json::from_str("{}")?;
        assert_eq!(TitleAnimation::try_from(bare)?, TitleAnimation::NONE);
        for broken in [
            r#"{"entrance": {"kind": "slide", "duration": {"value": 1, "timescale": 1}}}"#,
            r#"{"exit": {"kind": "fade", "edge": "top", "duration": {"value": 1, "timescale": 1}}}"#,
        ] {
            let dto: TitleAnimationDto = serde_json::from_str(broken)?;
            assert_eq!(
                TitleAnimation::try_from(dto),
                Err(ProtocolError::InvalidTitleAnimation)
            );
        }
        Ok(())
    }
}
