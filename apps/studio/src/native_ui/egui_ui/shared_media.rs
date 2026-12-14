//! Prism Stock (Wikimedia Commons search and import) and shared library
//! panels (Nextcloud and other `WebDAV` servers).

use super::{Studio, theme};
use egui::{Rect, Sense, Ui, vec2};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

#[derive(Clone, Default)]
struct CommonsItem {
    title: String,
    download_url: String,
    page_url: String,
    creator: String,
    license: String,
    license_url: String,
    thumbnail: crate::native_ui::toolkit::Image,
}
enum CommonsMessage {
    Search(Result<CommonsSearch, String>, bool),
    Download(Result<PathBuf, String>, CommonsItem),
}
#[derive(Default)]
pub(super) struct CommonsState {
    query: String,
    items: Vec<CommonsItem>,
    receiver: Option<Receiver<CommonsMessage>>,
    status: String,
    continuation: Option<Vec<(String, String)>>,
}
struct CommonsSearch {
    items: Vec<CommonsItem>,
    continuation: Option<Vec<(String, String)>>,
}
#[derive(Clone)]
struct DavEntry {
    name: String,
    href: String,
    folder: bool,
    size: u64,
}
enum LibraryMessage {
    Listed(Result<Vec<DavEntry>, String>),
    Downloaded(Result<PathBuf, String>),
}
#[derive(Default)]
pub(super) struct LibrariesState {
    server: String,
    username: String,
    password: String,
    current_url: String,
    entries: Vec<DavEntry>,
    receiver: Option<Receiver<LibraryMessage>>,
    status: String,
}

