//! Changing a video transition's kind and settings (`docs/QUESTIONS.md`,
//! "Wipe, push and slide transitions").

use super::{Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_project::{
    Project, TrackKind, TransitionAlignment, TransitionDirection, TransitionKind,
    TransitionSettings,
};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    video: TrackId,
    dissolve: TransitionId,
    crossfade: TransitionId,
}

/// Two adjacent clips on a video and on an audio track, each pair joined by
/// a one-second centred transition.
fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Styles");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let (video, audio) = (TrackId::new(), TrackId::new());
    let (dissolve, crossfade) = (TransitionId::new(), TransitionId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: "clip.mov".to_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (track_id, kind, transition_id, transition_kind) in [
        (video, TrackKind::Video, dissolve, TransitionKind::Dissolve),
        (
            audio,
            TrackKind::Audio,
            crossfade,
            TransitionKind::ConstantPower,
        ),
    ] {
        let (first, second) = (ClipId::new(), ClipId::new());
        commands.push(Command::CreateTrack {
            sequence_id,
            id: track_id,
            kind,
        });
        for (id, start, source) in [(first, 0, 0), (second, 4, 5)] {
            commands.push(Command::InsertClip {
                sequence_id,
                track_id,
                id,
                media_id,
                timeline_start: RationalTime::from_integer(start),
                source_start: RationalTime::from_integer(source),
                source_duration: RationalTime::from_integer(4),
            });
        }
        commands.push(Command::AddTransition {
            sequence_id,
            id: transition_id,
            outgoing_clip: first,
            incoming_clip: second,
            duration: RationalTime::from_integer(1),
            alignment: TransitionAlignment::Centered,
            kind: transition_kind,
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        video,
        dissolve,
        crossfade,
    })
}

fn set(
    fixture: &Fixture,
    transition_id: TransitionId,
    kind: TransitionKind,
    settings: TransitionSettings,
) -> Command {
    Command::SetTransitionStyle {
        sequence_id: fixture.sequence_id,
        transition_id,
        kind,
        settings,
    }
}

fn kind_of(fixture: &Fixture, transition_id: TransitionId) -> Option<TransitionKind> {
    fixture.project.sequences[&fixture.sequence_id]
        .transitions
        .iter()
        .find(|transition| transition.id == transition_id)
        .map(|transition| transition.kind)
}

const PLAIN: TransitionSettings = TransitionSettings {
    direction: TransitionDirection::Left,
    softness: 0,
    colour: [0; 3],
};

#[test]
fn a_video_transition_changes_kind_and_settings_with_undo() -> TestResult {
    let mut fixture = fixture()?;
    let duration = fixture.project.sequences[&fixture.sequence_id].transitions[0].duration;
    let soft_up = TransitionSettings {
        direction: TransitionDirection::Up,
        softness: 20,
        colour: [0; 3],
    };
    let command = set(&fixture, fixture.dissolve, TransitionKind::Wipe, soft_up);
    let outcome = CommandEngine::execute_transaction(&mut fixture.project, "Wipe", vec![command])?;
    assert_eq!(
        outcome.events,
        vec![Event::TransitionStyleChanged {
            id: fixture.dissolve,
            kind: TransitionKind::Wipe,
            settings: soft_up,
        }]
    );
    assert_eq!(
        kind_of(&fixture, fixture.dissolve),
        Some(TransitionKind::Wipe)
    );
    assert_eq!(
        fixture.project.transition_settings(fixture.dissolve),
        soft_up
    );
    // Placement and duration stay.
    assert_eq!(
        fixture.project.sequences[&fixture.sequence_id].transitions[0].duration,
        duration
    );
    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(
        kind_of(&fixture, fixture.dissolve),
        Some(TransitionKind::Dissolve)
    );
    assert!(fixture.project.all_transition_settings().is_empty());

    // Back to a kind that does not move: the defaults are not stored.
    let command = set(
        &fixture,
        fixture.dissolve,
        TransitionKind::Push,
        soft_up_hard(),
    );
    CommandEngine::execute(&mut fixture.project, command)?;
    let command = set(
        &fixture,
        fixture.dissolve,
        TransitionKind::DipToBlack,
        PLAIN,
    );
    CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(
        kind_of(&fixture, fixture.dissolve),
        Some(TransitionKind::DipToBlack)
    );
    assert!(fixture.project.all_transition_settings().is_empty());
    Ok(())
}

const fn soft_up_hard() -> TransitionSettings {
    TransitionSettings {
        direction: TransitionDirection::Up,
        softness: 0,
        colour: [0; 3],
    }
}

#[test]
fn changes_are_refused_for_crossfades_unsuited_settings_and_locked_tracks() -> TestResult {
    let mut fixture = fixture()?;
    let refused = |fixture: &mut Fixture, command| {
        CommandEngine::execute(&mut fixture.project, command).err()
    };
    let command = set(
        &fixture,
        fixture.crossfade,
        TransitionKind::DipToWhite,
        PLAIN,
    );
    assert_eq!(
        refused(&mut fixture, command),
        Some(CommandError::InvalidTransition)
    );
    let command = set(
        &fixture,
        fixture.dissolve,
        TransitionKind::ConstantGain,
        PLAIN,
    );
    assert_eq!(
        refused(&mut fixture, command),
        Some(CommandError::InvalidTransition)
    );
    let too_soft = TransitionSettings {
        direction: TransitionDirection::Left,
        softness: 51,
        colour: [0; 3],
    };
    let command = set(&fixture, fixture.dissolve, TransitionKind::Wipe, too_soft);
    assert_eq!(
        refused(&mut fixture, command),
        Some(CommandError::InvalidTransition)
    );
    // Only a wipe has a softness; only moving kinds a direction.
    let soft = TransitionSettings {
        direction: TransitionDirection::Left,
        softness: 10,
        colour: [0; 3],
    };
    let command = set(&fixture, fixture.dissolve, TransitionKind::Slide, soft);
    assert_eq!(
        refused(&mut fixture, command),
        Some(CommandError::InvalidTransition)
    );
    let command = set(
        &fixture,
        fixture.dissolve,
        TransitionKind::Dissolve,
        soft_up_hard(),
    );
    assert_eq!(
        refused(&mut fixture, command),
        Some(CommandError::InvalidTransition)
    );
    let command = set(&fixture, TransitionId::new(), TransitionKind::Wipe, PLAIN);
    assert_eq!(
        refused(&mut fixture, command),
        Some(CommandError::TransitionNotFound)
    );
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            locked: true,
        },
    )?;
    let command = set(&fixture, fixture.dissolve, TransitionKind::Wipe, PLAIN);
    assert_eq!(
        refused(&mut fixture, command),
        Some(CommandError::TrackLocked)
    );
    Ok(())
}

