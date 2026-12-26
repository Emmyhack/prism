//! Loudness matching in the Export panel (`docs/QUESTIONS.md`, "Loudness
//! matching"): the target export normalises the mix to, and a Measure
//! action that reads the sequence's loudness on a worker thread and shows
//! the gain export will apply.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_core::ProjectId;
use prism_export::{ExportCancellation, ExportError, LoudnessReport, LoudnessTarget};
use std::sync::mpsc;

/// Loudness targets in the order the Export panel lists them.
pub(super) const TARGETS: [(&str, Option<LoudnessTarget>); 3] = [
    ("Off", None),
    ("Web −14", Some(LoudnessTarget::WEB)),
    ("Broadcast −23", Some(LoudnessTarget::BROADCAST)),
];

/// The index of the Custom choice, after the presets.
pub(super) const CUSTOM: usize = TARGETS.len();

/// The custom target's starting values: −16 LUFS, the common podcast level.
pub(super) const DEFAULT_CUSTOM: LoudnessTarget = LoudnessTarget {
    lufs: -16.0,
    true_peak_ceiling_dbtp: -1.0,
};

/// The target chosen in the panel; None leaves the mix as mixed.
pub(super) fn chosen_target(ui: &PrismStudio) -> Option<LoudnessTarget> {
    let index = usize::try_from(ui.get_export_loudness_index()).ok()?;
    if index == CUSTOM {
        return Some(ui.export_loudness_custom());
    }
    TARGETS.get(index).and_then(|(_, target)| *target)
}

/// How the Mixer names the chosen target, e.g. "Web −14" or "Custom −16".
pub(super) fn target_label(ui: &PrismStudio) -> Option<(String, LoudnessTarget)> {
    let index = usize::try_from(ui.get_export_loudness_index()).ok()?;
    let target = chosen_target(ui)?;
    let label = TARGETS.get(index).map_or_else(
        || format!("{} {}", crate::i18n::tr("Custom"), signed(target.lufs)),
        |(label, _)| (*label).to_owned(),
    );
    Some((label, target))
}

/// A level with a true minus sign, as the preset labels write it.
pub(super) fn signed(value: f32) -> String {
    let text = format!("{value:.0}");
    text.strip_prefix('-')
        .map_or(text.clone(), |magnitude| format!("−{magnitude}"))
}

/// Reads `export.loudness_custom <lufs> <ceiling>`, keeping both in range.
fn custom_values(arguments: &str) -> Option<LoudnessTarget> {
    let mut values = arguments.split_whitespace().map(str::parse::<f32>);
    let target = LoudnessTarget {
        lufs: values.next()?.ok()?,
        true_peak_ceiling_dbtp: values.next()?.ok()?,
    };
    (values.next().is_none() && target.is_valid()).then_some(target)
}

/// Stores the Export panel's loudness settings in the project view.
pub(super) fn capture_view(ui: &PrismStudio, view: &mut crate::view_preferences::ViewPreferences) {
    let custom = ui.export_loudness_custom();
    view.export_loudness = ui.get_export_loudness_index();
    view.custom_lufs = custom.lufs;
    view.custom_true_peak_dbtp = custom.true_peak_ceiling_dbtp;
    view.loudness_report = ui.export_loudness_report();
    view.loudness_limiter = ui.export_loudness_limiter();
    view.match_targets = ui.sound_match_targets();
}

/// Restores the Export panel's loudness settings from the project view.
pub(super) fn apply_view(ui: &PrismStudio, view: &crate::view_preferences::ViewPreferences) {
    ui.set_export_loudness_index(view.export_loudness);
    ui.set_export_loudness_custom(LoudnessTarget {
        lufs: view.custom_lufs,
        true_peak_ceiling_dbtp: view.custom_true_peak_dbtp,
    });
    ui.set_export_loudness_text("".into());
    ui.set_export_loudness_report(view.loudness_report);
    ui.set_export_loudness_limiter(view.loudness_limiter);
    ui.set_sound_match_targets(view.match_targets);
}

/// What the panel says while a measurement runs.
pub(super) const MEASURING: &str = "Measuring the mix…";

type Measurement = Result<Option<LoudnessReport>, ExportError>;

/// A loudness measurement running on a worker thread.
pub(super) struct LoudnessJob {
    receiver: mpsc::Receiver<Measurement>,
    cancellation: ExportCancellation,
    project: ProjectId,
    revision: u64,
}

#[cfg(test)]
impl LoudnessJob {
    /// A job that has already finished with `result`, for tests.
    pub(super) fn finished(result: Measurement, project: ProjectId, revision: u64) -> Self {
        let (sender, receiver) = mpsc::channel();
        let _ = sender.send(result);
        Self {
            receiver,
            cancellation: ExportCancellation::new(),
            project,
            revision,
        }
    }
}

