//! Interlaced sources (`docs/QUESTIONS.md`, "Interlaced sources (#624)"):
//! the field order a file declares, and the deinterlacer that preview and
//! export put first in an interlaced clip's filters.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// How a video stream's fields are ordered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldOrder {
    /// Whole frames.
    Progressive,
    /// Interlaced, the upper (top) field shown first.
    UpperFirst,
    /// Interlaced, the lower (bottom) field shown first.
    LowerFirst,
}

impl FieldOrder {
    /// Reads `FFmpeg`'s `field_order`. The second letter of `tb` and `bt` is
    /// the field shown first, which is the one that matters.
    #[must_use]
    pub fn from_ffprobe(value: &str) -> Option<Self> {
        match value {
            "progressive" => Some(Self::Progressive),
            "tt" | "bt" => Some(Self::UpperFirst),
            "bb" | "tb" => Some(Self::LowerFirst),
            _ => None,
        }
    }

    /// The filter, with a trailing comma, that makes whole frames of this
    /// order at the same rate; empty when the frames are whole already.
    /// `bwdif` is LGPL-2.1 (`docs/decisions/ADR-012-licensing-codecs.md`).
    #[must_use]
    pub const fn deinterlace_filter(self) -> &'static str {
        match self {
            Self::Progressive => "",
            Self::UpperFirst => "bwdif=mode=send_frame:parity=tff:deint=all,",
            Self::LowerFirst => "bwdif=mode=send_frame:parity=bff:deint=all,",
        }
    }
}

/// Field orders read so far, by file.
static KNOWN: Mutex<Option<HashMap<PathBuf, FieldOrder>>> = Mutex::new(None);

/// Field orders the project sets by hand (Interpret Footage), by file;
/// they come before what inspecting the file found.
static OVERRIDES: Mutex<Option<HashMap<PathBuf, FieldOrder>>> = Mutex::new(None);

/// Sets, or with `None` clears, the hand-set field order of each file
/// (Interpret Footage, `docs/QUESTIONS.md`, "Interpret Footage: field
/// order (#652)"). Files not named keep theirs, so one project's export
/// never changes another's.
pub fn set_field_order_overrides(
    overrides: impl IntoIterator<Item = (PathBuf, Option<FieldOrder>)>,
) {
    let mut guard = OVERRIDES.lock().unwrap_or_else(PoisonError::into_inner);
    let map = guard.get_or_insert_with(HashMap::new);
    for (path, order) in overrides {
        match order {
            Some(order) => map.insert(path, order),
            None => map.remove(&path),
        };
    }
}

/// The field order set by hand for `path`, if any.
fn overridden(path: &Path) -> Option<FieldOrder> {
    OVERRIDES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|overrides| overrides.get(path).copied())
}

/// Records what inspecting `path` found.
pub(crate) fn remember_field_order(path: &Path, order: FieldOrder) {
    KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(path.to_path_buf(), order);
}

/// The deinterlacer for `path`, from what inspecting it found, with a
/// trailing comma; empty when it is progressive or not yet inspected.
#[must_use]
pub fn deinterlace_filter(path: &Path) -> &'static str {
    known_field_order(path).map_or("", FieldOrder::deinterlace_filter)
}

/// The order set by hand for `path`, else what inspecting it found, if
/// it has been inspected.
#[must_use]
pub fn known_field_order(path: &Path) -> Option<FieldOrder> {
    if let Some(order) = overridden(path) {
        return Some(order);
    }
    KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|known| known.get(path).copied())
}

/// What inspecting `path` found, ignoring any order set by hand.
#[must_use]
pub fn inspected_field_order(path: &Path) -> Option<FieldOrder> {
    KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|known| known.get(path).copied())
}

/// `graph` with each input's picture deinterlaced where it enters
/// (`[N:v:0]`), for inputs whose `deinterlace(N)` filter is not empty.
/// Every chain from that input then starts with whole frames.
#[must_use]
pub fn deinterlace_graph<S: AsRef<str>>(graph: &str, deinterlace: impl Fn(usize) -> S) -> String {
    let mut out = String::with_capacity(graph.len());
    let mut rest = graph;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']').map(|at| open + at) else {
            break;
        };
        let label = &rest[open + 1..close];
        out.push_str(&rest[..=close]);
        rest = &rest[close + 1..];
        let input = label
            .strip_suffix(":v:0")
            .and_then(|index| index.parse::<usize>().ok());
        let owned = input.map(&deinterlace);
        let filter = owned.as_ref().map_or("", AsRef::as_ref);
        if filter.is_empty() {
            continue;
        }
        // Straight into a label or the end of the chain: no comma.
        if rest.is_empty() || rest.starts_with(['[', ';']) {
            out.push_str(filter.trim_end_matches(','));
        } else {
            out.push_str(filter);
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_shown_first_decides_the_order() {
        assert_eq!(
            FieldOrder::from_ffprobe("progressive"),
            Some(FieldOrder::Progressive)
        );
        for (value, order) in [
            ("tt", FieldOrder::UpperFirst),
            ("bt", FieldOrder::UpperFirst),
            ("bb", FieldOrder::LowerFirst),
            ("tb", FieldOrder::LowerFirst),
        ] {
            assert_eq!(FieldOrder::from_ffprobe(value), Some(order), "{value}");
        }
        assert_eq!(FieldOrder::from_ffprobe("unknown"), None);
        let path = Path::new("/nowhere/interlaced.dv");
        assert_eq!(deinterlace_filter(path), "");
        remember_field_order(path, FieldOrder::LowerFirst);
        assert_eq!(
            deinterlace_filter(path),
            "bwdif=mode=send_frame:parity=bff:deint=all,"
        );
        remember_field_order(path, FieldOrder::Progressive);
        assert_eq!(deinterlace_filter(path), "");
    }

    #[test]
    fn an_interlaced_input_is_deinterlaced_where_it_enters() {
        let graph =
            "[0:v:0]fps=25,scale=320:180[a];[1:v:0]fps=25[b];[2:v:0][c];[a][b]overlay[outv]";
        let rewritten = deinterlace_graph(graph, |input| match input {
            0 | 2 => FieldOrder::UpperFirst.deinterlace_filter(),
            _ => "",
        });
        assert_eq!(
            rewritten,
            "[0:v:0]bwdif=mode=send_frame:parity=tff:deint=all,fps=25,scale=320:180[a];\
             [1:v:0]fps=25[b];[2:v:0]bwdif=mode=send_frame:parity=tff:deint=all[c];\
             [a][b]overlay[outv]"
        );
        assert_eq!(deinterlace_graph(graph, |_| ""), graph);
    }
}
