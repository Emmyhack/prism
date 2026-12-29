//! Timeline rubber bands (`docs/QUESTIONS.md`, "Timeline rubber bands
//! (#698)" and "Track volume lane (#700)"): the selected clip's Opacity or
//! Volume, or an audio track's volume automation, drawn as a line, dragged
//! up or down, with keyframes added by Ctrl/⌘-click, moved in time and
//! value, and deleted by Alt/Option-click.

use super::timeline_keyframes::drag_time;
use super::{NativeExportRuntime, PrismStudio, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipRef, Command};
use prism_core::SequenceId;
use prism_effects::{AutomationCurve, Keyframe};
use prism_project::{
    AnimatedProperty, Clip, KeyframeInterpolation, Project, PropertyKeyframe, TrackGainKeyframe,
    TrackKind,
};
use prism_timeline::RationalTime;

/// The quietest volume the band shows above silence, in dB.
pub(super) const FLOOR_DB: f32 = -40.0;
/// The loudest volume the band reaches, in dB.
pub(super) const CEILING_DB: f32 = 15.0;

/// How a band's values are counted and shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    /// Gain by decibels from [`FLOOR_DB`] to [`CEILING_DB`], silence at
    /// the bottom.
    Decibels,
    /// A fraction shown as a percentage, to the whole percent.
    Percent,
    /// Output pixels, whole.
    Pixels,
    /// Degrees, to a tenth.
    Degrees,
    /// An effect setting, to a thousandth of its range.
    Plain,
}

/// How a band maps its property's values to heights (#698, #716): the
/// property's range from bottom to top, and its name.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BandScale {
    unit: Unit,
    low: f32,
    high: f32,
    name: String,
}

impl BandScale {
    /// Volume, by decibels.
    pub(super) fn volume() -> Self {
        Self::new(Unit::Decibels, 0.0, 1.0, "Volume")
    }

    /// Opacity, 0 to 100%.
    pub(super) fn opacity() -> Self {
        Self::new(Unit::Percent, 0.0, 1.0, "Opacity")
    }

    fn new(unit: Unit, low: f32, high: f32, name: &str) -> Self {
        Self {
            unit,
            low,
            high,
            name: name.to_owned(),
        }
    }

    /// The scale of `property` on `clip`: transforms by their usual range
    /// (position a frame either way), effect settings by theirs; `None`
    /// for an effect setting the clip lacks.
    pub(super) fn of(
        project: &Project,
        sequence_id: SequenceId,
        clip: &Clip,
        property: AnimatedProperty,
    ) -> Option<Self> {
        let canvas = project.sequence_canvas(sequence_id);
        #[allow(clippy::cast_precision_loss)]
        let (width, height) = canvas.map_or((1920.0, 1080.0), |canvas| {
            (canvas.width as f32, canvas.height as f32)
        });
        Some(match property {
            AnimatedProperty::AudioGain => Self::volume(),
            AnimatedProperty::Opacity => Self::opacity(),
            AnimatedProperty::PositionX => Self::new(Unit::Pixels, -width, width, "Position X"),
            AnimatedProperty::PositionY => Self::new(Unit::Pixels, -height, height, "Position Y"),
            AnimatedProperty::ScaleX => Self::new(Unit::Percent, 0.01, 4.0, "Scale X"),
            AnimatedProperty::ScaleY => Self::new(Unit::Percent, 0.01, 4.0, "Scale Y"),
            AnimatedProperty::Rotation => Self::new(Unit::Degrees, -360.0, 360.0, "Rotation"),
            AnimatedProperty::Effect { effect, setting } => {
                let (effect, setting) = (usize::from(effect), usize::from(setting));
                let (name, low, high) = project
                    .clip_effects(clip.id)
                    .get(effect)
                    .and_then(|found| super::effects_ui::ranges(&found.kind).get(setting).cloned())
                    .or_else(|| {
                        project
                            .clip_audio_effects(clip.id)
                            .get(effect)
                            .and_then(|found| found.kind.ranges().get(setting).copied())
                            .map(|(name, low, high)| (name.to_owned(), low, high))
                    })?;
                Self::new(Unit::Plain, low, high, &name)
            }
        })
    }

