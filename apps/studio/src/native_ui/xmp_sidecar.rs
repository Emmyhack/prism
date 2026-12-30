//! XMP sidecars (`docs/QUESTIONS.md`, "Writing metadata to media"): Prism
//! never rewrites your media. Write XMP Sidecar saves an asset's logging
//! fields beside it as `<name>.xmp`, the sidecar Premiere, Bridge and
//! Lightroom read: description as `dc:description`, scene as
//! `xmpDM:scene`, take as `xmpDM:takeNumber` when it is a number, notes as
//! `xmpDM:logComment`, the label as `xmp:Label` and custom schema fields in
//! Prism's own namespace. A sidecar another app wrote is never replaced.
//! The Metadata panel's XMP set also lists the properties of a sidecar it
//! finds.

use prism_project::{MarkerColor, MediaLog};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Prism's namespace for fields with no standard XMP property.
const PRISM_NS: &str = "urn:prism-editor:xmp:1.0";
const RDF_NS: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
/// Sidecars larger than this are not read.
const READ_LIMIT: u64 = 1_048_576;

/// `clip.mov` → `clip.xmp`, the sidecar name Adobe applications use.
pub(super) fn sidecar_path(media: &Path) -> PathBuf {
    media.with_extension("xmp")
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\n' => escaped.push_str("&#10;"),
            '\r' => escaped.push_str("&#13;"),
            '\t' => escaped.push_str("&#9;"),
            // XML 1.0 cannot carry other control characters.
            character if character.is_control() => {}
            character => escaped.push(character),
        }
    }
    escaped
}

/// The sidecar's text for `log`.
pub(super) fn sidecar_xml(log: &MediaLog, label: Option<&str>) -> String {
    let mut attributes = String::new();
    let mut attribute = |name: &str, value: &str| {
        if !value.is_empty() {
            let _ = write!(attributes, "\n    {name}=\"{}\"", escape(value));
        }
    };
    attribute("xmpDM:scene", &log.scene);
    if let Ok(take) = log.take.trim().parse::<u32>() {
        attribute("xmpDM:takeNumber", &take.to_string());
    }
    attribute("prism:take", &log.take);
    attribute("xmpDM:logComment", &log.notes);
    attribute("xmp:Label", label.unwrap_or_default());
    let mut elements = String::new();
    if !log.description.is_empty() {
        let _ = write!(
            elements,
            "\n   <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>",
            escape(&log.description)
        );
    }
    if !log.custom_fields.is_empty() {
        elements.push_str("\n   <prism:customFields><rdf:Bag>");
        for (name, value) in &log.custom_fields {
            let _ = write!(
                elements,
                "\n    <rdf:li rdf:parseType=\"Resource\"><prism:name>{}</prism:name><prism:value>{}</prism:value></rdf:li>",
                escape(name),
                escape(value)
            );
        }
        elements.push_str("\n   </rdf:Bag></prism:customFields>");
    }
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n \
<rdf:RDF xmlns:rdf=\"{RDF_NS}\">\n  \
<rdf:Description rdf:about=\"\"\n    \
xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n    \
xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n    \
xmlns:xmpDM=\"http://ns.adobe.com/xmp/1.0/DynamicMedia/\"\n    \
xmlns:prism=\"{PRISM_NS}\"{attributes}>{elements}\n  \
</rdf:Description>\n \
</rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>\n"
    )
}

/// Why a sidecar was not written.
#[derive(Debug)]
pub(super) enum SidecarError {
    /// Another application's sidecar is already there.
    Foreign(PathBuf),
    Io(io::Error),
}

impl std::fmt::Display for SidecarError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Foreign(path) => write!(
                formatter,
                "{} was written by another application; Prism leaves it unchanged",
                path.display()
            ),
            Self::Io(error) => write!(formatter, "Could not write the XMP sidecar: {error}"),
        }
    }
}

impl std::error::Error for SidecarError {}

