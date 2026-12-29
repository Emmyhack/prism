//! Custom Program monitor guides (`docs/QUESTIONS.md`, "Custom guides
//! (#712)"): horizontal and vertical lines you add, drag, lock and clear,
//! kept with the project's view, and named guide sets offered in every
//! project.

use super::{NativeExportRuntime, PrismStudio};
use crate::guide_sets::{self, GuideSet};
use crate::view_preferences::Guide;

/// Where a new guide goes: the middle, then thirds and quarters, the first
/// place no guide of its direction holds.
const PLACES: [f32; 5] = [0.5, 1.0 / 3.0, 2.0 / 3.0, 0.25, 0.75];

/// `guides` with a new one of direction `vertical`.
pub(super) fn with_new_guide(guides: &[Guide], vertical: bool) -> Result<Vec<Guide>, String> {
    if guides.len() >= Guide::LIMIT {
        return Err(format!("You can keep up to {} guides", Guide::LIMIT));
    }
    let taken = |at: f32| {
        guides
            .iter()
            .any(|guide| guide.vertical == vertical && (guide.at - at).abs() < 1e-4)
    };
    let at = PLACES.into_iter().find(|at| !taken(*at)).unwrap_or(0.5);
    let mut guides = guides.to_vec();
    guides.push(Guide { vertical, at });
    Ok(guides)
}

/// A guide's label, as "Vertical guide 50.0%".
pub(super) fn label(guide: Guide) -> String {
    format!(
        "{} guide {:.1}%",
        if guide.vertical {
            "Vertical"
        } else {
            "Horizontal"
        },
        guide.at * 100.0
    )
}

impl NativeExportRuntime {
    /// Your guide sets, read from their file the first time.
    pub(super) fn guide_sets(&self) -> Vec<GuideSet> {
        let mut sets = self.guide_sets.borrow_mut();
        sets.get_or_insert_with(|| {
            self.guide_set_store
                .borrow()
                .as_deref()
                .and_then(|store| guide_sets::load(store).ok())
                .unwrap_or_default()
        })
        .clone()
    }

    fn store_guide_sets(&self, sets: Vec<GuideSet>) -> Result<(), String> {
        if let Some(store) = self.guide_set_store.borrow().as_deref() {
            guide_sets::save(store, &sets).map_err(|error| error.to_string())?;
        }
        *self.guide_sets.borrow_mut() = Some(sets);
        Ok(())
    }

    /// Routes the `guides.` commands.
    pub(super) fn guide_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let index = |prefix: &str| {
            command
                .strip_prefix(prefix)
                .and_then(|index| index.parse::<usize>().ok())
        };
        match command {
            "guides.add_horizontal" | "guides.add_vertical" => {
                let vertical = command == "guides.add_vertical";
                let guides = with_new_guide(&ui.get_custom_guides(), vertical)?;
                let added = guides.last().copied().map(label).unwrap_or_default();
                ui.set_custom_guides(guides);
                ui.set_custom_guides_shown(true);
                ui.set_feedback(format!("Added a {}", added.to_lowercase()).into());
                Ok(())
            }
            "guides.toggle_show" => {
                ui.set_custom_guides_shown(!ui.get_custom_guides_shown());
                Ok(())
            }
            "guides.toggle_lock" => {
                let locked = !ui.get_custom_guides_locked();
                ui.set_custom_guides_locked(locked);
                ui.set_feedback(
                    if locked {
                        "Guides locked"
                    } else {
                        "Guides unlocked"
                    }
                    .into(),
                );
                Ok(())
            }
            "guides.clear" => {
                if ui.get_custom_guides().is_empty() {
                    return Err("There are no guides to clear".to_owned());
                }
                ui.set_custom_guides(Vec::new());
                ui.set_feedback("Cleared the guides".into());
                Ok(())
            }
            "guides.save_dialog" => {
                if ui.get_custom_guides().is_empty() {
                    return Err("Add a guide first".to_owned());
                }
                ui.set_sequence_dialog_name(
                    format!("Guides {}", self.guide_sets().len() + 1).into(),
                );
                ui.set_sequence_dialog("save-guides".into());
                Ok(())
            }
            "guides.save_set" => {
                let set = GuideSet {
                    name: ui.get_sequence_dialog_name().trim().to_owned(),
                    guides: ui.get_custom_guides(),
                };
                let name = set.name.clone();
                self.store_guide_sets(guide_sets::with_saved(self.guide_sets(), set)?)?;
                ui.set_sequence_dialog("".into());
                ui.set_feedback(format!("Saved the {name} guide set").into());
                Ok(())
            }
            _ => {
                if let Some(index) = index("guides.set.apply.") {
                    let sets = self.guide_sets();
                    let set = sets.get(index).ok_or("That guide set is no longer saved")?;
                    ui.set_custom_guides(set.guides.clone());
                    ui.set_custom_guides_shown(true);
                    ui.set_feedback(format!("{} guides", set.name).into());
                    return Ok(());
                }
                if let Some(index) = index("guides.set.delete.") {
                    let mut sets = self.guide_sets();
                    if index >= sets.len() {
                        return Err("That guide set is no longer saved".to_owned());
                    }
                    let removed = sets.remove(index);
                    self.store_guide_sets(sets)?;
                    ui.set_feedback(format!("Deleted the {} guide set", removed.name).into());
                    return Ok(());
                }
                Err(format!("Unknown guides command {command}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{label, with_new_guide};
    use crate::view_preferences::Guide;

    #[test]
    fn new_guides_take_the_first_free_place_of_their_direction() -> Result<(), String> {
        let guides = with_new_guide(&[], true)?;
        assert_eq!(
            guides,
            [Guide {
                vertical: true,
                at: 0.5
            }]
        );
        let guides = with_new_guide(&guides, false)?;
        assert!((guides[1].at - 0.5).abs() < 1e-6, "other direction is free");
        let guides = with_new_guide(&guides, true)?;
        assert!((guides[2].at - 1.0 / 3.0).abs() < 1e-6);
        assert_eq!(label(guides[2]), "Vertical guide 33.3%");
        let full = vec![
            Guide {
                vertical: true,
                at: 0.5
            };
            Guide::LIMIT
        ];
        assert!(with_new_guide(&full, true).is_err());
        Ok(())
    }
}