    /// The property's name, such as "Opacity" or an effect setting's.
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// How high `value` sits, from 0 (bottom) to 1 (top).
    pub(super) fn height(&self, value: f32) -> f32 {
        match self.unit {
            Unit::Decibels if value <= 0.0 => 0.0,
            Unit::Decibels => {
                ((20.0 * value.log10() - FLOOR_DB) / (CEILING_DB - FLOOR_DB)).clamp(0.0, 1.0)
            }
            _ if self.high > self.low => {
                ((value - self.low) / (self.high - self.low)).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    /// The value at `height` (0 to 1), rounded as the unit is shown.
    pub(super) fn value_at(&self, height: f32) -> f32 {
        let height = height.clamp(0.0, 1.0);
        let raw = self.low + height * (self.high - self.low);
        let rounded = match self.unit {
            Unit::Decibels if height <= 0.0 => return 0.0,
            Unit::Decibels => {
                let db = FLOOR_DB + height * (CEILING_DB - FLOOR_DB);
                return 10_f32.powf((db * 10.0).round() / 10.0 / 20.0);
            }
            Unit::Percent => (raw * 100.0).round() / 100.0,
            Unit::Pixels => raw.round(),
            Unit::Degrees => (raw * 10.0).round() / 10.0,
            Unit::Plain => {
                let step = (self.high - self.low) / 1000.0;
                if step > 0.0 {
                    (raw / step).round() * step
                } else {
                    raw
                }
            }
        };
        rounded.clamp(self.low, self.high)
    }

    /// "Opacity 65%", "Volume −6.0 dB", "Rotation 45.0°" or "Blur 2.5".
    pub(super) fn label(&self, value: f32) -> String {
        let name = &self.name;
        match self.unit {
            Unit::Decibels if value <= 0.0 => format!("{name} −∞ dB"),
            Unit::Decibels => {
                let db = 20.0 * value.log10();
                let text = format!("{:.1}", db.abs());
                let sign = if db < -0.05 {
                    "−"
                } else if db > 0.05 {
                    "+"
                } else {
                    ""
                };
                format!("{name} {sign}{text} dB")
            }
            Unit::Percent => format!("{name} {:.0}%", value * 100.0),
            Unit::Pixels => format!("{name} {value:.0} px"),
            Unit::Degrees => format!("{name} {value:.1}°"),
            Unit::Plain => format!("{name} {value:.2}"),
        }
    }
}

/// What a band belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum BandTarget {
    /// The timeline clip at this index, in timeline order; across the clip.
    Clip(i32),
    /// The track at this display row of the timeline; across the sequence.
    Track(usize),
}

/// One point of a band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BandKey {
    /// Its place across the band, 0 to 1.
    pub(super) ratio: f32,
    /// Its time: clip-local for a clip, sequence time for a track.
    pub(super) time: RationalTime,
    pub(super) value: f32,
}

/// A band: its property, level without keyframes, keyframes, and values
/// sampled across a stretch of it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Band {
    pub(super) property: AnimatedProperty,
    /// How its values map to heights, and their name.
    pub(super) scale: BandScale,
    /// The value with no keyframes.
    pub(super) level: f32,
    /// Its keyframes in time order.
    pub(super) keys: Vec<BandKey>,
    /// The value at evenly spaced places from `from` to `to` across the
    /// band, following each keyframe's ease.
    pub(super) samples: Vec<f32>,
    pub(super) from: f32,
    pub(super) to: f32,
}

/// The clip at `index` (timeline order) with its sequence.
fn located(project: &Project, index: i32) -> Result<(SequenceId, ClipRef, &Clip), String> {
    let sequence_id = super::effects_ui::first_sequence(project)?;
    let reference = selection::clip_at(project, index).ok_or("Select a clip first")?;
    let clip = project.sequences[&sequence_id]
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == reference.clip_id)
        .ok_or("That clip is no longer in the sequence")?;
    Ok((sequence_id, reference, clip))
}

/// The audio track at display `row` with its sequence and the sequence's
/// length.
fn located_track(
    project: &Project,
    row: usize,
) -> Result<(SequenceId, prism_core::TrackId, RationalTime), String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let track = super::track_layout::placements(&sequence.tracks)
        .iter()
        .position(|placement| placement.row == row)
        .and_then(|index| sequence.tracks.get(index))
        .ok_or("That track is gone")?;
    if track.kind != TrackKind::Audio {
        return Err("Only audio tracks have a volume lane".to_owned());
    }
    let length = sequence.duration().map_err(|error| error.to_string())?;
    if !length.is_positive() {
        return Err("The sequence is empty".to_owned());
    }
    Ok((sequence.id, track.id, length))
}

