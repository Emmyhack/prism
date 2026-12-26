//! `WebDAV` and Nextcloud over HTTPS with `curl` (`docs/QUESTIONS.md`,
//! "Shared libraries" and "Saved libraries and credentials"): folder
//! listings with what the signed-in user may do, downloads, and read-only
//! share links. Credentials go to `curl` on its standard input, never on
//! its command line.

use crate::i18n::{en, tr, tr_with};

#[derive(Clone)]
pub(super) struct DavEntry {
    pub(super) name: String,
    pub(super) href: String,
    pub(super) folder: bool,
    pub(super) size: u64,
    /// What the signed-in user may do, when the server says.
    pub(super) access: Option<Access>,
}

/// What the signed-in user may do with an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Access {
    pub(super) write: bool,
    /// Nextcloud lets the user share it on.
    pub(super) share: bool,
}

impl Access {
    /// Nextcloud's `oc:permissions` letters: R share, W write, C or K
    /// create, D delete, N rename, V move.
    pub(super) fn from_nextcloud(letters: &str) -> Self {
        Self {
            write: letters
                .chars()
                .any(|c| matches!(c, 'W' | 'C' | 'K' | 'D' | 'N' | 'V')),
            share: letters.contains('R'),
        }
    }

    /// Words for the listing: "read only", "can edit", "can edit and share".
    pub(super) const fn label(self) -> &'static str {
        match (self.write, self.share) {
            (false, false) => en("read only"),
            (false, true) => en("read only, can share"),
            (true, false) => en("can edit"),
            (true, true) => en("can edit and share"),
        }
    }
}

/// What a `PROPFIND` response says the user may do: Nextcloud's
/// permissions, else the standard `current-user-privilege-set`.
fn entry_access(response: roxmltree::Node<'_, '_>) -> Option<Access> {
    if let Some(letters) = response
        .descendants()
        .find(|node| node.tag_name().name() == "permissions")
        .and_then(|node| node.text())
    {
        return Some(Access::from_nextcloud(letters.trim()));
    }
    let privileges = response
        .descendants()
        .find(|node| node.tag_name().name() == "current-user-privilege-set")?;
    let has = |name: &str| {
        privileges
            .descendants()
            .any(|node| node.tag_name().name() == name)
    };
    Some(Access {
        write: has("write") || has("all") || has("write-content"),
        share: false,
    })
}

pub(super) fn ensure_trailing_slash(value: &str) -> String {
    format!("{}/", value.trim().trim_end_matches('/'))
}

pub(super) fn dav_parent(current: &str) -> Option<String> {
    let trimmed = current.trim_end_matches('/');
    let parent = trimmed.rsplit_once('/')?.0;
    let origin_and_path = current.split_once("//")?.1;
    let origin = format!(
        "{}://{}",
        &current[..current.find("://")?],
        origin_and_path.split('/').next()?
    );
    (parent.starts_with(&origin)).then(|| ensure_trailing_slash(parent))
}

pub(super) fn curl_config(username: &str, password: &str) -> String {
    let escape = |value: &str| {
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace(['\r', '\n'], "")
    };
    format!("user = \"{}:{}\"\n", escape(username), escape(password))
}

