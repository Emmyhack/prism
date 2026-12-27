//! Drop-frame timecode (#608): only at 29.97 and 59.94, undoable, copied
//! with the sequence and dropped with it.

use crate::{Command, CommandEngine};
use prism_core::SequenceId;
use prism_project::Project;
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn drop_frame_needs_an_ntsc_rate_and_follows_the_sequence() -> TestResult {
    let mut project = Project::new("Timecode");
    let sequence_id = SequenceId::new();
    CommandEngine::execute(
        &mut project,
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    )?;
    let set = |drop_frame| Command::SetSequenceTimecode {
        sequence_id,
        drop_frame,
    };
    // 30 fps (the default) has no drop-frame numbering.
    assert!(CommandEngine::execute(&mut project, set(true)).is_err());
    assert!(!project.sequence_drop_frame(sequence_id));
    CommandEngine::execute(
        &mut project,
        Command::SetSequenceFrameRate {
            sequence_id,
            frame_rate: RationalTime::NTSC_FRAME_RATE,
        },
    )?;
    let outcome = CommandEngine::execute_transaction(&mut project, "Timecode", vec![set(true)])?;
    assert_eq!(
        project
            .sequence_timecode(sequence_id)
            .map(|t| t.format(17_982)),
        Some("00:10:00;00".to_owned())
    );
    outcome.undo.apply(&mut project)?;
    assert!(!project.sequence_drop_frame(sequence_id), "undone");
    CommandEngine::execute(&mut project, set(true))?;
    let copy = SequenceId::new();
    CommandEngine::execute(
        &mut project,
        Command::DuplicateSequence {
            sequence_id,
            id: copy,
            name: "Copy".to_owned(),
        },
    )?;
    assert!(project.sequence_drop_frame(copy), "a copy keeps it");
    // At 25 fps the setting stays but the numbering is non-drop.
    CommandEngine::execute(
        &mut project,
        Command::SetSequenceFrameRate {
            sequence_id: copy,
            frame_rate: RationalTime::from_integer(25),
        },
    )?;
    assert_eq!(
        project.sequence_timecode(copy).map(|t| t.is_drop_frame()),
        Some(false)
    );
    CommandEngine::execute(&mut project, Command::DeleteSequence { sequence_id: copy })?;
    assert_eq!(
        project.drop_frame_sequences().collect::<Vec<_>>(),
        [sequence_id]
    );
    CommandEngine::execute(&mut project, set(false))?;
    assert!(!project.sequence_drop_frame(sequence_id));
    Ok(())
}
