//! Timeline interchange with other editors, colourists and mixers
//! (`docs/QUESTIONS.md`, "Timeline interchange (#506)").
//!
//! A sequence is turned into a small neutral [`Timeline`] (clips, gaps,
//! dissolves, markers, speed, track switches) and written in an
//! interchange format; a file is read into a [`Timeline`] and turned into
//! the engine commands that build it as a new sequence. Whatever a format
//! or Prism cannot carry is listed in a [`Report`] rather than dropped
//! silently.

mod edl;
mod fcpxml;
mod fcpxml_read;
mod files;
mod from_project;
mod model;
mod otio;
mod time;
mod to_commands;
mod url;
mod xmeml;
mod xmeml_read;

pub use edl::write_edl;
pub use fcpxml::write_fcpxml;
pub use fcpxml_read::read_fcpxml;
pub use files::{Format, export_timeline, import_timeline};
pub use from_project::timeline_from_project;
pub use model::{Clip, Item, Marker, Timeline, Track, Transition};
pub use otio::{read_otio, write_otio};
pub use to_commands::{ImportPlan, import_commands};
pub use xmeml::write_xmeml;
pub use xmeml_read::read_xmeml;

use thiserror::Error;

/// What an export or import left out or changed, one plain sentence each.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    lines: Vec<String>,
}

impl Report {
    /// Notes one thing left out or changed.
    pub fn note(&mut self, line: impl Into<String>) {
        let line = line.into();
        if !self.lines.contains(&line) {
            self.lines.push(line);
        }
    }

    /// Notes `count` things of one kind, when there are any: `what` is
    /// the singular and `plural` the plural, `how` what became of them.
    pub fn count(&mut self, count: usize, what: &str, plural: &str, how: &str) {
        match count {
            0 => {}
            1 => self.note(format!("1 {what} {how}")),
            _ => self.note(format!("{count} {plural} {how}")),
        }
    }

    /// The notes, in the order they were made.
    #[must_use]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Adds `other`'s notes after these.
    pub fn extend(&mut self, other: Self) {
        for line in other.lines {
            self.note(line);
        }
    }

    /// Whether everything was carried.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Why a timeline could not be written or read.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum InterchangeError {
    /// The sequence to export does not exist.
    #[error("the sequence does not exist")]
    SequenceNotFound,
    /// The file is not the format it should be, with where and why.
    #[error("the file is not valid {format}: {reason}")]
    Malformed {
        /// The format expected.
        format: &'static str,
        /// What was wrong.
        reason: String,
    },
    /// The file's extension names no format Prism reads or writes.
    #[error(
        "Prism cannot read or write .{0} timelines: use .otio, .fcpxml, .xml or (export only) .edl"
    )]
    UnknownFormat(String),
    /// An EDL was given to import: Prism only writes them.
    #[error("Prism writes EDLs but cannot import them: use .otio, .fcpxml or .xml")]
    ExportOnly,
    /// The file to write already exists.
    #[error("{} already exists", .0.display())]
    Exists(std::path::PathBuf),
    /// The file could not be read or written.
    #[error("{0}")]
    Io(String),
    /// A time could not be represented exactly.
    #[error("a time is out of range: {0}")]
    Time(String),
}

impl From<prism_timeline::TimeError> for InterchangeError {
    fn from(error: prism_timeline::TimeError) -> Self {
        Self::Time(error.to_string())
    }
}
