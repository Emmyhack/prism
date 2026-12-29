//! The Metadata panel: the selected media's file, camera and XMP details,
//! its editable logging fields and the project's custom schema, filtered by
//! a built-in or your own metadata set (`crate::metadata_sets`).

use super::widgets::{Action, empty_state};
use super::{Studio, theme};
use crate::i18n::{en, ident, tr, tr_with};
use crate::metadata_sets::{BUILT_IN, MetadataSet};
use crate::native_ui::MetadataRow;
use crate::native_ui::toolkit::Model;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use std::collections::BTreeSet;

/// The set being named and ticked in the editor.
#[derive(Clone, Default)]
struct MetadataSetDraft {
    name: String,
    fields: BTreeSet<String>,
}

fn section_heading(label: &str) -> MetadataRow {
    MetadataRow {
        label: label.into(),
        heading: true,
        ..MetadataRow::default()
    }
}

fn value_row(label: &str, value: &str) -> MetadataRow {
    MetadataRow {
        label: label.into(),
        value: value.into(),
        ..MetadataRow::default()
    }
}

/// The logging fields of `log` that hold a value, as panel labels.
fn logging_values(log: &prism_project::MediaLog) -> Vec<(String, String)> {
    let label = log
        .label
        .map(crate::native_ui::marker_colors_ui::marker_color_label)
        .unwrap_or_default();
    [
        (en("Description"), log.description.as_str()),
        (en("Scene"), log.scene.as_str()),
        (en("Take"), log.take.as_str()),
        (en("Notes"), log.notes.as_str()),
        (en("Label"), label),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .chain(log.custom_fields.clone())
    .filter(|(_, value)| !value.is_empty())
    .collect()
}

/// One heading or label and selectable, wrapping value. Labels are the
/// English field names, shown in the interface language.
fn metadata_row(ui: &mut Ui, row: &MetadataRow) {
    if row.heading {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(tr(row.label.as_str()))
                .font(theme::bold(12.0))
                .color(theme::TEXT_STRONG),
        );
        return;
    }
    ui.horizontal_top(|ui| {
        let (label, _) = ui.allocate_exact_size(vec2(110.0, 18.0), Sense::hover());
        ui.painter().text(
            label.left_center(),
            Align2::LEFT_CENTER,
            tr(row.label.as_str()),
            theme::font(11.0),
            theme::text_dim(),
        );
        // Values wrap and can be selected and copied.
        ui.add(
            egui::Label::new(
                egui::RichText::new(row.value.as_str())
                    .font(theme::font(11.0))
                    .color(theme::TEXT),
            )
            .wrap()
            .selectable(true),
        );
    });
}

#[derive(Clone)]
struct MediaLogDraft {
    project_id: prism_core::ProjectId,
    media_id: prism_core::MediaAssetId,
    saved: prism_project::MediaLog,
    edited: prism_project::MediaLog,
}

