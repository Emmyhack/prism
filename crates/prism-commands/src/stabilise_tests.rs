//! Stabilise analyses through the engine (`docs/QUESTIONS.md`, "Stabilise").

use crate::{Command, CommandEngine, CommandError};
use prism_core::{MediaAssetId, SequenceId};
use prism_project::{Project, StabilisationAnalysis};
use prism_timeline::RationalTime;

fn analysis() -> Result<StabilisationAnalysis, Box<dyn std::error::Error>> {
    Ok(StabilisationAnalysis {
        source_fingerprint: "ab:10".to_owned(),
        width: 320,
        height: 180,
        frame_duration: RationalTime::new(1, 25)?,
        path: vec![[0.0; 3], [1.0, 0.5, 0.0]],
    })
}

#[test]
fn an_analysis_is_stored_undone_and_forgotten_on_relink() -> Result<(), Box<dyn std::error::Error>>
{
    let mut project = Project::new("Steady");
    let media = MediaAssetId::new();
    CommandEngine::execute(
        &mut project,
        Command::ImportMedia {
            id: media,
            source_path: "/shaky.mp4".into(),
        },
    )?;
    let outcome = CommandEngine::execute_transaction(
        &mut project,
        "Stabilise",
        vec![Command::SetStabilisationAnalysis {
            media_id: media,
            analysis: Some(analysis()?),
        }],
    )?;
    assert_eq!(project.stabilisation_analysis(media), Some(&analysis()?));
    outcome.undo.apply(&mut project)?;
    assert!(project.stabilisation_analysis(media).is_none());

    // Malformed analyses and missing media are refused.
    let mut empty = analysis()?;
    empty.path.clear();
    assert!(matches!(
        CommandEngine::execute(
            &mut project,
            Command::SetStabilisationAnalysis {
                media_id: media,
                analysis: Some(empty),
            },
        ),
        Err(CommandError::InvalidStabilisation(_))
    ));
    assert!(matches!(
        CommandEngine::execute(
            &mut project,
            Command::SetStabilisationAnalysis {
                media_id: MediaAssetId::new(),
                analysis: Some(analysis()?),
            },
        ),
        Err(CommandError::MediaNotFound)
    ));

    // Relinking to another file forgets the analysis.
    CommandEngine::execute(
        &mut project,
        Command::SetStabilisationAnalysis {
            media_id: media,
            analysis: Some(analysis()?),
        },
    )?;
    CommandEngine::execute(
        &mut project,
        Command::RelinkMedia {
            media_id: media,
            source_path: "/moved.mp4".into(),
        },
    )?;
    assert!(project.stabilisation_analysis(media).is_none());

    // A nested sequence has nothing to analyse.
    let (sequence, nest) = (SequenceId::new(), MediaAssetId::new());
    CommandEngine::execute_transaction(
        &mut project,
        "Nest",
        vec![
            Command::CreateSequence {
                id: sequence,
                name: "Inner".to_owned(),
            },
            Command::NestSequence {
                id: nest,
                sequence_id: sequence,
            },
        ],
    )?;
    assert!(matches!(
        CommandEngine::execute(
            &mut project,
            Command::SetStabilisationAnalysis {
                media_id: nest,
                analysis: Some(analysis()?),
            },
        ),
        Err(CommandError::InvalidStabilisation(_))
    ));
    Ok(())
}

#[test]
fn an_analysis_kept_in_history_survives_undo_and_redo() -> Result<(), Box<dyn std::error::Error>> {
    let mut project = Project::new("Steady");
    let media = MediaAssetId::new();
    let outcome = CommandEngine::execute_transaction(
        &mut project,
        "Import",
        vec![Command::ImportMedia {
            id: media,
            source_path: "/shaky.mp4".into(),
        }],
    )?;
    let mut undo = outcome.undo;
    let rename = CommandEngine::execute_transaction(
        &mut project,
        "Sequence",
        vec![Command::CreateSequence {
            id: SequenceId::new(),
            name: "Main".to_owned(),
        }],
    )?;
    let mut undo_rename = rename.undo;
    // The analysis arrives after both edits, outside history.
    let revision = project.revision();
    project.set_stabilisation_analysis(media, Some(analysis()?));
    assert_eq!(project.revision(), revision);
    undo_rename.keep_stabilisation_analysis(media, &analysis()?);
    undo.keep_stabilisation_analysis(media, &analysis()?);
    let mut redo = undo_rename.apply(&mut project)?;
    assert!(
        project.stabilisation_analysis(media).is_some(),
        "undo keeps it"
    );
    redo.keep_stabilisation_analysis(media, &analysis()?);
    redo.apply(&mut project)?;
    assert!(
        project.stabilisation_analysis(media).is_some(),
        "redo keeps it"
    );
    // Before the import there is no media to keep it for.
    let mut project = Project::new("Steady");
    let mut before_import = CommandEngine::execute_transaction(
        &mut project,
        "Import",
        vec![Command::ImportMedia {
            id: media,
            source_path: "/shaky.mp4".into(),
        }],
    )?
    .undo;
    before_import.keep_stabilisation_analysis(media, &analysis()?);
    before_import.apply(&mut project)?;
    assert!(project.stabilisation_analyses().is_empty());
    Ok(())
}