impl Studio {
    pub(super) fn prism_stock(&self, ui: &mut Ui, body: Rect) {
        let rect = body.shrink(12.0);
        let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        panel.label(
            egui::RichText::new("Free media from Wikimedia Commons").font(theme::bold(13.0)),
        );
        if self.receive_commons_message() {
            return;
        }
        let mut state = self.stock.borrow_mut();
        panel.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.query)
                    .hint_text("Search images, video, or audio")
                    .desired_width(ui.available_width() - 90.0),
            );
            if ui
                .add_enabled(
                    state.receiver.is_none() && !state.query.trim().is_empty(),
                    egui::Button::new("Search"),
                )
                .clicked()
            {
                let query = state.query.trim().to_owned();
                let (sender, receiver) = std::sync::mpsc::channel();
                state.receiver = Some(receiver);
                state.status = "Searching Wikimedia Commons…".into();
                state.items.clear();
                state.continuation = None;
                std::thread::spawn(move || {
                    let _ =
                        sender.send(CommonsMessage::Search(search_commons(&query, None), false));
                });
            }
        });
        if state.receiver.is_some() {
            panel.spinner();
            panel
                .ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
        }
        if !state.status.is_empty() {
            panel.label(&state.status);
        }
        let results_height = (panel.available_height() - 60.0).max(100.0);
        egui::ScrollArea::vertical()
            .id_salt("commons-results")
            .auto_shrink(false)
            .max_height(results_height)
            .show(&mut panel, |ui| {
                for item in state.items.clone() {
                    self.commons_card(ui, &mut state, item);
                }
            });
        if state.continuation.is_some() {
            panel.horizontal(|ui| {
                if ui
                    .add_enabled(
                        state.receiver.is_none(),
                        egui::Button::new("Load more results"),
                    )
                    .clicked()
                {
                    let query = state.query.trim().to_owned();
                    let continuation = state.continuation.clone();
                    let (sender, receiver) = std::sync::mpsc::channel();
                    state.receiver = Some(receiver);
                    state.status = "Loading more Commons results…".into();
                    std::thread::spawn(move || {
                        let _ = sender.send(CommonsMessage::Search(
                            search_commons(&query, continuation.as_deref()),
                            true,
                        ));
                    });
                }
            });
        }
        if panel.button("Export attribution report…").clicked() {
            let csv = commons_attribution_csv(&self.runtime);
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("prism-stock-attribution.csv")
                .save_file()
            {
                match std::fs::write(path, csv) {
                    Ok(()) => self
                        .ui
                        .set_feedback("Exported stock attribution report".into()),
                    Err(error) => self.ui.set_feedback(
                        format!("Could not export attribution report: {error}").into(),
                    ),
                }
            }
        }
        panel.label("License and creator are recorded in custom metadata when imported. Check each item’s terms before use.");
    }

    /// Applies a finished background search or download. Returns true once a
    /// download was imported, which ends this frame's drawing of the panel.
    fn receive_commons_message(&self) -> bool {
        let mut state = self.stock.borrow_mut();
        let Some(message) = state
            .receiver
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        else {
            return false;
        };
        state.receiver = None;
        match message {
            CommonsMessage::Search(Ok(result), append) => {
                if append {
                    state.items.extend(result.items);
                } else {
                    state.items = result.items;
                }
                state.continuation = result.continuation;
                state.status = format!("{} results", state.items.len());
            }
            CommonsMessage::Search(Err(error), _) => {
                state.status = format!("Search failed: {error}");
            }
            CommonsMessage::Download(Ok(path), item) => {
                state.status = format!("Imported {}", item.title);
                drop(state);
                self.record_stock_import(&path, &item);
                return true;
            }
            CommonsMessage::Download(Err(error), _) => {
                state.status = format!("Download failed: {error}");
            }
        }
        false
    }

    /// Imports a downloaded stock file and records its creator, license and
    /// source in the media's custom metadata.
    fn record_stock_import(&self, path: &std::path::Path, item: &CommonsItem) {
        if let Err(error) = self
            .runtime
            .import_selected_paths(&self.ui, &[path.to_path_buf()])
        {
            self.ui.set_feedback(error.into());
            return;
        }
        let project = self.runtime.project.borrow();
        let Some((id, mut log)) = project.as_ref().and_then(|project| {
            let asset = project
                .media
                .values()
                .find(|asset| asset.source_path == path.to_string_lossy())?;
            Some((
                asset.id,
                project.media_log(asset.id).cloned().unwrap_or_default(),
            ))
        }) else {
            return;
        };
        drop(project);
        for (key, value) in [
            ("stock:provider", "Wikimedia Commons"),
            ("stock:creator", item.creator.as_str()),
            ("stock:license", item.license.as_str()),
            ("stock:license_url", item.license_url.as_str()),
            ("stock:source_url", item.page_url.as_str()),
        ] {
            log.custom_fields.insert(key.into(), value.into());
        }
        if let Err(error) = self.runtime.commit(
            &self.ui,
            prism_commands::Command::SetMediaLog { id, log },
            "Record stock attribution",
        ) {
            self.ui.set_feedback(error.into());
        }
    }

    /// One search result with its preview, credits and download button.
    fn commons_card(&self, ui: &mut Ui, state: &mut CommonsState, item: CommonsItem) {
        ui.group(|ui| {
            ui.horizontal_top(|ui| {
                let (preview, _) = ui.allocate_exact_size(vec2(132.0, 76.0), Sense::hover());
                if !self.textures.contain(ui, &item.thumbnail, preview) {
                    ui.painter().rect_filled(preview, 2.0, theme::RAISED);
                }
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(&item.title).font(theme::bold(11.0)));
                    ui.label(format!("Creator: {}", item.creator));
                    ui.label(format!("License: {}", item.license));
                });
            });
            ui.horizontal(|ui| {
                ui.hyperlink_to("Source", &item.page_url);
                if !item.license_url.is_empty() {
                    ui.hyperlink_to("License", &item.license_url);
                }
                if ui
                    .add_enabled(
                        state.receiver.is_none(),
                        egui::Button::new("Download and Import"),
                    )
                    .clicked()
                {
                    let name = item.title.strip_prefix("File:").unwrap_or(&item.title);
                    if let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() {
                        let (sender, receiver) = std::sync::mpsc::channel();
                        state.receiver = Some(receiver);
                        state.status = format!("Downloading {}…", item.title);
                        std::thread::spawn(move || {
                            let _ = sender.send(CommonsMessage::Download(
                                download_commons(&item.download_url, &path).map(|()| path),
                                item,
                            ));
                        });
                    }
                }
            });
        });
    }

    pub(super) fn shared_libraries(&self, ui: &mut Ui, body: Rect) {
        let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(8.0)));
        egui::CollapsingHeader::new("Connect to a Nextcloud or WebDAV library")
            .default_open(true)
            .show(&mut panel, |ui| self.webdav_library(ui));
        egui::CollapsingHeader::new("Browse local, NAS, or synced folders")
            .default_open(false)
            .show(&mut panel, |ui| {
                let rect = ui.available_rect_before_wrap();
                self.media_browser(ui, rect);
                ui.allocate_rect(rect, Sense::hover());
            });
    }

    /// Connection fields, status and the folder listing of a `WebDAV` library.
    fn webdav_library(&self, ui: &mut Ui) {
        let downloaded = receive_library_message(&mut self.libraries.borrow_mut());
        if let Some(path) = downloaded {
            if let Err(error) = self.runtime.import_selected_paths(&self.ui, &[path]) {
                self.ui.set_feedback(error.into());
            }
            return;
        }
        let mut state = self.libraries.borrow_mut();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.server)
                    .hint_text("https://cloud.example/remote.php/dav/files/user/")
                    .desired_width(ui.available_width() - 90.0),
            );
            let can_connect = state.receiver.is_none() && state.server.starts_with("https://");
            if ui
                .add_enabled(can_connect, egui::Button::new("Connect"))
                .clicked()
            {
                state.current_url = ensure_trailing_slash(&state.server);
                spawn_dav_list(&mut state);
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.username)
                    .hint_text("Username")
                    .desired_width(120.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.password)
                    .password(true)
                    .hint_text("App password")
                    .desired_width(170.0),
            );
            if state.receiver.is_some() {
                ui.spinner();
            }
        });
        ui.small(
            "Uses a free self-hosted Nextcloud/WebDAV server. Credentials stay in memory and are sent only over HTTPS.",
        );
        if !state.status.is_empty() {
            ui.label(&state.status);
        }
        if !state.current_url.is_empty() {
            webdav_listing(ui, &mut state);
        }
    }
}

