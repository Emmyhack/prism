//! Loudness matching in the Export panel. Runs inside the offscreen
//! workspace test. The measurement itself is tested in `prism-export`
//! (`tests/loudness.rs`); this checks what Studio does with its result.

use super::loudness_ui::{DEFAULT_CUSTOM, LoudnessJob, chosen_target, describe, target_label};
use super::{NativeExportRuntime, PrismStudio};
use prism_export::{ExportError, LoudnessReport, LoudnessTarget};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const QUIET: LoudnessReport = LoudnessReport {
    measured_lufs: -24.0,
    true_peak_dbtp: -12.0,
    gain_db: 10.0,
    peak_limited: false,
    loudness_range_lu: 4.0,
    limiting_db: 0.0,
    limiter_loss_lu: 0.0,
};

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let (project, revision) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        (project.id, project.revision())
    };

    // Off: nothing to measure, and export leaves the mix alone.
    ui.invoke_command_invoked("export.loudness_0".into());
    assert_eq!(chosen_target(ui), None);
    assert!(
        runtime
            .loudness_command("export.loudness_measure", ui)
            .is_err()
    );
    assert!(runtime.loudness_command("export.loudness_9", ui).is_err());
    assert!(runtime.loudness_command("export.loudness_4", ui).is_err());

    ui.invoke_command_invoked("export.loudness_1".into());
    assert_eq!(chosen_target(ui), Some(LoudnessTarget::WEB));
    let finish = |result| {
        *runtime.loudness_job.borrow_mut() = Some(LoudnessJob::finished(result, project, revision));
        runtime.poll_loudness(ui);
        assert!(runtime.loudness_job.borrow().is_none());
    };
    finish(Ok(Some(QUIET)));
    assert_eq!(
        ui.get_export_loudness_text().as_str(),
        "Measured -24.0 LUFS, true peak -12.0 dBTP, range 4.0 LU; export turns it up 10.0 dB to -14.0 LUFS"
    );

    // Choosing another target forgets the old measurement.
    ui.invoke_command_invoked("export.loudness_2".into());
    assert_eq!(chosen_target(ui), Some(LoudnessTarget::BROADCAST));
    assert!(ui.get_export_loudness_text().is_empty());

    finish(Ok(None));
    assert_eq!(
        ui.get_export_loudness_text().as_str(),
        "The sequence has no audio to measure"
    );
    finish(Err(ExportError::AudioDecode("bad file".to_owned())));
    assert!(
        ui.get_export_loudness_text()
            .starts_with("Could not measure:")
    );
    *runtime.loudness_job.borrow_mut() = Some(LoudnessJob::finished(
        Ok(Some(QUIET)),
        project,
        revision + 1,
    ));
    runtime.poll_loudness(ui);
    assert_eq!(
        ui.get_export_loudness_text().as_str(),
        "The sequence changed; measure again"
    );

    // Custom: the panel's own level and ceiling.
    ui.invoke_command_invoked("export.loudness_3".into());
    assert_eq!(chosen_target(ui), Some(DEFAULT_CUSTOM));
    assert_eq!(
        target_label(ui).map(|(label, _)| label).as_deref(),
        Some("Custom −16")
    );
    finish(Ok(Some(QUIET)));
    runtime.loudness_command("export.loudness_custom -18.5 -2", ui)?;
    let custom = LoudnessTarget {
        lufs: -18.5,
        true_peak_ceiling_dbtp: -2.0,
    };
    assert_eq!(chosen_target(ui), Some(custom));
    assert!(
        ui.get_export_loudness_text().is_empty(),
        "a new level forgets the old measurement"
    );
    for bad in ["-2 -1", "-16 1", "-16", "-16 -1 0", "loud -1", "NaN -1"] {
        assert!(
            runtime
                .loudness_command(&format!("export.loudness_custom {bad}"), ui)
                .is_err(),
            "{bad}"
        );
    }
    assert_eq!(chosen_target(ui), Some(custom));
    // The custom values stay while another target is chosen.
    ui.invoke_command_invoked("export.loudness_1".into());
    assert_eq!(
        target_label(ui).map(|(label, _)| label).as_deref(),
        Some("Web −14")
    );
    ui.invoke_command_invoked("export.loudness_3".into());
    assert_eq!(chosen_target(ui), Some(custom));
    // The limiter toggles and, like a new level, forgets the measurement.
    finish(Ok(Some(QUIET)));
    assert!(!ui.export_loudness_limiter());
    ui.invoke_command_invoked("export.loudness_limiter".into());
    assert!(ui.export_loudness_limiter());
    assert!(ui.get_export_loudness_text().is_empty());
    ui.invoke_command_invoked("export.loudness_limiter".into());
    assert!(!ui.export_loudness_limiter());
    ui.set_export_loudness_custom(DEFAULT_CUSTOM);
    ui.invoke_command_invoked("export.loudness_0".into());
    assert!(target_label(ui).is_none());

    reset_clears_the_readings(ui);
    Ok(())
}