/// The track gain at sequence time `at`: its automation, else its fader.
fn track_gain(project: &Project, track_id: prism_core::TrackId, at: RationalTime) -> f32 {
    let points = project
        .track_gain_keyframes(track_id)
        .iter()
        .map(|point| Keyframe {
            time: point.time,
            value: point.value,
            interpolation: point.interpolation,
        });
    AutomationCurve::from_keyframes(points)
        .ok()
        .and_then(|curve| curve.evaluate(at))
        .unwrap_or_else(|| project.track_audio(track_id).gain)
}

fn keyframe_command(
    sequence_id: SequenceId,
    reference: ClipRef,
    keyframe: PropertyKeyframe,
) -> Command {
    Command::SetClipKeyframe {
        sequence_id,
        track_id: reference.track_id,
        clip_id: reference.clip_id,
        property: keyframe.property,
        time: keyframe.time,
        value: keyframe.value,
        interpolation: keyframe.interpolation,
    }
}

/// Replaces a track's whole curve with `points` in one automation pass.
fn track_curve_command(
    project: &Project,
    sequence_id: SequenceId,
    track_id: prism_core::TrackId,
    mut points: Vec<TrackGainKeyframe>,
) -> Command {
    points.sort_by_key(|point| point.time);
    let end = project
        .track_gain_keyframes(track_id)
        .iter()
        .chain(&points)
        .map(|point| point.time)
        .max()
        .unwrap_or(RationalTime::ZERO);
    Command::WriteTrackGainAutomation {
        sequence_id,
        track_id,
        start: RationalTime::ZERO,
        end,
        points,
    }
}

/// `time` as a place across a band `length` long.
#[allow(clippy::cast_possible_truncation)]
fn ratio_of(time: RationalTime, length: RationalTime) -> f32 {
    let length = length.as_seconds_f64();
    if length > 0.0 {
        (time.as_seconds_f64() / length) as f32
    } else {
        0.0
    }
}

/// The time `ratio` across a band `length` long names, to the frame.
fn time_of(length: RationalTime, frame: RationalTime, ratio: f32) -> Result<RationalTime, String> {
    drag_time(length, frame, ratio)
}

/// `property` on `clip` without keyframes: its transform, its effect's
/// setting, or unity volume.
fn static_level(project: &Project, clip: &Clip, property: AnimatedProperty) -> f32 {
    let transform = clip.transform;
    match property {
        AnimatedProperty::PositionX => transform.position_x,
        AnimatedProperty::PositionY => transform.position_y,
        AnimatedProperty::ScaleX => transform.scale_x,
        AnimatedProperty::ScaleY => transform.scale_y,
        AnimatedProperty::Rotation => transform.rotation_degrees,
        AnimatedProperty::Opacity => transform.opacity,
        AnimatedProperty::AudioGain => 1.0,
        AnimatedProperty::Effect { effect, setting } => project
            .clip_effects(clip.id)
            .get(usize::from(effect))
            .map(|found| found.kind.values())
            .or_else(|| {
                project
                    .clip_audio_effects(clip.id)
                    .get(usize::from(effect))
                    .map(|found| found.kind.values())
            })
            .and_then(|values| values.get(usize::from(setting)).copied())
            .unwrap_or(0.0),
    }
}

/// The command that sets `property` on `clip` to `value` without
/// keyframes: its transform or its effect's setting; volume as one point
/// at the start, which holds.
fn level_command(
    project: &Project,
    sequence_id: SequenceId,
    reference: ClipRef,
    clip: &Clip,
    property: AnimatedProperty,
    value: f32,
) -> Result<Command, String> {
    let mut transform = clip.transform;
    let field = match property {
        AnimatedProperty::PositionX => &mut transform.position_x,
        AnimatedProperty::PositionY => &mut transform.position_y,
        AnimatedProperty::ScaleX => &mut transform.scale_x,
        AnimatedProperty::ScaleY => &mut transform.scale_y,
        AnimatedProperty::Rotation => &mut transform.rotation_degrees,
        AnimatedProperty::Opacity => &mut transform.opacity,
        AnimatedProperty::AudioGain => {
            return Ok(keyframe_command(
                sequence_id,
                reference,
                PropertyKeyframe {
                    property,
                    time: RationalTime::ZERO,
                    value,
                    interpolation: KeyframeInterpolation::Linear,
                },
            ));
        }
        AnimatedProperty::Effect { effect, setting } => {
            return effect_level_command(project, sequence_id, reference, (effect, setting), value);
        }
    };
    *field = value;
    Ok(Command::SetClipTransform {
        sequence_id,
        track_id: reference.track_id,
        clip_id: reference.clip_id,
        transform,
    })
}

