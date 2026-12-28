//! Interpret Footage: field order (`docs/QUESTIONS.md`, "Interpret
//! Footage: field order (#652)"). A source's field order set by hand,
//! which preview and export use instead of what the file says. Sources
//! left as the file says are not stored.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::MediaAssetId;
use std::collections::BTreeMap;

/// How a source's fields are to be read, whatever the file says.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum MediaFieldOrder {
    /// Whole frames: never deinterlaced.
    Progressive,
    /// Interlaced, the upper field shown first.
    UpperFirst,
    /// Interlaced, the lower field shown first.
    LowerFirst,
}

impl MediaFieldOrder {
    /// The name stored in project files.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Progressive => "progressive",
            Self::UpperFirst => "upper",
            Self::LowerFirst => "lower",
        }
    }

    /// The order stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Progressive, Self::UpperFirst, Self::LowerFirst]
            .into_iter()
            .find(|order| order.name() == name)
    }
}

impl Project {
    /// The field order set by hand for `media_id`, if any.
    #[must_use]
    pub fn media_field_order(&self, media_id: MediaAssetId) -> Option<MediaFieldOrder> {
        self.media_field_orders.get(&media_id).copied()
    }

    /// Every field order set by hand.
    #[must_use]
    pub const fn media_field_orders(&self) -> &BTreeMap<MediaAssetId, MediaFieldOrder> {
        &self.media_field_orders
    }

    /// Sets `media_id`'s field order, or `None` to read it from the file.
    /// Commands validate first.
    pub fn set_media_field_order(
        &mut self,
        media_id: MediaAssetId,
        order: Option<MediaFieldOrder>,
    ) {
        match order {
            Some(order) => self.media_field_orders.insert(media_id, order),
            None => self.media_field_orders.remove(&media_id),
        };
    }

    /// Logging fields, field orders and pixel aspects refer only to media the project
    /// holds.
    pub(super) fn validate_media_records(&self) -> Result<(), ProjectError> {
        if self
            .media_logs
            .keys()
            .any(|id| !self.media.contains_key(id))
        {
            return Err(ProjectValidationError::OrphanMediaLog.into());
        }
        if self
            .media_field_orders
            .keys()
            .any(|id| !self.media.contains_key(id))
        {
            return Err(ProjectValidationError::OrphanMediaFieldOrder.into());
        }
        if self
            .media_pixel_aspects
            .keys()
            .any(|id| !self.media.contains_key(id))
        {
            return Err(ProjectValidationError::OrphanMediaPixelAspect.into());
        }
        Ok(())
    }
}
