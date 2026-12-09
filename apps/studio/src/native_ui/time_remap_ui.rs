//! Effect Controls' Time Remapping section, runtime side (`docs/QUESTIONS.md`,
//! "Time remapping"). A remap's points keep their timeline places; setting a
//! stretch's speed moves where its source ends, and the next stretch (the
//! one before, for the last) takes up the difference, so the clip keeps its
//! length and footage. Every change is one undoable step.

use super::effects_ui::{first_sequence, is_video};
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_commands::Command;
use prism_project::{Clip, Project, time_remap_problem};
use prism_timeline::{RationalTime, RetimePoint};

/// The straight line a clip plays without a remap: first frame to last.
fn line(clip: &Clip) -> Option<Vec<RetimePoint>> {
    Some(vec![
        RetimePoint {
            timeline_time: RationalTime::ZERO,
            source_time: RationalTime::ZERO,
        },
        RetimePoint {
            timeline_time: clip.timeline_duration().ok()?,
            source_time: clip.source_duration,
        },
    ])
}

/// `points` with a point at clip-local `local`, where the clip already plays
/// source `offset`, so playback does not change. `None` at an end or an
/// existing point.
pub(super) fn with_point(
    points: &[RetimePoint],
    local: RationalTime,
    offset: RationalTime,
) -> Option<Vec<RetimePoint>> {
    let last = points.last()?.timeline_time;
    if !local.is_positive() || local >= last || points.iter().any(|p| p.timeline_time == local) {
        return None;
    }
    let mut points = points.to_vec();
    let index = points.iter().position(|p| p.timeline_time > local)?;
    points.insert(
        index,
        RetimePoint {
            timeline_time: local,
            source_time: offset,
        },
    );
    Some(points)
}

/// `points` with stretch `index` playing at `speed` (zero freezes it). Its
/// neighbour takes up the difference; the result may not fit the clip,
/// which the engine reports.
pub(super) fn with_speed(
    points: &[RetimePoint],
    index: usize,
    speed: RationalTime,
) -> Result<Vec<RetimePoint>, String> {
    let stretches = points.len().checked_sub(1).ok_or("No time remap")?;
    if index >= stretches {
        return Err("No such stretch".to_owned());
    }
    let mut points = points.to_vec();
    let (start, end) = (points[index], points[index + 1]);
    let length = end
        .timeline_time
        .checked_sub(start.timeline_time)
        .map_err(|e| e.to_string())?;
    let span = length
        .checked_mul_ratio(speed, RationalTime::from_integer(1))
        .map_err(|e| e.to_string())?;
    if index + 1 < stretches {
        // Move where this stretch ends; the next stretch starts there.
        points[index + 1].source_time = start
            .source_time
            .checked_add(span)
            .map_err(|e| e.to_string())?;
    } else {
        // The last stretch ends at the clip's last frame: move its start.
        points[index].source_time = end
            .source_time
            .checked_sub(span)
            .map_err(|e| e.to_string())?;
    }
    Ok(points)
}

/// `points` without interior point `index`; `None` when only the straight
/// line would remain, which is the clip without a remap.
pub(super) fn without_point(points: &[RetimePoint], index: usize) -> Option<Vec<RetimePoint>> {
    let mut points = points.to_vec();
    if index == 0 || index + 1 >= points.len() {
        return Some(points);
    }
    points.remove(index);
    (points.len() > 2).then_some(points)
}

