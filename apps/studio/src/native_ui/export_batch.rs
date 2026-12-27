//! The export queue (`docs/QUESTIONS.md`, "Export queue"): Add to Queue
//! keeps the open sequence and the Export panel's settings as a job, and
//! Start Queue exports the jobs one after another.
//!
//! Each job keeps a copy of the project as it was when it was added, so
//! editing while the queue runs, or between adding and starting, does not
//! change what a job exports. A job that fails is reported and the queue
//! goes on; Cancel stops the running job and the queue, leaving the jobs
//! not yet run waiting for Start Queue.

use super::active_sequence::ActiveSequence as _;
use super::egui_state::ExportBatchItem;
use super::toolkit::SharedString;
use super::{NativeExportRuntime, PrismStudio};
use prism_core::SequenceId;
use prism_export::{ExportJobState, ExportPreset, SequenceExportOptions};
use prism_project::Project;
use std::path::PathBuf;

/// Where a queued job is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum BatchState {
    /// Not run yet.
    Waiting,
    /// Exporting now.
    Running,
    /// Written.
    Done,
    /// Refused or failed, with why.
    Failed(String),
    /// Cancelled while it ran.
    Cancelled,
}

/// One queued export.
#[derive(Clone)]
pub(super) struct BatchJob {
    pub(super) project: Project,
    pub(super) sequence_id: SequenceId,
    pub(super) sequence_name: String,
    pub(super) preset: ExportPreset,
    pub(super) options: SequenceExportOptions,
    pub(super) output: PathBuf,
    pub(super) state: BatchState,
}

/// The queue and whether it is running.
#[derive(Default)]
pub(super) struct ExportBatch {
    pub(super) jobs: Vec<BatchJob>,
    pub(super) running: bool,
}

impl ExportBatch {
    /// Whether `output` is already some job's destination.
    fn claims(&self, output: &std::path::Path) -> bool {
        self.jobs.iter().any(|job| job.output == output)
    }

    /// The rows the Export panel lists.
    pub(super) fn items(&self) -> Vec<ExportBatchItem> {
        self.jobs
            .iter()
            .map(|job| ExportBatchItem {
                name: job
                    .output
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
                    .into(),
                detail: format!("{} · {}", job.sequence_name, job.options.format.label()).into(),
                status: match &job.state {
                    BatchState::Waiting => "Waiting",
                    BatchState::Running => "Exporting",
                    BatchState::Done => "Done",
                    BatchState::Failed(_) => "Failed",
                    BatchState::Cancelled => "Cancelled",
                }
                .into(),
                why: match &job.state {
                    BatchState::Failed(why) => why.as_str().into(),
                    _ => SharedString::default(),
                },
                removable: job.state != BatchState::Running,
            })
            .collect()
    }

    /// How many jobs finished each way, for the closing message.
    fn summary(&self) -> String {
        let count = |wanted: fn(&BatchState) -> bool| {
            self.jobs.iter().filter(|job| wanted(&job.state)).count()
        };
        let done = count(|state| *state == BatchState::Done);
        let failed = count(|state| matches!(state, BatchState::Failed(_)));
        let files = if done == 1 { "file" } else { "files" };
        if failed == 0 {
            format!("Queue finished: {done} {files} exported")
        } else {
            format!("Queue finished: {done} {files} exported, {failed} failed")
        }
    }
}

impl NativeExportRuntime {
    /// Runs the `export.batch_*` commands.
    pub(super) fn export_batch_command(
        &self,
        command: &str,
        ui: &PrismStudio,
    ) -> Result<(), String> {
        match command {
            "export.batch_add" => self.add_to_batch(ui),
            "export.batch_start" => self.start_batch(ui),
            remove => {
                let index: usize = remove
                    .strip_prefix("export.batch_remove.")
                    .and_then(|index| index.parse().ok())
                    .ok_or("This command is not available")?;
                let mut batch = self.export_batch.borrow_mut();
                match batch.jobs.get(index) {
                    Some(job) if job.state == BatchState::Running => {
                        return Err("Cancel the export before removing it".to_owned());
                    }
                    Some(_) => {
                        batch.jobs.remove(index);
                    }
                    None => return Err("That job is no longer queued".to_owned()),
                }
                ui.set_export_batch(batch.items());
                Ok(())
            }
        }
    }

