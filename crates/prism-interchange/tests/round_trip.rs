//! A sequence written as `OpenTimelineIO` or FCPXML and imported back is
//! the same sequence, less what the format cannot carry, and an import is
//! one undoable step.

use prism_commands::{Command, CommandEngine, SourceMarkerCommand};
use prism_core::{ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_interchange::{
    InterchangeError, export_timeline, import_commands, import_timeline, read_fcpxml, read_otio,
    read_xmeml, timeline_from_project, write_fcpxml, write_otio, write_xmeml,
};
use prism_project::{MarkerColor, Project, TrackKind, TransitionAlignment, TransitionKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn seconds(value: i64, timescale: u32) -> Result<RationalTime, Box<dyn std::error::Error>> {
    Ok(RationalTime::new(value, timescale)?)
}

/// A sequence using everything interchange carries, and a title it does
/// not.
#[allow(clippy::too_many_lines)]
fn edited() -> Result<(Project, SequenceId), Box<dyn std::error::Error>> {
    let mut project = Project::new("Interchange");
    let sequence_id = SequenceId::new();
    let (v1, v2, a1) = (TrackId::new(), TrackId::new(), TrackId::new());
    let (shot, other, still) = (
        MediaAssetId::new(),
        MediaAssetId::new(),
        MediaAssetId::new(),
    );
    let (first, second, third, held, sound) = (
        ClipId::new(),
        ClipId::new(),
        ClipId::new(),
        ClipId::new(),
        ClipId::new(),
    );
    let marker = MarkerId::new();
    let insert =
        |track_id, id, media_id, start, source_start, source_duration| Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: start,
            source_start,
            source_duration,
        };
    let mut commands = vec![
        Command::CreateSequence {
            id: sequence_id,
            name: "Cut".to_owned(),
        },
        Command::SetSequenceFrameRate {
            sequence_id,
            frame_rate: RationalTime::new(25, 1)?,
        },
        Command::CreateTrack {
            sequence_id,
            id: v1,
            kind: TrackKind::Video,
        },
        Command::CreateTrack {
            sequence_id,
            id: v2,
            kind: TrackKind::Video,
        },
        Command::CreateTrack {
            sequence_id,
            id: a1,
            kind: TrackKind::Audio,
        },
        Command::ImportMedia {
            id: shot,
            source_path: "/clips/shot one.mov".to_owned(),
        },
        Command::ImportMedia {
            id: other,
            source_path: "/clips/other.mov".to_owned(),
        },
        Command::ImportMedia {
            id: still,
            source_path: "/clips/still.mov".to_owned(),
        },
    ];
    commands.extend([
        insert(
            v1,
            first,
            shot,
            seconds(1, 1)?,
            seconds(2, 1)?,
            seconds(3, 1)?,
        ),
        insert(
            v1,
            second,
            other,
            seconds(4, 1)?,
            seconds(2, 1)?,
            seconds(4, 1)?,
        ),
        Command::SetClipSpeed {
            sequence_id,
            track_id: v1,
            clip_id: second,
            speed: seconds(2, 1)?,
        },
        insert(
            v1,
            third,
            shot,
            seconds(6, 1)?,
            seconds(10, 1)?,
            seconds(1, 1)?,
        ),
        insert(
            v2,
            held,
            still,
            seconds(2, 1)?,
            RationalTime::ZERO,
            seconds(3, 2)?,
        ),
        Command::SetClipHold {
            sequence_id,
            track_id: v2,
            clip_id: held,
            hold: Some(seconds(1, 2)?),
        },
        insert(
            a1,
            sound,
            shot,
            seconds(1, 1)?,
            seconds(2, 1)?,
            seconds(3, 1)?,
        ),
        Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![first, sound],
        },
        Command::AddTransition {
            sequence_id,
            id: TransitionId::new(),
            outgoing_clip: first,
            incoming_clip: second,
            duration: seconds(1, 1)?,
            alignment: TransitionAlignment::Centered,
            kind: TransitionKind::DipToBlack,
        },
        Command::AddTransition {
            sequence_id,
            id: TransitionId::new(),
            outgoing_clip: second,
            incoming_clip: third,
            duration: seconds(2, 5)?,
            alignment: TransitionAlignment::StartAtCut,
            kind: TransitionKind::Dissolve,
        },
        Command::AddMarker {
            sequence_id,
            id: marker,
            time: seconds(3, 1)?,
            label: "Act two".to_owned(),
        },
        Command::SetMarkerDuration {
            marker_id: marker,
            duration: seconds(1, 1)?,
        },
        Command::SetMarkerComment {
            marker_id: marker,
            comment: "Lift the music".to_owned(),
        },
        Command::SetMarkerColor {
            marker_id: marker,
            color: MarkerColor::Violet,
        },
        Command::SourceMarker(SourceMarkerCommand::Add {
            id: MarkerId::new(),
            media_id: shot,
            time: seconds(3, 1)?,
            label: "Good take".to_owned(),
        }),
        // Switched off, it travels through every format but EDL (#684).
        Command::SetClipsEnabled {
            sequence_id,
            clip_ids: vec![third],
            enabled: false,
        },
        Command::SetTrackVisible {
            sequence_id,
            track_id: v2,
            visible: false,
        },
        Command::SetTrackLocked {
            sequence_id,
            track_id: a1,
            locked: true,
        },
    ]);
    CommandEngine::execute_transaction(&mut project, "Edit", commands)?;
    Ok((project, sequence_id))
}

