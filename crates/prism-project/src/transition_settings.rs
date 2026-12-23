//! Settings of the transitions that move (`docs/QUESTIONS.md`, "Wipe, push
//! and slide transitions"): the direction of a Wipe, Push or Slide, and the
//! softness of a wipe's edge. They live beside the transition, keyed by its
//! ID; the defaults (left, hard edge) are not stored.

use super::{Project, ProjectError, ProjectValidationError, TransitionKind};
use prism_core::TransitionId;
use std::collections::{BTreeMap, BTreeSet};

/// Most softness a wipe's edge may have, in percent of the frame.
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

/// How a Wipe, Push or Slide moves.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct TransitionSettings {
    /// The way the edge or pictures move.
    pub direction: TransitionDirection,
    /// Width of a wipe's soft edge, 0 to [`MAX_WIPE_SOFTNESS`] percent of
    /// the frame; 0 is a hard edge. Always 0 for the other kinds.
    pub softness: u8,
}

impl TransitionSettings {
    /// Whether `kind` may have these settings: only the moving kinds take a
    /// direction other than the default, and only a wipe a softness, up to
    /// [`MAX_WIPE_SOFTNESS`].
    #[must_use]
    pub fn suits(self, kind: TransitionKind) -> bool {
        match kind {
            TransitionKind::Wipe => self.softness <= MAX_WIPE_SOFTNESS,
            TransitionKind::Push | TransitionKind::Slide => self.softness == 0,
            _ => self == Self::default(),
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

    /// IDs of every Wipe, Push and Slide.
    fn moving_transitions(&self) -> BTreeSet<TransitionId> {
        self.sequences
            .values()
            .flat_map(|sequence| &sequence.transitions)
            .filter(|transition| transition.kind.moves())
            .map(|transition| transition.id)
            .collect()
    }

    /// Drops settings of transitions that are gone or no longer move.
    pub(super) fn retain_live_transition_settings(&mut self) {
        let live = self.moving_transitions();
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
                .is_some_and(|kind| kind.moves() && settings.suits(*kind))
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
        };
        assert!(soft.suits(TransitionKind::Wipe));
        assert!(!soft.suits(TransitionKind::Push));
        assert!(!soft.suits(TransitionKind::Dissolve));
        let up = TransitionSettings {
            direction: TransitionDirection::Up,
            softness: 0,
        };
        assert!(up.suits(TransitionKind::Slide));
        assert!(!up.suits(TransitionKind::DipToBlack));
        assert!(TransitionSettings::default().suits(TransitionKind::ConstantPower));
        let too_soft = TransitionSettings {
            direction: TransitionDirection::Left,
            softness: 51,
        };
        assert!(!too_soft.suits(TransitionKind::Wipe));
        assert_eq!(
            TransitionDirection::from_name("down"),
            Some(TransitionDirection::Down)
        );
    }
}
