//! CLAP plugins in Studio (`docs/QUESTIONS.md`, "CLAP audio plugins"; #585):
//! a scan in the background lists the plugins found in the Effects
//! browser's Audio tab (catalog indexes from [`PLUGIN_CATALOG_OFFSET`]).
//! Applying one gives each target clip a plugin effect with an entry of its
//! own. Effect Controls lists its parameters by the plugin's names and
//! ranges, and the project's own values when the plugin is not found.
//! Opening a project names plugins whose files are missing, and a plugin
//! the mix bypasses is reported once.

use super::active_sequence::ActiveSequence as _;
use super::{EffectCatalogItem, EffectParam, NativeExportRuntime, PrismStudio, selection};
use prism_clap::{PluginHost, PluginInfo};
use prism_commands::{ClipRef, Command};
use prism_core::{AudioPluginId, SequenceId};
use prism_project::{AudioEffect, AudioEffectKind, AudioPlugin, PluginParam, Project};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// Catalog indexes at and above this are plugins (above the audio effects'
/// [`super::audio_effects_ui::AUDIO_CATALOG_OFFSET`], so they count as audio).
pub(super) const PLUGIN_CATALOG_OFFSET: usize = 1000;

/// A plugin the scan found: its file and what describing it said.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ScannedPlugin {
    pub(super) path: PathBuf,
    pub(super) info: PluginInfo,
}

enum Scan {
    Idle,
    Running(Receiver<Vec<ScannedPlugin>>),
    Done,
}

thread_local! {
    /// The plugins found, once a scan has finished; the interface thread's own.
    static PLUGINS: RefCell<Rc<Vec<ScannedPlugin>>> = RefCell::default();
    /// The scan: not started, running, or done.
    static SCAN: RefCell<Scan> = const { RefCell::new(Scan::Idle) };
    /// Bypassed plugins already reported: file and id.
    static REPORTED: RefCell<BTreeSet<(PathBuf, String)>> = RefCell::default();
}

/// Every audio effect plugin in `files`, described by `host`. Files that
/// cannot be described are left out, as are plugins that make sound
/// rather than process it.
pub(super) fn scan(host: &PluginHost, files: &[PathBuf]) -> Vec<ScannedPlugin> {
    let mut found: Vec<ScannedPlugin> = files
        .iter()
        .filter_map(|path| Some((path, host.describe(path).ok()?)))
        .flat_map(|(path, plugins)| {
            plugins
                .into_iter()
                .filter(PluginInfo::is_audio_effect)
                .map(|info| ScannedPlugin {
                    path: path.clone(),
                    info,
                })
        })
        .collect();
    found.sort_by(|a, b| {
        (a.info.name.to_lowercase(), &a.info.id).cmp(&(b.info.name.to_lowercase(), &b.info.id))
    });
    found
}