#[test]
fn deleting_the_transition_drops_its_settings() -> TestResult {
    let mut fixture = fixture()?;
    let right = TransitionSettings {
        direction: TransitionDirection::Right,
        softness: 0,
        colour: [0; 3],
    };
    let command = set(&fixture, fixture.dissolve, TransitionKind::Push, right);
    CommandEngine::execute(&mut fixture.project, command)?;
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Delete",
        vec![Command::DeleteTransition {
            sequence_id: fixture.sequence_id,
            transition_id: fixture.dissolve,
        }],
    )?;
    assert!(fixture.project.all_transition_settings().is_empty());
    // Undo brings the transition back with its settings.
    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(
        kind_of(&fixture, fixture.dissolve),
        Some(TransitionKind::Push)
    );
    assert_eq!(fixture.project.transition_settings(fixture.dissolve), right);
    Ok(())
}

#[test]
fn irises_clock_wipes_and_colour_dips_take_their_own_settings() -> TestResult {
    let mut fixture = fixture()?;
    let soft = TransitionSettings {
        softness: 30,
        ..PLAIN
    };
    for kind in [
        TransitionKind::IrisRound,
        TransitionKind::IrisBox,
        TransitionKind::ClockWipe,
    ] {
        let command = set(&fixture, fixture.dissolve, kind, soft);
        CommandEngine::execute_transaction(&mut fixture.project, "Shape", vec![command])?;
        assert_eq!(kind_of(&fixture, fixture.dissolve), Some(kind));
        assert_eq!(fixture.project.transition_settings(fixture.dissolve), soft);
        // Shapes have no direction.
        let up = TransitionSettings {
            direction: TransitionDirection::Up,
            ..soft
        };
        let command = set(&fixture, fixture.dissolve, kind, up);
        assert!(matches!(
            CommandEngine::execute_transaction(&mut fixture.project, "Up", vec![command]),
            Err(CommandError::InvalidTransition)
        ));
    }
    let teal = TransitionSettings {
        colour: [0, 128, 128],
        ..PLAIN
    };
    let command = set(
        &fixture,
        fixture.dissolve,
        TransitionKind::DipToColour,
        teal,
    );
    CommandEngine::execute_transaction(&mut fixture.project, "Teal", vec![command])?;
    assert_eq!(fixture.project.transition_settings(fixture.dissolve), teal);
    // Only Dip to Colour takes a colour.
    let command = set(&fixture, fixture.dissolve, TransitionKind::DipToBlack, teal);
    assert!(matches!(
        CommandEngine::execute_transaction(&mut fixture.project, "Black", vec![command]),
        Err(CommandError::InvalidTransition)
    ));
    // Back to a dissolve drops the colour.
    let command = set(&fixture, fixture.dissolve, TransitionKind::Dissolve, PLAIN);
    CommandEngine::execute_transaction(&mut fixture.project, "Dissolve", vec![command])?;
    assert!(fixture.project.all_transition_settings().is_empty());
    Ok(())
}
