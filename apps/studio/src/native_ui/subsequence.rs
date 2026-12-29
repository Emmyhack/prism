//! Sequence › Make Subsequence (Shift+U; `docs/QUESTIONS.md`, "Make
//! Subsequence"): a new sequence holding the marked range of the open one
//! (In to Out, or else the selected clips' span), with everything in it.
//!
//! It is built from tested commands in one undoable step: the open sequence
//! is duplicated, then the copy's material after the range and before it is
//! extracted on every track, locked ones unlocked for the cut and locked
//! again. Effects, keyframes, links, transitions and track settings come
//! along as Duplicate Sequence copies them; markers outside the range go,
//! and titles and captions are shortened to it. The range starts at zero. The open sequence does not change and stays open.

use super::active_sequence::ActiveSequence as _;
use super::{NativeExportRuntime, PrismStudio};
use prism_commands::{CaptionCommand, Command, CommandEngine};
use prism_core::{SequenceId, TrackId};
use prism_project::{Caption, Project};
use prism_timeline::RationalTime;

/// Runs a command on the scratch project and keeps it for the real step.
type Runner<'a> = dyn FnMut(&mut Project, &dyn Fn() -> Command) -> Result<(), String> + 'a;

/// "<name> Sub 01", "<name> Sub 02"…, the first no sequence uses.
pub(super) fn subsequence_name(project: &Project, name: &str) -> String {
    (1..=project.sequences.len() + 1)
        .map(|n| format!("{name} Sub {n:02}"))
        .find(|candidate| project.sequences.values().all(|s| &s.name != candidate))
        .unwrap_or_else(|| format!("{name} Sub"))
}

/// The commands that make `id`, called `name`, from `start..end` of
/// `sequence_id`.
pub(super) fn subsequence_commands(
    project: &Project,
    sequence_id: SequenceId,
    (start, end): (RationalTime, RationalTime),
    id: SequenceId,
    name: &str,
) -> Result<Vec<Command>, String> {
    if end <= start || start.is_negative() {
        return Err("The range to make a subsequence from is empty".to_owned());
    }
    let mut scratch = project.clone();
    let mut commands = Vec::new();
    // Each command is made twice, once to run on the scratch copy (to see
    // the next command's starting point) and once to keep. Neither cut can
    // split a clip (nothing reaches before zero or past the end), so the two
    // are the same.
    let mut run = |scratch: &mut Project, make: &dyn Fn() -> Command| -> Result<(), String> {
        CommandEngine::execute_transaction(scratch, "Make Subsequence", vec![make()])
            .map_err(|error| error.to_string())?;
        commands.push(make());
        Ok(())
    };
    run(&mut scratch, &|| Command::DuplicateSequence {
        sequence_id,
        id,
        name: name.to_owned(),
    })?;
    let copy = scratch
        .sequences
        .get(&id)
        .ok_or("The copy was not made")?
        .clone();
    let locked: Vec<TrackId> = copy
        .tracks
        .iter()
        .filter(|track| track.locked)
        .map(|track| track.id)
        .collect();
    for track_id in &locked {
        run(&mut scratch, &|| Command::SetTrackLocked {
            sequence_id: id,
            track_id: *track_id,
            locked: false,
        })?;
    }
    trim_to_range(&mut scratch, &mut run, id, (start, end))?;
    let tracks: Vec<TrackId> = copy.tracks.iter().map(|track| track.id).collect();
    if tracks.is_empty() {
        return Err("The sequence has no tracks".to_owned());
    }
    let length = copy.duration().map_err(|error| error.to_string())?;
    // After the range first, so the range keeps its place for the second cut.
    for (from, to) in [(end, length), (RationalTime::ZERO, start)] {
        if to <= from {
            continue;
        }
        let sequence = scratch
            .sequences
            .get(&id)
            .ok_or("The copy was not made")?
            .clone();
        run(&mut scratch, &|| {
            super::sequence_marks::range_command(&sequence, tracks.clone(), (from, to), true)
        })?;
    }
    for track_id in &locked {
        run(&mut scratch, &|| Command::SetTrackLocked {
            sequence_id: id,
            track_id: *track_id,
            locked: true,
        })?;
    }
    Ok(commands)
}

