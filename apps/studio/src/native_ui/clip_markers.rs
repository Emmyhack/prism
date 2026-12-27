//! Clip markers in Studio (`docs/QUESTIONS.md`, "Clip markers"). A clip
//! marker lives on the source media at a source time; Studio draws it on
//! every timeline clip whose source range covers it and on the Source
//! monitor's scrub bar, lists each place it appears on the timeline in the
//! Markers panel, and decides what M marks.

use super::marker_colors_ui::marker_rgb;
use super::{ClipMarkerItem, MarkerFlag, NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{Command, SourceMarkerCommand};
use prism_core::{MarkerId, MediaAssetId};
use prism_project::{Clip, Project};
use prism_timeline::RationalTime;

/// Where a clip covers source time `time`, as a timeline time; `None` when
/// the clip does not cover it.
fn timeline_time(clip: &Clip, time: RationalTime) -> Option<RationalTime> {
    let end = clip.source_start.checked_add(clip.source_duration).ok()?;
    if time < clip.source_start || time >= end {
        return None;
    }
    let offset = time
        .checked_sub(clip.source_start)
        .ok()?
        .checked_mul_ratio(prism_project::NORMAL_SPEED, clip.speed)
        .ok()?;
    clip.timeline_start.checked_add(offset).ok()
}

/// Each place a clip marker appears on the first sequence: (marker, label,
/// timeline time), in timeline order.
pub(super) fn occurrences(project: &Project) -> Vec<(MarkerId, String, RationalTime)> {
    let mut found: Vec<(MarkerId, String, RationalTime)> = project
        .active_sequence()
        .into_iter()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .flat_map(|clip| {
            project
                .media_markers(clip.media_id)
                .into_iter()
                .filter_map(move |marker| {
                    timeline_time(clip, marker.time).map(|at| (marker.id, marker.label.clone(), at))
                })
        })
        .collect();
    found.sort_by(|a, b| (a.2, a.0).cmp(&(b.2, b.0)));
    found
}

/// The source time under `playhead` on the clip where clip marker `id`
/// appears at timeline time `at`; `None` when the playhead is off that clip.
pub(super) fn source_time_under(
    project: &Project,
    id: MarkerId,
    at: RationalTime,
    playhead: RationalTime,
) -> Option<RationalTime> {
    let marker = project.source_marker(id)?;
    let clip = project
        .active_sequence()?
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| {
            clip.media_id == marker.media_id && timeline_time(clip, marker.time) == Some(at)
        })?;
    let end = clip.timeline_end().ok()?;
    if playhead < clip.timeline_start || playhead >= end {
        return None;
    }
    let offset = playhead
        .checked_sub(clip.timeline_start)
        .ok()?
        .checked_mul_ratio(clip.speed, prism_project::NORMAL_SPEED)
        .ok()?;
    clip.source_start.checked_add(offset).ok()
}

/// The clip markers inside `clip`: where each sits (0 to 1 across the clip)
/// and its colour.
pub(super) fn clip_marker_flags(project: &Project, clip: &Clip) -> Vec<MarkerFlag> {
    let length = clip.source_duration.as_seconds_f64();
    if length <= 0.0 {
        return Vec::new();
    }
    project
        .media_markers(clip.media_id)
        .into_iter()
        .filter(|marker| timeline_time(clip, marker.time).is_some())
        .map(|marker| {
            #[allow(clippy::cast_possible_truncation)]
            let at = ((marker.time.as_seconds_f64() - clip.source_start.as_seconds_f64()) / length)
                as f32;
            MarkerFlag {
                at,
                range: marker_range(project.marker_duration(marker.id), length),
                color: marker_rgb(project.marker_color(marker.id)),
            }
        })
        .collect()
}