pub(super) fn webdav_list(
    url: &str,
    username: &str,
    password: &str,
) -> Result<Vec<DavEntry>, String> {
    if !url.starts_with("https://") {
        return Err(tr("WebDAV requires HTTPS").into_owned());
    }
    let body = "<?xml version=\"1.0\"?><d:propfind xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\"><d:prop><d:resourcetype/><d:getcontentlength/><oc:permissions/><d:current-user-privilege-set/></d:prop></d:propfind>";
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
        .map_err(|error| tr_with("Could not start curl: {}", &error.to_string()))?;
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
pub(super) fn parse_dav_listing(xml: &str, url: &str) -> Result<Vec<DavEntry>, String> {
    let document = roxmltree::Document::parse(xml)
        .map_err(|error| tr_with("Invalid WebDAV response: {}", &error.to_string()))?;
    let origin = url
        .split_once("//")
        .map(|(_, rest)| {
            format!(
                "{}://{}",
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
            access: entry_access(response),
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

pub(super) fn download_webdav(
    url: &str,
    username: &str,
    password: &str,
    path: &std::path::Path,
) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err(tr("WebDAV downloads require HTTPS").into_owned());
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
        .map_err(|error| tr_with("Could not start curl: {}", &error.to_string()))?;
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

/// Decodes `%XX` escapes in a URL path.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = (bytes[index] == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = escaped {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// The Nextcloud server root and the path inside `username`'s files of a
/// `.../remote.php/dav/files/<user>/...` URL.
pub(super) fn nextcloud_path(url: &str, username: &str) -> Option<(String, String)> {
    let marker = format!("/remote.php/dav/files/{username}");
    let at = url.find(&marker)?;
    let path = percent_decode(url[at + marker.len()..].trim_end_matches('/'));
    let path = if path.is_empty() {
        "/".to_owned()
    } else {
        path
    };
    Some((url[..at].to_owned(), path))
}

/// Creates a read-only public link to the Nextcloud file or folder at `url`
/// and returns it.
pub(super) fn create_share_link(
    url: &str,
    username: &str,
    password: &str,
) -> Result<String, String> {
    let (root, path) = nextcloud_path(url, username).ok_or_else(|| {
        tr("Share links need a Nextcloud address (…/remote.php/dav/files/you/)").into_owned()
    })?;
    if !root.starts_with("https://") {
        return Err(tr("Share links require HTTPS").into_owned());
    }
    let mut child = std::process::Command::new("curl")
        .args([
            "--config",
            "-",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "30",
            "--header",
            "OCS-APIRequest: true",
            "--header",
            "Accept: application/json",
            "--data-urlencode",
        ])
        .arg(format!("path={path}"))
        .args(["--data", "shareType=3", "--data", "permissions=1"])
        .arg(format!(
            "{root}/ocs/v2.php/apps/files_sharing/api/v1/shares"
        ))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| tr_with("Could not start curl: {}", &error.to_string()))?;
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
    share_link_from(&output.stdout)
}

/// The link in a Nextcloud OCS share reply.
fn share_link_from(reply: &[u8]) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_slice(reply)
        .map_err(|error| tr_with("Invalid share reply: {}", &error.to_string()))?;
    value["ocs"]["data"]["url"]
        .as_str()
        .filter(|link| link.starts_with("https://"))
        .map(str::to_owned)
        .ok_or_else(|| {
            value["ocs"]["meta"]["message"].as_str().map_or_else(
                || tr("The server did not return a link").into_owned(),
                str::to_owned,
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{Access, nextcloud_path, parse_dav_listing, share_link_from};

    const LISTING: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
 <d:response><d:href>/remote.php/dav/files/ada/Shoots/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype>
  <oc:permissions>RGDNVCK</oc:permissions></d:prop></d:propstat></d:response>
 <d:response><d:href>/remote.php/dav/files/ada/Shoots/Day%201/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype>
  <oc:permissions>SG</oc:permissions></d:prop></d:propstat></d:response>
 <d:response><d:href>/remote.php/dav/files/ada/Shoots/take.mov</d:href>
  <d:propstat><d:prop><d:resourcetype/><d:getcontentlength>2048</d:getcontentlength>
  <oc:permissions>RGDNVW</oc:permissions></d:prop></d:propstat></d:response>
 <d:response><d:href>/remote.php/dav/files/ada/Shoots/plain.wav</d:href>
  <d:propstat><d:prop><d:resourcetype/>
  <d:current-user-privilege-set><d:privilege><d:read/></d:privilege></d:current-user-privilege-set>
  </d:prop></d:propstat></d:response>
 <d:response><d:href>https://elsewhere.example/x.mov</d:href></d:response>
</d:multistatus>"#;

    #[test]
    fn listings_carry_names_sizes_and_what_the_user_may_do() -> Result<(), String> {
        let url = "https://cloud.example/remote.php/dav/files/ada/Shoots/";
        let entries = parse_dav_listing(LISTING, url)?;
        let rows: Vec<_> = entries
            .iter()
            .map(|e| {
                (
                    e.name.as_str(),
                    e.folder,
                    e.size,
                    e.access.map(Access::label),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Day 1", true, 0, Some("read only")),
                ("plain.wav", false, 0, Some("read only")),
                ("take.mov", false, 2048, Some("can edit and share")),
            ]
        );
        Ok(())
    }

    #[test]
    fn parents_stay_on_the_server() {
        use super::dav_parent;
        assert_eq!(
            dav_parent("https://cloud.example/dav/ada/Shoots/").as_deref(),
            Some("https://cloud.example/dav/ada/")
        );
        assert_eq!(dav_parent("https://cloud.example/"), None);
    }

    #[test]
    fn listed_folders_open_at_full_addresses() -> Result<(), String> {
        let url = "https://cloud.example/remote.php/dav/files/ada/Shoots/";
        let entries = parse_dav_listing(LISTING, url)?;
        assert_eq!(
            entries[0].href,
            "https://cloud.example/remote.php/dav/files/ada/Shoots/Day%201/"
        );
        Ok(())
    }

    #[test]
    fn nextcloud_paths_and_share_replies() {
        assert_eq!(
            nextcloud_path(
                "https://cloud.example/nc/remote.php/dav/files/ada/Shoots/Day%201/",
                "ada"
            ),
            Some((
                "https://cloud.example/nc".to_owned(),
                "/Shoots/Day 1".to_owned()
            ))
        );
        assert_eq!(
            nextcloud_path("https://cloud.example/remote.php/dav/files/ada/", "ada")
                .map(|found| found.1),
            Some("/".to_owned())
        );
        assert_eq!(nextcloud_path("https://dav.example/files/", "ada"), None);
        let reply =
            br#"{"ocs":{"meta":{"status":"ok"},"data":{"url":"https://cloud.example/s/AbC"}}}"#;
        assert_eq!(
            share_link_from(reply).as_deref(),
            Ok("https://cloud.example/s/AbC")
        );
        let refused = br#"{"ocs":{"meta":{"message":"Sharing is disabled"},"data":[]}}"#;
        assert_eq!(
            share_link_from(refused),
            Err("Sharing is disabled".to_owned())
        );
    }
}
