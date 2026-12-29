//! Three- and four-point editing (`docs/QUESTIONS.md`, "Three- and
//! four-point editing (#694)"): where Insert and Overwrite place the source
//! range, from the playhead, sequence In and Out and the source marks, and
//! Fit to Fill when four marks disagree.

use prism_commands::{Command, EditPlacement};
use prism_project::Clip;
use prism_timeline::RationalTime;

/// Where a source edit goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placement {
    /// Sequence time of the new clip's start.
    pub(super) position: RationalTime,
    /// Its length on the timeline.
    pub(super) length: RationalTime,
    /// The source it plays, from source In; with `length` different, Fit
    /// to Fill changes its speed.
    pub(super) source: RationalTime,
}

impl Placement {
    /// The speed that makes `source` last `length`; 1 without Fit to Fill.
    pub(super) fn speed(&self) -> Result<RationalTime, String> {
        self.source
            .checked_mul_ratio(RationalTime::from_integer(1), self.length)
            .map_err(|error| error.to_string())
    }

    /// Whether this is a Fit to Fill edit.
    pub(super) fn fits(&self) -> bool {
        self.source != self.length
    }
}

/// Places a source range of `source` length: at the playhead without
/// sequence marks, at sequence In, back-timed to end at sequence Out, or
/// over In to Out, where a marked source Out of another length fits to
/// fill.
pub(super) fn placement(
    playhead: RationalTime,
    (sequence_in, sequence_out): (Option<RationalTime>, Option<RationalTime>),
    source: RationalTime,
    source_out_marked: bool,
) -> Result<Placement, String> {
    let time = |result: Result<RationalTime, prism_timeline::TimeError>| {
        result.map_err(|error| error.to_string())
    };
    if !source.is_positive() {
        return Err("Mark a positive source range".to_owned());
    }
    let at = |position: RationalTime| Placement {
        position,
        length: source,
        source,
    };
    match (sequence_in, sequence_out) {
        (None, None) => Ok(at(playhead)),
        (Some(start), None) => Ok(at(start)),
        (None, Some(end)) => {
            let position = time(end.checked_sub(source))?;
            if position.is_negative() {
                return Err("The source range is longer than the sequence before Out".to_owned());
            }
            Ok(at(position))
        }
        (Some(start), Some(end)) => {
            let length = time(end.checked_sub(start))?;
            if !length.is_positive() {
                return Err("Sequence Out must come after In".to_owned());
            }
            Ok(Placement {
                position: start,
                length,
                source: if source_out_marked { source } else { length },
            })
        }
    }
}

/// The trims and speed changes that turn the clips `edit` placed, each
/// `placement.length` long at normal speed, into Fit to Fill clips playing
/// `placement.source` from `source_start`. Whichever change shortens a clip
/// comes first, so no clip ever overlaps its neighbour.
pub(super) fn fit_commands(
    edit: &Command,
    placement: Placement,
    source_start: RationalTime,
) -> Result<Vec<Command>, String> {
    let (sequence_id, placements) = match edit {
        Command::InsertEdit {
            sequence_id,
            placements,
            ..
        }
        | Command::OverwriteEdit {
            sequence_id,
            placements,
            ..
        } => (*sequence_id, placements),
        _ => return Err("Fit to Fill needs an Insert or Overwrite edit".to_owned()),
    };
    let speed = placement.speed()?;
    if !Clip::is_valid_speed(speed) {
        return Err(format!(
            "Fit to Fill would play the source at {}; the speed must be from 10% to 1000%",
            percent(speed)
        ));
    }
    let mut commands = Vec::new();
    for EditPlacement {
        track_id, clip_id, ..
    } in placements
    {
        let trim = Command::TrimClip {
            sequence_id,
            track_id: *track_id,
            clip_id: *clip_id,
            timeline_start: placement.position,
            source_start,
            source_duration: placement.source,
        };
        let retime = Command::SetClipSpeed {
            sequence_id,
            track_id: *track_id,
            clip_id: *clip_id,
            speed,
        };
        // Faster: the speed change shortens it first; slower: the trim.
        if speed > RationalTime::from_integer(1) {
            commands.extend([retime, trim]);
        } else {
            commands.extend([trim, retime]);
        }
    }
    Ok(commands)
}

/// `speed` as a percentage, as Speed/Duration shows it.
pub(super) fn percent(speed: RationalTime) -> String {
    let hundredths = speed
        .checked_mul_ratio(
            RationalTime::from_integer(10_000),
            RationalTime::from_integer(1),
        )
        .map(|scaled| scaled.value() / i64::from(scaled.timescale()))
        .unwrap_or_default();
    if hundredths % 100 == 0 {
        format!("{}%", hundredths / 100)
    } else {
        format!("{}.{:02}%", hundredths / 100, hundredths % 100)
    }
}

#[cfg(test)]
mod tests {
    use super::{Placement, percent, placement};
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    fn placed(position: i64, length: i64, source: i64) -> Placement {
        Placement {
            position: s(position),
            length: s(length),
            source: s(source),
        }
    }

    #[test]
    fn each_mark_combination_places_the_source() -> TestResult {
        // No sequence marks: the playhead.
        assert_eq!(placement(s(7), (None, None), s(3), true)?, placed(7, 3, 3));
        // In: from In.
        assert_eq!(
            placement(s(7), (Some(s(2)), None), s(3), false)?,
            placed(2, 3, 3)
        );
        // Out: back-timed to end there, refused before 0.
        assert_eq!(
            placement(s(7), (None, Some(s(10))), s(3), false)?,
            placed(7, 3, 3)
        );
        assert!(placement(s(7), (None, Some(s(2))), s(3), false).is_err());
        // In and Out, source Out not marked: the sequence range decides.
        assert_eq!(
            placement(s(7), (Some(s(2)), Some(s(6))), s(3), false)?,
            placed(2, 4, 4)
        );
        // Four marks: Fit to Fill, unless they agree.
        let fit = placement(s(7), (Some(s(2)), Some(s(6))), s(6), true)?;
        assert_eq!(fit, placed(2, 4, 6));
        assert!(fit.fits());
        assert_eq!(fit.speed()?, RationalTime::new(3, 2)?);
        assert!(!placement(s(7), (Some(s(2)), Some(s(5))), s(3), true)?.fits());
        assert!(placement(s(7), (None, None), RationalTime::ZERO, false).is_err());
        Ok(())
    }

    #[test]
    fn speeds_read_as_percentages() -> TestResult {
        assert_eq!(percent(RationalTime::new(3, 2)?), "150%");
        assert_eq!(percent(RationalTime::new(2, 3)?), "66.66%");
        Ok(())
    }
}
