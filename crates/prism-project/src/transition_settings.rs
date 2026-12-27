//! Settings of the transitions that move, reveal a shape or dip to a chosen
//! colour (`docs/QUESTIONS.md`, "Wipe, push and slide transitions" and
//! "Iris and clock wipes"): the direction of a Wipe, Push or Slide, the
//! softness of the edge of a Wipe, Iris or Clock Wipe, and the colour of a
//! Dip to Colour. They live beside the transition, keyed by its ID; the
//! defaults (left, hard edge, black) are not stored.

use super::{Project, ProjectError, ProjectValidationError, TransitionKind};
use prism_core::TransitionId;
use std::collections::{BTreeMap, BTreeSet};

/// Most softness a wipe's edge may have, in percent of the frame (of the
/// sweep for a Clock Wipe).
pub const MAX_WIPE_SOFTNESS: u8 = 50;

/// The way a wipe's edge or a pushed or sliding picture moves.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum TransitionDirection {
    /// Toward the left: the incoming clip enters from the right.
    #[default]
    Left,
    /// Toward the right: the incoming clip enters from the left.
    Right,
    /// Upward: the incoming clip enters from the bottom.
    Up,
    /// Downward: the incoming clip enters from the top.
    Down,
}

impl TransitionDirection {
    /// Every direction, in menu order.
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Up, Self::Down];

    /// The stored and protocol name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    /// The direction stored or sent as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|direction| direction.name() == name)
    }

    /// The name shown in Studio.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Up => "Up",
            Self::Down => "Down",
        }
    }
}

/// How a transition moves, how soft its edge is and what colour it dips
/// through.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct TransitionSettings {
    /// The way the edge or pictures move.
    pub direction: TransitionDirection,
    /// Width of a Wipe's, Iris's or Clock Wipe's soft edge, 0 to
    /// [`MAX_WIPE_SOFTNESS`] percent; 0 is a hard edge. Always 0 for the
    /// other kinds.
    pub softness: u8,
    /// The 8-bit RGB colour a Dip to Colour passes through; black for the
    /// other kinds.
    pub colour: [u8; 3],
}

impl TransitionSettings {
    /// Whether `kind` may have these settings: only the moving kinds take a
    /// direction other than the default, only a Wipe, Iris or Clock Wipe a
    /// softness, up to [`MAX_WIPE_SOFTNESS`], and only a Dip to Colour a
    /// colour other than black.
    #[must_use]
    pub fn suits(self, kind: TransitionKind) -> bool {
        let direction = kind.moves() || self.direction == TransitionDirection::default();
        let softness = if kind.soft_edged() {
            self.softness <= MAX_WIPE_SOFTNESS
        } else {
            self.softness == 0
        };
        let colour = kind == TransitionKind::DipToColour || self.colour == [0; 3];
        direction && softness && colour
    }

    /// These settings as far as `kind` takes them: the rest back at their
    /// defaults, and softness at most [`MAX_WIPE_SOFTNESS`].
    #[must_use]
    pub fn for_kind(self, kind: TransitionKind) -> Self {
        Self {
            direction: if kind.moves() {
                self.direction
            } else {
                TransitionDirection::default()
            },
            softness: if kind.soft_edged() {
                self.softness.min(MAX_WIPE_SOFTNESS)
            } else {
                0
            },
            colour: if kind == TransitionKind::DipToColour {
                self.colour
            } else {
                [0; 3]
            },
        }
    }
}

impl Project {
    /// A transition's settings; the defaults when none are stored.
    #[must_use]
    pub fn transition_settings(&self, transition_id: TransitionId) -> TransitionSettings {
        self.transition_settings
            .get(&transition_id)
            .copied()
            .unwrap_or_default()
    }

    /// Every transition with settings other than the defaults.
    #[must_use]
    pub const fn all_transition_settings(&self) -> &BTreeMap<TransitionId, TransitionSettings> {
        &self.transition_settings
    }

