//! Studio edits on persisted link groups (Task 7).

use prism_commands::{Command, CommandEngine};
use prism_project::{ClipTransform, Project};
use prism_timeline::RationalTime;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

/// An unlinked aligned pair at 0-3 s (indexes 0 and 2) and a pair appended by
/// Studio at 3-6 s, which is linked (indexes 1 and 3).
fn linked_project() -> Result<Project, Box<dyn std::error::Error>> {
    let mut project = Project::new("Linked studio edits");
    super::insert_stream_media_into_project(
        &mut project,
        std::path::Path::new("interview.mp4"),
        s(3),
        true,
        true,
        None,
    )?;
    let media_id = *project.media.keys().next().ok_or("missing media")?;
    let append = super::append_source_commands(&project, media_id, RationalTime::ZERO, s(3))?;
    CommandEngine::execute_transaction(&mut project, "Append", append)?;
    Ok(project)
}

/// (timeline start, source start, duration) of every clip on each track.
fn layout(project: &Project) -> Vec<Vec<(RationalTime, RationalTime, RationalTime)>> {
    project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .map(|track| {
            track
                .clips
                .iter()
                .map(|clip| (clip.timeline_start, clip.source_start, clip.source_duration))
                .collect()
        })
        .collect()
}

fn run(project: &mut Project, commands: Vec<Command>) -> Result<(), Box<dyn std::error::Error>> {
    CommandEngine::execute_transaction(project, "Studio edit", commands)?;
    Ok(())
}

#[test]
fn linked_pairs_edit_through_one_group_command() -> Result<(), Box<dyn std::error::Error>> {
    let mut project = linked_project()?;
    assert_eq!(super::aligned_av_companion_index(&project, 1), Some(3));
    let split = super::aligned_av_commands(&project, 1, "timeline.split_av", s(4))?;
    assert_eq!(split.len(), 1, "the engine splits the partner");
    run(&mut project, split)?;
    for track in layout(&project) {
        assert_eq!(track.len(), 3);
        assert_eq!(track[2], (s(4), s(1), s(2)));
    }
    assert_eq!(
        project.clip_links().count(),
        3,
        "the imported pair, the appended left halves and the new right halves"
    );

    // Every playhead split covers each group once.
    let split_all = super::split_all_commands(&project, s(5))?;
    assert_eq!(split_all.len(), 1);
    run(&mut project, split_all)?;
    assert_eq!(project.clip_links().count(), 4);

    let delete = super::aligned_av_commands(&project, 1, "timeline.delete_av", s(0))?;
    assert_eq!(delete.len(), 1);
    run(&mut project, delete)?;
    for track in layout(&project) {
        assert_eq!(track.len(), 3);
    }
    Ok(())
}

#[test]
fn linked_duplicate_slip_and_range_keep_the_group() -> Result<(), Box<dyn std::error::Error>> {
    let mut project = linked_project()?;
    let duplicate = super::duplicate_selected_commands(&project, 1)?;
    assert_eq!(duplicate.len(), 1);
    run(&mut project, duplicate)?;
    assert_eq!(
        project.clip_links().count(),
        3,
        "import, append and duplicate"
    );
    for track in layout(&project) {
        assert_eq!(track[2], (s(6), s(0), s(3)));
    }

    let slip = super::slip_selected_commands(&project, 1, RationalTime::new(1, 2)?)?;
    assert_eq!(
        slip.len(),
        2,
        "slip does not follow links, so Studio slips both"
    );
    run(&mut project, slip)?;

    let link_id = project
        .clip_links()
        .map(|link| link.id)
        .min()
        .ok_or("missing link")?;
    let before = project.clip_links().map(|link| link.id).collect::<Vec<_>>();
    let range = super::aligned_av_range_commands(&project, 1, s(3), s(1), s(2), s(10))?;
    run(&mut project, range)?;
    for track in layout(&project) {
        assert_eq!(track[1], (s(3), s(1), s(2)));
    }
    let after = project.clip_links().map(|link| link.id).collect::<Vec<_>>();
    assert_eq!(after, before, "the relink keeps the same link ID");
    assert!(project.clip_link(link_id).is_some());
    Ok(())
}

#[test]
fn source_edits_use_engine_insert_and_overwrite() -> Result<(), Box<dyn std::error::Error>> {
    let mut project = linked_project()?;
    let media_id = *project.media.keys().next().ok_or("missing media")?;
    let sequence = project
        .sequences
        .values_mut()
        .next()
        .ok_or("missing sequence")?;
    let scaled = ClipTransform {
        scale_x: 2.0,
        ..ClipTransform::default()
    };
    sequence.tracks[0].clips[1].transform = scaled;

    // Insert at 4 s splits the linked pair and links the inserted pair.
    let insert = super::source_edit_commands(
        &project,
        media_id,
        RationalTime::ZERO,
        s(1),
        s(4),
        false,
        &[],
    )?;
    assert!(matches!(insert.as_slice(), [Command::InsertEdit { .. }]));
    run(&mut project, insert)?;
    for track in layout(&project) {
        assert_eq!(track.len(), 4);
        assert_eq!(track[2], (s(4), s(0), s(1)));
        assert_eq!(track[3], (s(5), s(1), s(2)));
    }
    assert_eq!(project.clip_links().count(), 4);

    // Overwrite inside the right half keeps its transform on both remaining parts.
    let overwrite = super::source_edit_commands(
        &project,
        media_id,
        RationalTime::ZERO,
        RationalTime::new(1, 2)?,
        RationalTime::new(11, 2)?,
        true,
        &[],
    )?;
    assert!(matches!(
        overwrite.as_slice(),
        [Command::OverwriteEdit { .. }]
    ));
    run(&mut project, overwrite)?;
    let sequence = project
        .sequences
        .values()
        .next()
        .ok_or("missing sequence")?;
    let video = &sequence.tracks[0].clips;
    assert_eq!(video.len(), 6);
    assert_eq!(video[3].transform, scaled, "head keeps the transform");
    assert_eq!(video[5].transform, scaled, "tail keeps the transform");
    Ok(())
}
