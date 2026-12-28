//! Interpret Footage (#652): the Project panel's dialog for how a source's
//! fields are read. The choice is `Command::SetMediaFieldOrder`, so it is
//! saved with the project and undoable.

use super::{NativeExportRuntime, PrismStudio};
use prism_project::MediaFieldOrder;

/// The dialog's choices, in order: As in File, then the three orders.
pub(crate) const CHOICES: [Option<MediaFieldOrder>; 4] = [
    None,
    Some(MediaFieldOrder::Progressive),
    Some(MediaFieldOrder::UpperFirst),
    Some(MediaFieldOrder::LowerFirst),
];

/// How an order reads in the interface.
pub(crate) const fn label(order: Option<MediaFieldOrder>) -> &'static str {
    match order {
        None => crate::i18n::en("As in File"),
        Some(MediaFieldOrder::Progressive) => crate::i18n::en("Progressive"),
        Some(MediaFieldOrder::UpperFirst) => crate::i18n::en("Upper Field First"),
        Some(MediaFieldOrder::LowerFirst) => crate::i18n::en("Lower Field First"),
    }
}

/// The field order the file itself declares, as an interface label.
pub(crate) fn file_label(path: &std::path::Path) -> &'static str {
    match prism_media::inspected_field_order(path) {
        Some(prism_media::FieldOrder::Progressive) => label(Some(MediaFieldOrder::Progressive)),
        Some(prism_media::FieldOrder::UpperFirst) => label(Some(MediaFieldOrder::UpperFirst)),
        Some(prism_media::FieldOrder::LowerFirst) => label(Some(MediaFieldOrder::LowerFirst)),
        None => crate::i18n::en("not stated"),
    }
}

impl NativeExportRuntime {
    /// `media.interpret` opens the dialog for the selected source;
    /// `media.interpret.N` sets choice N of [`CHOICES`] and closes it.
    pub(super) fn interpret_command(&self, ui: &PrismStudio, command: &str) -> Result<(), String> {
        let media_id = self.selected_media_id(ui)?;
        let current = self
            .project
            .borrow()
            .as_ref()
            .ok_or("Open a project first")?
            .media_field_order(media_id);
        let Some(choice) = command.strip_prefix("media.interpret.") else {
            let index = CHOICES
                .iter()
                .position(|choice| *choice == current)
                .unwrap_or(0);
            ui.set_interpret_choice(i32::try_from(index).unwrap_or(0));
            ui.set_interpret_open(true);
            return Ok(());
        };
        let order = choice
            .parse::<usize>()
            .ok()
            .and_then(|index| CHOICES.get(index).copied())
            .ok_or("Unknown field order")?;
        ui.set_interpret_open(false);
        if order == current {
            return Ok(());
        }
        self.commit_commands(
            ui,
            vec![prism_commands::Command::SetMediaFieldOrder {
                media_id,
                field_order: order,
            }],
            "Interpret footage",
        )?;
        ui.set_feedback(
            crate::i18n::tr_with("Fields read as: {}", &crate::i18n::tr(label(order))).into(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::native_ui::active_sequence::set_active;
    use crate::native_ui::egui_ui::test_window::TestWindow;
    use crate::native_ui::project_edit::insert_media_into_project;
    use crate::native_ui::{
        NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    };
    use prism_project::{MediaFieldOrder, Project};
    use prism_timeline::RationalTime;
    use std::rc::Rc;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn order(runtime: &NativeExportRuntime) -> Option<MediaFieldOrder> {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.media_field_order(*project.media.keys().next()?))
    }

    #[test]
    fn interpret_footage_sets_the_field_order_preview_and_export_read() -> TestResult {
        set_active(None);
        let folder =
            std::env::temp_dir().join(format!("prism-interpret-ui-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let media = folder.join("tape.mov");
        let mut project = Project::new("Interpret");
        insert_media_into_project(&mut project, &media, RationalTime::from_integer(2), true)?;
        let path = folder.join("interpret.prism");
        prism_persistence::save_atomic(&project, &path)?;
        let ui = PrismStudio::new()?;
        apply_project_summary(&ui, &project, &path);
        let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
        bind_editor_callbacks(&ui, &runtime);
        let window = TestWindow::new(&ui, &runtime)?;
        ui.set_active_workspace("EDIT".into());
        runtime.refresh_cards(&ui, true);
        window.draw("EDIT")?;

        // Right-click the source › Interpret Footage….
        // The Project panel's row, not the timeline clip of the same name.
        let card = window
            .probe()
            .media_rows
            .first()
            .map(egui::Rect::center)
            .ok_or("the source is not listed")?;
        window.right_click(card)?;
        window.click(
            window
                .named("Interpret Footage…")
                .ok_or("no Interpret Footage…")?,
        )?;
        assert!(ui.get_interpret_open());
        window.draw("INTERPRET")?;
        assert!(
            window.named("As in File (not stated)").is_some(),
            "the file's own order is named"
        );
        window.click(
            window
                .named("Lower Field First")
                .ok_or("no Lower Field First")?,
        )?;
        window.click(window.named("OK").ok_or("no OK")?)?;
        assert!(!ui.get_interpret_open());
        assert_eq!(
            order(&runtime),
            Some(MediaFieldOrder::LowerFirst),
            "{}",
            ui.get_feedback()
        );
        // Preview reads the same order.
        assert_eq!(
            prism_media::known_field_order(&media),
            Some(prism_media::FieldOrder::LowerFirst)
        );
        // The Metadata panel says the order was set by hand.
        let mut rows = Vec::new();
        crate::native_ui::metadata::field_order_row(&mut rows, &media, None);
        assert_eq!(
            rows.first().map(|row| row.value.to_string()),
            Some("Lower field first · set in Interpret Footage".to_owned())
        );

        // Undo returns it to the file's own order, in preview too.
        ui.invoke_command_invoked("edit.undo".into());
        assert_eq!(order(&runtime), None);
        assert_eq!(prism_media::known_field_order(&media), None);

        // Opening again shows the current choice; Cancel changes nothing.
        ui.invoke_command_invoked("media.interpret".into());
        assert_eq!(ui.get_interpret_choice(), 0);
        window.draw("INTERPRET_AGAIN")?;
        window.click(window.named("Progressive").ok_or("no Progressive")?)?;
        window.click(window.named("Cancel").ok_or("no Cancel")?)?;
        assert_eq!(order(&runtime), None);
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }
}