impl Studio {
    /// The selected media's details, filtered by the chosen metadata set.
    pub(super) fn metadata_panel(&self, ui: &mut Ui, body: Rect) {
        let rows = self.ui.get_metadata_rows();
        if rows.row_count() == 0 {
            empty_state(
                ui,
                Rect::from_min_size(body.min, vec2(body.width(), 120.0)),
                "No media selected",
                "Select media in the Project panel to see its details.",
            );
            return;
        }
        let sets = self.runtime.metadata_sets();
        let set_id = ui.id().with("metadata-set");
        let editing_id = ui.id().with("metadata-set-editor");
        let mut selected_set = ui
            .data(|data| data.get_temp::<String>(set_id))
            .filter(|name| {
                BUILT_IN.contains(&name.as_str()) || sets.iter().any(|set| &set.name == name)
            })
            .unwrap_or_else(|| ident("All").to_owned());
        let mut editing = ui
            .data(|data| data.get_temp::<bool>(editing_id))
            .unwrap_or(false);
        let mut controls = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(body.min, vec2(body.width(), 30.0))),
        );
        controls.horizontal(|ui| {
            for label in BUILT_IN {
                if ui
                    .selectable_label(selected_set == label, tr(label))
                    .clicked()
                {
                    label.clone_into(&mut selected_set);
                }
            }
            if !sets.is_empty() {
                let current = if BUILT_IN.contains(&selected_set.as_str()) {
                    tr("Your sets")
                } else {
                    std::borrow::Cow::Borrowed(selected_set.as_str())
                };
                let mut chosen = None;
                egui::ComboBox::from_id_salt("metadata-own-sets")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for set in &sets {
                            if ui
                                .selectable_label(selected_set == set.name, &set.name)
                                .clicked()
                            {
                                chosen = Some(set.name.clone());
                            }
                        }
                    });
                if let Some(name) = chosen {
                    selected_set = name;
                }
            }
            if ui
                .selectable_label(editing, tr("Sets…"))
                .on_hover_text(tr("Create, change or delete your own metadata sets"))
                .clicked()
            {
                editing = !editing;
            }
        });
        let content = Rect::from_min_max(pos2(body.left(), body.top() + 30.0), body.max);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(content.shrink(10.0)));
        egui::ScrollArea::vertical()
            .id_salt("metadata")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if editing {
                    if let Some(saved) = self.metadata_set_editor(ui, &rows, &selected_set) {
                        selected_set = saved;
                        editing = false;
                    }
                    return;
                }
                match sets.iter().find(|set| set.name == selected_set) {
                    Some(set) => self.own_set_rows(ui, &rows, set),
                    None => self.built_in_set_rows(ui, &rows, &selected_set),
                }
            });
        ui.data_mut(|data| {
            data.insert_temp(set_id, selected_set);
            data.insert_temp(editing_id, editing);
        });
    }

    /// All, Camera, XMP (with any sidecar) or Logging.
    fn built_in_set_rows(&self, ui: &mut Ui, rows: &impl Model<Data = MetadataRow>, set: &str) {
        let everything = set == "All" || set == "Logging";
        if everything {
            self.media_log_editor(ui);
        }
        let mut section = String::new();
        for row in rows.iter() {
            if row.heading {
                section = row.label.to_string();
            }
            if everything || section.starts_with(set) {
                metadata_row(ui, &row);
            }
        }
    }

    /// Only the rows `set` names, with each section's heading when it has
    /// one, then the named logging and custom schema fields.
    fn own_set_rows(&self, ui: &mut Ui, rows: &impl Model<Data = MetadataRow>, set: &MetadataSet) {
        let mut heading: Option<MetadataRow> = None;
        for row in rows.iter() {
            if row.heading {
                heading = Some(row);
            } else if set.shows(row.label.as_str()) {
                if let Some(heading) = heading.take() {
                    metadata_row(ui, &heading);
                }
                metadata_row(ui, &row);
            }
        }
        let logged = self
            .selected_media_log()
            .map(|log| logging_values(&log))
            .unwrap_or_default()
            .into_iter()
            .filter(|(label, _)| set.shows(label))
            .collect::<Vec<_>>();
        if !logged.is_empty() {
            metadata_row(ui, &section_heading(en("Logging")));
            for (label, value) in logged {
                metadata_row(ui, &value_row(&label, &value));
            }
        }
    }

    fn selected_media_log(&self) -> Option<prism_project::MediaLog> {
        let media_id = self.runtime.selected_media_id(&self.ui).ok()?;
        let project = self.runtime.project.borrow();
        Some(
            project
                .as_ref()?
                .media_log(media_id)
                .cloned()
                .unwrap_or_default(),
        )
    }

    /// Name a set and tick its fields. Returns the saved set's name.
    fn metadata_set_editor(
        &self,
        ui: &mut Ui,
        rows: &impl Model<Data = MetadataRow>,
        selected: &str,
    ) -> Option<String> {
        let draft_id = ui.id().with("metadata-set-draft");
        let existing = self
            .runtime
            .metadata_sets()
            .into_iter()
            .find(|set| set.name == selected);
        let mut draft = ui
            .data(|data| data.get_temp::<MetadataSetDraft>(draft_id))
            .unwrap_or_else(|| MetadataSetDraft {
                name: existing
                    .as_ref()
                    .map(|set| set.name.clone())
                    .unwrap_or_default(),
                fields: existing
                    .as_ref()
                    .map(|set| set.fields.iter().cloned().collect())
                    .unwrap_or_default(),
            });
        ui.label(egui::RichText::new(tr("Metadata set")).font(theme::bold(12.0)));
        ui.add(
            egui::TextEdit::singleline(&mut draft.name)
                .hint_text(tr("Set name, for example Dailies")),
        );
        ui.small(tr("Tick the fields this set shows."));
        for field in self.available_metadata_fields(rows) {
            let mut ticked = draft.fields.contains(&field);
            if ui.checkbox(&mut ticked, tr(&field)).changed() {
                if ticked {
                    draft.fields.insert(field);
                } else {
                    draft.fields.remove(&field);
                }
            }
        }
        let mut saved = None;
        let mut close = false;
        ui.horizontal(|ui| {
            if Action::new("Save Set")
                .primary()
                .show(ui, &self.icons)
                .clicked()
            {
                let set = MetadataSet {
                    name: draft.name.trim().to_owned(),
                    fields: draft.fields.iter().cloned().collect(),
                };
                match self.runtime.save_metadata_set(set) {
                    Ok(()) => {
                        saved = Some(draft.name.trim().to_owned());
                        close = true;
                    }
                    Err(error) => self.ui.set_feedback(error.into()),
                }
            }
            if let Some(set) = &existing
                && Action::new("Delete Set")
                    .quiet()
                    .show(ui, &self.icons)
                    .clicked()
            {
                match self.runtime.delete_metadata_set(&set.name) {
                    Ok(()) => {
                        saved = Some(ident("All").to_owned());
                        close = true;
                    }
                    Err(error) => self.ui.set_feedback(error.into()),
                }
            }
        });
        ui.data_mut(|data| {
            if close {
                data.remove::<MetadataSetDraft>(draft_id);
            } else {
                data.insert_temp(draft_id, draft);
            }
        });
        saved
    }

    /// Every field a set can name: the selected media's detail rows, the
    /// logging fields and the project's custom schema fields.
    fn available_metadata_fields(&self, rows: &impl Model<Data = MetadataRow>) -> Vec<String> {
        let mut fields = Vec::new();
        let mut add = |field: String| {
            if !fields.contains(&field) {
                fields.push(field);
            }
        };
        for row in rows.iter().filter(|row| !row.heading) {
            add(row.label.to_string());
        }
        for field in [
            ident("Description"),
            ident("Scene"),
            ident("Take"),
            ident("Notes"),
            ident("Label"),
        ] {
            add(field.to_owned());
        }
        let project = self.runtime.project.borrow();
        for log in project
            .iter()
            .flat_map(|project| project.media_logs().values())
        {
            for key in log.custom_fields.keys() {
                add(key.clone());
            }
        }
        fields
    }

    fn media_log_editor(&self, ui: &mut Ui) {
        let Ok(media_id) = self.runtime.selected_media_id(&self.ui) else {
            return;
        };
        let (project_id, saved, schema_fields) = {
            let project = self.runtime.project.borrow();
            let Some(project) = project.as_ref() else {
                return;
            };
            let fields = project
                .media_logs()
                .values()
                .flat_map(|log| log.custom_fields.keys().cloned())
                .collect::<std::collections::BTreeSet<_>>();
            (
                project.id,
                project.media_log(media_id).cloned().unwrap_or_default(),
                fields,
            )
        };
        let draft_id = ui.id().with("media-log");
        let mut draft = ui
            .data(|data| data.get_temp::<MediaLogDraft>(draft_id))
            .filter(|draft| {
                draft.project_id == project_id && draft.media_id == media_id && draft.saved == saved
            })
            .unwrap_or_else(|| MediaLogDraft {
                project_id,
                media_id,
                saved: saved.clone(),
                edited: saved,
            });
        for field in &schema_fields {
            draft.edited.custom_fields.entry(field.clone()).or_default();
        }
        ui.push_id((project_id, media_id), |ui| {
            ui.label(egui::RichText::new(tr("Logging")).font(theme::bold(12.0)));
            for (label, text) in [
                (en("Description"), &mut draft.edited.description),
                (en("Scene"), &mut draft.edited.scene),
                (en("Take"), &mut draft.edited.take),
                (en("Notes"), &mut draft.edited.notes),
            ] {
                let label_id = ui.label(tr(label)).id;
                let edit = if label == "Notes" {
                    egui::TextEdit::multiline(text).desired_rows(2)
                } else {
                    egui::TextEdit::singleline(text)
                };
                ui.add(edit.desired_width(ui.available_width()))
                    .labelled_by(label_id);
            }
            custom_schema_fields(ui, &mut draft.edited.custom_fields);
            let dirty = draft.edited != draft.saved;
            ui.horizontal_wrapped(|ui| {
                if Action::new("Apply")
                    .primary()
                    .enabled(dirty)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    let command = prism_commands::Command::SetMediaLog {
                        id: media_id,
                        log: draft.edited.clone(),
                    };
                    match self
                        .runtime
                        .commit(&self.ui, command, "Edit media metadata")
                    {
                        Ok(()) => draft.saved = draft.edited.clone(),
                        Err(error) => self.ui.set_feedback(error.into()),
                    }
                }
                if Action::new("Reset")
                    .quiet()
                    .enabled(dirty)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    draft.edited = draft.saved.clone();
                }
                self.sidecar_buttons(ui, dirty);
            });
        });
        ui.data_mut(|data| data.insert_temp(draft_id, draft));
        ui.separator();
    }

    /// Write XMP Sidecar and Read XMP Sidecar (#732), with the fields saved.
    fn sidecar_buttons(&self, ui: &mut Ui, dirty: bool) {
        if Action::new("Write XMP Sidecar")
            .quiet()
            .enabled(!dirty)
            .hint("Save these fields beside the media as an .xmp sidecar that Premiere, Bridge and Lightroom read; the media file is not changed")
            .show(ui, &self.icons)
            .clicked()
        {
            match self.runtime.write_selected_sidecar(&self.ui) {
                Ok(path) => self.ui.set_feedback(
                    tr_with("Wrote {}", &path.display().to_string()).into(),
                ),
                Err(error) => self.ui.set_feedback(error.into()),
            }
        }
        if Action::new("Read XMP Sidecar")
            .quiet()
            .enabled(!dirty)
            .hint("Bring the values in the .xmp sidecar beside the media into these fields, whichever application wrote it; fields it lacks keep their values")
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui
                .invoke_command_invoked("metadata.read_sidecar".into());
        }
    }
}

