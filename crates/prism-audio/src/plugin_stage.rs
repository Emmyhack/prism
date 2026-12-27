//! CLAP plugins in the mix (`docs/QUESTIONS.md`, "CLAP audio plugins";
//! #585): a clip effect or track insert processed by a plugin in its own
//! `prism-clap-host` process.
//!
//! Playback and export render through this same stage, so a plugin sounds
//! the same in both. It keeps the mix pure as the built-in effects do: each
//! chain the mix starts (at every segment, after its pre-roll) resets the
//! plugin and sets every parameter, so a sample depends on its timeline
//! position alone, not on how the range was split into blocks.
//!
//! Open plugins are kept in a pool between chains, since starting a host
//! process is slow. A plugin that cannot be opened (its file is missing,
//! it is not a plugin, the host program is missing) or that crashes or
//! hangs is bypassed: its stage passes the sound through unchanged, and
//! [`plugin_failures`] says which and why. It is not tried again until
//! [`retry_plugins`].

use super::mix::MIX_SAMPLE_RATE;
use prism_clap::{PluginHost, PluginInstance};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError, RwLock};

/// The most frames one call to a plugin carries.
const MAX_BLOCK: u32 = 4096;

/// A CLAP plugin as an effect: which plugin, and its parameter values by
/// the plugin's parameter ids. Parameters not listed are at the plugin's
/// defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginEffect {
    /// The `.clap` file or bundle.
    pub path: PathBuf,
    /// The plugin's id within it.
    pub plugin_id: String,
    /// Parameter values, by id.
    pub params: Vec<(u32, f64)>,
}

/// Which plugin: its file and id.
type Key = (PathBuf, String);

/// An open plugin waiting for a chain, and the values its parameters have.
type Pooled = (PluginInstance, Vec<(u32, f64)>);

fn host() -> &'static RwLock<Option<PluginHost>> {
    static HOST: OnceLock<RwLock<Option<PluginHost>>> = OnceLock::new();
    HOST.get_or_init(|| RwLock::new(PluginHost::locate()))
}

fn pool() -> &'static Mutex<HashMap<Key, Vec<Pooled>>> {
    static POOL: OnceLock<Mutex<HashMap<Key, Vec<Pooled>>>> = OnceLock::new();
    POOL.get_or_init(Mutex::default)
}

fn failures() -> &'static Mutex<BTreeMap<Key, String>> {
    static FAILURES: OnceLock<Mutex<BTreeMap<Key, String>>> = OnceLock::new();
    FAILURES.get_or_init(Mutex::default)
}

/// Uses `host` to run plugins from now on (by default, the
/// `prism-clap-host` beside the running program, or `PRISM_CLAP_HOST`);
/// `None` bypasses every plugin.
pub fn set_plugin_host(host_program: Option<PluginHost>) {
    *host().write().unwrap_or_else(PoisonError::into_inner) = host_program;
    retry_plugins();
}

/// Plugins bypassed because they failed: each plugin file, id and why.
#[must_use]
pub fn plugin_failures() -> Vec<(PathBuf, String, String)> {
    failures()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|((path, id), why)| (path.clone(), id.clone(), why.clone()))
        .collect()
}

/// Forgets which plugins failed, so the next chains try them again.
pub fn retry_plugins() {
    failures()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

fn record_failure(key: &Key, why: String) {
    failures()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key.clone(), why);
}

fn has_failed(key: &Key) -> bool {
    failures()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains_key(key)
}

/// A pooled instance of `key`, or a newly opened one.
fn instance(key: &Key) -> Option<Pooled> {
    if let Some(pooled) = pool()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_mut(key)
        .and_then(Vec::pop)
    {
        return Some(pooled);
    }
    let Some(host) = host()
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    else {
        record_failure(key, "the plugin host program is missing".to_owned());
        return None;
    };
    match host.open(&key.0, &key.1, f64::from(MIX_SAMPLE_RATE), 2, MAX_BLOCK) {
        Ok(instance) => Some((instance, Vec::new())),
        Err(error) => {
            record_failure(key, error.to_string());
            None
        }
    }
}

/// A plugin's running state in a chain.
#[derive(Debug)]
pub(super) struct PluginStage {
    key: Key,
    open: Option<Pooled>,
    planar: [Vec<f32>; 2],
}

impl PluginStage {
    /// The plugin `effect` names, reset and set to its values; bypassed
    /// when it fails.
    pub(super) fn new(effect: &PluginEffect) -> Self {
        let key = (effect.path.clone(), effect.plugin_id.clone());
        let open = if has_failed(&key) {
            None
        } else {
            instance(&key).and_then(|(mut plugin, mut applied)| {
                match prepare(&mut plugin, &mut applied, &effect.params) {
                    Ok(()) => Some((plugin, applied)),
                    Err(why) => {
                        record_failure(&key, why);
                        None
                    }
                }
            })
        };
        Self {
            key,
            open,
            planar: [Vec::new(), Vec::new()],
        }
    }

    /// Processes interleaved stereo `samples` in place, or leaves them as
    /// they are when the plugin is bypassed or fails now.
    pub(super) fn process(&mut self, samples: &mut [f32]) {
        let Some((plugin, _)) = &mut self.open else {
            return;
        };
        for (channel, planar) in self.planar.iter_mut().enumerate() {
            planar.clear();
            planar.extend(samples.iter().skip(channel).step_by(2));
        }
        if plugin.process_or_bypass(&mut self.planar) {
            for (frame, samples) in samples.chunks_exact_mut(2).enumerate() {
                samples[0] = self.planar[0][frame];
                samples[1] = self.planar[1][frame];
            }
        } else {
            let why = plugin
                .failure()
                .map_or_else(|| "it failed".to_owned(), ToString::to_string);
            record_failure(&self.key, why);
            self.open = None;
        }
    }
}

impl Drop for PluginStage {
    fn drop(&mut self) {
        if let Some(pooled) = self.open.take()
            && pooled.0.failure().is_none()
        {
            pool()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(self.key.clone())
                .or_default()
                .push(pooled);
        }
    }
}

/// Resets `plugin` and sets every parameter to `params` (or its default),
/// skipping those `applied` already holds.
fn prepare(
    plugin: &mut PluginInstance,
    applied: &mut Vec<(u32, f64)>,
    params: &[(u32, f64)],
) -> Result<(), String> {
    plugin.reset().map_err(|error| error.to_string())?;
    let wanted: Vec<(u32, f64)> = plugin
        .params()
        .iter()
        .map(|param| {
            let value = params
                .iter()
                .find(|(id, _)| *id == param.id)
                .map_or(param.default, |(_, value)| *value);
            (param.id, value)
        })
        .collect();
    for &(id, value) in &wanted {
        let known = applied
            .iter()
            .any(|&(was, old)| was == id && old.to_bits() == value.to_bits());
        if !known {
            plugin
                .set_param(id, value)
                .map_err(|error| error.to_string())?;
        }
    }
    *applied = wanted;
    Ok(())
}

#[cfg(test)]
#[path = "plugin_stage_tests.rs"]
mod tests;
