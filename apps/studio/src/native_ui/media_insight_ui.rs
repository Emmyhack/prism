//! Media intelligence in Studio (`docs/QUESTIONS.md`, "Media intelligence
//! search"): `media.analyse` analyses the project's media on this computer,
//! one file at a time in the background; search then finds media by what
//! is said in it and how it looks and sounds, and `media.find_similar`
//! orders media by how much each looks like the selected one.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use crate::media_insights::InsightCache;
use prism_media::{InsightRequest, MediaInsight, WhisperTranscriber};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// Media differing by more than this are not listed as similar.
pub(super) const SIMILAR_LIMIT: f64 = 0.35;

/// One analysis result: (media path, what was found or why not).
type Analysed = (String, Result<MediaInsight, String>);

/// Analysis running in the background.
pub(super) struct InsightJob {
    receiver: mpsc::Receiver<Analysed>,
    cancelled: Arc<AtomicBool>,
    total: usize,
    done: usize,
    failed: usize,
}

impl Drop for InsightJob {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

/// The cache, the running analysis, and the media Find Similar compares to.
#[derive(Default)]
pub(super) struct InsightState {
    cache: Option<InsightCache>,
    pub(super) job: Option<InsightJob>,
    /// (path, name) of the media similar ones are listed for.
    pub(super) similar_to: Option<(String, String)>,
}

fn analyse_all(
    files: Vec<String>,
    speech: Option<&(WhisperTranscriber, String)>,
    cancelled: &AtomicBool,
    sender: &mpsc::Sender<Analysed>,
) {
    let ffmpeg = media_tool("ffmpeg");
    let folder = std::env::temp_dir().join(format!(
        "prism-insight-{}-{}",
        std::process::id(),
        prism_core::CaptionId::new().as_uuid()
    ));
    for path in files {
        if cancelled.load(Ordering::Acquire) {
            break;
        }
        let duration = super::source_length(Path::new(&path))
            .ok()
            .flatten()
            .map_or(0.0, prism_timeline::RationalTime::as_seconds_f64);
        let result = std::fs::create_dir_all(&folder)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                let request = InsightRequest {
                    ffmpeg: &ffmpeg,
                    source: Path::new(&path),
                    duration,
                    speech: speech.map(|(whisper, language)| (whisper, language.as_str())),
                    work: &folder,
                };
                prism_media::analyse_media(&request, cancelled).map_err(|error| error.to_string())
            });
        if sender.send((path, result)).is_err() {
            break;
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}

impl NativeExportRuntime {
    /// The insight cache, loaded from disk the first time.
    fn with_insights<T>(&self, read: impl FnOnce(&InsightCache) -> T) -> T {
        let mut state = self.insights.borrow_mut();
        let cache = state.cache.get_or_insert_with(|| {
            self.insight_store
                .borrow()
                .as_deref()
                .and_then(|store| InsightCache::load(store).ok())
                .unwrap_or_default()
        });
        read(cache)
    }

    /// What analysis found in the media at `path`.
    pub(super) fn insight(&self, path: &str) -> Option<MediaInsight> {
        self.with_insights(|cache| cache.get(path).cloned())
    }

    /// `media.analyse` (start, or cancel one running), `media.find_similar`
    /// and `media.clear_similar`.
    pub(super) fn insight_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        match command {
            "media.analyse" => {
                if self.insights.borrow_mut().job.take().is_some() {
                    ui.set_feedback("Media analysis cancelled".into());
                    return Ok(());
                }
                self.start_analysis(ui)
            }
            "media.find_similar" => self.find_similar(ui),
            "media.clear_similar" => {
                self.insights.borrow_mut().similar_to = None;
                self.filter_cards(ui);
                Ok(())
            }
            _ => Err("Unknown media analysis action".to_owned()),
        }
    }

