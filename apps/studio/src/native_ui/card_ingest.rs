//! Camera cards in the Media Browser (`docs/QUESTIONS.md`, "Camera card
//! ingest"). Import brings in a card's recordings where they are; Ingest…
//! first copies them (or the whole card) to a chosen folder, checking every
//! file against the card. A recording the camera split is joined into one
//! movie without re-encoding: in the project cache for Import, beside the
//! copy for Ingest. Incomplete recordings are skipped and named. Both run in
//! the background, report progress and can be cancelled; the media comes in
//! as one undoable step.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_commands::Command;
use prism_core::MediaAssetId;
use prism_media::{CameraCard, IngestRequest, MediaError, Recording, ingest_card, join_recording};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How often progress is reported while copying.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// A card import or ingest in progress.
pub(super) struct CardJob {
    receiver: mpsc::Receiver<CardMessage>,
    cancelled: Arc<AtomicBool>,
}

enum CardMessage {
    Progress(String),
    Done(Result<CardResult, String>),
}

/// What a finished job brings into the project.
struct CardResult {
    card: String,
    movies: Vec<PathBuf>,
    skipped: Vec<(String, String)>,
    /// Files checked and files that failed, for Ingest.
    copied: Option<(usize, usize)>,
}

/// `bytes` as a short size, e.g. "1.2 GB".
fn size(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let bytes = bytes as f64;
    match bytes {
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b if b >= 1e6 => format!("{:.1} MB", b / 1e6),
        b => format!("{:.0} KB", b / 1e3),
    }
}

/// Movies to import, and recordings skipped with why.
type Movies = (Vec<PathBuf>, Vec<(String, String)>);

/// The movie to import for each complete recording (joining split ones into
/// `joined`), and the incomplete ones skipped with why.
fn movies(
    recordings: &[Recording],
    joined: &Path,
    cancelled: &AtomicBool,
    progress: &dyn Fn(String),
) -> Result<Movies, String> {
    let ffmpeg = media_tool("ffmpeg");
    let mut movies = Vec::new();
    let mut skipped = Vec::new();
    for recording in recordings {
        if let Some(problem) = &recording.problem {
            skipped.push((recording.name.clone(), problem.clone()));
            continue;
        }
        if !recording.spanned() {
            movies.extend(recording.parts.first().cloned());
            continue;
        }
        std::fs::create_dir_all(joined).map_err(|error| error.to_string())?;
        let output = joined.join(format!("{}.mov", recording.name));
        if !output.is_file() {
            progress(format!(
                "Joining {} ({} parts)…",
                recording.name,
                recording.parts.len()
            ));
            join_recording(&ffmpeg, recording, &output, cancelled).map_err(
                |error| match error {
                    MediaError::ProxyCancelled | MediaError::OperationCancelled => {
                        "Cancelled".to_owned()
                    }
                    other => other.to_string(),
                },
            )?;
        }
        movies.push(output);
    }
    Ok((movies, skipped))
}