impl Drop for LoudnessJob {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

/// What the panel says about a finished measurement.
pub(super) fn describe(report: Option<LoudnessReport>, target: LoudnessTarget) -> String {
    let Some(report) = report else {
        return "The sequence has no audio to measure".to_owned();
    };
    if !report.measured_lufs.is_finite() {
        return "The mix is silent; export leaves it as it is".to_owned();
    }
    let change = if report.gain_db.abs() < 0.05 {
        "export leaves it as it is".to_owned()
    } else if report.gain_db > 0.0 {
        format!("export turns it up {:.1} dB", report.gain_db)
    } else {
        format!("export turns it down {:.1} dB", -report.gain_db)
    };
    let held = if report.peak_limited {
        format!(
            ", to {:.1} LUFS: the {:.0} dBTP true-peak ceiling stops it short of {:.0}",
            report.output_lufs(),
            target.true_peak_ceiling_dbtp,
            target.lufs
        )
    } else {
        format!(" to {:.1} LUFS", report.output_lufs())
    };
    let limited = if report.limiting_db >= 0.05 {
        format!(
            "; the limiter turns peaks down by up to {:.1} dB",
            report.limiting_db
        )
    } else {
        String::new()
    };
    format!(
        "Measured {:.1} LUFS, true peak {:.1} dBTP, range {:.1} LU; {change}{held}{limited}",
        report.measured_lufs, report.true_peak_dbtp, report.loudness_range_lu
    )
}

impl NativeExportRuntime {
    /// `export.loudness_<index>` chooses a target; `export.loudness_measure`
    /// starts a measurement, or cancels the one running.
    pub(super) fn loudness_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        if command == "export.loudness_measure" {
            if self.loudness_job.borrow_mut().take().is_some() {
                ui.set_export_loudness_text("Measurement cancelled".into());
                return Ok(());
            }
            return self.start_loudness(ui);
        }
        if command == "export.loudness_limiter" {
            // The plan changes, so any measurement is out of date.
            *self.loudness_job.borrow_mut() = None;
            ui.set_export_loudness_limiter(!ui.export_loudness_limiter());
            ui.set_export_loudness_text("".into());
            return Ok(());
        }
        if let Some(arguments) = command.strip_prefix("export.loudness_custom ") {
            let target = custom_values(arguments)
                .ok_or("A custom target is -40 to -5 LUFS with a ceiling of -12 to 0 dBTP")?;
            *self.loudness_job.borrow_mut() = None;
            ui.set_export_loudness_custom(target);
            ui.set_export_loudness_text("".into());
            return Ok(());
        }
        let index = command
            .strip_prefix("export.loudness_")
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|index| *index <= CUSTOM)
            .ok_or("Unknown loudness target")?;
        *self.loudness_job.borrow_mut() = None;
        ui.set_export_loudness_index(i32::try_from(index).map_err(|error| error.to_string())?);
        ui.set_export_loudness_text("".into());
        Ok(())
    }

    fn start_loudness(&self, ui: &PrismStudio) -> Result<(), String> {
        let target = chosen_target(ui).ok_or("Choose a loudness target first")?;
        let limiter = ui.export_loudness_limiter();
        let (project, sequence) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = *project
                .active_sequence_key()
                .ok_or("Import media to create a sequence first")?;
            (project.clone(), sequence)
        };
        let job_project = project.id;
        let revision = project.revision();
        let cancellation = ExportCancellation::new();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let (ffmpeg, ffprobe) = (media_tool("ffmpeg"), media_tool("ffprobe"));
        std::thread::Builder::new()
            .name("prism-loudness".to_owned())
            .spawn(move || {
                let result = prism_export::measure_sequence_loudness(
                    (&ffmpeg, &ffprobe),
                    &project,
                    sequence,
                    target,
                    limiter,
                    Some(&worker_cancellation),
                );
                let _ = sender.send(result);
            })
            .map_err(|error| error.to_string())?;
        *self.loudness_job.borrow_mut() = Some(LoudnessJob {
            receiver,
            cancellation,
            project: job_project,
            revision,
        });
        ui.set_export_loudness_text(MEASURING.into());
        Ok(())
    }

    /// Shows a finished measurement; called from the poll loop.
    pub(super) fn poll_loudness(&self, ui: &PrismStudio) {
        let result = match self.loudness_job.borrow().as_ref() {
            Some(job) => match job.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(ExportError::AudioDecode("the worker stopped".to_owned()))
                }
            },
            None => return,
        };
        let Some(job) = self.loudness_job.borrow_mut().take() else {
            return;
        };
        let unchanged =
            self.project.borrow().as_ref().is_some_and(|project| {
                project.id == job.project && project.revision() == job.revision
            });
        let message = match (result, chosen_target(ui)) {
            (Err(ExportError::Cancelled), _) => return,
            (Err(error), _) => format!("Could not measure: {error}"),
            (Ok(_), _) if !unchanged => "The sequence changed; measure again".to_owned(),
            (Ok(_), None) => String::new(),
            (Ok(report), Some(target)) => describe(report, target),
        };
        ui.set_export_loudness_text(message.into());
    }
}