/// Applies a finished background listing or download to `state`, returning
/// a downloaded file to import.
fn receive_library_message(state: &mut LibrariesState) -> Option<PathBuf> {
    let message = state
        .receiver
        .as_ref()
        .and_then(|receiver| receiver.try_recv().ok())?;
    state.receiver = None;
    match message {
        LibraryMessage::Listed(Ok(entries)) => {
            state.entries = entries;
            state.status = format!("{} items · encrypted WebDAV", state.entries.len());
        }
        LibraryMessage::Listed(Err(error)) => {
            state.status = format!("Could not browse library: {error}");
        }
        LibraryMessage::Downloaded(Ok(path)) => {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("asset");
            state.status = format!("Downloaded {name}");
            return Some(path);
        }
        LibraryMessage::Downloaded(Err(error)) => {
            state.status = format!("Download failed: {error}");
        }
    }
    None
}

/// The current folder's navigation buttons and entries.
fn webdav_listing(ui: &mut Ui, state: &mut LibrariesState) {
    ui.horizontal(|ui| {
        let at_root = state.current_url == ensure_trailing_slash(&state.server);
        if ui
            .add_enabled(
                state.receiver.is_none() && !at_root,
                egui::Button::new("Up"),
            )
            .clicked()
            && let Some(parent) = dav_parent(&state.current_url)
        {
            state.current_url = parent;
            spawn_dav_list(state);
        }
        ui.label(&state.current_url);
        if ui
            .add_enabled(state.receiver.is_none(), egui::Button::new("Refresh"))
            .clicked()
        {
            spawn_dav_list(state);
        }
    });
    egui::ScrollArea::vertical()
        .max_height(220.0)
        .id_salt("webdav-library")
        .show(ui, |ui| {
            for entry in state.entries.clone() {
                ui.horizontal(|ui| webdav_entry(ui, state, &entry));
            }
        });
}

