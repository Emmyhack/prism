//! Real-time device runs: the simulated device in the normal suite, and the
//! system device on demand.

use prism_audio::MixPlan;
use prism_audio_output::{
    CpalOutput, PlaybackPlan, PlaybackSession, SessionConfig, SimulatedDevice,
};
use prism_playback::{AudioChunkDecoder, AudioChunkRequest};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Never asked for anything: the plans here are silent.
struct NoDecoder;

impl AudioChunkDecoder for NoDecoder {
    fn decode(&mut self, _: &AudioChunkRequest, _: &AtomicBool) -> Result<Vec<f32>, String> {
        Err("no sources".to_owned())
    }
}

fn silent() -> PlaybackPlan {
    PlaybackPlan {
        track_keys: Vec::new(),
        plan: MixPlan {
            tracks: Vec::new(),
            master_gain: 1.0,
        },
        sources: Vec::new(),
    }
}

/// Clock frames advanced over `elapsed`, minus what wall time predicts.
#[allow(clippy::cast_precision_loss)]
fn drift_ms(frames: i64, elapsed: Duration) -> f64 {
    frames as f64 / 48.0 - elapsed.as_secs_f64() * 1_000.0
}

#[test]
fn simulated_device_clock_tracks_wall_time() {
    let (session, consumer) =
        PlaybackSession::start(0, silent(), NoDecoder, SessionConfig::default());
    let clock = session.clock();
    let device = {
        let clock = clock.clone();
        SimulatedDevice::start(consumer, 480, 960, move || clock.now_nanos())
    };
    session.play();
    std::thread::sleep(Duration::from_millis(100));
    let (start_frame, started) = (clock.position_frames(), Instant::now());
    std::thread::sleep(Duration::from_secs(1));
    let (end_frame, elapsed) = (clock.position_frames(), started.elapsed());
    drop(device);
    let drift = drift_ms(end_frame - start_frame, elapsed);
    assert!(
        drift.abs() < 15.0,
        "simulated clock drifted {drift:.2} ms over 1 s"
    );
    assert_eq!(clock.underrun_frames(), 0);
}

#[test]
#[ignore = "plays silence on the system audio device; needs PRISM_AUDIO_DEVICE_TEST=1 (PRISM_AUDIO_DRIFT_SECONDS, default 10)"]
fn system_device_reports_latency_and_drift() -> TestResult {
    // Headless runners have no audio device; this gate is opt-in.
    if std::env::var_os("PRISM_AUDIO_DEVICE_TEST").is_none_or(|value| value != "1") {
        eprintln!("system-audio skipped: set PRISM_AUDIO_DEVICE_TEST=1 to run on a real device");
        return Ok(());
    }
    let seconds: u64 = std::env::var("PRISM_AUDIO_DRIFT_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(10);
    let (session, consumer) =
        PlaybackSession::start(0, silent(), NoDecoder, SessionConfig::default());
    let clock = session.clock();
    let output = CpalOutput::start(consumer, clock.clone())?;
    session.play();
    std::thread::sleep(Duration::from_millis(500));
    let (start_frame, started) = (clock.position_frames(), Instant::now());
    let underruns_before = clock.underrun_frames();
    let mut worst = 0.0_f64;
    while started.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(250));
        let drift = drift_ms(clock.position_frames() - start_frame, started.elapsed());
        worst = worst.max(drift.abs());
    }
    let elapsed = started.elapsed();
    let drift = drift_ms(clock.position_frames() - start_frame, elapsed);
    let sample = clock.sample();
    #[allow(clippy::cast_precision_loss)]
    let latency_ms = sample.latency_frames as f64 / 48.0;
    eprintln!(
        "system-audio device=\"{}\" channels={} seconds={:.1} latency_ms={latency_ms:.2} \
         callback_frames={} drift_ms={drift:.3} worst_drift_ms={worst:.3} underrun_frames={} \
         backend_errors={} callbacks={}",
        output.device_name(),
        output.channels(),
        elapsed.as_secs_f64(),
        sample.block_frames,
        clock.underrun_frames() - underruns_before,
        output.errors(),
        clock.callbacks(),
    );
    drop(output);
    assert_eq!(
        clock.underrun_frames(),
        underruns_before,
        "steady-state underruns"
    );
    assert!(
        worst < 25.0,
        "audio clock drifted up to {worst:.3} ms from monotonic time"
    );
    Ok(())
}
