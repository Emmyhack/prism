//! XMP sidecars (`docs/QUESTIONS.md`, "Writing metadata to media"): Prism
//! never rewrites your media. Write XMP Sidecar saves an asset's logging
//! fields beside it as `<name>.xmp`, the sidecar Premiere, Bridge and
//! Lightroom read: description as `dc:description`, scene as
//! `xmpDM:scene`, take as `xmpDM:takeNumber` when it is a number, notes as
//! `xmpDM:logComment`, the label as `xmp:Label` and custom schema fields in
//! Prism's own namespace. A sidecar another app wrote is never replaced.
//! The Metadata panel's XMP set also lists the properties of a sidecar it
//! finds.

use prism_project::MediaLog;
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

#[cfg(test)]
mod tests {
    use super::{
        SidecarError, parse_properties, read_sidecar, sidecar_path, sidecar_xml, write_sidecar,
    };
    use prism_project::MediaLog;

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
