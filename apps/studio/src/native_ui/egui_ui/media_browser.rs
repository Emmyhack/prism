use super::{Studio, theme};
use crate::i18n::tr;
use crate::native_ui::media_browser::{Entry, MediaBrowser};
use egui::{Key, Rect, Ui};
use std::path::PathBuf;

impl Studio {
    pub(super) fn media_browser(&self, ui: &mut Ui, body: Rect) {
        let paths = {
            let mut browser = self.runtime.media_browser.borrow_mut();
            browser.poll();
            if browser.directory.is_none() && browser.error.is_none() && !browser.loading() {
                let initial = self
                    .runtime
                    .project_path
                    .borrow()
                    .as_deref()
                    .and_then(std::path::Path::parent)
                    .filter(|path| !path.as_os_str().is_empty())
                    .map(std::path::Path::to_path_buf)
                    .or_else(|| std::env::current_dir().ok());
                if let Some(path) = initial {
                    browser.open(path);
                }
            }
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(8.0)));
            browser_location(&mut panel, &mut browser);
            let import = browser_filters(&mut panel, &mut browser);
            self.probe.borrow_mut().media_browser_import = Some(import.rect);
            if browser.loading() {
                panel
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(30));
                panel.spinner();
            }
            if let Some(error) = &browser.error {
                panel.colored_label(theme::ERROR, error);
            }
            let (action, item) = browser_entries(&mut panel, &mut browser);
            self.probe.borrow_mut().media_browser_file = item;
            match action {
                BrowserAction::Open(path) => {
                    browser.open(path);
                    Vec::new()
                }
                BrowserAction::Import(path) => vec![path],
                BrowserAction::None if import.clicked() => {
                    browser.selected.iter().cloned().collect()
                }
                BrowserAction::None => Vec::new(),
            }
        };
        if !paths.is_empty() {
            self.ui.set_focused_panel("lower".into());
            if let Err(error) = self.runtime.import_selected_paths(&self.ui, &paths) {
                self.ui.set_feedback(error.into());
            }
        }
    }
}

fn browser_location(ui: &mut Ui, browser: &mut MediaBrowser) {
    ui.horizontal(|ui| {
        let ready = !browser.loading();
        if ui
            .add_enabled(ready, egui::Button::new(tr("Open Folder…")))
            .clicked()
        {
            let mut dialog = rfd::FileDialog::new().set_title(tr("Browse Media Folder"));
            if let Some(directory) = &browser.directory {
                dialog = dialog.set_directory(directory);
            }
            if let Some(path) = dialog.pick_folder() {
                browser.open(path);
            }
        }
        let parent = browser
            .directory
            .as_deref()
            .and_then(std::path::Path::parent);
        if ui
            .add_enabled(ready && parent.is_some(), egui::Button::new(tr("Up")))
            .clicked()
            && let Some(parent) = parent
        {
            browser.open(parent.to_path_buf());
        }
        if ui
            .add_enabled(
                ready && browser.directory.is_some(),
                egui::Button::new(tr("Refresh")),
            )
            .clicked()
            && let Some(path) = browser.directory.clone()
        {
            browser.open(path);
        }
    });
    let field = ui.add_enabled(
        !browser.loading(),
        egui::TextEdit::singleline(&mut browser.location)
            .hint_text(tr("Folder path"))
            .desired_width(f32::INFINITY),
    );
    if field.lost_focus()
        && ui.input(|input| input.key_pressed(Key::Enter))
        && !browser.location.trim().is_empty()
    {
        let mut path = PathBuf::from(&browser.location);
        if path.is_relative()
            && let Some(base) = &browser.directory
        {
            path = base.join(path);
        }
        browser.open(path);
    }
}

fn browser_filters(ui: &mut Ui, browser: &mut MediaBrowser) -> egui::Response {
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut browser.query)
                .hint_text(tr("Filter by name"))
                .desired_width(100.0),
        );
        ui.checkbox(&mut browser.media_only, tr("Media only"));
        ui.selectable_value(&mut browser.grid, false, tr("List"));
        ui.selectable_value(&mut browser.grid, true, tr("Grid"));
        ui.add_enabled(
            !browser.selected.is_empty() && !browser.loading(),
            egui::Button::new(tr("Import Selected")),
        )
    })
    .inner
}

enum BrowserAction {
    None,
    Open(PathBuf),
    Import(PathBuf),
}

fn browser_entries(ui: &mut Ui, browser: &mut MediaBrowser) -> (BrowserAction, Option<Rect>) {
    let loading = browser.loading();
    let query = browser.query.trim().to_lowercase();
    let visible: Vec<_> = browser
        .entries
        .iter()
        .filter(|entry| entry.matches(&query, browser.media_only))
        .collect();
    if visible.is_empty() && !loading {
        ui.label(tr("No matching files or folders."));
        return (BrowserAction::None, None);
    }
    let columns = if browser.grid && ui.available_width() >= 300.0 {
        3
    } else {
        1
    };
    let rows = visible.len().div_ceil(columns);
    let mut action = BrowserAction::None;
    let mut first_file = None;
    let selected = &mut browser.selected;
    egui::ScrollArea::vertical()
        .id_salt("media-browser-entries")
        .show_rows(ui, 25.0, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    let width = if columns == 1 {
                        ui.available_width()
                    } else {
                        (ui.available_width() - 16.0) / 3.0
                    };
                    for entry in visible.iter().skip(row * columns).take(columns) {
                        let response =
                            entry_button(ui, entry, width, selected.contains(&entry.path));
                        if !entry.folder && first_file.is_none() {
                            first_file = Some(response.rect);
                        }
                        if loading {
                            continue;
                        }
                        if response.double_clicked() {
                            action = if entry.folder {
                                BrowserAction::Open(entry.path.clone())
                            } else {
                                BrowserAction::Import(entry.path.clone())
                            };
                        } else if response.clicked()
                            && !entry.folder
                            && !selected.remove(&entry.path)
                        {
                            selected.insert(entry.path.clone());
                        }
                    }
                });
            }
        });
    (action, first_file)
}

fn entry_button(ui: &mut Ui, entry: &Entry, width: f32, selected: bool) -> egui::Response {
    let label = if entry.folder {
        format!("▸ {}", entry.name)
    } else {
        entry.name.clone()
    };
    ui.add_sized(
        [width.max(24.0), 25.0],
        egui::Button::selectable(selected, label).truncate(),
    )
    .on_hover_text(entry.path.to_string_lossy())
}