/// Shows the selected video clip's stretches, or empties the section.
pub(super) fn show(ui: &PrismStudio, selected: Option<(&Project, &Clip)>) {
    let rows = selected
        .and_then(|(project, clip)| project.clip_time_remap(clip.id))
        .map(|points| {
            points
                .windows(2)
                .map(|pair| {
                    let (from, to) = (pair[0], pair[1]);
                    let label = format!(
                        "{:.2}s – {:.2}s",
                        from.timeline_time.as_seconds_f64(),
                        to.timeline_time.as_seconds_f64()
                    );
                    let source =
                        to.source_time.as_seconds_f64() - from.source_time.as_seconds_f64();
                    let timeline =
                        to.timeline_time.as_seconds_f64() - from.timeline_time.as_seconds_f64();
                    let speed = if source <= 0.0 {
                        "Freeze".to_owned()
                    } else {
                        format!("{:.0}%", source / timeline * 100.0)
                    };
                    (label, speed)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    ui.set_remap_clip(selected.is_some());
    ui.set_remap_rows(super::toolkit::list(
        rows.iter()
            .map(|(label, _)| label.as_str().into())
            .collect(),
    ));
    ui.set_remap_speeds(super::toolkit::list(
        rows.iter()
            .map(|(_, speed)| speed.as_str().into())
            .collect(),
    ));
}

impl NativeExportRuntime {
    /// Runs `remap.add`, `remap.clear`, `remap.remove.<point>`,
    /// `remap.freeze.<stretch>` and `remap.speed.<stretch>.<percent>`.
    pub(super) fn remap_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let action = command
            .strip_prefix("remap.")
            .ok_or("Unknown remap action")?;
        let (points, label) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let clip_ref = selection::clip_at(project, ui.get_selected_clip_index())
                .filter(|clip| is_video(project, sequence_id, *clip))
                .ok_or("Select a video clip first")?;
            let clip = project
                .sequences
                .get(&sequence_id)
                .and_then(|sequence| {
                    sequence
                        .tracks
                        .iter()
                        .flat_map(|track| &track.clips)
                        .find(|clip| clip.id == clip_ref.clip_id)
                })
                .ok_or("Select a video clip first")?;
            let current = project.clip_time_remap(clip.id).map(<[_]>::to_vec);
            let base = current
                .clone()
                .or_else(|| line(clip))
                .ok_or("The clip has no length")?;
            let (points, label) = match action.split('.').collect::<Vec<_>>().as_slice() {
                ["add"] => {
                    let local = self
                        .playhead
                        .get()
                        .checked_sub(clip.timeline_start)
                        .map_err(|e| e.to_string())?;
                    let offset = project
                        .clip_source_offset(clip, local)
                        .ok_or("Move the playhead over the clip first")?;
                    let points = with_point(&base, local, offset)
                        .ok_or("Move the playhead inside the clip, off its ends and points")?;
                    (Some(points), "Add time remap point")
                }
                ["clear"] => (None, "Remove time remap"),
                ["remove", index] => {
                    let index = index.parse::<usize>().map_err(|_| "Unknown remap point")?;
                    (without_point(&base, index), "Remove time remap point")
                }
                ["freeze", index] => {
                    let index = index.parse::<usize>().map_err(|_| "Unknown stretch")?;
                    (
                        Some(with_speed(&base, index, RationalTime::ZERO)?),
                        "Freeze frame",
                    )
                }
                ["speed", index, percent] => {
                    let index = index.parse::<usize>().map_err(|_| "Unknown stretch")?;
                    let percent = percent
                        .trim_end_matches('%')
                        .parse::<i64>()
                        .ok()
                        .filter(|percent| (10..=1000).contains(percent))
                        .ok_or("Speed must be a whole percentage from 10 to 1000")?;
                    let speed = RationalTime::new(percent, 100).map_err(|e| e.to_string())?;
                    (Some(with_speed(&base, index, speed)?), "Set stretch speed")
                }
                _ => return Err("Unknown remap action".to_owned()),
            };
            if points == current {
                return Ok(());
            }
            if let Some(problem) = points
                .as_deref()
                .and_then(|points| time_remap_problem(clip, points))
            {
                return Err(format!("Not possible: {problem}"));
            }
            (
                Command::SetClipTimeRemap {
                    sequence_id,
                    track_id: clip_ref.track_id,
                    clip_id: clip.id,
                    points,
                },
                label,
            )
        };
        self.commit_commands(ui, vec![points], label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(t: i64, s: i64) -> RetimePoint {
        RetimePoint {
            timeline_time: RationalTime::from_integer(t),
            source_time: RationalTime::from_integer(s),
        }
    }

    #[test]
    fn points_are_added_speeds_set_and_points_removed() -> Result<(), Box<dyn std::error::Error>> {
        let line = [p(0, 0), p(4, 4)];
        let added = with_point(
            &line,
            RationalTime::from_integer(2),
            RationalTime::from_integer(2),
        )
        .ok_or("not added")?;
        assert_eq!(added, [p(0, 0), p(2, 2), p(4, 4)]);
        assert_eq!(
            with_point(&added, RationalTime::from_integer(2), RationalTime::ZERO),
            None
        );
        assert_eq!(
            with_point(&added, RationalTime::from_integer(4), RationalTime::ZERO),
            None
        );

        // Half speed for the first stretch: the second plays 3 s in 2 s.
        let half = RationalTime::new(1, 2)?;
        assert_eq!(with_speed(&added, 0, half)?, [p(0, 0), p(2, 1), p(4, 4)]);
        // The last stretch moves its start instead.
        assert_eq!(with_speed(&added, 1, half)?, [p(0, 0), p(2, 3), p(4, 4)]);
        assert_eq!(
            with_speed(&added, 0, RationalTime::ZERO)?,
            [p(0, 0), p(2, 0), p(4, 4)]
        );
        assert!(with_speed(&added, 2, half).is_err());

        let three = [p(0, 0), p(1, 1), p(3, 1), p(4, 4)];
        assert_eq!(
            without_point(&three, 2),
            Some(vec![p(0, 0), p(1, 1), p(4, 4)])
        );
        assert_eq!(without_point(&added, 1), None, "only the line is left");
        assert_eq!(without_point(&added, 0), Some(added.clone()), "ends stay");
        Ok(())
    }
}

#[cfg(test)]
#[path = "time_remap_ui_tests.rs"]
mod runtime_tests;