impl NativeExportRuntime {
    /// `media.card_ingest` ingests the Media Browser's card (its selected
    /// recordings, or all of it), `media.card_import` imports the selected
    /// recordings, and `media.card_cancel` stops either.
    pub(super) fn card_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        if command == "media.card_cancel" {
            let job = self.card_job.borrow_mut().take();
            let job = job.ok_or("No camera card is importing")?;
            job.cancelled.store(true, Ordering::Release);
            ui.set_feedback("Cancelled the camera card import".into());
            return Ok(());
        }
        let (card, selected) = {
            let browser = self.media_browser.borrow();
            let card = browser
                .card
                .clone()
                .ok_or("Open a camera card in the Media Browser first")?;
            (
                card,
                browser.card_selected.iter().copied().collect::<Vec<_>>(),
            )
        };
        if command == "media.card_import" {
            return self.import_card(ui, &card, &selected);
        }
        let selected = (!selected.is_empty()).then_some(selected);
        let mut dialog = rfd::FileDialog::new()
            .set_title(format!("Ingest {}: choose where the copy goes", card.name));
        if let Some(folder) = self.project_path.borrow().as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        let Some(destination) = dialog.pick_folder() else {
            return Ok(());
        };
        self.ingest_camera_card(ui, card, selected, destination)
    }

    fn card_ready(&self) -> Result<PathBuf, String> {
        if self.card_job.borrow().is_some() {
            return Err("A camera card is already importing; wait or cancel it".to_owned());
        }
        if self.project.borrow().is_none() {
            return Err("Open or create a project first".to_owned());
        }
        self.cache_root()
            .ok_or_else(|| "Save the project first".to_owned())
    }

    fn start_card_job(
        &self,
        ui: &PrismStudio,
        started: String,
        work: impl FnOnce(&AtomicBool, &dyn Fn(String)) -> Result<CardResult, String> + Send + 'static,
    ) {
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |text: String| {
                let _ = progress_sender.send(CardMessage::Progress(text));
            };
            let result = work(&worker_cancelled, &progress);
            let _ = sender.send(CardMessage::Done(result));
        });
        *self.card_job.borrow_mut() = Some(CardJob {
            receiver,
            cancelled,
        });
        ui.set_feedback(started.into());
    }

    /// Imports the recordings at `chosen` (all of them when empty) from the
    /// card where it is.
    pub(super) fn import_card(
        &self,
        ui: &PrismStudio,
        card: &CameraCard,
        chosen: &[usize],
    ) -> Result<(), String> {
        let cache = self.card_ready()?;
        let recordings: Vec<Recording> = if chosen.is_empty() {
            card.recordings.clone()
        } else {
            chosen
                .iter()
                .filter_map(|index| card.recordings.get(*index).cloned())
                .collect()
        };
        if recordings.is_empty() {
            return Err("The card has no recordings".to_owned());
        }
        let joined = cache.join("cards").join(&card.name);
        let name = card.name.clone();
        self.start_card_job(
            ui,
            format!("Importing {} recording(s) from {name}…", recordings.len()),
            move |cancelled, progress| {
                let (movies, skipped) = movies(&recordings, &joined, cancelled, progress)?;
                Ok(CardResult {
                    card: name,
                    movies,
                    skipped,
                    copied: None,
                })
            },
        );
        Ok(())
    }

    /// Copies the card's recordings at `selected` (the whole card when
    /// `None`) into `destination`, checked, then imports them from the copy.
    pub(super) fn ingest_camera_card(
        &self,
        ui: &PrismStudio,
        card: CameraCard,
        selected: Option<Vec<usize>>,
        destination: PathBuf,
    ) -> Result<(), String> {
        self.card_ready()?;
        let name = card.name.clone();
        let request = IngestRequest {
            card,
            selected,
            destination,
        };
        self.start_card_job(
            ui,
            format!("Ingesting {name}…"),
            move |cancelled, progress| {
                let mut reported = Instant::now();
                let outcome = ingest_card(
                    &request,
                    &mut |done, total| {
                        if reported.elapsed() >= PROGRESS_EVERY || done == total {
                            reported = Instant::now();
                            let percent = (done * 100).checked_div(total).unwrap_or(100);
                            progress(format!(
                                "Ingesting {name}: {percent}% ({} of {})",
                                size(done),
                                size(total)
                            ));
                        }
                    },
                    cancelled,
                )
                .map_err(|error| match error {
                    MediaError::OperationCancelled => "Cancelled".to_owned(),
                    other => other.to_string(),
                })?;
                let joined = outcome.folder.join("Joined");
                let (movies, skipped) = movies(&outcome.recordings, &joined, cancelled, progress)?;
                Ok(CardResult {
                    card: name,
                    movies,
                    skipped,
                    copied: Some((outcome.verified, outcome.failed.len())),
                })
            },
        );
        Ok(())
    }

    /// Reports progress and finishes a card job; called from the poll loop.
    pub(super) fn poll_card_job(&self, ui: &PrismStudio) {
        let mut finished = None;
        if let Some(job) = self.card_job.borrow().as_ref() {
            loop {
                match job.receiver.try_recv() {
                    Ok(CardMessage::Progress(text)) => ui.set_feedback(text.into()),
                    Ok(CardMessage::Done(result)) => {
                        finished = Some(result);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        finished = Some(Err("The camera card import stopped".to_owned()));
                        break;
                    }
                }
            }
        }
        let Some(result) = finished else { return };
        let cancelled = self
            .card_job
            .borrow_mut()
            .take()
            .is_some_and(|job| job.cancelled.load(Ordering::Acquire));
        if cancelled {
            ui.set_feedback("Cancelled the camera card import".into());
            return;
        }
        match result.and_then(|result| self.add_card_media(ui, &result)) {
            Ok(text) => ui.set_feedback(text.into()),
            Err(error) => {
                ui.set_feedback(format!("Could not import the camera card: {error}").into());
            }
        }
    }

    /// Adds the job's movies that are not in the project yet, undoably, and
    /// says what happened.
    fn add_card_media(&self, ui: &PrismStudio, result: &CardResult) -> Result<String, String> {
        let present: Vec<String> = self
            .project
            .borrow()
            .as_ref()
            .map(|project| {
                project
                    .media
                    .values()
                    .map(|asset| asset.source_path.clone())
                    .collect()
            })
            .unwrap_or_default();
        let commands: Vec<Command> = result
            .movies
            .iter()
            .map(|movie| movie.display().to_string())
            .filter(|path| !present.contains(path))
            .map(|source_path| Command::ImportMedia {
                id: MediaAssetId::new(),
                source_path,
            })
            .collect();
        let imported = commands.len();
        // Each recording's XMP sidecar fills in its logging fields (#734).
        let commands = super::xmp_sidecar::with_sidecar_logs(commands);
        if imported > 0 {
            let label = if result.copied.is_some() {
                "Ingest camera card"
            } else {
                "Import camera card"
            };
            self.commit_commands(ui, commands, label)?;
        }
        let mut text = match result.copied {
            Some((verified, _)) => format!(
                "Ingested {}: {verified} file(s) checked against the card, {imported} recording(s) imported",
                result.card
            ),
            None => format!("Imported {imported} recording(s) from {}", result.card),
        };
        if imported < result.movies.len() {
            let _ = write!(
                text,
                "; {} already in the project",
                result.movies.len() - imported
            );
        }
        if let Some((_, failed)) = result.copied
            && failed > 0
        {
            let _ = write!(
                text,
                "; {failed} file(s) did not copy correctly (see the ingest report)"
            );
        }
        if !result.skipped.is_empty() {
            let skipped: Vec<String> = result
                .skipped
                .iter()
                .map(|(name, problem)| format!("{name} ({problem})"))
                .collect();
            let _ = write!(text, "; skipped incomplete: {}", skipped.join(", "));
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::size;

    #[test]
    fn sizes_read_shortly() {
        assert_eq!(size(512), "1 KB");
        assert_eq!(size(2_500_000), "2.5 MB");
        assert_eq!(size(1_234_000_000), "1.2 GB");
    }
}