    /// Adds the open sequence, with the Export panel's settings, as a job.
    fn add_to_batch(&self, ui: &PrismStudio) -> Result<(), String> {
        let (project, preset, options, output) = self.prepare_export(ui)?;
        let mut batch = self.export_batch.borrow_mut();
        if batch.claims(&output) {
            return Err(format!(
                "{} is already queued; choose another name or format",
                output.display()
            ));
        }
        let sequence = project
            .active_sequence()
            .filter(|sequence| super::active_sequence::has_output(sequence))
            .ok_or("The sequence has nothing to export")?;
        let (sequence_id, sequence_name) = (sequence.id, sequence.name.clone());
        batch.jobs.push(BatchJob {
            project,
            sequence_id,
            sequence_name,
            preset,
            options,
            output,
            state: BatchState::Waiting,
        });
        ui.set_export_batch(batch.items());
        let waiting = batch
            .jobs
            .iter()
            .filter(|job| job.state == BatchState::Waiting)
            .count();
        ui.set_feedback(format!("Queued · {waiting} waiting").into());
        Ok(())
    }

    /// Starts the queue's waiting jobs, one after another.
    fn start_batch(&self, ui: &PrismStudio) -> Result<(), String> {
        if self.worker.borrow().is_some() {
            return Err("An export is already running".to_owned());
        }
        super::media_runtime_status()?;
        {
            let mut batch = self.export_batch.borrow_mut();
            if !batch
                .jobs
                .iter()
                .any(|job| job.state == BatchState::Waiting)
            {
                return Err("Add exports to the queue first".to_owned());
            }
            batch.running = true;
        }
        self.start_next_batch_job(ui);
        Ok(())
    }

    /// Starts the next waiting job, skipping any that cannot start, or ends
    /// the queue when none is left.
    fn start_next_batch_job(&self, ui: &PrismStudio) {
        loop {
            let job = {
                let mut batch = self.export_batch.borrow_mut();
                let Some(job) = batch
                    .jobs
                    .iter_mut()
                    .find(|job| job.state == BatchState::Waiting)
                else {
                    batch.running = false;
                    ui.set_export_batch(batch.items());
                    ui.set_feedback(batch.summary().into());
                    return;
                };
                if job.output.exists() {
                    job.state = BatchState::Failed(
                        "the file exists; Prism does not replace media".to_owned(),
                    );
                    continue;
                }
                job.state = BatchState::Running;
                job.clone()
            };
            *self.queued_export.borrow_mut() =
                Some((job.project.clone(), job.preset, job.options.clone()));
            let mut controller = self.controller.borrow_mut();
            controller.queue(job.output.clone());
            let started = super::launcher::launch_sequence_export(
                &mut controller,
                &mut self.worker.borrow_mut(),
                &job.project,
                job.sequence_id,
                job.output.clone(),
                (job.preset, job.options),
            );
            super::apply_export_status(ui, controller.status().as_ref());
            drop(controller);
            let mut batch = self.export_batch.borrow_mut();
            if let Err(error) = started
                && let Some(running) = batch
                    .jobs
                    .iter_mut()
                    .find(|job| job.state == BatchState::Running)
            {
                running.state = BatchState::Failed(error);
                continue;
            }
            ui.set_export_batch(batch.items());
            return;
        }
    }

    /// Records how the running job ended and starts the next, after an
    /// export worker finishes. Does nothing outside a running queue.
    pub(super) fn batch_job_finished(&self, ui: &PrismStudio, state: Option<&ExportJobState>) {
        let cancelled = {
            let mut batch = self.export_batch.borrow_mut();
            if !batch.running {
                return;
            }
            let Some(job) = batch
                .jobs
                .iter_mut()
                .find(|job| job.state == BatchState::Running)
            else {
                return;
            };
            job.state = match state {
                Some(ExportJobState::Completed) => BatchState::Done,
                Some(ExportJobState::Failed { message }) => BatchState::Failed(message.clone()),
                _ => BatchState::Cancelled,
            };
            let cancelled = job.state == BatchState::Cancelled;
            if cancelled {
                batch.running = false;
            }
            ui.set_export_batch(batch.items());
            cancelled
        };
        if cancelled {
            ui.set_feedback("Queue stopped; Start Queue runs the jobs left".into());
        } else {
            self.start_next_batch_job(ui);
        }
    }
}