/// Writes `log` beside `media`, replacing only a sidecar Prism wrote.
pub(super) fn write_sidecar(
    media: &Path,
    log: &MediaLog,
    label: Option<&str>,
) -> Result<PathBuf, SidecarError> {
    let path = sidecar_path(media);
    match std::fs::read_to_string(&path) {
        Ok(existing) if !existing.contains(PRISM_NS) => return Err(SidecarError::Foreign(path)),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        // Unreadable or not UTF-8: treat it as another application's.
        Err(_) => return Err(SidecarError::Foreign(path)),
    }
    let temporary = path.with_extension(format!("xmp.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(sidecar_xml(log, label).as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, &path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map(|()| path).map_err(SidecarError::Io)
}

/// The simple properties of the sidecar beside `media`, as `prefix:name`
/// keys, or nothing when there is no readable sidecar.
pub(super) fn read_sidecar(media: &Path) -> BTreeMap<String, String> {
    let path = sidecar_path(media);
    let readable = std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() <= READ_LIMIT);
    let Some(text) = readable
        .then(|| std::fs::read_to_string(&path).ok())
        .flatten()
    else {
        return BTreeMap::new();
    };
    parse_properties(&text)
}

fn prefixed(node: roxmltree::Node<'_, '_>, name: roxmltree::ExpandedName<'_, '_>) -> String {
    let prefix = name
        .namespace()
        .and_then(|namespace| node.lookup_prefix(namespace))
        .unwrap_or_default();
    if prefix.is_empty() {
        name.name().to_owned()
    } else {
        format!("{prefix}:{}", name.name())
    }
}

/// `rdf:Description` attributes and simple child elements, keyed by
/// `prefix:name`; language alternatives give their first value.
pub(super) fn parse_properties(text: &str) -> BTreeMap<String, String> {
    let Ok(document) = roxmltree::Document::parse(text) else {
        return BTreeMap::new();
    };
    let mut properties = BTreeMap::new();
    for description in document
        .descendants()
        .filter(|node| node.has_tag_name((RDF_NS, "Description")))
    {
        for attribute in description.attributes() {
            if attribute
                .namespace()
                .is_some_and(|namespace| namespace != RDF_NS)
            {
                let key = match attribute.namespace() {
                    Some(namespace) => match description.lookup_prefix(namespace) {
                        Some(prefix) => format!("{prefix}:{}", attribute.name()),
                        None => attribute.name().to_owned(),
                    },
                    None => attribute.name().to_owned(),
                };
                properties.insert(key, attribute.value().to_owned());
            }
        }
        for child in description.children().filter(roxmltree::Node::is_element) {
            let source = child
                .descendants()
                .find(|node| node.has_tag_name((RDF_NS, "li")))
                .unwrap_or(child);
            let value = source
                .text()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            if let Some(value) = value {
                properties.insert(prefixed(child, child.tag_name()), value.to_owned());
            }
        }
    }
    properties
}

/// The label colour an `xmp:Label` names: Prism's colour names in any
/// case, or Bridge's default label names.
fn label_color(label: &str) -> Option<MarkerColor> {
    let label = label.trim();
    MarkerColor::ALL
        .into_iter()
        .find(|color| {
            super::marker_colors_ui::marker_color_label(*color).eq_ignore_ascii_case(label)
        })
        .or_else(|| {
            [
                ("Select", MarkerColor::Red),
                ("Second", MarkerColor::Yellow),
                ("Approved", MarkerColor::Green),
                ("Review", MarkerColor::Blue),
                ("To Do", MarkerColor::Violet),
            ]
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(label))
            .map(|(_, color)| color)
        })
}

/// The custom fields in Prism's bag, by name.
fn custom_fields(text: &str) -> BTreeMap<String, String> {
    let Ok(document) = roxmltree::Document::parse(text) else {
        return BTreeMap::new();
    };
    let child_text = |item: roxmltree::Node<'_, '_>, name: &str| {
        item.descendants()
            .find(|node| node.has_tag_name((PRISM_NS, name)))
            .map(|node| node.text().unwrap_or_default().to_owned())
    };
    document
        .descendants()
        .filter(|node| node.has_tag_name((PRISM_NS, "customFields")))
        .flat_map(|bag| {
            bag.descendants()
                .filter(|node| node.has_tag_name((RDF_NS, "li")))
        })
        .filter_map(|item| {
            let name = child_text(item, "name")?;
            (!name.trim().is_empty()).then(|| (name, child_text(item, "value").unwrap_or_default()))
        })
        .collect()
}

