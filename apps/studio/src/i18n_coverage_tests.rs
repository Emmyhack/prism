//! Every piece of English the interface draws goes through the catalogue.
//!
//! The scan reads the egui sources as tokens and finds each string literal
//! that looks like interface text (it starts with a capital letter and has
//! a word in it). Such a literal must be an argument of a call that
//! translates it (`tr`, `tr_with`, `tr_args`, `en`, or a shared builder
//! that calls `tr` itself), an argument of a call that never shows it (an
//! id, a log line), or be listed in `NOT_SHOWN`. A literal that is
//! translated must also have an entry in `locales/fr.json`.

use std::collections::BTreeSet;

/// Calls whose text arguments are translated before they are drawn.
const TRANSLATING: &[&str] = &[
    "tr",
    "tr_with",
    "tr_args",
    "en",
    "Action::new",
    "hint",
    "item",
    "keyed",
    "check",
    "Submenu",
    "row",
    "section",
    "group_label",
    "note",
    "empty_state",
    "panel_bar",
    "set_context_help",
    "field",
    "field_locked",
    "plain_field",
    "describe",
    "commit",
    "commit_commands",
    "dialog_box",
    "comparison_panes",
    "set_reference_button",
    "save_shapes",
    "save_path",
    "apply_path_shapes",
    "apply_program_path",
    "set_feedback",
    "effect_search_matches",
];

/// Calls whose text arguments are never drawn: ids, logs, assertions, file
/// and environment lookups.
const NEVER_SHOWN: &[&str] = &[
    "ident",
    "Id::new",
    "id_salt",
    "with",
    "push_id",
    "expect",
    "panic!",
    "unreachable!",
    "assert!",
    "assert_eq!",
    "debug_assert!",
    "info!",
    "warn!",
    "error!",
    "debug!",
    "trace!",
    "include_str!",
    "var_os",
    "write!",
    "matches!",
    "starts_with",
    "strip_prefix",
    "ends_with",
    "contains",
    "set_active_workspace",
    "set_inspector_tab",
    "set_inspector_section",
    "set_browser_tab",
    "set_focused_panel",
    "show_browser",
    "set_active_tool",
    "describe_as",
];

/// Literals that are not interface text: font family names, and the
/// headers, user agent and request body sent to web services.
const NOT_SHOWN: &[&str] = &[
    "Inter",
    "Inter Bold",
    "Prism Studio/1.0 (https://github.com/Emmyhack/prism)",
    "Depth: 1",
    "Content-Type: application/xml",
    "OCS-APIRequest: true",
    "Accept: application/json",
    "user = \"{}:{}\"\n",
    "<?xml version=\"1.0\"?><d:propfind xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\"><d:prop><d:resourcetype/><d:getcontentlength/><oc:permissions/><d:current-user-privilege-set/></d:prop></d:propfind>",
];

/// Files still to move to the catalogue (#510); each is taken off as its
/// text is translated.
const PENDING: &[&str] = &[
    "caption_style_ui.rs",
    "clip_mixer.rs",
    "colour.rs",
    "colour_hue.rs",
    "colour_mode.rs",
    "effect_controls.rs",
    "effect_controls_clip.rs",
    "effect_controls_more.rs",
    "effect_controls_remap.rs",
    "export.rs",
    "menu_bar.rs",
    "mixer.rs",
    "mixer_fader.rs",
    "mixer_inserts.rs",
    "sound.rs",
    "title_animation_ui.rs",
    "title_shapes_ui.rs",
    "title_text_ui.rs",
];

#[derive(Debug)]
enum Token {
    Text(String, usize),
    Name(String),
    Open(char),
    Close,
    Path,
    Other(char),
}

/// A raw string's text from `start` to its closing quote and `hashes`
/// hashes: (text, index after it, lines it spans).
fn raw_body(bytes: &[char], start: usize, hashes: usize) -> (String, usize, usize) {
    let mut cursor = start;
    let mut lines = 0;
    let mut text = String::new();
    while let Some(&at) = bytes.get(cursor) {
        if at == '"' && (1..=hashes).all(|offset| bytes.get(cursor + offset) == Some(&'#')) {
            return (text, cursor + 1 + hashes, lines);
        }
        if at == '\n' {
            lines += 1;
        }
        text.push(at);
        cursor += 1;
    }
    (text, cursor, lines)
}