    /// Sets a transition's settings; the defaults remove them. Commands
    /// validate first.
    pub fn set_transition_settings(
        &mut self,
        transition_id: TransitionId,
        settings: TransitionSettings,
    ) {
        if settings == TransitionSettings::default() {
            self.transition_settings.remove(&transition_id);
        } else {
            self.transition_settings.insert(transition_id, settings);
        }
    }

    /// IDs of every transition that takes settings.
    fn transitions_with_settings(&self) -> BTreeSet<TransitionId> {
        self.sequences
            .values()
            .flat_map(|sequence| &sequence.transitions)
            .filter(|transition| transition.kind.has_settings())
            .map(|transition| transition.id)
            .collect()
    }

    /// Drops settings of transitions that are gone or no longer take them.
    pub(super) fn retain_live_transition_settings(&mut self) {
        let live = self.transitions_with_settings();
        self.transition_settings.retain(|id, _| live.contains(id));
    }

    pub(super) fn validate_transition_settings(&self) -> Result<(), ProjectError> {
        let kinds: BTreeMap<_, _> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.transitions)
            .map(|transition| (transition.id, transition.kind))
            .collect();
        for (id, settings) in &self.transition_settings {
            if !kinds
                .get(id)
                .is_some_and(|kind| kind.has_settings() && settings.suits(*kind))
            {
                return Err(ProjectValidationError::InvalidTransition {
                    transition_id: id.as_uuid().to_string(),
                }
                .into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{TransitionDirection, TransitionSettings};
    use crate::TransitionKind;

    #[test]
    fn settings_suit_only_the_kinds_that_move() {
        let soft = TransitionSettings {
            direction: TransitionDirection::Up,
            softness: 20,
            colour: [0; 3],
        };
        assert!(soft.suits(TransitionKind::Wipe));
        assert!(!soft.suits(TransitionKind::Push));
        assert!(!soft.suits(TransitionKind::Dissolve));
        let up = TransitionSettings {
            direction: TransitionDirection::Up,
            softness: 0,
            colour: [0; 3],
        };
        assert!(up.suits(TransitionKind::Slide));
        assert!(!up.suits(TransitionKind::DipToBlack));
        assert!(TransitionSettings::default().suits(TransitionKind::ConstantPower));
        let too_soft = TransitionSettings {
            direction: TransitionDirection::Left,
            softness: 51,
            colour: [0; 3],
        };
        assert!(!too_soft.suits(TransitionKind::Wipe));
        assert!(!too_soft.suits(TransitionKind::IrisRound));
        // Shapes take a softness but no direction; only Dip to Colour a
        // colour.
        let soft_iris = TransitionSettings {
            softness: 30,
            ..TransitionSettings::default()
        };
        for kind in [
            TransitionKind::IrisRound,
            TransitionKind::IrisBox,
            TransitionKind::ClockWipe,
        ] {
            assert!(soft_iris.suits(kind));
            assert!(!soft.suits(kind), "no direction");
        }
        let teal = TransitionSettings {
            colour: [0, 128, 128],
            ..TransitionSettings::default()
        };
        assert!(teal.suits(TransitionKind::DipToColour));
        assert!(!teal.suits(TransitionKind::DipToBlack));
        assert!(!teal.suits(TransitionKind::Wipe));
        assert!(!soft_iris.suits(TransitionKind::DipToColour));
        // Switching kind keeps only what the new kind takes.
        let mixed = TransitionSettings {
            direction: TransitionDirection::Down,
            softness: 20,
            colour: [9, 9, 9],
        };
        assert_eq!(
            mixed.for_kind(TransitionKind::IrisBox),
            TransitionSettings {
                softness: 20,
                ..TransitionSettings::default()
            }
        );
        assert_eq!(
            mixed.for_kind(TransitionKind::DipToColour),
            TransitionSettings {
                colour: [9, 9, 9],
                ..TransitionSettings::default()
            }
        );
        assert_eq!(
            mixed.for_kind(TransitionKind::Slide),
            TransitionSettings {
                direction: TransitionDirection::Down,
                ..TransitionSettings::default()
            }
        );
        assert_eq!(
            TransitionDirection::from_name("down"),
            Some(TransitionDirection::Down)
        );
    }
}
