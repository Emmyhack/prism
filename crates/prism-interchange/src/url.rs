//! Media paths as the `file:` URLs interchange formats write.

use std::fmt::Write as _;

/// A path as a `file:` URL, with anything but unreserved characters and `/`
/// percent-encoded. A relative path stays relative.
pub(crate) fn file_url(path: &str) -> String {
    let normalised = path.replace('\\', "/");
    let mut encoded = String::with_capacity(normalised.len());
    for byte in normalised.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    if normalised.starts_with('/') {
        format!("file://{encoded}")
    } else if normalised.as_bytes().get(1) == Some(&b':') {
        format!("file:///{encoded}")
    } else {
        encoded
    }
}

/// The path a `target_url` names: a `file:` URL decoded, or a plain path.
pub(crate) fn path_of_url(url: &str) -> String {
    let Some(rest) = url.strip_prefix("file://") else {
        return percent_decode(url.strip_prefix("file:").unwrap_or(url));
    };
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let path = percent_decode(rest);
    // file:///C:/clip.mov is C:/clip.mov.
    if path.as_bytes().get(2) == Some(&b':') && path.starts_with('/') {
        path[1..].to_owned()
    } else {
        path
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(byte) = text
                .get(index + 1..index + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_paths_convert_both_ways() {
        assert_eq!(file_url("/a b/ç.mov"), "file:///a%20b/%C3%A7.mov");
        assert_eq!(file_url("C:\\clips\\x.mov"), "file:///C:/clips/x.mov");
        assert_eq!(file_url("clips/x.mov"), "clips/x.mov");
        assert_eq!(path_of_url("file:///a%20b/%C3%A7.mov"), "/a b/ç.mov");
        assert_eq!(path_of_url("file://localhost/x.mov"), "/x.mov");
        assert_eq!(path_of_url("file:///C:/clips/x.mov"), "C:/clips/x.mov");
        assert_eq!(path_of_url("plain/path.mov"), "plain/path.mov");
        assert_eq!(path_of_url("file:///bad%zzname"), "/bad%zzname");
    }
}