/// The command that sets setting `setting` of the clip's effect `effect`
/// (video or audio) to `value`.
fn effect_level_command(
    project: &Project,
    sequence_id: SequenceId,
    reference: ClipRef,
    (effect, setting): (u8, u8),
    value: f32,
) -> Result<Command, String> {
    let gone = || "That effect is no longer on the clip".to_owned();
    let (effect, setting) = (usize::from(effect), usize::from(setting));
    let changed = |mut values: Vec<f32>| {
        *values.get_mut(setting)? = value;
        Some(values)
    };
    let mut video = project.clip_effects(reference.clip_id).to_vec();
    if let Some(found) = video.get_mut(effect) {
        found.kind = changed(found.kind.values())
            .and_then(|values| found.kind.with_values(&values))
            .ok_or_else(gone)?;
        return Ok(Command::SetClipEffects {
            sequence_id,
            track_id: reference.track_id,
            clip_id: reference.clip_id,
            effects: video,
        });
    }
    let mut audio = project.clip_audio_effects(reference.clip_id).to_vec();
    let found = audio.get_mut(effect).ok_or_else(gone)?;
    found.kind = changed(found.kind.values())
        .and_then(|values| found.kind.with_values(&values))
        .ok_or_else(gone)?;
    Ok(Command::SetClipAudioEffects {
        sequence_id,
        track_id: reference.track_id,
        clip_id: reference.clip_id,
        effects: audio,
    })
}

impl NativeExportRuntime {
    /// What the clip at `index` can show as its rubber band (#716), as
    /// Effect Controls names them: its volume, or its transform; then its
    /// effects' settings.
    pub(super) fn band_choices(&self, index: i32) -> Vec<(String, String)> {
        let project = self.project.borrow();
        let Some(project) = project.as_ref() else {
            return Vec::new();
        };
        let Ok((sequence_id, reference, clip)) = located(project, index) else {
            return Vec::new();
        };
        let audio = project.sequences[&sequence_id]
            .tracks
            .iter()
            .find(|track| track.id == reference.track_id)
            .is_some_and(|track| track.kind == TrackKind::Audio);
        let basic: &[AnimatedProperty] = if audio {
            &[AnimatedProperty::AudioGain]
        } else {
            &[
                AnimatedProperty::Opacity,
                AnimatedProperty::PositionX,
                AnimatedProperty::PositionY,
                AnimatedProperty::ScaleX,
                AnimatedProperty::ScaleY,
                AnimatedProperty::Rotation,
            ]
        };
        let effects: Vec<usize> = if audio {
            project
                .clip_audio_effects(clip.id)
                .iter()
                .map(|effect| effect.kind.values().len())
                .collect()
        } else {
            project
                .clip_effects(clip.id)
                .iter()
                .map(|effect| effect.kind.values().len())
                .collect()
        };
        let settings = effects.into_iter().enumerate().flat_map(|(effect, count)| {
            (0..count).filter_map(move |setting| {
                Some(AnimatedProperty::Effect {
                    effect: u8::try_from(effect).ok()?,
                    setting: u8::try_from(setting).ok()?,
                })
            })
        });
        basic
            .iter()
            .copied()
            .chain(settings)
            .filter_map(|property| {
                let scale = BandScale::of(project, sequence_id, clip, property)?;
                Some((
                    super::timeline_keyframes::property_id(property),
                    scale.name().to_owned(),
                ))
            })
            .collect()
    }