/// Starts looking for plugins in the standard folders, unless a scan has
/// run or is running. Without a host program nothing is found.
pub(super) fn start_scan() {
    SCAN.with_borrow_mut(|state| {
        if !matches!(state, Scan::Idle) {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("prism-plugin-scan".to_owned())
            .spawn(move || {
                let found = PluginHost::locate().map_or_else(Vec::new, |host| {
                    let files =
                        prism_clap::scan::find_plugins(&prism_clap::scan::standard_folders());
                    scan(&host, &files)
                });
                let _ = sender.send(found);
            });
        *state = if started.is_ok() {
            Scan::Running(receiver)
        } else {
            Scan::Done
        };
    });
}

/// Takes a finished scan's plugins; true when the list changed.
pub(super) fn take_scan() -> bool {
    let found = SCAN.with_borrow_mut(|state| {
        let Scan::Running(receiver) = state else {
            return None;
        };
        let found = match receiver.try_recv() {
            Ok(found) => found,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Vec::new(),
        };
        *state = Scan::Done;
        Some(found)
    });
    found.is_some_and(set_plugins)
}

/// Uses `found` as the plugins on offer; true when the list changed.
pub(super) fn set_plugins(found: Vec<ScannedPlugin>) -> bool {
    PLUGINS.with_borrow_mut(|plugins| {
        let changed = plugins.as_slice() != found.as_slice();
        *plugins = Rc::new(found);
        changed
    })
}

fn plugins() -> Rc<Vec<ScannedPlugin>> {
    PLUGINS.with_borrow(Rc::clone)
}

fn detail(plugin: &ScannedPlugin) -> String {
    if plugin.info.vendor.trim().is_empty() {
        "CLAP plugin".to_owned()
    } else {
        format!("CLAP plugin · {}", plugin.info.vendor)
    }
}

/// The browser's plugins whose name, maker or description matches `query`.
pub(super) fn catalog_items(query: &str) -> Vec<EffectCatalogItem> {
    plugins()
        .iter()
        .enumerate()
        .filter(|(_, plugin)| {
            super::effects_ui::effect_search_matches(
                query,
                "Audio Effects Plugins",
                &plugin.info.name,
                &detail(plugin),
            )
        })
        .map(|(index, plugin)| EffectCatalogItem {
            index: i32::try_from(PLUGIN_CATALOG_OFFSET + index).unwrap_or(-1),
            name: plugin.info.name.clone().into(),
            detail: detail(plugin).into(),
        })
        .collect()
}

/// What the scan said about `plugin`, if it found that plugin.
fn described(plugin: &AudioPlugin) -> Option<PluginInfo> {
    plugins()
        .iter()
        .find(|found| {
            found.info.id == plugin.plugin_id && found.path.as_path() == Path::new(&plugin.path)
        })
        .map(|found| found.info.clone())
}

/// One parameter Effect Controls shows: its id, name, value and range
/// (none when the plugin was not found).
struct Shown {
    id: u32,
    name: String,
    value: f64,
    range: Option<(f64, f64, bool)>,
}

/// The parameters Effect Controls shows for `plugin`, in its own order:
/// every visible one when the scan found it, else the values the project
/// keeps.
fn shown_params(plugin: &AudioPlugin) -> Vec<Shown> {
    let value = |id: u32| {
        plugin
            .params
            .iter()
            .find(|param| param.id == id)
            .map(|param| param.value)
    };
    match described(plugin) {
        Some(info) => info
            .params
            .iter()
            .map(|param| Shown {
                id: param.id,
                name: param.name.clone(),
                value: value(param.id).unwrap_or(param.default),
                range: Some((param.min, param.max, param.stepped)),
            })
            .collect(),
        None => plugin
            .params
            .iter()
            .map(|param| Shown {
                id: param.id,
                name: format!("Parameter {}", param.id),
                value: param.value,
                range: None,
            })
            .collect(),
    }
}

/// The name Effect Controls gives plugin effect entry `id`.
pub(super) fn effect_name(project: &Project, id: AudioPluginId) -> String {
    match project.audio_plugin(id) {
        Some(plugin) if described(plugin).is_some() || Path::new(&plugin.path).exists() => {
            plugin.name.clone()
        }
        Some(plugin) => format!("{} (missing)", plugin.name),
        None => "Plugin".to_owned(),
    }
}

/// Effect Controls rows for plugin effect entry `id`.
pub(super) fn effect_params(project: &Project, id: AudioPluginId) -> Vec<EffectParam> {
    project
        .audio_plugin(id)
        .map(shown_params)
        .unwrap_or_default()
        .into_iter()
        .map(|param| EffectParam {
            label: param.name.into(),
            value: format!("{}", param.value).into(),
        })
        .collect()
}

/// For each of `effects`, a plugin's name and parameter rows, or `None`
/// for a built-in effect.
pub(super) fn plugin_rows(
    project: &Project,
    effects: &[AudioEffect],
) -> Vec<Option<(String, Vec<EffectParam>)>> {
    effects
        .iter()
        .map(|effect| match effect.kind {
            AudioEffectKind::Plugin { plugin } => {
                Some((effect_name(project, plugin), effect_params(project, plugin)))
            }
            _ => None,
        })
        .collect()
}

/// The names of the plugins on offer, in catalog order.
pub(super) fn plugin_names() -> Vec<String> {
    plugins()
        .iter()
        .map(|plugin| plugin.info.name.clone())
        .collect()
}

/// `plugin` with shown parameter `setting` set to `value`, checked against
/// the plugin's range (whole numbers for a stepped one).
pub(super) fn with_param(
    plugin: &AudioPlugin,
    setting: usize,
    value: f64,
) -> Result<AudioPlugin, String> {
    let shown = shown_params(plugin);
    let param = shown
        .get(setting)
        .ok_or("That plugin has no such setting")?;
    if !value.is_finite() {
        return Err(format!("{} must be a number", param.name));
    }
    let value = match param.range {
        Some((min, max, stepped)) => {
            let value = if stepped { value.round() } else { value };
            if !(min..=max).contains(&value) {
                return Err(format!("{} must be from {min} to {max}", param.name));
            }
            value
        }
        None => value,
    };
    let mut changed = plugin.clone();
    match changed.params.iter_mut().find(|set| set.id == param.id) {
        Some(set) => set.value = value,
        None => changed.params.push(PluginParam {
            id: param.id,
            value,
        }),
    }
    Ok(changed)
}

/// The names of `project`'s plugins whose files are missing, each once.
pub(super) fn missing_plugins(project: &Project) -> Vec<String> {
    project
        .audio_plugins()
        .values()
        .filter(|plugin| !Path::new(&plugin.path).exists())
        .map(|plugin| plugin.name.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// What to say about plugins the mix has bypassed since the last report.
pub(super) fn new_failures() -> Option<String> {
    let fresh: Vec<_> = prism_audio::plugin_failures()
        .into_iter()
        .filter(|(path, id, _)| {
            REPORTED.with_borrow_mut(|reported| reported.insert((path.clone(), id.clone())))
        })
        .collect();
    let (path, id, why) = fresh.first()?;
    let name = plugins()
        .iter()
        .find(|found| &found.path == path && &found.info.id == id)
        .map_or_else(|| id.clone(), |found| found.info.name.clone());
    Some(match fresh.len() {
        1 => format!("{name} is bypassed: {why}"),
        count => format!("{name} and {} more plugins are bypassed: {why}", count - 1),
    })
}

/// Forgets which plugins were reported and tries them all again.
pub(super) fn retry() {
    REPORTED.with_borrow_mut(BTreeSet::clear);
    prism_audio::retry_plugins();
}

impl NativeExportRuntime {
    /// Adds scanned plugin `index` to each selected audio clip, or to the
    /// clip it was dropped on, in one step; each gets an entry of its own.
    pub(super) fn apply_plugin(
        &self,
        ui: &PrismStudio,
        index: usize,
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        let found = plugins();
        let plugin = found.get(index).ok_or("That plugin is no longer listed")?;
        let entry = AudioPlugin {
            path: plugin.path.display().to_string(),
            plugin_id: plugin.info.id.clone(),
            name: plugin.info.name.clone(),
            params: Vec::new(),
        };
        let template = AudioPluginId::new();
        self.apply_audio_stack_with(
            ui,
            &plugin.info.name,
            &[AudioEffect::new(AudioEffectKind::Plugin {
                plugin: template,
            })],
            &[(template, entry)],
            drop_target,
        )
    }

    /// Adds scanned plugin `value` (its catalog place) as an insert on
    /// Mixer strip `row`, with an entry of its own, in one step.
    pub(super) fn add_plugin_insert(
        &self,
        ui: &PrismStudio,
        row: i32,
        value: &str,
    ) -> Result<(), String> {
        let found = plugins();
        let plugin = value
            .parse::<usize>()
            .ok()
            .and_then(|index| found.get(index))
            .ok_or("That plugin is no longer listed")?;
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = *project
                .active_sequence_key()
                .ok_or("Open a sequence first")?;
            let tracks = super::mixer::audio_tracks(project);
            let (_, track) = usize::try_from(row)
                .ok()
                .and_then(|row| tracks.get(row))
                .ok_or("Audio track unavailable")?;
            let mut effects = project.track_audio_effects(track.id).to_vec();
            if effects.len() >= prism_project::MAX_TRACK_AUDIO_EFFECTS {
                return Err(format!(
                    "A track holds at most {} inserts; remove one first",
                    prism_project::MAX_TRACK_AUDIO_EFFECTS
                ));
            }
            let id = AudioPluginId::new();
            effects.push(AudioEffect::new(AudioEffectKind::Plugin { plugin: id }));
            vec![
                Command::SetAudioPlugin {
                    id,
                    plugin: Some(AudioPlugin {
                        path: plugin.path.display().to_string(),
                        plugin_id: plugin.info.id.clone(),
                        name: plugin.info.name.clone(),
                        params: Vec::new(),
                    }),
                },
                Command::SetTrackAudioEffects {
                    sequence_id,
                    track_id: track.id,
                    effects,
                },
            ]
        };
        self.commit_commands(ui, commands, "Add Track Insert")
    }

    /// Changes shown parameter `setting` of plugin effect entry `entry`.
    pub(super) fn edit_plugin_param(
        &self,
        ui: &PrismStudio,
        entry: AudioPluginId,
        setting: usize,
        value: f64,
    ) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let plugin = project
                .audio_plugin(entry)
                .ok_or("That effect is no longer on the clip")?;
            Command::SetAudioPlugin {
                id: entry,
                plugin: Some(with_param(plugin, setting, value)?),
            }
        };
        let result = self.commit(ui, command, "Change effect setting");
        self.update_inspector(ui);
        result
    }

    /// Clears plugin effect entry `entry`'s parameters back to the plugin's
    /// defaults, as one command.
    pub(super) fn reset_plugin(entry: AudioPluginId, project: &Project) -> Option<Command> {
        let mut plugin = project.audio_plugin(entry)?.clone();
        plugin.params.clear();
        Some(Command::SetAudioPlugin {
            id: entry,
            plugin: Some(plugin),
        })
    }

    /// Lists plugins once a scan finishes and reports plugins the mix has
    /// bypassed; called from the poll loop.
    pub(super) fn poll_plugins(ui: &PrismStudio) {
        if take_scan() {
            Self::search_effects(ui, ui.get_effect_query().as_str());
        }
        if let Some(report) = new_failures() {
            ui.set_feedback(report.into());
        }
    }

    /// Names plugins a just-opened project uses whose files are missing,
    /// and tries every plugin again.
    pub(super) fn report_missing_plugins(ui: &PrismStudio, project: &Project) {
        retry();
        let missing = missing_plugins(project);
        let Some(first) = missing.first() else {
            return;
        };
        ui.set_feedback(
            match missing.len() {
                1 => format!("Plugin not found, so bypassed: {first}"),
                count => format!(
                    "{count} plugins not found, so bypassed: {}",
                    missing.join(", ")
                ),
            }
            .into(),
        );
    }
}