/// `current` with the values the sidecar `text` holds in place of its own
/// (#732): a field the sidecar lacks keeps its value.
pub(super) fn merged_log(text: &str, current: &MediaLog) -> MediaLog {
    let properties = parse_properties(text);
    let value = |key: &str| properties.get(key).cloned();
    let mut log = current.clone();
    if let Some(description) = value("dc:description") {
        log.description = description;
    }
    if let Some(scene) = value("xmpDM:scene") {
        log.scene = scene;
    }
    if let Some(take) = value("prism:take").or_else(|| value("xmpDM:takeNumber")) {
        log.take = take;
    }
    if let Some(notes) = value("xmpDM:logComment") {
        log.notes = notes;
    }
    if let Some(color) = value("xmp:Label").as_deref().and_then(label_color) {
        log.label = Some(color);
    }
    log.custom_fields.extend(custom_fields(text));
    log
}

/// The sidecar beside `media` with `current` merged in, or why not.
pub(super) fn read_into(media: &Path, current: &MediaLog) -> Result<MediaLog, String> {
    let path = sidecar_path(media);
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let metadata =
        std::fs::metadata(&path).map_err(|_| format!("There is no {name} beside the media"))?;
    if metadata.len() > READ_LIMIT {
        return Err(format!(
            "{name} is larger than 1 MB; Prism does not read it"
        ));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("Could not read {name}: {error}"))?;
    if roxmltree::Document::parse(&text).is_err() {
        return Err(format!("{name} is not valid XMP"));
    }
    Ok(merged_log(&text, current))
}