    /// `value` of `target`'s `property` as its band names it, such as
    /// "Opacity 65%".
    fn band_label(&self, target: BandTarget, property: AnimatedProperty, value: f32) -> String {
        let scale = match target {
            BandTarget::Track(_) => Some(BandScale::volume()),
            BandTarget::Clip(index) => self.project.borrow().as_ref().and_then(|project| {
                let (sequence_id, _, clip) = located(project, index).ok()?;
                BandScale::of(project, sequence_id, clip, property)
            }),
        };
        scale.unwrap_or_else(BandScale::opacity).label(value)
    }

    /// The band of `property` on `target`, sampled at `samples` places
    /// (at least two) from `from` to `to` across it.
    pub(super) fn band(
        &self,
        target: BandTarget,
        property: AnimatedProperty,
        (from, to): (f32, f32),
        samples: usize,
    ) -> Option<Band> {
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let (from, to) = (
            from.clamp(0.0, 1.0),
            to.clamp(0.0, 1.0).max(from.clamp(0.0, 1.0)),
        );
        let last = samples.max(2) - 1;
        // The time at a place across a band `length` long, to the frame and
        // inside it.
        let frame = self.frame_duration();
        let inside = |length: RationalTime, ratio: f32| {
            drag_time(length, frame, ratio).unwrap_or(RationalTime::ZERO)
        };
        #[allow(clippy::cast_precision_loss)]
        let places = (0..=last).map(|step| from + (to - from) * step as f32 / last as f32);
        match target {
            BandTarget::Clip(index) => {
                let (sequence_id, _, clip) = located(project, index).ok()?;
                let scale = BandScale::of(project, sequence_id, clip, property)?;
                let length = clip.timeline_duration().ok()?;
                let keys = project
                    .clip_keyframes(clip.id)
                    .iter()
                    .filter(|key| key.property == property)
                    .map(|key| BandKey {
                        ratio: ratio_of(key.time, length),
                        time: key.time,
                        value: key.value,
                    })
                    .collect();
                let samples = places
                    .map(|ratio| {
                        project.evaluate_clip_property(clip, property, inside(length, ratio))
                    })
                    .collect();
                Some(Band {
                    property,
                    scale,
                    level: static_level(project, clip, property),
                    keys,
                    samples,
                    from,
                    to,
                })
            }
            BandTarget::Track(row) => {
                let (_, track_id, length) = located_track(project, row).ok()?;
                let keys = project
                    .track_gain_keyframes(track_id)
                    .iter()
                    .map(|point| BandKey {
                        ratio: ratio_of(point.time, length),
                        time: point.time,
                        value: point.value,
                    })
                    .collect();
                let samples = places
                    .map(|ratio| track_gain(project, track_id, inside(length, ratio)))
                    .collect();
                Some(Band {
                    property: AnimatedProperty::AudioGain,
                    scale: BandScale::volume(),
                    level: project.track_audio(track_id).gain,
                    keys,
                    samples,
                    from,
                    to,
                })
            }
        }
    }

