//! Stabilise in Studio (`docs/QUESTIONS.md`, "Stabilise"). When a clip has
//! a Stabilise effect and its source has not been analysed, the source is
//! analysed in the background, one at a time, with the feedback line
//! showing progress; until then the clip plays as shot. Analyses are cached
//! in the project's cache folder by source fingerprint.
//!
//! A finished analysis is measured, not edited, so it is stored outside the
//! undo history: in the project and in every undo and redo state holding
//! that source, without a new history step. Otherwise undoing would throw
//! it away and start it again.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_core::MediaAssetId;
use prism_export::{ExportCancellation, analyse_stabilisation};
use prism_project::{Project, StabilisationAnalysis};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// What an analysis worker reports.
enum Report {
    /// The fraction done.
    Progress(f32),
    /// The analysis, or why there is none.
    Done(Result<StabilisationAnalysis, String>),
}

/// The analysis in progress.
struct Pending {
    media: MediaAssetId,
    name: String,
    receiver: Receiver<Report>,
    cancellation: ExportCancellation,
    /// The last progress shown, in whole percent.
    shown: u32,
}

/// Background Stabilise analyses.
#[derive(Default)]
pub(super) struct StabiliseJobs {
    pending: Option<Pending>,
    /// Sources whose analysis failed, by media and path, with why; not
    /// tried again until the path changes.
    failed: BTreeMap<MediaAssetId, (String, String)>,
    /// The project revision last looked at for sources to analyse.
    checked: Option<u64>,
}

/// The first source a clip stabilises with no analysis, that is not known
/// to fail, with its path.
fn wanted(
    project: &Project,
    failed: &BTreeMap<MediaAssetId, (String, String)>,
) -> Option<(MediaAssetId, String)> {
    project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .filter(|clip| project.clip_stabilise(clip.id).is_some())
        .filter(|clip| project.stabilisation_analysis(clip.media_id).is_none())
        .find_map(|clip| {
            let asset = project.media.get(&clip.media_id)?;
            let known_bad = failed
                .get(&asset.id)
                .is_some_and(|(path, _)| *path == asset.source_path);
            (!asset.is_nested_sequence() && !known_bad)
                .then(|| (asset.id, asset.source_path.clone()))
        })
}

impl NativeExportRuntime {
    /// Starts analysing a source that needs it when nothing else is being
    /// analysed and the project has changed since the last look.
    fn start_stabilise_analysis(&self, ui: &PrismStudio) {
        let target = {
            let project = self.project.borrow();
            let Some(project) = project.as_ref() else {
                return;
            };
            let mut jobs = self.stabilise_jobs.borrow_mut();
            if jobs.pending.is_some() || jobs.checked == Some(project.revision()) {
                return;
            }
            jobs.checked = Some(project.revision());
            wanted(project, &jobs.failed)
        };
        let Some((media, path)) = target else {
            return;
        };
        let name = Path::new(&path)
            .file_name()
            .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
        let cache = self.cache_root().map(|root| root.join("stabilise"));
        let cancellation = ExportCancellation::new();
        let (sender, receiver) = channel();
        let worker = cancellation.clone();
        std::thread::spawn(move || {
            let progress = sender.clone();
            let result = analyse_stabilisation(
                (&media_tool("ffmpeg"), &media_tool("ffprobe")),
                &PathBuf::from(&path),
                cache.as_deref(),
                Some(&worker),
                |done| {
                    let _ = progress.send(Report::Progress(done));
                },
            )
            .map_err(|error| error.to_string());
            let _ = sender.send(Report::Done(result));
        });
        ui.set_feedback(format!("Analysing {name} for Stabilise…").into());
        self.stabilise_jobs.borrow_mut().pending = Some(Pending {
            media,
            name,
            receiver,
            cancellation,
            shown: 0,
        });
    }

    /// Shows progress, keeps a finished analysis, and starts the next one;
    /// called from the poll loop.
    pub(super) fn poll_stabilise(&self, ui: &PrismStudio) {
        self.start_stabilise_analysis(ui);
        let finished = {
            let mut jobs = self.stabilise_jobs.borrow_mut();
            let Some(pending) = jobs.pending.as_mut() else {
                return;
            };
            let mut finished = None;
            while let Ok(report) = pending.receiver.try_recv() {
                match report {
                    Report::Progress(done) => {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let percent = (done * 100.0).round() as u32;
                        if percent >= pending.shown + 5 && percent < 100 {
                            pending.shown = percent;
                            ui.set_feedback(
                                format!("Analysing {} for Stabilise… {percent}%", pending.name)
                                    .into(),
                            );
                        }
                    }
                    Report::Done(result) => finished = Some(result),
                }
            }
            let Some(result) = finished else {
                return;
            };
            let Some(pending) = jobs.pending.take() else {
                return;
            };
            // Look again: another source may be waiting.
            jobs.checked = None;
            (pending.media, pending.name, result)
        };
        let (media, name, result) = finished;
        match result.and_then(|analysis| self.keep_stabilisation_analysis(media, &analysis)) {
            Ok(()) => {
                ui.set_feedback(format!("Stabilise is ready for {name}").into());
                self.seek_time(ui, self.playhead.get());
            }
            Err(reason) => {
                let path = self
                    .project
                    .borrow()
                    .as_ref()
                    .and_then(|project| project.media.get(&media))
                    .map(|asset| asset.source_path.clone())
                    .unwrap_or_default();
                self.stabilise_jobs
                    .borrow_mut()
                    .failed
                    .insert(media, (path, reason.clone()));
                ui.set_feedback(format!("Could not analyse {name} for Stabilise: {reason}").into());
            }
        }
    }

    /// Stores `analysis` of `media` in the project and in every undo and
    /// redo state holding it, then saves, without a history step.
    fn keep_stabilisation_analysis(
        &self,
        media: MediaAssetId,
        analysis: &StabilisationAnalysis,
    ) -> Result<(), String> {
        let path = self
            .project_path
            .borrow()
            .clone()
            .ok_or("Save a project first")?;
        let mut updated = self
            .project
            .borrow()
            .clone()
            .ok_or("Open a project first")?;
        if !updated.media.contains_key(&media) {
            return Err("The source was removed while it was analysed".to_owned());
        }
        updated.set_stabilisation_analysis(media, Some(analysis.clone()));
        prism_persistence::save_atomic(&updated, &path).map_err(|error| error.to_string())?;
        *self.project.borrow_mut() = Some(updated);
        for record in self
            .undo
            .borrow_mut()
            .iter_mut()
            .chain(self.redo.borrow_mut().iter_mut())
        {
            record.project.keep_stabilisation_analysis(media, analysis);
        }
        Ok(())
    }

    /// Stops an analysis in progress, as when the project closes.
    pub(super) fn cancel_stabilise_analysis(&self) {
        let mut jobs = self.stabilise_jobs.borrow_mut();
        if let Some(pending) = jobs.pending.take() {
            pending.cancellation.cancel();
        }
        jobs.failed.clear();
        jobs.checked = None;
    }

    /// Whether a Stabilise analysis is running, for tests.
    #[cfg(test)]
    pub(super) fn stabilise_analysing(&self) -> bool {
        self.stabilise_jobs.borrow().pending.is_some()
    }
}

#[cfg(test)]
#[path = "stabilise_ui_tests.rs"]
mod tests;