#[test]
fn a_sequence_comes_back_from_otio_unchanged() -> TestResult {
    let (mut project, sequence_id) = edited()?;
    let (timeline, report) = timeline_from_project(&project, sequence_id)?;
    assert_eq!(
        report.lines(),
        ["1 dip, wipe, push, slide, iris or clock wipe was written as a dissolve"]
    );
    let text = write_otio(&timeline);
    let (read, report) = read_otio(&text)?;
    assert!(report.is_empty(), "{:?}", report.lines());
    let media_before = project.media.len();
    let source_markers_before = project.source_markers().len();
    let revision = project.revision();
    let plan = import_commands(&project, &read, None)?;
    // Every file is already in the project; none is offline.
    assert!(plan.report.is_empty(), "{:?}", plan.report.lines());
    let imported = plan.sequence_id;
    CommandEngine::execute_transaction(&mut project, "Import Timeline", plan.commands)?;
    assert_eq!(project.revision(), revision + 1);
    assert_eq!(project.media.len(), media_before);
    assert_eq!(project.source_markers().len(), source_markers_before);
    let (again, _) = timeline_from_project(&project, imported)?;
    assert_eq!(again, timeline);
    // Links became link groups again, and the locked track is locked.
    assert_eq!(
        project
            .clip_links()
            .filter(|link| link.sequence_id == imported)
            .count(),
        1
    );
    let tracks = &project.sequences[&imported].tracks;
    assert!(tracks[2].locked);
    assert!(!tracks[1].visible);
    Ok(())
}

#[test]
fn a_new_project_gets_the_media_offline() -> TestResult {
    let (project, sequence_id) = edited()?;
    let (timeline, _) = timeline_from_project(&project, sequence_id)?;
    let mut fresh = Project::new("Elsewhere");
    let plan = import_commands(&fresh, &timeline, None)?;
    assert_eq!(
        plan.report.lines(),
        ["3 media files were not found and are offline: relink them"]
    );
    let imported = plan.sequence_id;
    CommandEngine::execute_transaction(&mut fresh, "Import Timeline", plan.commands)?;
    assert_eq!(fresh.media.len(), 3);
    assert_eq!(fresh.source_markers().len(), 1);
    let (again, _) = timeline_from_project(&fresh, imported)?;
    assert_eq!(again, timeline);
    Ok(())
}

#[test]
fn relative_paths_resolve_against_the_files_folder() -> TestResult {
    let text = include_str!("../../../fixtures/interchange/other_editor.otio");
    let (timeline, _) = read_otio(text)?;
    let mut project = Project::new("Imported");
    let plan = import_commands(
        &project,
        &timeline,
        Some(std::path::Path::new("/projects/x")),
    )?;
    let (sequence_id, report) = (plan.sequence_id, plan.report);
    CommandEngine::execute_transaction(&mut project, "Import Timeline", plan.commands)?;
    let paths: Vec<&str> = project
        .media
        .values()
        .map(|asset| asset.source_path.as_str())
        .collect();
    assert!(paths.contains(&"/projects/x/music.wav"), "{paths:?}");
    assert!(paths.contains(&"/Volumes/Shoot Day/A001_C002.mov"));
    assert_eq!(
        report.lines(),
        [
            "3 media files were not found and are offline: relink them",
            "1 transition now starts at its cut: the incoming clip has too little media before it"
        ]
    );
    let sequence = &project.sequences[&sequence_id];
    assert_eq!(sequence.transitions.len(), 1);
    assert_eq!(
        sequence.transitions[0].alignment,
        TransitionAlignment::StartAtCut
    );
    assert!(sequence.tracks[1].muted);
    Ok(())
}

