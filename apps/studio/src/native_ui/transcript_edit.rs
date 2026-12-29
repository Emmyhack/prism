//! Text-based editing (`docs/QUESTIONS.md`, "Text-based editing"): the
//! Text panel's Transcript view lists the sequence's captions as words, and
//! cutting words cuts the sequence. Delete extracts the selected words'
//! time from the tracks Extract would use and closes the gap; Lift leaves
//! it. Remove Pauses and Remove Fillers cut every long silence or "um" at
//! once. Captions lose the cut words and move with the edit, all in one
//! undoable step.

use super::sequence_marks::{range_command, range_tracks};
use super::{NativeExportRuntime, PrismStudio, TranscriptWordItem};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{CaptionCommand, Command};
use prism_project::{Project, TranscriptWord};
use prism_timeline::RationalTime;

/// Silences longer than this between words count as pauses.
const LONGEST_PAUSE: (i64, u32) = (1, 1);
/// Quiet kept on each side of a removed pause.
const PAUSE_KEEP: (i64, u32) = (1, 4);

/// The active sequence's transcript words.
fn words(project: &Project) -> Vec<TranscriptWord> {
    project
        .active_sequence()
        .map(|sequence| prism_project::transcript_words(project.captions(sequence.id)))
        .unwrap_or_default()
}

/// The Transcript view's rows for `project`, placed against `duration`.
pub(super) fn transcript_items(
    project: &Project,
    duration: RationalTime,
) -> Vec<TranscriptWordItem> {
    let total = duration.as_seconds_f64();
    #[allow(clippy::cast_possible_truncation)]
    let ratio = |time: RationalTime| {
        if total > 0.0 {
            (time.as_seconds_f64() / total) as f32
        } else {
            0.0
        }
    };
    let captions = project
        .active_sequence()
        .map(|sequence| project.captions(sequence.id))
        .unwrap_or_default();
    words(project)
        .into_iter()
        .map(|word| TranscriptWordItem {
            speaker: captions
                .get(word.caption)
                .and_then(|caption| caption.speaker.as_deref())
                .unwrap_or_default()
                .into(),
            filler: prism_project::is_filler(&word.text),
            text: word.text.into(),
            ratio: ratio(word.start),
            end_ratio: ratio(word.end),
            estimated: word.estimated,
            caption: i32::try_from(word.caption).unwrap_or(-1),
        })
        .collect()
}

fn time(value: (i64, u32)) -> RationalTime {
    RationalTime::new(value.0, value.1).unwrap_or(RationalTime::ZERO)
}

/// `ranges` snapped to whole frames of `frame`, merged, without empty ones.
fn on_frames(
    ranges: Vec<(RationalTime, RationalTime)>,
    frame: RationalTime,
) -> Vec<(RationalTime, RationalTime)> {
    prism_project::merge_ranges(
        ranges
            .into_iter()
            .filter_map(|(start, end)| {
                Some((
                    start.snap_to_grid(frame).ok()?,
                    end.snap_to_grid(frame).ok()?,
                ))
            })
            .collect(),
    )
}