#[allow(clippy::cast_possible_truncation)]
pub(super) fn marker_range(duration: RationalTime, length: f64) -> f32 {
    if length > 0.0 {
        (duration.as_seconds_f64() / length).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

/// The source playhead's media and source time, from the Source monitor.
fn source_media(ui: &PrismStudio, project: &Project) -> Option<MediaAssetId> {
    let index = usize::try_from(ui.get_selected_media_index()).ok()?;
    project.media.keys().nth(index).copied()
}

/// The Markers panel's clip markers: each place one appears on the first
/// sequence, in timeline order.
pub(super) fn clip_marker_items(
    project: &Project,
    timecode: prism_timeline::Timecode,
    duration: RationalTime,
) -> Vec<ClipMarkerItem> {
    occurrences(project)
        .into_iter()
        .map(|(id, label, at)| ClipMarkerItem {
            comment: project.marker_comment(id).into(),
            duration: super::preview::timing_text(project.marker_duration(id)),
            label: label.into(),
            color: marker_rgb(project.marker_color(id)),
            timecode: super::display_timecode_in(at, timecode).into(),
            #[allow(clippy::cast_possible_truncation)]
            ratio: if duration.is_positive() {
                (at.as_seconds_f64() / duration.as_seconds_f64()) as f32
            } else {
                0.0
            },
        })
        .collect()
}

impl NativeExportRuntime {
    /// Refreshes the clip marker positions on the Source monitor's scrub bar.
    pub(super) fn refresh_source_markers(&self, ui: &PrismStudio) {
        let source_length = self.source_duration.get().as_seconds_f64();
        let project = self.project.borrow();
        let ratios: Vec<MarkerFlag> = project
            .as_ref()
            .and_then(|project| {
                let media_id = source_media(ui, project)?;
                Some(
                    project
                        .media_markers(media_id)
                        .into_iter()
                        .map(|marker| {
                            #[allow(clippy::cast_possible_truncation)]
                            let at = (marker.time.as_seconds_f64() / source_length) as f32;
                            MarkerFlag {
                                at,
                                range: marker_range(
                                    project.marker_duration(marker.id),
                                    source_length,
                                ),
                                color: marker_rgb(project.marker_color(marker.id)),
                            }
                        })
                        .filter(|flag| (0.0..=1.0).contains(&flag.at))
                        .collect(),
                )
            })
            .filter(|_| source_length > 0.0)
            .unwrap_or_default();
        ui.set_source_marker_ratios(super::toolkit::list(ratios));
    }

    /// M: in the Source monitor, marks the source; with the Timeline focused
    /// and a clip selected under the playhead, marks that clip; otherwise
    /// adds a sequence marker.
    pub(super) fn add_marker_here(&self, ui: &PrismStudio) -> Result<(), String> {
        match ui.get_focused_panel().as_str() {
            "upper" if ui.get_source_ready() && !ui.get_inspector_open() => {
                self.add_source_marker(ui)
            }
            "timeline" if ui.get_selected_clip_index() >= 0 && self.playhead_on_selected(ui) => {
                self.add_clip_marker(ui)
            }
            _ => self.add_marker(ui),
        }
    }

    fn playhead_on_selected(&self, ui: &PrismStudio) -> bool {
        let project = self.project.borrow();
        project
            .as_ref()
            .and_then(|project| super::clip_speed::clip_at(project, ui.get_selected_clip_index()))
            .is_some_and(|clip| {
                let playhead = self.playhead.get();
                clip.timeline_end()
                    .is_ok_and(|end| clip.timeline_start <= playhead && playhead < end)
            })
    }

    fn commit_marker(
        &self,
        ui: &PrismStudio,
        media_id: MediaAssetId,
        time: RationalTime,
    ) -> Result<(), String> {
        let number = self
            .project
            .borrow()
            .as_ref()
            .map_or(0, |project| project.source_markers().len())
            + 1;
        self.commit(
            ui,
            Command::SourceMarker(SourceMarkerCommand::Add {
                id: MarkerId::new(),
                media_id,
                time,
                label: format!("Clip marker {number}"),
            }),
            "Add clip marker",
        )?;
        self.refresh_source_markers(ui);
        ui.set_feedback(format!("Added clip marker {number}").into());
        Ok(())
    }

    /// Clip › Add Clip Marker: marks the selected clip at the playhead.
    pub(super) fn add_clip_marker(&self, ui: &PrismStudio) -> Result<(), String> {
        let (media_id, time) = {
            let project = self.project.borrow();
            let clip = project
                .as_ref()
                .and_then(|project| {
                    super::clip_speed::clip_at(project, ui.get_selected_clip_index())
                })
                .ok_or("Select a clip first")?;
            let offset = self
                .playhead
                .get()
                .checked_sub(clip.timeline_start)
                .map_err(|e| e.to_string())?;
            let end = clip.timeline_end().map_err(|e| e.to_string())?;
            if offset.is_negative() || self.playhead.get() >= end {
                return Err("Move the playhead over the selected clip to mark it".to_owned());
            }
            let time = clip
                .source_start
                .checked_add(clip.source_span(offset).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            (clip.media_id, time)
        };
        self.commit_marker(ui, media_id, time)
    }

    /// M in the Source monitor: marks the source at its playhead.
    fn add_source_marker(&self, ui: &PrismStudio) -> Result<(), String> {
        let media_id = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| source_media(ui, project))
            .ok_or("Open a clip in the Source monitor first")?;
        self.commit_marker(ui, media_id, self.source_position.get())
    }

    /// Rename or delete the clip marker selected in the Markers panel.
    pub(super) fn clip_marker_command(
        &self,
        command: &str,
        ui: &PrismStudio,
    ) -> Result<(), String> {
        if command == "clip.add_marker" {
            return self.add_clip_marker(ui);
        }
        let index = usize::try_from(ui.get_selected_clip_marker_index())
            .map_err(|_| "Select a clip marker first".to_owned())?;
        let marker_id = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| occurrences(project).get(index).map(|found| found.0))
            .ok_or("Selected clip marker is unavailable")?;
        let (operation, label) = match command {
            "clip.rename_marker" => (
                SourceMarkerCommand::Rename {
                    marker_id,
                    label: ui.get_clip_marker_label().to_string(),
                },
                "Rename clip marker",
            ),
            "clip.delete_marker" => (
                SourceMarkerCommand::Delete { marker_id },
                "Delete clip marker",
            ),
            _ => return Err("Unknown clip marker action".to_owned()),
        };
        self.commit(ui, Command::SourceMarker(operation), label)?;
        if command == "clip.delete_marker" {
            ui.set_selected_clip_marker_index(-1);
        }
        self.refresh_source_markers(ui);
        Ok(())
    }
}