/// A quoted string's text from `start` to its closing quote, unescaped:
/// (text, index after it, lines it spans).
fn quoted_body(bytes: &[char], start: usize) -> (String, usize, usize) {
    let mut index = start;
    let mut lines = 0;
    let mut text = String::new();
    while index < bytes.len() && bytes[index] != '"' {
        if bytes[index] == '\\' {
            let escaped = bytes.get(index + 1).copied().unwrap_or(' ');
            index += 2;
            match escaped {
                // A line continuation drops the break and the next indent.
                '\n' => {
                    lines += 1;
                    while bytes.get(index).is_some_and(|c| c.is_whitespace()) {
                        if bytes[index] == '\n' {
                            lines += 1;
                        }
                        index += 1;
                    }
                }
                'n' => text.push('\n'),
                't' => text.push('\t'),
                'u' if bytes.get(index) == Some(&'{') => {
                    let hex: String = bytes[index + 1..]
                        .iter()
                        .take_while(|c| **c != '}')
                        .collect();
                    index += hex.len() + 2;
                    if let Some(character) =
                        u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                    {
                        text.push(character);
                    }
                }
                other => text.push(other),
            }
            continue;
        }
        if bytes[index] == '\n' {
            lines += 1;
        }
        text.push(bytes[index]);
        index += 1;
    }
    (text, index + 1, lines)
}

/// `source` as tokens, without comments, characters and lifetimes.
fn tokens(source: &str) -> Vec<Token> {
    let bytes: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    let mut line = 1;
    while index < bytes.len() {
        let character = bytes[index];
        let next = bytes.get(index + 1).copied();
        if character == '\n' {
            line += 1;
            index += 1;
        } else if character == '/' && next == Some('/') {
            while index < bytes.len() && bytes[index] != '\n' {
                index += 1;
            }
        } else if character == '/' && next == Some('*') {
            index += 2;
            while index + 1 < bytes.len() && !(bytes[index] == '*' && bytes[index + 1] == '/') {
                if bytes[index] == '\n' {
                    line += 1;
                }
                index += 1;
            }
            index += 2;
        } else if character == 'r'
            && (next == Some('"') || next == Some('#'))
            && !index
                .checked_sub(1)
                .is_some_and(|before| bytes[before].is_alphanumeric() || bytes[before] == '_')
        {
            let mut cursor = index + 1;
            let mut hashes = 0;
            while bytes.get(cursor) == Some(&'#') {
                hashes += 1;
                cursor += 1;
            }
            if bytes.get(cursor) != Some(&'"') {
                out.push(Token::Name("r".to_owned()));
                index += 1;
                continue;
            }
            let (text, end, lines) = raw_body(&bytes, cursor + 1, hashes);
            out.push(Token::Text(text, line));
            line += lines;
            index = end;
        } else if character == '"' {
            let (text, end, lines) = quoted_body(&bytes, index + 1);
            out.push(Token::Text(text, line));
            line += lines;
            index = end;
        } else if character == '\'' {
            // A character ('a', '\n', '\u{2026}') or a lifetime ('a).
            let rest: String = bytes[index..bytes.len().min(index + 12)].iter().collect();
            let length = if rest.starts_with("'\\u{") {
                rest.find('}').map_or(1, |end| end + 2)
            } else if rest.starts_with("'\\") {
                4
            } else if rest.chars().nth(2) == Some('\'') {
                3
            } else {
                1
            };
            index += length;
        } else if character.is_alphabetic() || character == '_' {
            let mut name = String::new();
            while index < bytes.len() && (bytes[index].is_alphanumeric() || bytes[index] == '_') {
                name.push(bytes[index]);
                index += 1;
            }
            if bytes.get(index) == Some(&'!') && bytes.get(index + 1) != Some(&'=') {
                name.push('!');
                index += 1;
            }
            out.push(Token::Name(name));
        } else if character == ':' && next == Some(':') {
            out.push(Token::Path);
            index += 2;
        } else if matches!(character, '(' | '[' | '{') {
            out.push(Token::Open(character));
            index += 1;
        } else if matches!(character, ')' | ']' | '}') {
            out.push(Token::Close);
            index += 1;
        } else if !character.is_whitespace() {
            out.push(Token::Other(character));
            index += 1;
        } else {
            index += 1;
        }
    }
    out
}