/// `captions` limited to `start..end`: those outside go, those crossing an
/// end are shortened, with their words.
fn clip_captions(captions: &[Caption], start: RationalTime, end: RationalTime) -> Vec<Caption> {
    captions
        .iter()
        .filter_map(|caption| {
            let caption_end = caption.start.checked_add(caption.duration).ok()?;
            if caption_end <= start || caption.start >= end {
                return None;
            }
            let new_start = caption.start.max(start);
            let new_end = caption_end.min(end);
            let cut = new_start.checked_sub(caption.start).ok()?;
            let length = new_end.checked_sub(new_start).ok()?;
            let mut clipped = caption.clone();
            clipped.start = new_start;
            clipped.duration = length;
            clipped.words = caption
                .words
                .iter()
                .filter_map(|word| {
                    let offset = word.offset.checked_sub(cut).ok()?;
                    let word_end = offset.checked_add(word.duration).ok()?;
                    (!offset.is_negative() && word_end <= length).then(|| {
                        let mut word = word.clone();
                        word.offset = offset;
                        word
                    })
                })
                .collect();
            Some(clipped)
        })
        .collect()
}

/// Removes the copy's markers outside `start..end` and shortens or removes
/// its titles and captions to fit, so the cuts leave only the range.
fn trim_to_range(
    scratch: &mut Project,
    run: &mut Runner<'_>,
    id: SequenceId,
    (start, end): (RationalTime, RationalTime),
) -> Result<(), String> {
    let sequence = scratch
        .sequences
        .get(&id)
        .ok_or("The copy was not made")?
        .clone();
    for marker in &sequence.markers {
        if marker.time < start || marker.time >= end {
            run(scratch, &|| Command::DeleteMarker {
                sequence_id: id,
                marker_id: marker.id,
            })?;
        }
    }
    for title in &sequence.titles {
        let title_end = title
            .start
            .checked_add(title.duration)
            .map_err(|error| error.to_string())?;
        if title_end <= start || title.start >= end {
            run(scratch, &|| Command::DeleteTitle {
                sequence_id: id,
                title_id: title.id,
            })?;
        } else if title.start < start || title_end > end {
            let mut shortened = title.clone();
            shortened.start = title.start.max(start);
            shortened.duration = title_end
                .min(end)
                .checked_sub(shortened.start)
                .map_err(|error| error.to_string())?;
            run(scratch, &|| Command::UpdateTitle {
                sequence_id: id,
                title: shortened.clone(),
            })?;
        }
    }
    let tracks = scratch.caption_tracks(id);
    for (index, track) in tracks.tracks.iter().enumerate() {
        let clipped = clip_captions(&track.captions, start, end);
        if clipped != track.captions {
            run(scratch, &|| {
                Command::Caption(CaptionCommand::ReplaceTrack {
                    sequence_id: id,
                    index,
                    captions: clipped.clone(),
                })
            })?;
        }
    }
    Ok(())
}