impl NativeExportRuntime {
    /// Runs one of the `transcript.*` commands.
    pub(super) fn transcript_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        match command {
            "transcript.delete" => self.cut_selection(ui, true),
            "transcript.lift" => self.cut_selection(ui, false),
            "transcript.mark" => self.mark_selection(ui),
            "transcript.pauses" => {
                let words = self
                    .project
                    .borrow()
                    .as_ref()
                    .map(words)
                    .unwrap_or_default();
                let ranges = prism_project::pauses(&words, time(LONGEST_PAUSE), time(PAUSE_KEEP));
                self.cut_ranges(ui, ranges, true, "Remove pauses", "pause")
            }
            "transcript.fillers" => {
                let words = self
                    .project
                    .borrow()
                    .as_ref()
                    .map(words)
                    .unwrap_or_default();
                let ranges = prism_project::filler_ranges(&words);
                self.cut_ranges(ui, ranges, true, "Remove filler words", "filler word")
            }
            _ => Err("Unknown transcript action".to_owned()),
        }
    }

    /// The selected words' time, and whether any of it is estimated.
    fn selected_words(
        &self,
        ui: &PrismStudio,
    ) -> Result<(RationalTime, RationalTime, bool), String> {
        let (from, to) = (ui.get_transcript_from(), ui.get_transcript_to());
        let (Ok(first), Ok(last)) = (usize::try_from(from.min(to)), usize::try_from(from.max(to)))
        else {
            return Err("Select words in the transcript first".to_owned());
        };
        let words = self
            .project
            .borrow()
            .as_ref()
            .map(words)
            .unwrap_or_default();
        let chosen = words
            .get(first..=last)
            .filter(|chosen| !chosen.is_empty())
            .ok_or("The transcript changed; select the words again")?;
        let (start, end) = (chosen[0].start, chosen[chosen.len() - 1].end);
        Ok((start, end, chosen.iter().any(|word| word.estimated)))
    }

    fn cut_selection(&self, ui: &PrismStudio, ripple: bool) -> Result<(), String> {
        let (start, end, estimated) = self.selected_words(ui)?;
        let (label, noun) = if ripple {
            ("Delete transcript words", "range")
        } else {
            ("Lift transcript words", "range")
        };
        self.cut_ranges(ui, vec![(start, end)], ripple, label, noun)?;
        if estimated {
            ui.set_feedback(
                "Cut the words; their timing was estimated from the caption's length, so check \
                 the edit"
                    .into(),
            );
        }
        Ok(())
    }

    fn mark_selection(&self, ui: &PrismStudio) -> Result<(), String> {
        let (start, end, _) = self.selected_words(ui)?;
        let frame = self.frame_duration();
        let ranges = on_frames(vec![(start, end)], frame);
        let (start, end) = *ranges
            .first()
            .ok_or("The selection is shorter than a frame")?;
        self.sequence_in.set(Some(start));
        self.sequence_out.set(Some(end));
        self.show_sequence_marks(ui);
        ui.set_feedback("Marked the selected words".into());
        Ok(())
    }

    /// Cuts `ranges` from the sequence and its captions in one step.
    fn cut_ranges(
        &self,
        ui: &PrismStudio,
        ranges: Vec<(RationalTime, RationalTime)>,
        ripple: bool,
        label: &str,
        noun: &str,
    ) -> Result<(), String> {
        let ranges = on_frames(ranges, self.frame_duration());
        if ranges.is_empty() {
            ui.set_feedback(format!("No {noun}s to remove").into());
            return Ok(());
        }
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("No sequence available")?;
            let tracks = range_tracks(sequence, ui)?;
            // Latest first, so each cut leaves the earlier ranges in place.
            let mut commands: Vec<Command> = ranges
                .iter()
                .rev()
                .map(|range| range_command(sequence, tracks.clone(), *range, ripple))
                .collect();
            commands.push(Command::Caption(CaptionCommand::Replace {
                sequence_id: sequence.id,
                captions: prism_project::cut_captions(
                    project.captions(sequence.id),
                    &ranges,
                    ripple,
                ),
            }));
            // Every other caption track loses the same words and moves too.
            let tracks = project.caption_tracks(sequence.id);
            for (index, track) in tracks.tracks.iter().enumerate() {
                if index != tracks.active {
                    commands.push(Command::Caption(CaptionCommand::ReplaceTrack {
                        sequence_id: sequence.id,
                        index,
                        captions: prism_project::cut_captions(&track.captions, &ranges, ripple),
                    }));
                }
            }
            commands
        };
        self.commit_commands(ui, commands, label)?;
        ui.set_transcript_from(-1);
        ui.set_transcript_to(-1);
        self.seek_time(ui, ranges[0].0);
        let count = ranges.len();
        ui.set_feedback(
            match (noun, count) {
                ("range", _) if ripple => "Deleted the words and closed the gap".to_owned(),
                ("range", _) => "Lifted the words, leaving a gap".to_owned(),
                (noun, 1) => format!("Removed 1 {noun}"),
                (noun, count) => format!("Removed {count} {noun}s"),
            }
            .into(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::on_frames;
    use prism_timeline::RationalTime;

    #[test]
    fn ranges_land_on_frames_and_merge() {
        let ms = |value| RationalTime::new(value, 1000).unwrap_or(RationalTime::ZERO);
        let frame = RationalTime::new(1, 25).unwrap_or(RationalTime::ZERO);
        let snapped = on_frames(
            vec![(ms(415), ms(705)), (ms(700), ms(900)), (ms(10), ms(15))],
            frame,
        );
        assert_eq!(snapped, vec![(ms(400), ms(920))]);
    }
}
