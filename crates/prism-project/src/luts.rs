//! Project LUTs (`docs/QUESTIONS.md`, "LUTs"): the files LUT effects use,
//! referenced in place like media and keyed by identifier, so relinking a
//! moved file changes one entry. A LUT no effect uses is dropped when edits
//! are committed.

use super::{Project, ProjectError, ProjectValidationError, VideoEffectKind};
use prism_core::LutId;
use std::collections::{BTreeMap, BTreeSet};

impl Project {
    /// Every LUT the project lists, by identifier.
    #[must_use]
    pub const fn luts(&self) -> &BTreeMap<LutId, String> {
        &self.luts
    }

    /// The file of LUT `id`, if the project lists it.
    #[must_use]
    pub fn lut_path(&self, id: LutId) -> Option<&str> {
        self.luts.get(&id).map(String::as_str)
    }

    /// Lists (or repoints) LUT `id` at `path`. Commands validate first.
    pub fn set_lut_path(&mut self, id: LutId, path: String) {
        self.luts.insert(id, path);
    }

    /// The LUTs some effect uses.
    fn used_luts(&self) -> BTreeSet<LutId> {
        self.all_clip_effects()
            .values()
            .flatten()
            .filter_map(|effect| match effect.kind {
                VideoEffectKind::Lut { lut, .. } => Some(lut),
                _ => None,
            })
            .collect()
    }

    /// Drops LUTs no effect uses; runs with the effect clean-up before each
    /// transaction is validated.
    pub(super) fn retain_used_luts(&mut self) {
        let used = self.used_luts();
        self.luts.retain(|id, _| used.contains(id));
    }

    pub(super) fn validate_luts(&self) -> Result<(), ProjectError> {
        let reason = if self
            .used_luts()
            .iter()
            .any(|id| !self.luts.contains_key(id))
        {
            Some("an effect uses a LUT the project does not list")
        } else if self
            .luts
            .values()
            .any(|path| path.trim().is_empty() || path.contains('\0'))
        {
            Some("a LUT has no file")
        } else {
            None
        };
        match reason {
            Some(reason) => Err(ProjectValidationError::InvalidClipEffects { reason }.into()),
            None => Ok(()),
        }
    }
}