/// The Mixer's Reset clears the loudness readings, playing or not.
fn reset_clears_the_readings(ui: &PrismStudio) {
    ui.set_master_loudness([-14.0, -15.0, -16.0]);
    ui.set_master_loudness_range(6.0);
    ui.set_master_true_peak(-0.4);
    // Earlier playback in this test filled some history already.
    ui.clear_master_loudness_history();
    ui.record_master_loudness(0, -20.0);
    ui.record_master_loudness(48_000, -20.0);
    assert_eq!(ui.master_loudness_history().len(), 10);
    ui.invoke_command_invoked("audio.reset_loudness".into());
    assert!(ui.master_loudness().iter().all(|lufs| lufs.is_infinite()));
    assert!(ui.master_loudness_range().abs() < f32::EPSILON);
    assert!(ui.master_true_peak().is_infinite());
    assert!(
        ui.master_loudness_history().is_empty(),
        "Reset clears the graph"
    );
}

#[test]
fn the_panel_explains_the_gain() {
    let limited = LoudnessReport {
        measured_lufs: -30.0,
        true_peak_dbtp: -6.0,
        gain_db: 5.0,
        peak_limited: true,
        loudness_range_lu: 7.5,
        limiting_db: 0.0,
        limiter_loss_lu: 0.0,
    };
    assert_eq!(
        describe(Some(limited), LoudnessTarget::WEB),
        "Measured -30.0 LUFS, true peak -6.0 dBTP, range 7.5 LU; export turns it up 5.0 dB, to -25.0 LUFS: \
         the -1 dBTP true-peak ceiling stops it short of -14"
    );
    let loud = LoudnessReport {
        measured_lufs: -10.0,
        true_peak_dbtp: -0.5,
        gain_db: -13.0,
        peak_limited: false,
        loudness_range_lu: 0.0,
        limiting_db: 0.0,
        limiter_loss_lu: 0.0,
    };
    assert!(describe(Some(loud), LoudnessTarget::BROADCAST).contains("turns it down 13.0 dB"));
    // With the limiter the full gain goes ahead and the peaks are limited.
    let with_limiter = LoudnessReport {
        gain_db: 16.0,
        peak_limited: false,
        limiting_db: 11.0,
        ..limited
    };
    assert_eq!(
        describe(Some(with_limiter), LoudnessTarget::WEB),
        "Measured -30.0 LUFS, true peak -6.0 dBTP, range 7.5 LU; export turns it up 16.0 dB to -14.0 LUFS; \
         the limiter turns peaks down by up to 11.0 dB"
    );
    let silent = LoudnessReport {
        measured_lufs: f64::NEG_INFINITY,
        true_peak_dbtp: f32::NEG_INFINITY,
        gain_db: 0.0,
        peak_limited: false,
        loudness_range_lu: 0.0,
        limiting_db: 0.0,
        limiter_loss_lu: 0.0,
    };
    assert_eq!(
        describe(Some(silent), LoudnessTarget::WEB),
        "The mix is silent; export leaves it as it is"
    );
}