/// With `PRISM_PYTHON` naming a Python that has `opentimelineio`, the
/// library itself reads Prism's file, checks what it holds, and writes it
/// back; Prism reads that and gets the same timeline. Skipped otherwise.
#[test]
fn opentimelineio_itself_reads_and_rewrites_the_file() -> TestResult {
    let Some(python) = std::env::var_os("PRISM_PYTHON") else {
        return Ok(());
    };
    let has_otio = std::process::Command::new(&python)
        .args(["-c", "import opentimelineio"])
        .output()
        .is_ok_and(|output| output.status.success());
    if !has_otio {
        return Ok(());
    }
    let (project, sequence_id) = edited()?;
    let (timeline, _) = timeline_from_project(&project, sequence_id)?;
    let folder = std::env::temp_dir().join(format!("prism-otio-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (written, rewritten) = (folder.join("cut.otio"), folder.join("again.otio"));
    std::fs::write(&written, write_otio(&timeline))?;
    let script = r#"
import sys, opentimelineio as otio
t = otio.core.deserialize_json_from_file(sys.argv[1])
assert t.name == "Cut", t.name
assert [k.kind for k in t.tracks] == ["Video", "Video", "Audio"]
v1 = t.tracks[0]
assert len(list(v1.find_clips())) == 3
assert abs(v1.duration().to_seconds() - 7.0) < 1e-9, v1.duration()
assert len(t.tracks.markers) == 1 and t.tracks.markers[0].color == "PURPLE"
clip = list(v1.find_clips())[0]
assert clip.media_reference.target_url == "file:///clips/shot%20one.mov"
assert abs(clip.source_range.start_time.to_seconds() - 2.0) < 1e-9
assert len(clip.markers) == 1
fast = list(v1.find_clips())[1]
assert fast.effects[0].time_scalar == 2.0
assert not t.tracks[1].enabled
otio.core.serialize_json_to_file(t, sys.argv[2])
"#;
    let output = std::process::Command::new(&python)
        .arg("-c")
        .arg(script)
        .arg(&written)
        .arg(&rewritten)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (again, report) = read_otio(&std::fs::read_to_string(&rewritten)?)?;
    std::fs::remove_dir_all(&folder)?;
    assert!(report.is_empty(), "{:?}", report.lines());
    assert_eq!(again, timeline);
    Ok(())
}

#[test]
fn a_sequence_comes_back_from_fcpxml_less_locks_and_colours() -> TestResult {
    let (mut project, sequence_id) = edited()?;
    let (timeline, _) = timeline_from_project(&project, sequence_id)?;
    let (text, report) = write_fcpxml(&timeline);
    assert_eq!(
        report.lines(),
        [
            "1 track lock was left out: FCPXML has no locked tracks",
            "1 marker colour was left out: FCPXML markers have no colour"
        ]
    );
    let (read, report) = read_fcpxml(&text)?;
    assert!(report.is_empty(), "{:?}", report.lines());
    let plan = import_commands(&project, &read, None)?;
    assert!(plan.report.is_empty(), "{:?}", plan.report.lines());
    let imported = plan.sequence_id;
    CommandEngine::execute_transaction(&mut project, "Import Timeline", plan.commands)?;
    let (again, _) = timeline_from_project(&project, imported)?;
    let mut expected = timeline;
    for track in &mut expected.tracks {
        track.locked = false;
    }
    for marker in &mut expected.markers {
        marker.color = MarkerColor::default();
    }
    assert_eq!(again, expected);
    Ok(())
}

#[test]
fn a_sequence_comes_back_from_xmeml_on_whole_frames() -> TestResult {
    let (mut project, sequence_id) = edited()?;
    let (timeline, _) = timeline_from_project(&project, sequence_id)?;
    let (text, report) = write_xmeml(&timeline);
    assert_eq!(
        report.lines(),
        [
            "5 times between frames were rounded to the nearest frame: xmeml counts whole frames",
            "1 marker colour was left out: xmeml markers have no colour",
            "1 held frame was written as 0% speed, which some editors do not read"
        ]
    );
    let (read, report) = read_xmeml(&text)?;
    assert!(report.is_empty(), "{:?}", report.lines());
    let plan = import_commands(&project, &read, None)?;
    // Rounding the dissolve's halves to frames leaves them a frame apart.
    assert_eq!(
        plan.report.lines(),
        ["1 off-centre transition was centred on its cut"]
    );
    let imported = plan.sequence_id;
    CommandEngine::execute_transaction(&mut project, "Import Timeline", plan.commands)?;
    let (again, _) = timeline_from_project(&project, imported)?;
    // The same tracks, clips, links and transitions, on whole frames.
    let shape = |timeline: &prism_interchange::Timeline| {
        timeline
            .tracks
            .iter()
            .map(|track| {
                let kinds: Vec<&str> = track
                    .items
                    .iter()
                    .map(|item| match item {
                        prism_interchange::Item::Clip(clip) => {
                            if clip.held {
                                "held"
                            } else {
                                clip.path.as_str()
                            }
                        }
                        prism_interchange::Item::Gap(_) => "gap",
                        prism_interchange::Item::Transition(_) => "transition",
                    })
                    .collect();
                (track.kind, track.locked, track.enabled, kinds.join(" "))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(&again), shape(&timeline));
    assert_eq!(again.markers.len(), timeline.markers.len());
    assert_eq!(again.frame_rate, timeline.frame_rate);
    Ok(())
}

#[test]
fn a_premiere_timeline_imports_as_a_sequence() -> TestResult {
    let text = include_str!("../../../fixtures/interchange/premiere.xml");
    let (timeline, _) = read_xmeml(text)?;
    let mut project = Project::new("From Premiere");
    let plan = import_commands(&project, &timeline, None)?;
    assert_eq!(
        plan.report.lines(),
        ["2 media files were not found and are offline: relink them"]
    );
    let imported = plan.sequence_id;
    CommandEngine::execute_transaction(&mut project, "Import Timeline", plan.commands)?;
    let sequence = &project.sequences[&imported];
    assert_eq!(sequence.tracks.len(), 3);
    assert_eq!(sequence.transitions.len(), 1);
    assert_eq!(
        project.sequence_frame_rate(imported),
        Some(RationalTime::new(24_000, 1001)?)
    );
    assert_eq!(
        project
            .clip_links()
            .filter(|link| link.sequence_id == imported)
            .count(),
        1
    );
    Ok(())
}

#[test]
fn a_final_cut_timeline_imports_as_a_sequence() -> TestResult {
    let text = include_str!("../../../fixtures/interchange/final_cut.fcpxml");
    let (timeline, _) = read_fcpxml(text)?;
    let mut project = Project::new("From Final Cut");
    let plan = import_commands(&project, &timeline, None)?;
    assert_eq!(
        plan.report.lines(),
        ["4 media files were not found and are offline: relink them"]
    );
    let imported = plan.sequence_id;
    CommandEngine::execute_transaction(&mut project, "Import Timeline", plan.commands)?;
    let sequence = &project.sequences[&imported];
    assert_eq!(sequence.tracks.len(), 5);
    assert_eq!(sequence.transitions.len(), 1);
    assert_eq!(
        project.sequence_frame_rate(imported),
        Some(RationalTime::new(24_000, 1001)?)
    );
    // The interview's picture and sound are one link group.
    assert_eq!(
        project
            .clip_links()
            .filter(|link| link.sequence_id == imported)
            .count(),
        1
    );
    // Its two markers are on its media, once, though picture and sound
    // both carry them.
    assert_eq!(project.source_markers().len(), 2);
    Ok(())
}

#[test]
fn adjustment_layers_are_left_as_gaps() -> TestResult {
    let (mut project, sequence_id) = edited()?;
    let track_id = project.sequences[&sequence_id].tracks[1].id;
    let media_id = MediaAssetId::new();
    CommandEngine::execute_transaction(
        &mut project,
        "Adjustment layer",
        vec![
            Command::AddAdjustmentLayer { id: media_id },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: ClipId::new(),
                media_id,
                timeline_start: seconds(5, 1)?,
                source_start: RationalTime::ZERO,
                source_duration: seconds(1, 1)?,
            },
        ],
    )?;
    let (timeline, report) = timeline_from_project(&project, sequence_id)?;
    assert!(
        report
            .lines()
            .contains(&"1 adjustment layer was left as a gap".to_owned()),
        "{:?}",
        report.lines()
    );
    assert!(timeline.tracks[1].items.iter().all(|item| match item {
        prism_interchange::Item::Clip(clip) => clip.path == "/clips/still.mov",
        _ => true,
    }));
    Ok(())
}

/// A folder of its own for one test's files.
fn folder(name: &str) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let folder =
        std::env::temp_dir().join(format!("prism-interchange-{name}-{}", std::process::id()));
    if folder.exists() {
        std::fs::remove_dir_all(&folder)?;
    }
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

#[test]
fn timeline_files_are_written_by_extension_and_imported_back() -> TestResult {
    let (mut project, sequence_id) = edited()?;
    let folder = folder("files")?;
    for (name, expected) in [
        ("cut.otio", "\"OTIO_SCHEMA\": \"Timeline.1\""),
        ("cut.FCPXML", "<fcpxml version=\"1.10\">"),
        ("cut.edl", "FCM: NON-DROP FRAME"),
        ("cut.xml", "<xmeml version=\"5\">"),
    ] {
        let path = folder.join(name);
        let report = export_timeline(&project, sequence_id, &path)?;
        assert!(std::fs::read_to_string(&path)?.contains(expected), "{name}");
        if name == "cut.edl" {
            assert!(
                report
                    .lines()
                    .contains(&"1 other video track was left out: an EDL holds one".to_owned())
            );
        }
        // An existing file is never replaced.
        assert_eq!(
            export_timeline(&project, sequence_id, &path),
            Err(InterchangeError::Exists(path.clone()))
        );
    }
    for name in ["cut.otio", "cut.FCPXML", "cut.xml"] {
        let plan = import_timeline(&project, &folder.join(name))?;
        let imported = plan.sequence_id;
        CommandEngine::execute_transaction(&mut project, "Import Timeline", plan.commands)?;
        assert_eq!(project.sequences[&imported].name, "Cut");
    }
    assert_eq!(
        import_timeline(&project, &folder.join("cut.edl")).err(),
        Some(InterchangeError::ExportOnly)
    );
    assert_eq!(
        export_timeline(&project, sequence_id, &folder.join("cut.aaf")),
        Err(InterchangeError::UnknownFormat("aaf".to_owned()))
    );
    assert!(matches!(
        import_timeline(&project, &folder.join("missing.otio")),
        Err(InterchangeError::Io(_))
    ));
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
fn an_imports_report_starts_with_what_the_file_held() -> TestResult {
    let folder = folder("report")?;
    let path = folder.join("other.otio");
    std::fs::write(
        &path,
        include_str!("../../../fixtures/interchange/other_editor.otio"),
    )?;
    let plan = import_timeline(&Project::new("Elsewhere"), &path)?;
    assert_eq!(
        plan.report.lines(),
        [
            "1 clip with no media file was left as a gap",
            "1 clip effect was left out",
            "3 media files were not found and are offline: relink them",
            "1 transition now starts at its cut: the incoming clip has too little media before it"
        ]
    );
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// The edited sequence's dip and dissolve restyled as an iris and a dip to
/// colour.
fn reshaped(
    project: &mut Project,
    sequence_id: SequenceId,
    kinds: [TransitionKind; 2],
) -> TestResult {
    let transitions: Vec<TransitionId> = project.sequences[&sequence_id]
        .transitions
        .iter()
        .map(|transition| transition.id)
        .collect();
    let settings = |kind: TransitionKind| {
        prism_project::TransitionSettings {
            softness: 10,
            colour: [0, 128, 128],
            ..prism_project::TransitionSettings::default()
        }
        .for_kind(kind)
    };
    let commands = transitions
        .into_iter()
        .zip(kinds)
        .map(|(transition_id, kind)| Command::SetTransitionStyle {
            sequence_id,
            transition_id,
            kind,
            settings: settings(kind),
        })
        .collect();
    CommandEngine::execute_transaction(project, "Restyle", commands)?;
    Ok(())
}

#[test]
fn irises_clock_wipes_and_colour_dips_keep_their_kind_in_every_format() -> TestResult {
    for kinds in [
        [TransitionKind::IrisRound, TransitionKind::DipToColour],
        [TransitionKind::IrisBox, TransitionKind::ClockWipe],
    ] {
        let (mut project, sequence_id) = edited()?;
        reshaped(&mut project, sequence_id, kinds)?;
        let (timeline, report) = timeline_from_project(&project, sequence_id)?;
        assert!(
            report.lines().contains(
                &"2 transitions' directions, softness or colours were left out".to_owned()
            ),
            "{:?}",
            report.lines()
        );
        let read_kinds = |timeline: &prism_interchange::Timeline| -> Vec<TransitionKind> {
            timeline
                .tracks
                .iter()
                .flat_map(|track| &track.items)
                .filter_map(|item| match item {
                    prism_interchange::Item::Transition(transition) => Some(transition.kind),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(read_kinds(&timeline), kinds);
        let (otio, _) = read_otio(&write_otio(&timeline))?;
        assert_eq!(read_kinds(&otio), kinds, "OTIO");
        let (fcpxml, _) = read_fcpxml(&write_fcpxml(&timeline).0)?;
        assert_eq!(read_kinds(&fcpxml), kinds, "FCPXML");
        let (xmeml, _) = read_xmeml(&write_xmeml(&timeline).0)?;
        assert_eq!(read_kinds(&xmeml), kinds, "xmeml");
    }
    Ok(())
}