    /// Sets the whole band's level, with no keyframes: a clip's opacity in
    /// its transform; volume as one point at the start, which holds.
    pub(super) fn set_band_level(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        value: f32,
    ) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            match target {
                BandTarget::Track(row) => {
                    let (sequence_id, track_id, _) = located_track(project, row)?;
                    track_curve_command(
                        project,
                        sequence_id,
                        track_id,
                        vec![TrackGainKeyframe {
                            time: RationalTime::ZERO,
                            value,
                            interpolation: KeyframeInterpolation::Linear,
                        }],
                    )
                }
                BandTarget::Clip(index) => {
                    let (sequence_id, reference, clip) = located(project, index)?;
                    level_command(project, sequence_id, reference, clip, property, value)?
                }
            }
        };
        let shown = self.band_label(target, property, value);
        self.commit_commands(ui, vec![command], &shown)?;
        ui.set_feedback(shown.into());
        Ok(())
    }

    /// Rewrites `target`'s keyframes of `property` with `edit`, in one
    /// undoable step labelled `label`.
    fn edit_band(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        label: &str,
        edit: impl FnOnce(RationalTime, &mut Vec<BandKey>) -> Result<(), String>,
    ) -> Result<(), String> {
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let band = self
                .band(target, property, (0.0, 1.0), 2)
                .ok_or("Nothing to edit there")?;
            let mut keys = band.keys.clone();
            match target {
                BandTarget::Clip(index) => {
                    let (sequence_id, reference, clip) = located(project, index)?;
                    let length = clip
                        .timeline_duration()
                        .map_err(|error| error.to_string())?;
                    edit(length, &mut keys)?;
                    let stored: Vec<PropertyKeyframe> = project
                        .clip_keyframes(clip.id)
                        .iter()
                        .filter(|key| key.property == property)
                        .copied()
                        .collect();
                    let mut commands: Vec<Command> = stored
                        .iter()
                        .filter(|old| !keys.iter().any(|key| key.time == old.time))
                        .map(|old| Command::DeleteClipKeyframe {
                            sequence_id,
                            track_id: reference.track_id,
                            clip_id: reference.clip_id,
                            property,
                            time: old.time,
                        })
                        .collect();
                    for key in &keys {
                        let interpolation = stored
                            .iter()
                            .find(|old| old.time == key.time)
                            .map_or(KeyframeInterpolation::Linear, |old| old.interpolation);
                        let unchanged = stored.iter().any(|old| {
                            old.time == key.time && old.value.to_bits() == key.value.to_bits()
                        });
                        if !unchanged {
                            commands.push(keyframe_command(
                                sequence_id,
                                reference,
                                PropertyKeyframe {
                                    property,
                                    time: key.time,
                                    value: key.value,
                                    interpolation,
                                },
                            ));
                        }
                    }
                    commands
                }
                BandTarget::Track(row) => {
                    let (sequence_id, track_id, length) = located_track(project, row)?;
                    edit(length, &mut keys)?;
                    let stored = project.track_gain_keyframes(track_id);
                    let points = keys
                        .iter()
                        .map(|key| TrackGainKeyframe {
                            time: key.time,
                            value: key.value,
                            interpolation: stored
                                .iter()
                                .find(|old| old.time == key.time)
                                .map_or(KeyframeInterpolation::Linear, |old| old.interpolation),
                        })
                        .collect();
                    vec![track_curve_command(project, sequence_id, track_id, points)]
                }
            }
        };
        if commands.is_empty() {
            return Ok(());
        }
        self.commit_commands(ui, commands, label)
    }

    /// Gives the keyframes at `changes`' times their new values.
    pub(super) fn set_band_keys(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        changes: &[(RationalTime, f32)],
    ) -> Result<(), String> {
        self.edit_band(ui, target, property, "Change keyframe values", |_, keys| {
            for (time, value) in changes {
                let key = keys
                    .iter_mut()
                    .find(|key| key.time == *time)
                    .ok_or("Keyframe unavailable")?;
                key.value = *value;
            }
            Ok(())
        })?;
        if let Some((_, value)) = changes.first() {
            ui.set_feedback(self.band_label(target, property, *value).into());
        }
        Ok(())
    }

    /// Moves the keyframe at `time` to `ratio` across the band (to the
    /// frame) with `value`.
    pub(super) fn move_band_key(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        time: RationalTime,
        ratio: f32,
        value: f32,
    ) -> Result<(), String> {
        let frame = self.frame_duration();
        self.edit_band(ui, target, property, "Move keyframe", |length, keys| {
            let to = time_of(length, frame, ratio)?;
            if to != time && keys.iter().any(|key| key.time == to) {
                return Err("A keyframe already exists at that time".to_owned());
            }
            let key = keys
                .iter_mut()
                .find(|key| key.time == time)
                .ok_or("Keyframe unavailable")?;
            key.time = to;
            key.value = value;
            Ok(())
        })?;
        ui.set_feedback(self.band_label(target, property, value).into());
        Ok(())
    }

    /// Adds a keyframe at `ratio` across the band (to the frame), at the
    /// band's value there.
    pub(super) fn add_band_key(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        ratio: f32,
    ) -> Result<(), String> {
        let frame = self.frame_duration();
        let value = std::cell::Cell::new(0.0);
        let at_time = |time: RationalTime| -> Option<f32> {
            let project = self.project.borrow();
            let project = project.as_ref()?;
            Some(match target {
                BandTarget::Clip(index) => {
                    let (_, _, clip) = located(project, index).ok()?;
                    project.evaluate_clip_property(clip, property, time)
                }
                BandTarget::Track(row) => {
                    let (_, track_id, _) = located_track(project, row).ok()?;
                    track_gain(project, track_id, time)
                }
            })
        };
        // Read the value before the edit borrows the project.
        let length = match target {
            BandTarget::Clip(index) => {
                let project = self.project.borrow();
                let project = project.as_ref().ok_or("Open a project first")?;
                located(project, index)?
                    .2
                    .timeline_duration()
                    .map_err(|error| error.to_string())?
            }
            BandTarget::Track(row) => {
                let project = self.project.borrow();
                let project = project.as_ref().ok_or("Open a project first")?;
                located_track(project, row)?.2
            }
        };
        let time = time_of(length, frame, ratio)?;
        value.set(at_time(time).ok_or("Nothing to edit there")?);
        self.edit_band(ui, target, property, "Add keyframe", |length, keys| {
            if keys.iter().any(|key| key.time == time) {
                return Err("A keyframe already exists there".to_owned());
            }
            keys.push(BandKey {
                ratio: ratio_of(time, length),
                time,
                value: value.get(),
            });
            keys.sort_by_key(|key| key.time);
            Ok(())
        })?;
        ui.set_feedback(
            format!(
                "Added a keyframe · {}",
                self.band_label(target, property, value.get())
            )
            .into(),
        );
        Ok(())
    }

    /// The clip at `index`'s keyframe of `property` at `time`.
    pub(super) fn clip_band_keyframe(
        &self,
        index: i32,
        property: AnimatedProperty,
        time: RationalTime,
    ) -> Result<PropertyKeyframe, String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let (_, _, clip) = located(project, index)?;
        project
            .clip_keyframes(clip.id)
            .iter()
            .find(|stored| stored.property == property && stored.time == time)
            .copied()
            .ok_or_else(|| "Keyframe unavailable".to_owned())
    }

    /// Deletes the keyframe at `time` (Alt/Option-click).
    pub(super) fn delete_band_key(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        time: RationalTime,
    ) -> Result<(), String> {
        self.edit_band(ui, target, property, "Delete keyframe", |_, keys| {
            let before = keys.len();
            keys.retain(|key| key.time != time);
            if keys.len() == before {
                return Err("Keyframe unavailable".to_owned());
            }
            Ok(())
        })?;
        ui.set_feedback("Deleted the keyframe".into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{BandScale, Unit};

    #[test]
    fn heights_map_opacity_and_decibels() {
        let (opacity, volume) = (BandScale::opacity(), BandScale::volume());
        assert!((opacity.height(0.65) - 0.65).abs() < 1e-6);
        assert!((opacity.value_at(0.654) - 0.65).abs() < 1e-6);
        // 0 dB sits 40/55 of the way up; the bottom is silence.
        assert!((volume.height(1.0) - 40.0 / 55.0).abs() < 1e-6);
        assert!(volume.height(0.0).abs() < f32::EPSILON);
        assert!(volume.value_at(0.0).abs() < f32::EPSILON);
        let half = volume.value_at(34.0 / 55.0);
        assert!((20.0 * half.log10() + 6.0).abs() < 1e-3, "−6 dB");
        assert_eq!(volume.label(half), "Volume −6.0 dB");
        assert_eq!(volume.label(1.0), "Volume 0.0 dB");
        assert_eq!(volume.label(0.0), "Volume −∞ dB");
        assert_eq!(opacity.label(0.65), "Opacity 65%");
    }

    #[test]
    fn other_properties_span_their_ranges() {
        let position = BandScale::new(Unit::Pixels, -1920.0, 1920.0, "Position X");
        assert!((position.height(0.0) - 0.5).abs() < 1e-6);
        assert!((position.value_at(0.75) - 960.0).abs() < 1e-3);
        assert_eq!(position.label(-12.0), "Position X -12 px");
        let rotation = BandScale::new(Unit::Degrees, -360.0, 360.0, "Rotation");
        assert!((rotation.value_at(0.5625) - 45.0).abs() < 1e-3);
        assert_eq!(rotation.label(45.0), "Rotation 45.0°");
        let scale = BandScale::new(Unit::Percent, 0.01, 4.0, "Scale X");
        assert!((scale.value_at(0.0) - 0.01).abs() < 1e-6, "never zero");
        let blur = BandScale::new(Unit::Plain, 0.0, 50.0, "Blur");
        assert!((blur.value_at(0.0501) - 2.5).abs() < 1e-3);
        assert_eq!(blur.label(2.5), "Blur 2.50");
    }
}
