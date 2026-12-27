//! CLAP plugins in the mix, with the test plugin `prism-clap` builds: the
//! same samples however a range is split into blocks (as playback and
//! export split it), and bypassed when missing or crashing.

use crate::{ClipEffect, MixClip, MixPlan, MixScratch, MixSource, MixTrack, render_mix};
use crate::{PluginEffect, plugin_failures, set_plugin_host};
use prism_clap::PluginHost;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PLUGIN: &str = "dev.prism.test-gain";
const GAIN: u32 = 0;
const CRASH: u32 = 1;
const SMOOTHING: u32 = 3;

/// The build folder's `debug` (or other profile) folder.
fn profile_folder() -> Option<PathBuf> {
    // Tests run from `<profile>/deps`.
    Some(
        std::env::current_exe()
            .ok()?
            .parent()?
            .parent()?
            .to_path_buf(),
    )
}

/// The host program and the test plugin, built if a narrower test run did
/// not build them, and the host put to use once.
fn test_plugin() -> Result<PathBuf, Box<dyn std::error::Error>> {
    static READY: OnceLock<Option<PathBuf>> = OnceLock::new();
    let library = READY.get_or_init(|| {
        let profile = profile_folder()?;
        let host = profile.join(format!("prism-clap-host{}", std::env::consts::EXE_SUFFIX));
        let library = profile.join("examples").join(format!(
            "{}prism_clap_test_plugin{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        ));
        if !host.is_file() || !library.is_file() {
            let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
            let built = std::process::Command::new(cargo)
                .args([
                    "build",
                    "-p",
                    "prism-clap",
                    "--bins",
                    "--example",
                    "prism_clap_test_plugin",
                ])
                .status()
                .ok()?;
            if !built.success() {
                return None;
            }
        }
        set_plugin_host(Some(PluginHost::new(host)));
        Some(library)
    });
    library
        .clone()
        .ok_or_else(|| "the plugin host and test plugin build".into())
}

/// The test plugin copied to a file of `name`'s own, so a failure in one
/// test does not bypass it in another.
fn plugin_copy(name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let folder = std::env::temp_dir().join(format!("prism-audio-clap-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{name}.clap"));
    std::fs::copy(test_plugin()?, &path)?;
    Ok(path)
}

/// A slow sweep, different on each side, so a low-pass shows.
struct Sweep;

impl MixSource for Sweep {
    fn read(&mut self, _source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        for (index, frame) in out.chunks_exact_mut(2).enumerate() {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)]
            let time = (start_frame + index as i64) as f32 / 48_000.0;
            frame[0] = 0.5 * (std::f32::consts::TAU * 220.0 * time * (1.0 + time)).sin();
            frame[1] = 0.25 * (std::f32::consts::TAU * 3000.0 * time).sin();
        }
        out.len() / 2
    }
}

fn plan(effects: Vec<ClipEffect>, frames: i64) -> MixPlan {
    MixPlan {
        tracks: vec![MixTrack {
            gain: 1.0,
            pan: 0.0,
            stereo_width: 1.0,
            invert_polarity: false,
            limiter_db: None,
            voice: false,
            ducking: None,
            automation: Vec::new(),
            effects: Vec::new(),
            clips: vec![MixClip {
                source: 0,
                timeline_start: 0,
                source_start: 0,
                frames,
                gain: Vec::new(),
                fade_in: 0,
                fade_out: 0,
                crossfade_in: None,
                crossfade_out: None,
                effects,
                effect_automation: Vec::new(),
            }],
        }],
        master_gain: 1.0,
    }
}

fn plugin(path: &Path, params: Vec<(u32, f64)>) -> ClipEffect {
    ClipEffect::Plugin(PluginEffect {
        path: path.to_path_buf(),
        plugin_id: PLUGIN.to_owned(),
        params,
    })
}

