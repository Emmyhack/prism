//! CLAP plugin effects (#585): each effect has its own plugin entry, which
//! split, duplicate, sequence copies and the clipboard copy; entries no
//! effect uses are dropped and effects without one are refused.

use crate::linked_edit::LinkedClipId;
use crate::{ClipRef, Command, CommandEngine, PasteMode, copy_clips};
use prism_core::{AudioPluginId, ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AudioEffect, AudioEffectKind, AudioPlugin, PluginParam, Project, TrackKind};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn gain(decibels: f64) -> AudioPlugin {
    AudioPlugin {
        path: "/Library/Audio/Plug-Ins/CLAP/Gain.clap".to_owned(),
        plugin_id: "dev.prism.test-gain".to_owned(),
        name: "Prism Test Gain".to_owned(),
        params: vec![PluginParam {
            id: 0,
            value: decibels,
        }],
    }
}

fn effect(plugin: AudioPluginId) -> AudioEffect {
    AudioEffect::new(AudioEffectKind::Plugin { plugin })
}

/// The entry each of `clip`'s effects names, in stack order.
fn entries(project: &Project, clip: ClipId) -> Vec<AudioPluginId> {
    project
        .clip_audio_effects(clip)
        .iter()
        .filter_map(|effect| match effect.kind {
            AudioEffectKind::Plugin { plugin } => Some(plugin),
            _ => None,
        })
        .collect()
}

/// A 4 s clip on an audio track with a gain plugin at -6 dB.
fn setup() -> TestResult<(Project, SequenceId, TrackId, ClipId, AudioPluginId)> {
    let mut project = Project::new("Plugins");
    let (media_id, sequence_id, track_id, clip_id, plugin) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
        AudioPluginId::new(),
    );
    CommandEngine::execute_transaction(
        &mut project,
        "Setup",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "/media/voice.wav".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Audio,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: clip_id,
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(4),
            },
            Command::SetAudioPlugin {
                id: plugin,
                plugin: Some(gain(-6.0)),
            },
            Command::SetClipAudioEffects {
                sequence_id,
                track_id,
                clip_id,
                effects: vec![effect(plugin)],
            },
        ],
    )?;
    Ok((project, sequence_id, track_id, clip_id, plugin))
}

#[test]
fn effects_need_an_entry_of_their_own_and_unused_entries_go() -> TestResult {
    let (mut project, sequence_id, track_id, clip_id, plugin) = setup()?;
    assert_eq!(project.audio_plugin(plugin), Some(&gain(-6.0)));
    // Changing the settings is one command.
    CommandEngine::execute(
        &mut project,
        Command::SetAudioPlugin {
            id: plugin,
            plugin: Some(gain(-3.0)),
        },
    )?;
    assert_eq!(project.audio_plugin(plugin), Some(&gain(-3.0)));
    // An effect naming no entry, two effects sharing one, a bad entry and
    // removing an entry still in use are refused.
    let set = |effects| Command::SetClipAudioEffects {
        sequence_id,
        track_id,
        clip_id,
        effects,
    };
    let dangling = set(vec![effect(AudioPluginId::new())]);
    assert!(CommandEngine::execute(&mut project, dangling).is_err());
    let shared = set(vec![effect(plugin), effect(plugin)]);
    assert!(CommandEngine::execute(&mut project, shared).is_err());
    let mut bad = gain(0.0);
    bad.params[0].value = f64::INFINITY;
    let bad = Command::SetAudioPlugin {
        id: plugin,
        plugin: Some(bad),
    };
    assert!(CommandEngine::execute(&mut project, bad).is_err());
    let removed = Command::SetAudioPlugin {
        id: plugin,
        plugin: None,
    };
    assert!(CommandEngine::execute(&mut project, removed).is_err());
    assert_eq!(project.audio_plugin(plugin), Some(&gain(-3.0)));
    // Removing the effect drops its entry; undo brings both back.
    let cleared = CommandEngine::execute_transaction(&mut project, "Clear", vec![set(Vec::new())])?;
    assert!(project.audio_plugins().is_empty());
    cleared.undo.apply(&mut project)?;
    assert_eq!(entries(&project, clip_id), vec![plugin]);
    assert_eq!(project.audio_plugin(plugin), Some(&gain(-3.0)));
    // An entry nothing uses does not stay.
    let orphan = Command::SetAudioPlugin {
        id: AudioPluginId::new(),
        plugin: Some(gain(0.0)),
    };
    CommandEngine::execute(&mut project, orphan)?;
    assert_eq!(project.audio_plugins().len(), 1);
    Ok(())
}