/// One listing row: a folder to open or a file to download and import.
fn webdav_entry(ui: &mut Ui, state: &mut LibrariesState, entry: &DavEntry) {
    if entry.folder {
        if ui.button(format!("📁 {}", entry.name)).clicked() {
            state.current_url.clone_from(&entry.href);
            spawn_dav_list(state);
        }
        return;
    }
    ui.label(format!("{} · {} bytes", entry.name, entry.size));
    if ui
        .add_enabled(
            state.receiver.is_none(),
            egui::Button::new("Download and Import"),
        )
        .clicked()
        && let Some(path) = rfd::FileDialog::new()
            .set_file_name(&entry.name)
            .save_file()
    {
        let (sender, receiver) = std::sync::mpsc::channel();
        let url = entry.href.clone();
        let username = state.username.clone();
        let password = state.password.clone();
        state.receiver = Some(receiver);
        state.status = format!("Downloading {}…", entry.name);
        std::thread::spawn(move || {
            let result = download_webdav(&url, &username, &password, &path).map(|()| path);
            let _ = sender.send(LibraryMessage::Downloaded(result));
        });
    }
}

fn search_commons(
    query: &str,
    continuation: Option<&[(String, String)]>,
) -> Result<CommonsSearch, String> {
    let mut command = std::process::Command::new("curl");
    command
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "20",
            "--get",
            "-A",
            "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
        ])
        .arg("https://commons.wikimedia.org/w/api.php")
        .args([
            "--data-urlencode",
            "action=query",
            "--data-urlencode",
            "generator=search",
            "--data-urlencode",
        ])
        .arg(format!("gsrsearch={query}"))
        .args([
            "--data-urlencode",
            "gsrnamespace=6",
            "--data-urlencode",
            "gsrlimit=24",
            "--data-urlencode",
            "prop=imageinfo",
            "--data-urlencode",
            "iiprop=url|extmetadata",
            "--data-urlencode",
            "iiurlwidth=180",
            "--data-urlencode",
            "iiextmetadatafilter=Artist|LicenseShortName|LicenseUrl",
            "--data-urlencode",
            "format=json",
            "--data-urlencode",
            "formatversion=2",
        ]);
    if let Some(continuation) = continuation {
        for (key, value) in continuation {
            command
                .arg("--data-urlencode")
                .arg(format!("{key}={value}"));
        }
    }
    let output = command
        .output()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let root: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Invalid Commons response: {error}"))?;
    let pages = root
        .pointer("/query/pages")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "Commons returned no file results".to_owned())?;
    let items = pages.iter().filter_map(commons_item).collect();
    let continuation = root
        .get("continue")
        .and_then(serde_json::Value::as_object)
        .map(|values| {
            values
                .iter()
                .filter(|(key, _)| key.as_str() != "continue")
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_owned()))
                })
                .collect::<Vec<_>>()
        })
        .filter(|values| !values.is_empty());
    Ok(CommonsSearch {
        items,
        continuation,
    })
}