/// Renders `frames` from `start` in blocks of `block` frames.
fn render(
    plan: &MixPlan,
    start: i64,
    frames: usize,
    block: usize,
) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let mut scratch = MixScratch::default();
    let mut out = vec![0.0; frames * 2];
    let mut done = 0;
    while done < frames {
        let count = block.min(frames - done);
        let at = start + i64::try_from(done)?;
        render_mix(
            plan,
            &mut Sweep,
            at,
            &mut out[done * 2..(done + count) * 2],
            &mut scratch,
        )?;
        done += count;
    }
    Ok(out)
}

const SECONDS: usize = 5;
const FRAMES: usize = SECONDS * 48_000;

#[test]
fn a_plugin_sounds_the_same_however_the_mix_is_split() -> TestResult {
    let path = plugin_copy("split")?;
    let frames = i64::try_from(FRAMES)?;
    // Stateful: a low-pass whose memory runs across blocks.
    let smoothed = plan(
        vec![plugin(&path, vec![(GAIN, -6.0), (SMOOTHING, 0.8)])],
        frames,
    );
    let export = render(&smoothed, 0, FRAMES, FRAMES)?;
    let plain = render(&plan(Vec::new(), frames), 0, FRAMES, FRAMES)?;
    assert_ne!(export, plain, "the plugin changed the sound");
    // Playback's small blocks, and odd ones, give the same samples.
    assert_eq!(render(&smoothed, 0, FRAMES, 1024)?, export);
    assert_eq!(render(&smoothed, 0, FRAMES, 997)?, export);
    // So does starting part way, as a seek does.
    let from = 3 * 48_000 + 123;
    assert_eq!(
        render(&smoothed, i64::try_from(from)?, FRAMES - from, 2048)?,
        export[from * 2..]
    );
    assert!(
        !plugin_failures().iter().any(|(failed, ..)| failed == &path),
        "{:?}",
        plugin_failures()
    );
    Ok(())
}

#[test]
fn a_plugin_does_what_it_says_in_the_mix() -> TestResult {
    let path = plugin_copy("gain")?;
    let frames = i64::try_from(FRAMES)?;
    let quieter = render(
        &plan(vec![plugin(&path, vec![(GAIN, -6.0)])], frames),
        0,
        FRAMES,
        4096,
    )?;
    let plain = render(&plan(Vec::new(), frames), 0, FRAMES, 4096)?;
    #[allow(clippy::cast_possible_truncation)]
    let factor = 10_f64.powf(-6.0 / 20.0) as f32;
    for (got, dry) in quieter.iter().zip(&plain) {
        assert!(
            (got - dry * factor).abs() <= 1e-6,
            "{got} against {}",
            dry * factor
        );
    }
    // Parameters not saved are at their defaults: 0 dB changes nothing.
    let unity = render(
        &plan(vec![plugin(&path, Vec::new())], frames),
        0,
        FRAMES,
        4096,
    )?;
    assert_eq!(unity, plain);
    Ok(())
}

#[test]
fn missing_and_crashing_plugins_are_bypassed_and_reported() -> TestResult {
    test_plugin()?;
    let frames = i64::try_from(FRAMES)?;
    let plain = render(&plan(Vec::new(), frames), 0, FRAMES, 4096)?;
    let missing =
        std::env::temp_dir().join(format!("prism-audio-missing-{}.clap", std::process::id()));
    let crashing = plugin_copy("crash")?;
    for path in [&missing, &crashing] {
        let effect = plugin(path, vec![(GAIN, 12.0), (CRASH, 1.0)]);
        assert_eq!(
            render(&plan(vec![effect], frames), 0, FRAMES, 4096)?,
            plain,
            "{} passes the sound through",
            path.display()
        );
        let failures = plugin_failures();
        let failure = failures
            .iter()
            .find(|(failed, id, _)| failed == path && id == PLUGIN)
            .ok_or("the failure is reported")?;
        let expected = if path == &missing {
            "could not load"
        } else {
            "crashed"
        };
        assert!(failure.2.contains(expected), "{failure:?}");
    }
    Ok(())
}