    /// Queues every media file not yet analysed (or analysed without words
    /// when a speech model is now chosen).
    fn start_analysis(&self, ui: &PrismStudio) -> Result<(), String> {
        let model = self.speech_model.borrow().clone();
        let files: Vec<String> = self
            .project
            .borrow()
            .as_ref()
            .ok_or("Open a project first")?
            .media
            .values()
            .map(|asset| asset.source_path.clone())
            .filter(|path| Path::new(path).is_file())
            .collect();
        let files: Vec<String> = files
            .into_iter()
            .filter(|path| {
                self.insight(path)
                    .is_none_or(|found| model.is_some() && !found.transcribed)
            })
            .collect();
        if files.is_empty() {
            ui.set_feedback("All media is analysed".into());
            return Ok(());
        }
        let speech = model.map(|model: PathBuf| {
            (
                WhisperTranscriber::new(super::transcription_ui::whisper_executable(), model),
                self.speech_language.borrow().clone(),
            )
        });
        let cancelled = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::channel();
        let total = files.len();
        let flag = Arc::clone(&cancelled);
        std::thread::Builder::new()
            .name("prism-media-insight".to_owned())
            .spawn(move || analyse_all(files, speech.as_ref(), &flag, &sender))
            .map_err(|error| error.to_string())?;
        self.insights.borrow_mut().job = Some(InsightJob {
            receiver,
            cancelled,
            total,
            done: 0,
            failed: 0,
        });
        ui.set_feedback(format!("Analysing {total} media on this computer…").into());
        Ok(())
    }

    /// Takes in finished analyses; called from the poll loop.
    pub(super) fn poll_insights(&self, ui: &PrismStudio) {
        let mut found = Vec::new();
        let finished = {
            let mut state = self.insights.borrow_mut();
            let Some(job) = state.job.as_mut() else {
                return;
            };
            loop {
                match job.receiver.try_recv() {
                    Ok(result) => found.push(result),
                    Err(mpsc::TryRecvError::Empty) => break false,
                    Err(mpsc::TryRecvError::Disconnected) => break true,
                }
            }
        };
        if found.is_empty() && !finished {
            return;
        }
        let (done, failed, total) = {
            let mut state = self.insights.borrow_mut();
            let job = state.job.as_mut();
            let counts = job.map_or((0, 0, 0), |job| {
                job.done += found.len();
                job.failed += found.iter().filter(|(_, result)| result.is_err()).count();
                (job.done, job.failed, job.total)
            });
            let cache = state.cache.get_or_insert_with(InsightCache::default);
            for (path, result) in found {
                if let Ok(insight) = result {
                    cache.insert(&path, insight);
                }
            }
            if finished {
                state.job = None;
            }
            counts
        };
        self.save_insights();
        self.filter_cards(ui);
        self.request_metadata(ui);
        ui.set_feedback(if finished {
            let note = if failed > 0 {
                format!(" ({failed} could not be read)")
            } else {
                String::new()
            };
            format!("Analysed {} media{note}", done.saturating_sub(failed)).into()
        } else {
            format!("Analysed {done} of {total} media…").into()
        });
    }

    fn save_insights(&self) {
        let store = self.insight_store.borrow().clone();
        if let Some(store) = store {
            let state = self.insights.borrow();
            if let Some(cache) = state.cache.as_ref()
                && let Err(error) = cache.save(&store)
            {
                eprintln!("Could not save media analysis: {error}");
            }
        }
    }

    /// Lists media by how much each looks like the selected media.
    fn find_similar(&self, ui: &PrismStudio) -> Result<(), String> {
        let path = self.selected_media_path(ui).ok_or("Select media first")?;
        let analysed = self
            .insight(&path)
            .is_some_and(|found| !found.signature.is_empty());
        if !analysed {
            return Err("Analyse media first (right-click media › Analyse Media)".to_owned());
        }
        let name = ui.get_selected_media().to_string();
        self.insights.borrow_mut().similar_to = Some((path, name.clone()));
        ui.set_search("".into());
        self.filter_cards(ui);
        ui.set_feedback(format!("Media that looks like {name}").into());
        Ok(())
    }

    /// With Find Similar on, keeps the media within [`SIMILAR_LIMIT`] of
    /// the chosen one, most alike first.
    pub(super) fn order_by_similarity(&self, cards: &mut Vec<super::MediaCard>) {
        let Some((path, _)) = self.insights.borrow().similar_to.clone() else {
            return;
        };
        let Some(reference) = self.insight(&path) else {
            return;
        };
        let mut ranked: Vec<(f64, super::MediaCard)> = cards
            .drain(..)
            .filter_map(|card| {
                let insight = self.insight(&card.source_path)?;
                let distance =
                    prism_media::visual_distance(&reference.signature, &insight.signature)?;
                (distance <= SIMILAR_LIMIT).then_some((distance, card))
            })
            .collect();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.index.cmp(&b.1.index)));
        cards.extend(ranked.into_iter().map(|(_, card)| card));
    }

    /// Whether `query` (lower case) is in what was said in, or the tags of,
    /// the media at `path`.
    pub(super) fn insight_matches(&self, path: &str, query: &str) -> bool {
        !query.is_empty() && self.insight(path).is_some_and(|found| found.matches(query))
    }
}