/// A downloadable file from one Commons search result page, or `None` when
/// the page has no image info or links.
fn commons_item(page: &serde_json::Value) -> Option<CommonsItem> {
    let info = page.pointer("/imageinfo/0")?;
    let metadata = &info["extmetadata"];
    let read = |key: &str| {
        metadata[key]["value"]
            .as_str()
            .map(clean_html)
            .unwrap_or_default()
    };
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    let item = CommonsItem {
        title: page["title"]
            .as_str()
            .unwrap_or("Untitled media")
            .to_owned(),
        download_url: text(&info["url"]),
        page_url: text(&info["descriptionurl"]),
        creator: read("Artist"),
        license: read("LicenseShortName"),
        license_url: text(&metadata["LicenseUrl"]["value"]),
        thumbnail: crate::native_ui::toolkit::Image::default(),
    };
    if item.download_url.is_empty() || item.page_url.is_empty() {
        return None;
    }
    let thumbnail = info["thumburl"]
        .as_str()
        .map(download_commons_thumbnail)
        .unwrap_or_default();
    Some(CommonsItem { thumbnail, ..item })
}

fn clean_html(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut in_tag = false;
    for character in value.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => output.push(character),
            _ => {}
        }
    }
    output
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .trim()
        .to_owned()
}

fn download_commons_thumbnail(url: &str) -> crate::native_ui::toolkit::Image {
    if !url.starts_with("https://upload.wikimedia.org/") {
        return crate::native_ui::toolkit::Image::default();
    }
    let Ok(output) = std::process::Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "8",
            "--max-filesize",
            "1048576",
            "-A",
            "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
        ])
        .arg(url)
        .output()
    else {
        return crate::native_ui::toolkit::Image::default();
    };
    if !output.status.success() {
        return crate::native_ui::toolkit::Image::default();
    }
    let Ok(decoded) = image::load_from_memory(&output.stdout) else {
        return crate::native_ui::toolkit::Image::default();
    };
    let rgba = decoded.to_rgba8();
    crate::native_ui::toolkit::Image::from_rgba(&rgba, rgba.width(), rgba.height())
}

fn commons_attribution_csv(runtime: &super::NativeExportRuntime) -> String {
    let mut csv = String::from("file,creator,license,license_url,source_url\n");
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return csv;
    };
    for asset in project.media.values() {
        let Some(log) = project.media_log(asset.id) else {
            continue;
        };
        let fields = &log.custom_fields;
        if fields.get("stock:provider").map(String::as_str) != Some("Wikimedia Commons") {
            continue;
        }
        let values = [
            asset.source_path.as_str(),
            fields.get("stock:creator").map_or("", String::as_str),
            fields.get("stock:license").map_or("", String::as_str),
            fields.get("stock:license_url").map_or("", String::as_str),
            fields.get("stock:source_url").map_or("", String::as_str),
        ];
        csv.push_str(&values.map(csv_cell).join(","));
        csv.push('\n');
    }
    csv
}