impl NativeExportRuntime {
    /// Makes a subsequence of the marked range, or of the selected clips'
    /// span when nothing is marked, without leaving the open sequence.
    pub(super) fn make_subsequence(&self, ui: &PrismStudio) -> Result<(), String> {
        let range = self.marked_range().or_else(|marks| {
            self.project
                .borrow()
                .as_ref()
                .and_then(|project| super::selection::selected_span(project, ui))
                .ok_or(marks)
        })?;
        let (commands, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let name = subsequence_name(project, &sequence.name);
            let commands =
                subsequence_commands(project, sequence.id, range, SequenceId::new(), &name)?;
            (commands, name)
        };
        self.commit_commands(ui, commands, &format!("Make Subsequence {name}"))?;
        self.show_open_sequence(ui);
        ui.set_feedback(format!("Made {name}").into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{subsequence_commands, subsequence_name};
    use prism_commands::CommandEngine;
    use prism_core::{CaptionId, ClipId, MarkerId, MediaAssetId, SequenceId, TitleId, TrackId};
    use prism_project::{
        Caption, CaptionWord, Clip, ClipTransform, Marker, MediaAsset, NORMAL_SPEED, Project,
        RgbaColor, Sequence, Title, TitleAlignment, TitleFontWeight, Track, TrackKind,
    };
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    fn clip(media: MediaAssetId, at: i64, source: i64, length: i64) -> Clip {
        Clip {
            id: ClipId::new(),
            media_id: media,
            timeline_start: s(at),
            source_start: s(source),
            source_duration: s(length),
            transform: ClipTransform::default(),
            speed: NORMAL_SPEED,
        }
    }

    fn title(start: i64) -> Title {
        Title {
            id: TitleId::new(),
            text: "Name".to_owned(),
            font_family: "Inter".to_owned(),
            font_size: 64.0,
            font_weight: TitleFontWeight::Bold,
            alignment: TitleAlignment::Center,
            fill: RgbaColor {
                red: 1.0,
                green: 1.0,
                blue: 1.0,
                alpha: 1.0,
            },
            stroke: None,
            background: None,
            start: s(start),
            duration: s(2),
        }
    }

    fn word(offset: i64, text: &str) -> CaptionWord {
        CaptionWord {
            offset: s(offset),
            duration: s(1),
            text: text.to_owned(),
        }
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn a_subsequence_holds_the_range_from_zero_with_everything_in_it() -> TestResult {
        let mut project = Project::new("Subs");
        let media = MediaAssetId::new();
        project.media.insert(
            media,
            MediaAsset {
                id: media,
                source_path: "/footage/a.mov".into(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
        let marker = |time| Marker {
            id: MarkerId::new(),
            time: s(time),
            label: format!("at {time}"),
        };
        let sequence = Sequence {
            id: SequenceId::new(),
            name: "Edit".into(),
            markers: vec![marker(2), marker(7), marker(15)],
            transitions: Vec::new(),
            titles: vec![title(4), title(16)],
            tracks: vec![
                Track {
                    id: TrackId::new(),
                    kind: TrackKind::Video,
                    clips: vec![clip(media, 0, 0, 10), clip(media, 10, 100, 10)],
                    locked: true,
                    visible: true,
                    muted: false,
                },
                Track {
                    id: TrackId::new(),
                    kind: TrackKind::Audio,
                    clips: vec![clip(media, 0, 0, 20)],
                    locked: false,
                    visible: true,
                    muted: false,
                },
            ],
        };
        let original = sequence.id;
        project.sequences.insert(original, sequence);
        project.set_captions(
            original,
            vec![Caption {
                id: CaptionId::new(),
                start: s(3),
                duration: s(5),
                text: "one two".into(),
                words: vec![word(0, "one"), word(3, "two")],
                style: None,
                speaker: None,
            }],
        );
        project.validate()?;
        let name = subsequence_name(&project, "Edit");
        assert_eq!(name, "Edit Sub 01");
        let id = SequenceId::new();
        let commands = subsequence_commands(&project, original, (s(5), s(15)), id, &name)?;
        let before = project.clone();
        CommandEngine::execute_transaction(&mut project, "Make Subsequence", commands)?;
        let made = &project.sequences[&id];
        assert_eq!(made.name, "Edit Sub 01");
        let spans = |track: &Track| -> Vec<(RationalTime, RationalTime, RationalTime)> {
            track
                .clips
                .iter()
                .map(|clip| (clip.timeline_start, clip.source_start, clip.source_duration))
                .collect()
        };
        assert_eq!(
            spans(&made.tracks[0]),
            [(s(0), s(5), s(5)), (s(5), s(100), s(5))]
        );
        assert_eq!(spans(&made.tracks[1]), [(s(0), s(5), s(10))]);
        assert!(made.tracks[0].locked && !made.tracks[1].locked);
        let markers: Vec<_> = made
            .markers
            .iter()
            .map(|m| (m.time, m.label.as_str()))
            .collect();
        assert_eq!(markers, [(s(2), "at 7")]);
        let titles: Vec<_> = made.titles.iter().map(|t| (t.start, t.duration)).collect();
        assert_eq!(titles, [(s(0), s(1))]);
        let captions = project.captions(id);
        assert_eq!(captions.len(), 1);
        assert_eq!((captions[0].start, captions[0].duration), (s(0), s(3)));
        assert_eq!(captions[0].words, [word(1, "two")]);
        // The open sequence is untouched.
        assert_eq!(
            project.sequences[&original].tracks[0].clips.len(),
            before.sequences[&original].tracks[0].clips.len()
        );
        assert_eq!(project.captions(original), before.captions(original));
        assert_eq!(subsequence_name(&project, "Edit"), "Edit Sub 02");
        assert!(
            subsequence_commands(&project, original, (s(5), s(5)), SequenceId::new(), "x").is_err()
        );
        Ok(())
    }
}
