//! Directory navigation and filtering for the Media Browser.

use prism_media::CameraCard;
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "avi", "webm", "mpeg", "mpg", "mts", "m2ts", "mxf",
];
pub(super) const AUDIO_EXTENSIONS: &[&str] =
    &["wav", "aif", "aiff", "mp3", "m4a", "aac", "flac", "ogg"];

pub(super) struct Entry {
    pub(super) path: PathBuf,
    pub(super) name: String,
    pub(super) folder: bool,
    pub(super) media: bool,
    folded_name: String,
}

impl Entry {
    pub(super) fn matches(&self, folded_query: &str, media_only: bool) -> bool {
        (self.folder || !media_only || self.media) && self.folded_name.contains(folded_query)
    }
}

type DirectoryRead = io::Result<(PathBuf, Vec<Entry>, Option<CameraCard>)>;

#[derive(Default)]
pub(super) struct MediaBrowser {
    pub(super) directory: Option<PathBuf>,
    pub(super) location: String,
    pub(super) query: String,
    pub(super) media_only: bool,
    pub(super) grid: bool,
    pub(super) entries: Vec<Entry>,
    pub(super) selected: BTreeSet<PathBuf>,
    pub(super) error: Option<String>,
    /// The camera card the folder is on (`docs/QUESTIONS.md`, "Camera card
    /// ingest"), listed by recording.
    pub(super) card: Option<CameraCard>,
    /// Whether the card is shown by recording rather than by file.
    pub(super) card_view: bool,
    /// The card recordings selected, by index.
    pub(super) card_selected: BTreeSet<usize>,
    request: Option<Receiver<DirectoryRead>>,
}

impl MediaBrowser {
    pub(super) fn new() -> Self {
        Self {
            media_only: true,
            card_view: true,
            ..Self::default()
        }
    }
    pub(super) fn loading(&self) -> bool {
        self.request.is_some()
    }

    pub(super) fn open(&mut self, path: PathBuf) {
        if self.loading() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.error = None;
        self.request = Some(receiver);
        // Moving around one card keeps what was found on it.
        let known = self.card.clone();
        std::thread::spawn(move || {
            let result = path.canonicalize().and_then(|directory| {
                let entries = read_entries(&directory)?;
                let card = read_card(&directory, known);
                Ok((directory, entries, card))
            });
            let _ = sender.send(result);
        });
    }

    /// Reads the folder again, and its camera card from scratch.
    pub(super) fn refresh(&mut self) {
        if let Some(path) = self.directory.clone()
            && !self.loading()
        {
            self.card = None;
            self.open(path);
        }
    }

    pub(super) fn poll(&mut self) {
        let Some(request) = &self.request else { return };
        let result = match request.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(io::Error::other("Directory reader closed")),
        };
        self.request = None;
        match result {
            Ok((directory, entries, card)) => {
                self.location = directory.to_string_lossy().into_owned();
                self.directory = Some(directory);
                self.entries = entries;
                self.selected.clear();
                if card.as_ref().map(|card| &card.root) != self.card.as_ref().map(|card| &card.root)
                {
                    self.card_selected.clear();
                }
                self.card = card;
            }
            Err(error) => self.error = Some(format!("Could not open folder: {error}")),
        }
    }
}

/// The camera card `directory` is on, its recordings inspected: `known`
/// when that is the same card.
fn read_card(directory: &Path, known: Option<CameraCard>) -> Option<CameraCard> {
    let root = prism_media::find_card_root(directory)?;
    if let Some(card) = known.filter(|card| card.root == root) {
        return Some(card);
    }
    let mut card = prism_media::read_card(&root).ok()?;
    let ffprobe = super::media_tool("ffprobe");
    let never = AtomicBool::new(false);
    prism_media::settle_card(&mut card, &mut |part| {
        prism_media::probe_part(&ffprobe, part, &never).map_err(|error| error.to_string())
    });
    Some(card)
}

fn read_entries(directory: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in std::fs::read_dir(directory)? {
        let Ok(item) = item else { continue };
        let Ok(mut kind) = item.file_type() else {
            continue;
        };
        let path = item.path();
        if kind.is_symlink() {
            let Ok(metadata) = path.metadata() else {
                continue;
            };
            kind = metadata.file_type();
        }
        if !kind.is_dir() && !kind.is_file() {
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        let folded_name = name.to_lowercase();
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);
        let media = kind.is_file()
            && (prism_media::is_still_image(&path)
                || extension.as_deref().is_some_and(|ext| {
                    VIDEO_EXTENSIONS.contains(&ext) || AUDIO_EXTENSIONS.contains(&ext)
                }));
        entries.push(Entry {
            path,
            name,
            folder: kind.is_dir(),
            media,
            folded_name,
        });
    }
    entries.sort_by(|a, b| {
        (!a.folder, &a.folded_name, &a.path).cmp(&(!b.folder, &b.folded_name, &b.path))
    });
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::{MediaBrowser, read_entries};
    use std::time::{Duration, Instant};

    #[test]
    fn media_browser_lists_folders_first_and_filters_case_insensitively()
    -> Result<(), Box<dyn std::error::Error>> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let folder =
            std::env::temp_dir().join(format!("prism-browser-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&folder)?;
        std::fs::create_dir(folder.join("Footage"))?;
        for file in ["Take.MOV", "music.wav", "logo.PNG", "notes.txt"] {
            std::fs::write(folder.join(file), [])?;
        }
        let entries = read_entries(&folder)?;
        assert!(entries[0].folder);
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.matches("", true))
                .count(),
            4
        );
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.matches("take", true))
                .count(),
            1
        );
        let mut browser = MediaBrowser::default();
        browser.open(folder.clone());
        let deadline = Instant::now() + Duration::from_secs(5);
        while browser.loading() && Instant::now() < deadline {
            browser.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(browser.directory, Some(folder.canonicalize()?));
        assert_eq!(browser.entries.len(), 5);
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}