/// `commands` with each imported file's sidecar values given to its new
/// asset in the same step (#734): an `ImportMedia` whose file has a
/// readable sidecar with logging values is followed by its `SetMediaLog`.
pub(super) fn with_sidecar_logs(
    commands: Vec<prism_commands::Command>,
) -> Vec<prism_commands::Command> {
    let mut out = Vec::with_capacity(commands.len());
    for command in commands {
        let log = match &command {
            prism_commands::Command::ImportMedia { id, source_path } => {
                read_into(Path::new(source_path), &MediaLog::default())
                    .ok()
                    .filter(|log| *log != MediaLog::default())
                    .map(|log| prism_commands::Command::SetMediaLog { id: *id, log })
            }
            _ => None,
        };
        out.push(command);
        out.extend(log);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        SidecarError, parse_properties, read_sidecar, sidecar_path, sidecar_xml, write_sidecar,
    };
    use prism_project::{MarkerColor, MediaLog};

    fn log() -> MediaLog {
        MediaLog {
            description: "Wide <angle> & \"dusk\"".to_owned(),
            scene: "12A".to_owned(),
            take: "003".to_owned(),
            notes: "First line\nSecond line".to_owned(),
            custom_fields: [("client:shot".to_owned(), "A-7".to_owned())].into(),
            label: None,
        }
    }

    #[test]
    fn sidecar_xml_is_valid_xmp_with_standard_properties() {
        let properties = parse_properties(&sidecar_xml(&log(), Some("Rose")));
        assert_eq!(
            properties.get("dc:description").map(String::as_str),
            Some("Wide <angle> & \"dusk\"")
        );
        assert_eq!(
            properties.get("xmpDM:scene").map(String::as_str),
            Some("12A")
        );
        assert_eq!(
            properties.get("xmpDM:takeNumber").map(String::as_str),
            Some("3")
        );
        assert_eq!(
            properties.get("prism:take").map(String::as_str),
            Some("003")
        );
        assert_eq!(
            properties.get("xmpDM:logComment").map(String::as_str),
            Some("First line\nSecond line")
        );
        assert_eq!(
            properties.get("xmp:Label").map(String::as_str),
            Some("Rose")
        );
        // A take that is not a number is kept only in Prism's namespace.
        let named = MediaLog {
            take: "pickup".to_owned(),
            ..log()
        };
        let properties = parse_properties(&sidecar_xml(&named, None));
        assert!(!properties.contains_key("xmpDM:takeNumber"));
        assert!(!properties.contains_key("xmp:Label"));
    }

    #[test]
    fn a_sidecar_merges_into_the_logging_fields() {
        // Prism's own sidecar gives back everything it wrote.
        let written = sidecar_xml(&log(), Some("Rose"));
        let read = super::merged_log(&written, &MediaLog::default());
        assert_eq!(
            read,
            MediaLog {
                label: Some(MarkerColor::Rose),
                ..log()
            }
        );
        // Another application's: standard properties only, merged.
        let foreign = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
            <rdf:Description rdf:about="" xmlns:xmpDM="http://ns.adobe.com/xmp/1.0/DynamicMedia/" xmlns:xmp="http://ns.adobe.com/xap/1.0/"
              xmpDM:scene="7" xmpDM:takeNumber="2" xmp:Label="Approved">
              <xmpDM:logComment>Good take</xmpDM:logComment>
            </rdf:Description></rdf:RDF></x:xmpmeta>"#;
        let read = super::merged_log(foreign, &log());
        assert_eq!(read.scene, "7");
        assert_eq!(read.take, "2");
        assert_eq!(read.notes, "Good take");
        assert_eq!(read.label, Some(MarkerColor::Green));
        assert_eq!(read.description, log().description, "kept");
        assert_eq!(read.custom_fields, log().custom_fields, "kept");
        // An unknown label is ignored.
        let odd = foreign.replace("Approved", "Mauve");
        assert_eq!(super::merged_log(&odd, &log()).label, None);
    }

    #[test]
    fn imports_take_their_sidecars_logging_values() -> Result<(), Box<dyn std::error::Error>> {
        use prism_commands::Command;
        let folder = std::env::temp_dir().join(format!("prism-xmp-import-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let logged = folder.join("logged.mov");
        write_sidecar(&logged, &log(), Some("Green"))?;
        std::fs::write(folder.join("broken.xmp"), "<not xml")?;
        let import = |name: &str| Command::ImportMedia {
            id: prism_core::MediaAssetId::new(),
            source_path: folder.join(name).to_string_lossy().into_owned(),
        };
        let commands = super::with_sidecar_logs(vec![
            import("plain.mov"),
            import("logged.mov"),
            import("broken.mov"),
        ]);
        assert_eq!(commands.len(), 4, "only the logged file gains a step");
        let Command::SetMediaLog { id, log: read } = &commands[2] else {
            return Err("no SetMediaLog after the logged import".into());
        };
        assert!(
            matches!(&commands[1], Command::ImportMedia { id: imported, .. } if imported == id)
        );
        assert_eq!(read.scene, "12A");
        assert_eq!(read.label, Some(MarkerColor::Green));
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn sidecars_replace_only_their_own_and_read_back() -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-xmp-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let media = folder.join("clip.mov");
        let path = write_sidecar(&media, &log(), None)?;
        assert_eq!(path, sidecar_path(&media));
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("clip.xmp")
        );
        let renamed = MediaLog {
            scene: "14".to_owned(),
            ..log()
        };
        write_sidecar(&media, &renamed, Some("Red"))?;
        let read = read_sidecar(&media);
        assert_eq!(read.get("xmpDM:scene").map(String::as_str), Some("14"));
        assert_eq!(read.get("xmp:Label").map(String::as_str), Some("Red"));

        let foreign = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>";
        std::fs::write(&path, foreign)?;
        assert!(matches!(
            write_sidecar(&media, &log(), None),
            Err(SidecarError::Foreign(_))
        ));
        assert_eq!(std::fs::read_to_string(&path)?, foreign, "left unchanged");
        assert!(read_sidecar(&folder.join("missing.mov")).is_empty());
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