/// The project's custom schema fields for one asset: edit or remove each
/// value, and add a field that every asset in the project then offers.
fn custom_schema_fields(ui: &mut Ui, fields: &mut std::collections::BTreeMap<String, String>) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tr("Project custom schema")).font(theme::bold(11.0)));
    ui.small(tr(
        "Fields created on one asset are available on every asset in this project.",
    ));
    let keys = fields.keys().cloned().collect::<Vec<_>>();
    for key in keys {
        ui.horizontal(|ui| {
            ui.label(&key);
            if let Some(value) = fields.get_mut(&key) {
                ui.text_edit_singleline(value);
            }
            if ui
                .small_button("×")
                .on_hover_text(tr("Remove metadata field"))
                .clicked()
            {
                fields.remove(&key);
            }
        });
    }
    let key_id = ui.id().with("custom-metadata-key");
    let mut new_key = ui
        .data(|data| data.get_temp::<String>(key_id))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut new_key)
                .hint_text(tr("Schema field, for example client:shot")),
        );
        if ui.small_button(tr("Add field")).clicked() && !new_key.trim().is_empty() {
            fields.entry(new_key.trim().to_owned()).or_default();
            new_key.clear();
        }
    });
    ui.data_mut(|data| data.insert_temp(key_id, new_key));
}