fn csv_cell(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn download_commons(url: &str, path: &std::path::Path) -> Result<(), String> {
    if !(url.starts_with("https://upload.wikimedia.org/")
        || url.starts_with("https://commons.wikimedia.org/"))
    {
        return Err("Commons returned an unexpected download host".to_owned());
    }
    let output = std::process::Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--max-time",
            "300",
            "--max-filesize",
            "2147483648",
            "-A",
            "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
            "--output",
        ])
        .arg(path)
        .arg(url)
        .output()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if output.status.success() && path.metadata().is_ok_and(|metadata| metadata.len() > 0) {
        Ok(())
    } else {
        let _ = std::fs::remove_file(path);
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

fn ensure_trailing_slash(value: &str) -> String {
    format!("{}/", value.trim().trim_end_matches('/'))
}

fn spawn_dav_list(state: &mut LibrariesState) {
    let url = state.current_url.clone();
    let username = state.username.clone();
    let password = state.password.clone();
    let (sender, receiver) = std::sync::mpsc::channel();
    state.receiver = Some(receiver);
    state.status = "Loading shared library…".into();
    std::thread::spawn(move || {
        let _ = sender.send(LibraryMessage::Listed(webdav_list(
            &url, &username, &password,
        )));
    });
}

fn dav_parent(current: &str) -> Option<String> {
    let trimmed = current.trim_end_matches('/');
    let parent = trimmed.rsplit_once('/')?.0;
    let origin_and_path = current.split_once("//")?.1;
    let origin = format!(
        "{}//{}",
        &current[..current.find("://")?],
        origin_and_path.split('/').next()?
    );
    (parent.starts_with(&origin)).then(|| ensure_trailing_slash(parent))
}

fn curl_config(username: &str, password: &str) -> String {
    let escape = |value: &str| {
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace(['\r', '\n'], "")
    };
    format!("user = \"{}:{}\"\n", escape(username), escape(password))
}

fn webdav_list(url: &str, username: &str, password: &str) -> Result<Vec<DavEntry>, String> {
    if !url.starts_with("https://") {
        return Err("WebDAV requires HTTPS".into());
    }
    let body = "<?xml version=\"1.0\"?><d:propfind xmlns:d=\"DAV:\"><d:prop><d:resourcetype/><d:getcontentlength/></d:prop></d:propfind>";
    let mut child = std::process::Command::new("curl")
        .args([
            "--config",
            "-",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "30",
            "--request",
            "PROPFIND",
            "--header",
            "Depth: 1",
            "--header",
            "Content-Type: application/xml",
            "--data",
            body,
            "-A",
            "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
        ])
        .arg(url)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        std::io::Write::write_all(&mut stdin, curl_config(username, password).as_bytes())
            .map_err(|error| error.to_string())?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let xml = std::str::from_utf8(&output.stdout).map_err(|error| error.to_string())?;
    parse_dav_listing(xml, url)
}

/// The entries of a `WebDAV` `PROPFIND` reply for the folder at `url`,
/// folders first, excluding the folder itself and links to other hosts.
fn parse_dav_listing(xml: &str, url: &str) -> Result<Vec<DavEntry>, String> {
    let document = roxmltree::Document::parse(xml)
        .map_err(|error| format!("Invalid WebDAV response: {error}"))?;
    let origin = url
        .split_once("//")
        .map(|(_, rest)| {
            format!(
                "{}//{}",
                &url[..url.find("://").unwrap_or(0)],
                rest.split('/').next().unwrap_or_default()
            )
        })
        .unwrap_or_default();
    let mut entries = Vec::new();
    for response in document
        .descendants()
        .filter(|node| node.tag_name().name() == "response")
    {
        let Some(href) = response
            .children()
            .find(|node| node.tag_name().name() == "href")
            .and_then(|node| node.text())
        else {
            continue;
        };
        let full_href = if href.starts_with("https://") {
            href.to_owned()
        } else {
            format!("{origin}{href}")
        };
        if full_href.trim_end_matches('/') == url.trim_end_matches('/') {
            continue;
        }
        if !full_href.starts_with(&origin) {
            continue;
        }
        let folder = response
            .descendants()
            .any(|node| node.tag_name().name() == "collection");
        let size = response
            .descendants()
            .find(|node| node.tag_name().name() == "getcontentlength")
            .and_then(|node| node.text())
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let name = full_href
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .replace("%20", " ");
        entries.push(DavEntry {
            name,
            href: if folder {
                ensure_trailing_slash(&full_href)
            } else {
                full_href
            },
            folder,
            size,
        });
    }
    entries.sort_by(|left, right| {
        right
            .folder
            .cmp(&left.folder)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(entries)
}

fn download_webdav(
    url: &str,
    username: &str,
    password: &str,
    path: &std::path::Path,
) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("WebDAV downloads require HTTPS".into());
    }
    let mut child = std::process::Command::new("curl")
        .args([
            "--config",
            "-",
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--max-time",
            "300",
            "--max-filesize",
            "2147483648",
            "--output",
        ])
        .arg(path)
        .arg(url)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        std::io::Write::write_all(&mut stdin, curl_config(username, password).as_bytes())
            .map_err(|error| error.to_string())?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if output.status.success() && path.metadata().is_ok_and(|metadata| metadata.len() > 0) {
        Ok(())
    } else {
        let _ = std::fs::remove_file(path);
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}
