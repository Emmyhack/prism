//! The plugin host with the repository's test plugin
//! (`examples/test_plugin.rs`): describing, processing, crashing, hanging
//! and missing plugins.

use prism_clap::scan::find_plugins;
use prism_clap::{ClapError, PluginHost};
use std::path::{Path, PathBuf};
use std::time::Duration;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PLUGIN: &str = "dev.prism.test-gain";
const GAIN: u32 = 0;
const CRASH: u32 = 1;
const HANG: u32 = 2;
const SMOOTHING: u32 = 3;

fn host() -> PluginHost {
    PluginHost::new(env!("CARGO_BIN_EXE_prism-clap-host"))
}

/// The test plugin's library, built as an example of this package (built
/// here when a narrower `cargo test` did not).
fn plugin_library() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let examples = Path::new(env!("CARGO_BIN_EXE_prism-clap-host"))
        .parent()
        .ok_or("the host is in a folder")?
        .join("examples");
    let library = examples.join(format!(
        "{}prism_clap_test_plugin{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    if !library.is_file() {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let status = std::process::Command::new(cargo)
            .args([
                "build",
                "-p",
                "prism-clap",
                "--example",
                "prism_clap_test_plugin",
            ])
            .status()?;
        assert!(status.success(), "the test plugin builds");
    }
    Ok(library)
}