/// The call a `(` at `tokens[at]` opens: its last two path segments, such
/// as `Action::new` or `label`.
fn callee(tokens: &[Token], at: usize) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut cursor = at;
    while cursor > 0 && parts.len() < 3 {
        cursor -= 1;
        match &tokens[cursor] {
            Token::Name(name) => {
                if parts.first().is_some_and(|first| *first != "::") {
                    break;
                }
                parts.insert(0, name);
            }
            Token::Path => {
                if parts.first().is_none_or(|first| *first == "::") {
                    break;
                }
                parts.insert(0, "::");
            }
            _ => break,
        }
    }
    let joined = parts.concat();
    let segments: Vec<&str> = joined.split("::").collect();
    segments[segments.len().saturating_sub(2)..].join("::")
}

/// Whether the literal at `tokens[at]` is a `match` pattern (`"a" =>`,
/// `"a" | "b"`) or one side of `==` or `!=`.
fn compared(tokens: &[Token], at: usize) -> bool {
    let symbol = |offset: isize| {
        at.checked_add_signed(offset)
            .and_then(|index| tokens.get(index))
            .and_then(|token| match token {
                Token::Other(character) => Some(*character),
                _ => None,
            })
    };
    matches!(
        (symbol(1), symbol(2)),
        (Some('='), Some('=' | '>')) | (Some('!'), Some('=')) | (Some('|'), None)
    ) || matches!((symbol(-2), symbol(-1)), (Some('=' | '!'), Some('=')))
}

fn looks_like_text(text: &str) -> bool {
    // A command such as `caption.track_rename {}` is an id.
    let first = text.split(' ').next().unwrap_or("");
    if first.contains('.')
        && first
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.')
    {
        return false;
    }
    // Placeholders are not words.
    let mut plain = String::with_capacity(text.len());
    let mut depth = 0_u32;
    for character in text.chars() {
        match character {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(character),
            _ => {}
        }
    }
    let run = |accept: fn(&u8) -> bool, length: usize| {
        plain
            .as_bytes()
            .windows(length)
            .any(|window| window.iter().all(accept))
    };
    let has_word = run(u8::is_ascii_alphabetic, 2);
    let identifier = plain
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    let capitalised = plain.chars().next().is_some_and(char::is_uppercase) && !identifier;
    // Text that starts lower case or with a number: "{} clips", "none".
    let sentence = plain.contains(' ') && run(u8::is_ascii_lowercase, 3);
    has_word && (capitalised || sentence)
}

/// What a file's scan found: literals drawn untranslated (line, call,
/// text) and literals that are translated.
#[derive(Default)]
struct Found {
    untranslated: Vec<(usize, String, String)>,
    translated: BTreeSet<String>,
}

fn scan(source: &str) -> Found {
    // A file's own unit tests are not interface.
    let source = source
        .find("#[cfg(test)]\nmod ")
        .map_or(source, |at| &source[..at]);
    let tokens = tokens(source);
    let mut calls: Vec<String> = Vec::new();
    let mut found = Found::default();
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Token::Open('(') => calls.push(callee(&tokens, at)),
            // The arms of an `if`, `else` or `match` inside a call are its
            // arguments too; a closure's body and a table are not.
            Token::Open('{') if at > 0 && !matches!(tokens[at - 1], Token::Other('|')) => {
                calls.push(calls.last().cloned().unwrap_or_default());
            }
            Token::Open(_) => calls.push(String::new()),
            Token::Close => {
                calls.pop();
            }
            // A `match` pattern or a comparison is an id, not text.
            Token::Text(_, _) if compared(&tokens, at) => {}
            Token::Text(text, line) if looks_like_text(text) => {
                let call = calls.last().map_or("", String::as_str);
                let last = call.rsplit("::").next().unwrap_or("");
                let named = |list: &[&str]| list.contains(&call) || list.contains(&last);
                if named(TRANSLATING) {
                    found.translated.insert(text.clone());
                } else if !named(NEVER_SHOWN) && !NOT_SHOWN.contains(&text.as_str()) {
                    found
                        .untranslated
                        .push((*line, call.to_owned(), text.clone()));
                }
            }
            _ => {}
        }
    }
    found
}