#[test]
fn copies_get_entries_of_their_own() -> TestResult {
    let (mut project, sequence_id, track_id, clip_id, plugin) = setup()?;
    let right = ClipId::new();
    CommandEngine::execute(
        &mut project,
        Command::SplitClip {
            sequence_id,
            track_id,
            clip_id,
            right_clip_id: right,
            timeline_position: RationalTime::from_integer(2),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    let copy = ClipId::new();
    CommandEngine::execute(
        &mut project,
        Command::DuplicateClip {
            sequence_id,
            track_id,
            clip_id,
            new_clip_id: copy,
            timeline_start: RationalTime::from_integer(10),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    let used: Vec<_> = [clip_id, right, copy]
        .iter()
        .flat_map(|clip| entries(&project, *clip))
        .collect();
    assert_eq!(used[0], plugin);
    assert_eq!(used.len(), 3);
    assert!(used[1] != used[0] && used[2] != used[0] && used[1] != used[2]);
    for id in &used {
        assert_eq!(project.audio_plugin(*id), Some(&gain(-6.0)));
    }
    // Changing one copy leaves the others alone.
    CommandEngine::execute(
        &mut project,
        Command::SetAudioPlugin {
            id: used[1],
            plugin: Some(gain(4.0)),
        },
    )?;
    assert_eq!(project.audio_plugin(plugin), Some(&gain(-6.0)));
    assert_eq!(project.audio_plugin(used[2]), Some(&gain(-6.0)));
    Ok(())
}

#[test]
fn the_clipboard_carries_entries_even_once_the_original_is_gone() -> TestResult {
    let (mut project, sequence_id, track_id, clip_id, plugin) = setup()?;
    let payload = copy_clips(&project, sequence_id, &[ClipRef { track_id, clip_id }])?;
    assert_eq!(payload.audio_plugins.get(&plugin), Some(&gain(-6.0)));
    CommandEngine::execute(
        &mut project,
        Command::DeleteClip {
            sequence_id,
            track_id,
            clip_id,
        },
    )?;
    assert!(project.audio_plugins().is_empty());
    let pasted = ClipId::new();
    let paste = |payload| Command::PasteClips {
        sequence_id,
        payload,
        time: RationalTime::from_integer(6),
        base_track_id: track_id,
        mode: PasteMode::Overwrite,
        clip_ids: vec![LinkedClipId {
            clip_id,
            new_clip_id: pasted,
        }],
        link_ids: Vec::new(),
        split_ids: Vec::new(),
        split_link_ids: Vec::new(),
    };
    // A payload missing an effect's entry is refused.
    let mut broken = payload.clone();
    broken.audio_plugins.clear();
    assert!(CommandEngine::execute(&mut project, paste(broken)).is_err());
    CommandEngine::execute(&mut project, paste(payload))?;
    let used = entries(&project, pasted);
    assert_eq!(used.len(), 1);
    assert_ne!(used[0], plugin);
    assert_eq!(project.audio_plugin(used[0]), Some(&gain(-6.0)));
    assert_eq!(project.audio_plugins().len(), 1);
    Ok(())
}

#[test]
fn sequence_copies_give_track_inserts_entries_of_their_own() -> TestResult {
    let (mut project, sequence_id, track_id, _, _) = setup()?;
    let insert = AudioPluginId::new();
    CommandEngine::execute_transaction(
        &mut project,
        "Track plugin",
        vec![
            Command::SetAudioPlugin {
                id: insert,
                plugin: Some(gain(2.0)),
            },
            Command::SetTrackAudioEffects {
                sequence_id,
                track_id,
                effects: vec![effect(insert)],
            },
        ],
    )?;
    let copy = SequenceId::new();
    CommandEngine::execute(
        &mut project,
        Command::DuplicateSequence {
            sequence_id,
            id: copy,
            name: "Copy".to_owned(),
        },
    )?;
    let copied_track = project.sequences[&copy].tracks[0].id;
    let copied_clip = project.sequences[&copy].tracks[0].clips[0].id;
    let copied_insert = match project.track_audio_effects(copied_track)[0].kind {
        AudioEffectKind::Plugin { plugin } => plugin,
        _ => return Err("the insert is not a plugin".into()),
    };
    assert_ne!(copied_insert, insert);
    assert_eq!(project.audio_plugin(copied_insert), Some(&gain(2.0)));
    assert_eq!(entries(&project, copied_clip).len(), 1);
    // Two clips, two inserts: four entries.
    assert_eq!(project.audio_plugins().len(), 4);
    Ok(())
}