/// The selected audio clip's plugin effect `index`, if it is one.
pub(super) fn plugin_effect(
    project: &Project,
    clip: ClipRef,
    index: usize,
) -> Option<AudioPluginId> {
    match project.clip_audio_effects(clip.clip_id).get(index)?.kind {
        AudioEffectKind::Plugin { plugin } => Some(plugin),
        _ => None,
    }
}

/// The clips an audio stack applies to: the drop target, else the
/// selection, audio clips only.
pub(super) fn audio_targets(
    project: &Project,
    sequence_id: SequenceId,
    ui: &PrismStudio,
    drop_target: Option<i32>,
) -> Result<Vec<ClipRef>, String> {
    let targets = match drop_target {
        Some(index) => vec![
            selection::clip_at(project, index).ok_or("That clip is no longer on the timeline")?,
        ],
        None => selection::group_or_clip(
            project,
            &ui.get_selected_clips(),
            ui.get_selected_clip_index(),
        )?,
    };
    Ok(targets
        .into_iter()
        .filter(|clip| super::audio_effects_ui::is_audio(project, sequence_id, *clip))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_info() -> PluginInfo {
        PluginInfo {
            id: "dev.prism.test-gain".to_owned(),
            name: "Prism Test Gain".to_owned(),
            vendor: "Prism".to_owned(),
            version: "1".to_owned(),
            features: vec!["audio-effect".to_owned()],
            params: vec![
                prism_clap::ParamInfo {
                    id: 0,
                    name: "Gain".to_owned(),
                    min: -60.0,
                    max: 12.0,
                    default: 0.0,
                    stepped: false,
                },
                prism_clap::ParamInfo {
                    id: 3,
                    name: "Smoothing".to_owned(),
                    min: 0.0,
                    max: 4.0,
                    default: 0.0,
                    stepped: true,
                },
            ],
        }
    }

    fn entry(path: &str) -> AudioPlugin {
        AudioPlugin {
            path: path.to_owned(),
            plugin_id: "dev.prism.test-gain".to_owned(),
            name: "Prism Test Gain".to_owned(),
            params: vec![PluginParam { id: 3, value: 2.0 }],
        }
    }

    #[test]
    fn scanned_plugins_are_searchable_and_their_params_range_checked() {
        set_plugins(vec![ScannedPlugin {
            path: PathBuf::from("/plugins/Gain.clap"),
            info: gain_info(),
        }]);
        let items = catalog_items("gain");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].index, 1000);
        assert_eq!(items[0].detail.as_str(), "CLAP plugin · Prism");
        assert_eq!(catalog_items("prism").len(), 1, "by maker");
        assert!(catalog_items("reverb").is_empty());
        // Found: every parameter, by name, at its value or default.
        let plugin = entry("/plugins/Gain.clap");
        let shown: Vec<_> = shown_params(&plugin)
            .into_iter()
            .map(|param| (param.name, param.value))
            .collect();
        assert_eq!(
            shown,
            [("Gain".to_owned(), 0.0), ("Smoothing".to_owned(), 2.0)]
        );
        let changed = with_param(&plugin, 0, -6.0);
        assert_eq!(
            changed.map(|plugin| plugin.params),
            Ok(vec![
                PluginParam { id: 3, value: 2.0 },
                PluginParam { id: 0, value: -6.0 }
            ])
        );
        assert_eq!(
            with_param(&plugin, 1, 2.6).map(|plugin| plugin.params),
            Ok(vec![PluginParam { id: 3, value: 3.0 }]),
            "stepped parameters take whole numbers"
        );
        assert_eq!(
            with_param(&plugin, 0, 20.0),
            Err("Gain must be from -60 to 12".to_owned())
        );
        assert!(with_param(&plugin, 2, 0.0).is_err());
        // Not found: the project's own values, by id, unchecked but finite.
        let elsewhere = entry("/elsewhere/Gain.clap");
        assert_eq!(shown_params(&elsewhere)[0].name, "Parameter 3");
        assert!(with_param(&elsewhere, 0, 9.0).is_ok());
        assert!(with_param(&elsewhere, 0, f64::NAN).is_err());
        set_plugins(Vec::new());
        assert!(catalog_items("").is_empty());
    }

    #[test]
    fn missing_plugin_files_are_named_once() {
        let mut project = Project::new("Plugins");
        project.set_audio_plugin(AudioPluginId::new(), Some(entry("/nowhere/Gain.clap")));
        project.set_audio_plugin(AudioPluginId::new(), Some(entry("/nowhere/Gain.clap")));
        assert_eq!(missing_plugins(&project), ["Prism Test Gain"]);
    }
}