fn sources() -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/native_ui/egui_ui");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_owned();
        if path.extension().is_some_and(|extension| extension == "rs")
            && !name.ends_with("tests.rs")
            && name != "test_window.rs"
            && name != "offscreen.rs"
        {
            files.push((name, std::fs::read_to_string(&path)?));
        }
    }
    files.sort();
    Ok(files)
}

/// Every literal the scan finds translated, in every file.
pub(super) fn translated_texts() -> Result<BTreeSet<String>, Box<dyn std::error::Error>> {
    let mut texts = BTreeSet::new();
    for (_, source) in sources()? {
        texts.extend(scan(&source).translated);
    }
    Ok(texts)
}

#[test]
fn the_scan_reads_calls_text_and_comments() {
    let found = scan(
        "fn draw() {\n    // \"Not code\"\n    ui.label(tr(\"Shown\"));\n    \
         ui.label(\"Bare\");\n    let id = ui.id().with(\"Key name\");\n    \
         let c = '\"'; let s: &'static str = en(\"Kept\");\n    \
         Action::new(if on { \"On\" } else { \"Off\" });\n    \
         let t = [(\"Table\", 1)];\n}\n",
    );
    let untranslated: Vec<(usize, &str, &str)> = found
        .untranslated
        .iter()
        .map(|(line, call, text)| (*line, call.as_str(), text.as_str()))
        .collect();
    assert_eq!(
        untranslated,
        vec![(4, "label", "Bare"), (8, "", "Table")],
        "{:?}",
        found.untranslated
    );
    assert_eq!(
        found.translated.into_iter().collect::<Vec<_>>(),
        vec!["Kept", "Off", "On", "Shown"]
    );
}

#[test]
fn interface_text_goes_through_the_catalogue() -> Result<(), Box<dyn std::error::Error>> {
    let catalogue = super::french();
    let mut drawn_untranslated = Vec::new();
    let mut missing = BTreeSet::new();
    let mut names = BTreeSet::new();
    for (name, source) in sources()? {
        names.insert(name.clone());
        let found = scan(&source);
        missing.extend(
            found
                .translated
                .into_iter()
                .filter(|text| !catalogue.contains_key(text)),
        );
        if PENDING.contains(&name.as_str()) {
            continue;
        }
        drawn_untranslated.extend(
            found
                .untranslated
                .into_iter()
                .map(|(line, call, text)| format!("{name}:{line} {call}({text:?})")),
        );
    }
    let stale: Vec<&&str> = PENDING
        .iter()
        .filter(|pending| !names.contains(**pending))
        .collect();
    assert!(stale.is_empty(), "no such file: {stale:?}");
    assert!(
        drawn_untranslated.is_empty(),
        "drawn without translation; pass through tr, tr_with, tr_args or en:\n{}",
        drawn_untranslated.join("\n")
    );
    assert!(
        missing.is_empty(),
        "add these to apps/studio/locales/fr.json: {}",
        serde_json::to_string(&missing).unwrap_or_default()
    );
    Ok(())
}

#[test]
fn translations_keep_every_placeholder() {
    let placeholders = |text: &str| {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let Some(end) = rest[start..].find('}') else {
                break;
            };
            found.push(rest[start + 1..start + end].to_owned());
            rest = &rest[start + end + 1..];
        }
        found
    };
    let mut wrong = Vec::new();
    for (english, translated) in super::french() {
        let source = placeholders(english);
        let mut target = placeholders(translated);
        // A translation may number its placeholders to reorder them.
        if target.iter().all(|name| name.parse::<usize>().is_ok()) && !target.is_empty() {
            target.sort();
            let numbered: Vec<String> = (0..source.len()).map(|index| index.to_string()).collect();
            if target == numbered {
                continue;
            }
        }
        if source != target {
            wrong.push(english.clone());
        }
    }
    wrong.sort();
    assert!(wrong.is_empty(), "placeholders differ: {wrong:?}");
}

#[test]
fn values_fill_placeholders_in_order_or_by_number() {
    assert_eq!(super::tr_args("{} of {}", &["3", "9"]), "3 of 9");
    assert_eq!(super::tr_args("{} of {}", &["3"]), "3 of {}");
}