/// The test plugin installed as `<folder>/Test Gain.clap`.
fn installed(name: &str) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let folder = std::env::temp_dir().join(format!("prism-clap-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let plugin = folder.join("Test Gain.clap");
    std::fs::copy(plugin_library()?, &plugin)?;
    Ok((folder, plugin))
}

/// Two channels of a quiet ramp, different on each side.
fn stereo(frames: usize) -> Vec<Vec<f32>> {
    (0..2_u16)
        .map(|channel| {
            (0..frames)
                .map(|frame| {
                    let frame = f32::from(u16::try_from(frame % 1000).unwrap_or(0));
                    (frame / 1000.0 - 0.5) * if channel == 0 { 1.0 } else { -0.5 }
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_plugin_file_is_found_and_described() -> TestResult {
    let (folder, plugin) = installed("describe")?;
    assert_eq!(
        find_plugins(std::slice::from_ref(&folder)),
        vec![plugin.clone()]
    );
    let plugins = host().describe(&plugin)?;
    assert_eq!(plugins.len(), 1);
    let gain = &plugins[0];
    assert_eq!(
        (
            gain.id.as_str(),
            gain.name.as_str(),
            gain.vendor.as_str(),
            gain.version.as_str()
        ),
        (PLUGIN, "Prism Test Gain", "Prism", "1.0.0")
    );
    assert!(gain.is_audio_effect());
    assert_eq!(
        gain.params
            .iter()
            .map(|param| (
                param.id,
                param.name.as_str(),
                param.min,
                param.max,
                param.default,
                param.stepped
            ))
            .collect::<Vec<_>>(),
        vec![
            (GAIN, "Gain", -60.0, 24.0, 0.0, false),
            (CRASH, "Crash", 0.0, 1.0, 0.0, true),
            (HANG, "Hang", 0.0, 1.0, 0.0, true),
            (SMOOTHING, "Smoothing", 0.0, 1.0, 0.0, false),
        ]
    );
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
fn a_plugin_processes_audio_exactly_in_blocks() -> TestResult {
    let (folder, plugin) = installed("process")?;
    let mut gain = host().open(&plugin, PLUGIN, 48_000.0, 2, 512)?;
    assert_eq!(gain.params().len(), 4);
    // At its default the gain changes nothing.
    let original = stereo(1500);
    let mut audio = original.clone();
    gain.process(&mut audio)?;
    assert_eq!(audio, original);
    // −6 dB, over blocks of 512, 512 and 476 frames.
    gain.set_param(GAIN, -6.0)?;
    let mut audio = original.clone();
    gain.process(&mut audio)?;
    #[allow(clippy::cast_possible_truncation)]
    let factor = 10_f64.powf(-6.0 / 20.0) as f32;
    let expected: Vec<Vec<f32>> = original
        .iter()
        .map(|channel| channel.iter().map(|sample| sample * factor).collect())
        .collect();
    assert_eq!(audio, expected, "bit for bit");
    // The same audio again gives the same result.
    let mut again = original.clone();
    assert!(gain.process_or_bypass(&mut again));
    assert_eq!(again, expected);
    // Audio of the wrong shape is refused without harming the plugin.
    assert!(matches!(
        gain.process(&mut original[..1].to_vec()),
        Err(ClapError::Audio(_))
    ));
    assert!(gain.failure().is_none());
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
fn a_crashing_plugin_is_bypassed() -> TestResult {
    let (folder, plugin) = installed("crash")?;
    let mut gain = host().open(&plugin, PLUGIN, 48_000.0, 2, 256)?;
    gain.set_param(GAIN, 12.0)?;
    gain.set_param(CRASH, 1.0)?;
    let original = stereo(1000);
    let mut audio = original.clone();
    assert!(!gain.process_or_bypass(&mut audio), "the plugin crashed");
    assert_eq!(audio, original, "the audio passes through untouched");
    assert!(
        matches!(gain.failure(), Some(ClapError::Crashed(_))),
        "{:?}",
        gain.failure()
    );
    // From then on it stays bypassed, at once.
    let started = std::time::Instant::now();
    assert!(!gain.process_or_bypass(&mut audio));
    assert!(started.elapsed() < Duration::from_millis(100));
    assert!(gain.set_param(GAIN, 0.0).is_err());
    assert_eq!(audio, original);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
fn a_hanging_plugin_is_stopped_and_bypassed() -> TestResult {
    let (folder, plugin) = installed("hang")?;
    let mut gain = host()
        .with_timeout(Duration::from_secs(2))
        .open(&plugin, PLUGIN, 48_000.0, 2, 256)?;
    gain.set_param(HANG, 1.0)?;
    let original = stereo(100);
    let mut audio = original.clone();
    let started = std::time::Instant::now();
    assert!(!gain.process_or_bypass(&mut audio));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(gain.failure(), Some(&ClapError::Hung));
    assert_eq!(audio, original);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
fn missing_and_broken_plugins_are_reported() -> TestResult {
    let (folder, plugin) = installed("missing")?;
    let host = host();
    // A plugin id the file does not offer.
    let error = host.open(&plugin, "com.example.absent", 48_000.0, 2, 256);
    assert!(
        matches!(&error, Err(ClapError::Plugin(message)) if message.contains("no plugin com.example.absent")),
        "{error:?}"
    );
    // A layout it does not take.
    let error = host.open(&plugin, PLUGIN, 48_000.0, 6, 256);
    assert!(
        matches!(&error, Err(ClapError::Plugin(message)) if message.contains("takes 2 channels")),
        "{error:?}"
    );
    // A file that has gone, and one that is not a plugin.
    let gone = folder.join("Gone.clap");
    assert!(matches!(host.describe(&gone), Err(ClapError::Plugin(_))));
    assert!(matches!(
        host.open(&gone, PLUGIN, 48_000.0, 2, 256),
        Err(ClapError::Plugin(_))
    ));
    let fake = folder.join("Fake.clap");
    std::fs::write(&fake, b"not a library")?;
    assert!(matches!(host.describe(&fake), Err(ClapError::Plugin(_))));
    // A host program that is missing.
    assert!(matches!(
        PluginHost::new(folder.join("no-host")).describe(&plugin),
        Err(ClapError::Start(_))
    ));
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
fn reset_clears_a_plugins_state_but_keeps_its_parameters() -> TestResult {
    let (folder, plugin) = installed("reset")?;
    let mut smooth = host().open(&plugin, PLUGIN, 48_000.0, 2, 300)?;
    smooth.set_param(SMOOTHING, 0.9)?;
    let original = stereo(1000);
    let mut first = original.clone();
    smooth.process(&mut first)?;
    assert_ne!(first, original, "the low-pass changed the sound");
    // Carrying on remembers the last samples, so the same audio differs.
    let mut carried = original.clone();
    smooth.process(&mut carried)?;
    assert_ne!(carried, first);
    // After a reset it starts as it did, still smoothing.
    smooth.reset()?;
    let mut again = original.clone();
    smooth.process(&mut again)?;
    assert_eq!(again, first);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
