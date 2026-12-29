//! `SQLite` persistence adapter for the UI-independent Prism domain model.

use prism_core::{
    ClipId, MarkerId, MediaAssetId, ProjectId, SequenceId, TitleId, TrackId, TransitionId,
};
use prism_project::{
    AnimatedProperty, Clip, ClipTransform, KeyframeInterpolation, Marker, MediaAsset, Project,
    ProjectError, PropertyKeyframe, ProxySourceFingerprint, RestoredProject, RgbaColor, Sequence,
    SequenceCanvas, Title, TitleAlignment, TitleFontWeight, TitleStroke, Track, TrackKind,
    Transition, TransitionAlignment, TransitionKind,
};
use prism_timeline::{RationalTime, TimeError};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::{
    collections::BTreeMap,
    fs::File,
    path::{Path, PathBuf},
};
use thiserror::Error;
use uuid::Uuid;

mod audio;
mod audio_effects;
mod audio_plugins;
mod audio_types;
mod autosave;
mod blend_modes;
mod caption_styles;
mod caption_tracks;
mod captions;
mod clip_enable;
mod clip_groups;
mod clip_pitch;
mod drop_frame;
mod effect_keyframes;
mod effects;
mod field_orders;
mod frame_rates;
mod frame_sampling;
mod holds;
mod integrity;
mod keyframe_ease;
mod links;
mod marker_colors;
mod media_bins;
mod media_log;
mod media_transcripts;
mod multicam;
mod pixel_aspects;
mod schema;
mod source_markers;
mod stabilisation;
mod sync_lock;
mod time_remap;
mod title_animations;
mod title_keyframes;
mod title_shapes;
mod title_styles;
mod track_names;
mod transition_settings;

pub use autosave::{
    AutosaveCandidate, AutosaveResult, AutosaveRetentionReport, AutosaveScheduler, AutosaveSubmit,
    list_autosaves, recover_autosave, retain_autosaves, save_autosave,
};
use schema::{
    check_storage_version, check_writable_storage_version, initialize, upgrade_storage_schema,
    validate_database,
};

const STORAGE_SCHEMA_VERSION: u32 = 77;
type StoredSequences = (
    BTreeMap<SequenceId, Sequence>,
    BTreeMap<SequenceId, RationalTime>,
    BTreeMap<SequenceId, SequenceCanvas>,
);

/// Persistence and stored-data validation failures.
#[derive(Debug, Error)]
pub enum PersistenceError {
    /// `SQLite` operation failed.
    #[error("SQLite error: {0}")]
    Sql(#[from] rusqlite::Error),
    /// Filesystem operation failed.
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    /// Stored identifier was not a UUID.
    #[error("invalid UUID in {field}: {value}")]
    InvalidUuid {
        /// Column or object containing the invalid value.
        field: &'static str,
        /// Invalid stored text.
        value: String,
    },
    /// Stored integer could not fit its domain representation.
    #[error("invalid integer in {field}: {value}")]
    InvalidInteger {
        /// Invalid column.
        field: &'static str,
        /// Invalid stored value.
        value: i64,
    },
    /// Stored enum text was not recognized.
    #[error("invalid value in {field}: {value}")]
    InvalidEnum {
        /// Invalid column.
        field: &'static str,
        /// Invalid stored value.
        value: String,
    },
    /// `SQLite` integrity validation reported corruption.
    #[error("project database integrity check failed: {0}")]
    Integrity(String),
    /// Database contains no project root.
    #[error("project database has no project root")]
    MissingProject,
    /// Stored schema is newer than this build understands.
    #[error("unsupported storage schema {found}; maximum supported is {supported}")]
    UnsupportedStorageSchema {
        /// Stored schema version.
        found: u32,
        /// Maximum supported schema version.
        supported: u32,
    },
    /// The disk filled while saving; the project on disk is unchanged
    /// (`docs/QUESTIONS.md`, "Project integrity (#678)").
    #[error("Not enough disk space to save; the project on disk is unchanged")]
    DiskFull,
    /// Recovery backups never replace an existing artifact.
    #[error("backup already exists: {0}")]
    BackupExists(PathBuf),
    /// Autosave queues must have at least one pending slot.
    #[error("autosave queue capacity must be positive")]
    InvalidAutosaveQueueCapacity,
    /// Stored relationship references a missing parent.
    #[error("stored {child} references missing {parent} {id}")]
    Orphan {
        /// Child object kind.
        child: &'static str,
        /// Parent object kind.
        parent: &'static str,
        /// Missing parent identifier.
        id: String,
    },
    /// Exact stored time was invalid.
    #[error("invalid stored time: {0}")]
    Time(#[from] TimeError),
    /// Restored domain state violated project requirements.
    #[error("invalid restored project: {0}")]
    Project(#[from] ProjectError),
}

/// Saves a complete project to an open `SQLite` connection transactionally.
///
/// # Errors
///
/// Returns [`PersistenceError`] if schema initialization or any write fails.
/// The `SQLite` transaction rolls back automatically on failure.
pub fn save_to_connection(
    connection: &mut Connection,
    project: &Project,
) -> Result<(), PersistenceError> {
    check_writable_storage_version(connection)?;
    upgrade_storage_schema(connection)?;
    initialize(connection)?;
    // `initialize` stamps the schema it began from (41); the upgrades
    // since then bring the stamp to the current one, so a file is never
    // labelled older than it is (#678).
    upgrade_storage_schema(connection)?;
    let transaction = connection.transaction()?;
    clear_project(&transaction)?;
    write_project(&transaction, project)?;
    transaction.commit()?;
    Ok(())
}

/// Loads and validates a complete project from `SQLite`.
///
/// # Errors
///
/// Returns [`PersistenceError`] for unsupported schemas, malformed values,
/// broken relationships, or `SQLite` failures.
pub fn load_from_connection(connection: &Connection) -> Result<Project, PersistenceError> {
    upgrade_storage_schema(connection)?;
    check_storage_version(connection)?;
    validate_database(connection)?;
    let root = read_root(connection)?;
    let media = read_media(connection)?;
    let (mut sequences, sequence_frame_rates, sequence_canvases) = read_sequences(connection)?;
    read_markers(connection, &mut sequences)?;
    read_transitions(connection, &mut sequences)?;
    read_titles(connection, &mut sequences)?;
    read_tracks(connection, &mut sequences)?;
    read_clips(connection, &mut sequences, &media)?;
    let mut clip_keyframes = read_keyframes(connection)?;
    effect_keyframes::read_into(connection, &mut clip_keyframes)?;
    keyframe_ease::apply(connection, &mut clip_keyframes)?;
    let clip_links = links::read_links(connection)?;
    let clip_groups = clip_groups::read(connection)?;
    let mut audio = audio::read_audio(connection)?;
    audio.track_effects = audio_effects::read_tracks(connection)?;
    let sync_off_tracks = sync_lock::read_sync_off(connection)?;
    let source_markers = source_markers::read_source_markers(connection)?;
    let clip_holds = holds::read_clip_holds(connection)?;
    let (captions, caption_tracks) =
        caption_tracks::read(connection, captions::read_captions(connection)?)?;
    let clip_effects = effects::read_clip_effects(connection)?;
    let marker_colors = marker_colors::read_marker_colors(connection)?;
    let luts = effects::read_luts(connection)?;
    let audio_plugins = audio_plugins::read(connection)?;
    let drop_frame_sequences = drop_frame::read(connection)?;
    let clip_audio_effects = audio_effects::read(connection)?;
    let clip_blend_modes = blend_modes::read(connection)?;
    let clip_frame_sampling = frame_sampling::read(connection)?;
    let clip_pitch_follows_speed = clip_pitch::read(connection)?;
    let clip_disabled = clip_enable::read(connection)?;
    let media_transcripts = media_transcripts::read(connection)?;
    let track_names = track_names::read(connection)?;
    let media_field_orders = field_orders::read(connection)?;
    let media_pixel_aspects = pixel_aspects::read(connection)?;
    let media_frame_rates = frame_rates::read(connection)?;
    let transition_settings = transition_settings::read(connection)?;
    let clip_audio_types = audio_types::read(connection)?;
    let clip_time_remaps = time_remap::read(connection)?;
    let mut title_styles = title_styles::read(connection)?;
    title_shapes::read(connection, &mut title_styles)?;
    title_animations::read(connection, &mut title_styles)?;
    title_keyframes::read(connection, &mut title_styles)?;
    Project::restore(RestoredProject {
        id: root.id,
        name: root.name,
        schema_version: root.domain_schema,
        revision: root.revision,
        media,
        sequences,
        sequence_frame_rates,
        sequence_canvases,
        drop_frame_sequences,
        clip_keyframes,
        clip_links,
        clip_groups,
        audio,
        sync_off_tracks,
        source_markers,
        clip_holds,
        captions,
        caption_tracks,
        clip_effects,
        marker_colors,
        marker_durations: marker_colors::read_marker_durations(connection)?,
        marker_comments: marker_colors::read_marker_comments(connection)?,
        luts,
        audio_plugins,
        media_logs: media_log::read(connection)?,
        media_field_orders,
        media_pixel_aspects,
        media_frame_rates,
        stabilisation_analyses: stabilisation::read(connection)?,
        multicam_sources: multicam::read_sources(connection)?,
        clip_angles: multicam::read_clip_angles(connection)?,
        media_bins: media_bins::read(connection)?,
        clip_audio_effects,
        clip_blend_modes,
        clip_frame_sampling,
        clip_pitch_follows_speed,
        clip_disabled,
        media_transcripts,
        track_names,
        transition_settings,
        clip_audio_types,
        clip_time_remaps,
        title_styles,
        caption_styles: caption_styles::read(connection)?,
    })
    .map_err(PersistenceError::from)
}

/// Writes a new database beside the destination and atomically renames it.
///
/// On Unix this also syncs the file and parent directory; on Windows the
/// rename replaces an existing destination (`MoveFileExW` with
/// `MOVEFILE_REPLACE_EXISTING`). A save killed part-way leaves the
/// destination as it was; its temporary is removed by a later save once an
/// hour old. A full disk fails as [`PersistenceError::DiskFull`]
/// (`docs/QUESTIONS.md`, "Project integrity (#678)").
///
/// # Errors
///
/// Returns [`PersistenceError`] if the temporary database cannot be written,
/// synced, validated, or renamed into place.
pub fn save_atomic(project: &Project, path: &Path) -> Result<(), PersistenceError> {
    let temporary = temporary_path(path);
    let result = save_atomic_inner(project, path, &temporary);
    if result.is_err() {
        let _cleanup_result = std::fs::remove_file(&temporary);
    } else {
        integrity::remove_stale_temporaries(path);
    }
    result.map_err(integrity::name_full_disk)
}

/// Writes a recovery backup without replacing an existing backup artifact.
///
/// Callers should choose a unique, versioned destination (for example, one
/// file per autosave revision). The active project is never modified.
///
/// # Errors
///
/// Returns [`PersistenceError::BackupExists`] when the destination already
/// exists, or another persistence error when the atomic write fails.
pub fn save_backup(project: &Project, path: &Path) -> Result<(), PersistenceError> {
    if path.exists() {
        return Err(PersistenceError::BackupExists(path.to_path_buf()));
    }
    save_atomic(project, path)
}

/// Opens and loads a project database from disk. The file is only read:
/// it is copied into memory, where an older project is upgraded, so
/// opening never changes it (`docs/QUESTIONS.md`, "Project integrity
/// (#678)").
///
/// # Errors
///
/// Returns [`PersistenceError`] if the file cannot be opened or validated.
pub fn load(path: &Path) -> Result<Project, PersistenceError> {
    load_from_connection(&integrity::open_copy(path)?)
}

fn save_atomic_inner(
    project: &Project,
    path: &Path,
    temporary: &Path,
) -> Result<(), PersistenceError> {
    let mut connection = Connection::open(temporary)?;
    save_to_connection(&mut connection, project)?;
    connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    connection.close().map_err(|(_, error)| error)?;
    File::open(temporary)?.sync_all()?;
    std::fs::rename(temporary, path)?;
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        File::open(parent)?.sync_all()?;
    }
    Ok(())
}

fn temporary_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("project.prism");
    path.with_file_name(format!(".{file_name}.{}.tmp", Uuid::new_v4()))
}

fn clear_project(transaction: &Transaction<'_>) -> Result<(), rusqlite::Error> {
    transaction.execute_batch(multicam::CLEAR)?;
    transaction.execute_batch(
        "DELETE FROM caption_speaker;
         DELETE FROM title_keyframe;
         DELETE FROM media_transcript_word;
         DELETE FROM media_transcript;
         DELETE FROM clip_disabled;
         DELETE FROM clip_audio_type;
         DELETE FROM clip_blend_mode;
         DELETE FROM clip_audio_effect;
         DELETE FROM track_audio_effect;
         DELETE FROM sequence_drop_frame;
         DELETE FROM audio_plugin_param;
         DELETE FROM audio_plugin;
         DELETE FROM clip_effect_keyframe;
         DELETE FROM media_bin_member;
         DELETE FROM media_bin;
         DELETE FROM media_log;
         DELETE FROM stabilisation_analysis;
         DELETE FROM lut;
         DELETE FROM marker_duration;
         DELETE FROM marker_comment;
         DELETE FROM marker_color;
         DELETE FROM clip_effect;
         DELETE FROM caption_style;
         DELETE FROM caption_own_style;
         DELETE FROM caption_track_style;
         DELETE FROM caption_track_language;
         DELETE FROM caption_track_shown;
         DELETE FROM caption_track_member;
         DELETE FROM caption_track;
         DELETE FROM caption_word;
         DELETE FROM caption;
         DELETE FROM clip_hold;
         DELETE FROM source_marker;
         DELETE FROM track_sync_off;
         DELETE FROM clip_fade;
         DELETE FROM track_audio;
         DELETE FROM track_gain_keyframe;
         DELETE FROM track_audio_automation_mode;
         DELETE FROM track_name;
         DELETE FROM media_field_order;
         DELETE FROM media_pixel_aspect;
         DELETE FROM media_frame_rate;
         DELETE FROM track_submix;
         DELETE FROM audio_submix;
         DELETE FROM sequence_audio;
         DELETE FROM clip_group;
         DELETE FROM clip_link;
         DELETE FROM clip_keyframe;
         DELETE FROM title_shape;
         DELETE FROM title;
         DELETE FROM transition;
         DELETE FROM clip;
         DELETE FROM marker;
         DELETE FROM track;
         DELETE FROM sequence;
         DELETE FROM media;
         DELETE FROM project;",
    )
}

/// Interpret Footage's hand-set field orders (#652), pixel aspects (#656)
/// and frame rates (#668).
fn write_interpretations(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    field_orders::write(transaction, project)?;
    pixel_aspects::write(transaction, project)?;
    frame_rates::write(transaction, project)
}

fn write_project(transaction: &Transaction<'_>, project: &Project) -> Result<(), PersistenceError> {
    transaction.execute(
        "INSERT INTO project(singleton, id, name, domain_schema, revision)
         VALUES(1, ?1, ?2, ?3, ?4)",
        params![
            project.id.as_uuid().to_string(),
            project.name,
            i64::from(project.schema_version),
            to_i64(project.revision(), "revision")?
        ],
    )?;
    for asset in project.media.values() {
        transaction.execute(
            "INSERT INTO media(
                 id, source_path, proxy_path, proxy_source_sha256, proxy_source_bytes
             ) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                asset.id.as_uuid().to_string(),
                asset.source_path,
                asset.proxy_path,
                asset
                    .proxy_source_fingerprint
                    .as_ref()
                    .map(|fingerprint| fingerprint.sha256.as_str()),
                asset
                    .proxy_source_fingerprint
                    .as_ref()
                    .map(|fingerprint| to_i64(fingerprint.byte_length, "proxy_source_bytes"))
                    .transpose()?
            ],
        )?;
    }
    for sequence in project.sequences.values() {
        let frame_rate =
            project
                .sequence_frame_rate(sequence.id)
                .ok_or(PersistenceError::Orphan {
                    child: "sequence settings",
                    parent: "sequence",
                    id: sequence.id.as_uuid().to_string(),
                })?;
        let canvas = project
            .sequence_canvas(sequence.id)
            .ok_or(PersistenceError::Orphan {
                child: "sequence canvas",
                parent: "sequence",
                id: sequence.id.as_uuid().to_string(),
            })?;
        transaction.execute(
            "INSERT INTO sequence(id, name, frame_rate_value, frame_rate_scale, canvas_width, canvas_height)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                sequence.id.as_uuid().to_string(),
                sequence.name,
                frame_rate.value(),
                i64::from(frame_rate.timescale()),
                i64::from(canvas.width),
                i64::from(canvas.height)
            ],
        )?;
        write_markers(transaction, sequence)?;
        write_transitions(transaction, sequence)?;
        write_titles(transaction, sequence)?;
        write_tracks(transaction, sequence)?;
    }
    write_keyframes(transaction, project)?;
    links::write_links(transaction, project)?;
    audio::write_audio(transaction, project)?;
    sync_lock::write_sync_off(transaction, project)?;
    source_markers::write_source_markers(transaction, project)?;
    holds::write_clip_holds(transaction, project)?;
    captions::write_captions(transaction, project)?;
    caption_tracks::write(transaction, project)?;
    caption_styles::write(transaction, project)?;
    effects::write_clip_effects(transaction, project)?;
    marker_colors::write_marker_colors(transaction, project)?;
    marker_colors::write_marker_durations(transaction, project)?;
    marker_colors::write_marker_comments(transaction, project)?;
    effects::write_luts(transaction, project)?;
    effect_keyframes::write(transaction, project)?;
    audio_effects::write(transaction, project)?;
    audio_plugins::write(transaction, project)?;
    drop_frame::write(transaction, project)?;
    write_clip_settings(transaction, project)?;
    track_names::write(transaction, project)?;
    write_interpretations(transaction, project)?;
    transition_settings::write(transaction, project)?;
    audio_types::write(transaction, project)?;
    time_remap::write(transaction, project)?;
    keyframe_ease::write(transaction, project)?;
    title_styles::write(transaction, project)?;
    title_shapes::write(transaction, project)?;
    title_keyframes::write(transaction, project)?;
    title_animations::write(transaction, project)?;
    media_log::write(transaction, project)?;
    stabilisation::write(transaction, project)?;
    multicam::write(transaction, project)?;
    media_bins::write(transaction, project)?;
    Ok(())
}

/// Per-clip settings: blend mode, frame sampling, pitch, enabled, groups.
fn write_clip_settings(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    blend_modes::write(transaction, project)?;
    frame_sampling::write(transaction, project)?;
    clip_pitch::write(transaction, project)?;
    clip_enable::write(transaction, project)?;
    media_transcripts::write(transaction, project)?;
    clip_groups::write(transaction, project)
}

fn write_keyframes(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, keyframes) in project.keyed_clips() {
        // Effect keyframes have their own table (`effect_keyframes`).
        for keyframe in keyframes
            .iter()
            .filter(|keyframe| !matches!(keyframe.property, AnimatedProperty::Effect { .. }))
        {
            transaction.execute(
                "INSERT INTO clip_keyframe(clip_id, property, time_value, time_scale, value, interpolation)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    clip_id.as_uuid().to_string(),
                    property_name(keyframe.property),
                    keyframe.time.value(),
                    i64::from(keyframe.time.timescale()),
                    f64::from(keyframe.value),
                    interpolation_name(keyframe.interpolation),
                ],
            )?;
        }
    }
    Ok(())
}

fn write_markers(
    transaction: &Transaction<'_>,
    sequence: &Sequence,
) -> Result<(), PersistenceError> {
    for (position, marker) in sequence.markers.iter().enumerate() {
        transaction.execute(
            "INSERT INTO marker(id, sequence_id, position, time_value, time_scale, label)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                marker.id.as_uuid().to_string(),
                sequence.id.as_uuid().to_string(),
                to_i64_usize(position, "marker.position")?,
                marker.time.value(),
                i64::from(marker.time.timescale()),
                marker.label,
            ],
        )?;
    }
    Ok(())
}

fn write_transitions(
    transaction: &Transaction<'_>,
    sequence: &Sequence,
) -> Result<(), PersistenceError> {
    for (position, transition) in sequence.transitions.iter().enumerate() {
        transaction.execute(
            "INSERT INTO transition(id, sequence_id, position, outgoing_clip_id, incoming_clip_id, duration_value, duration_scale, alignment, kind)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                transition.id.as_uuid().to_string(),
                sequence.id.as_uuid().to_string(),
                to_i64_usize(position, "transition.position")?,
                transition.outgoing_clip.as_uuid().to_string(),
                transition.incoming_clip.as_uuid().to_string(),
                transition.duration.value(),
                i64::from(transition.duration.timescale()),
                match transition.alignment {
                    TransitionAlignment::StartAtCut => "start_at_cut",
                    TransitionAlignment::Centered => "centered",
                    TransitionAlignment::EndAtCut => "end_at_cut",
                },
                transition.kind.name(),
            ],
        )?;
    }
    Ok(())
}

fn write_titles(
    transaction: &Transaction<'_>,
    sequence: &Sequence,
) -> Result<(), PersistenceError> {
    for (position, title) in sequence.titles.iter().enumerate() {
        let stroke = title.stroke;
        let background = title.background;
        transaction.execute(
            "INSERT INTO title(id, sequence_id, position, text, font_family, font_size, font_weight, alignment,
             fill_red, fill_green, fill_blue, fill_alpha, stroke_red, stroke_green, stroke_blue, stroke_alpha,
             stroke_width, background_red, background_green, background_blue, background_alpha,
             start_value, start_scale, duration_value, duration_scale)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)",
            params![title.id.as_uuid().to_string(), sequence.id.as_uuid().to_string(),
                to_i64_usize(position, "title.position")?, title.text, title.font_family,
                f64::from(title.font_size), match title.font_weight { TitleFontWeight::Regular => "regular", TitleFontWeight::Bold => "bold" },
                match title.alignment { TitleAlignment::Left => "left", TitleAlignment::Center => "center", TitleAlignment::Right => "right" },
                f64::from(title.fill.red), f64::from(title.fill.green), f64::from(title.fill.blue), f64::from(title.fill.alpha),
                stroke.map(|value| f64::from(value.color.red)), stroke.map(|value| f64::from(value.color.green)),
                stroke.map(|value| f64::from(value.color.blue)), stroke.map(|value| f64::from(value.color.alpha)),
                stroke.map(|value| f64::from(value.width)), background.map(|value| f64::from(value.red)),
                background.map(|value| f64::from(value.green)), background.map(|value| f64::from(value.blue)),
                background.map(|value| f64::from(value.alpha)), title.start.value(), i64::from(title.start.timescale()),
                title.duration.value(), i64::from(title.duration.timescale())],
        )?;
    }
    Ok(())
}

fn write_tracks(
    transaction: &Transaction<'_>,
    sequence: &Sequence,
) -> Result<(), PersistenceError> {
    for (track_position, track) in sequence.tracks.iter().enumerate() {
        transaction.execute(
            "INSERT INTO track(id, sequence_id, position, kind, locked, visible, muted)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                track.id.as_uuid().to_string(),
                sequence.id.as_uuid().to_string(),
                to_i64_usize(track_position, "track.position")?,
                match track.kind {
                    TrackKind::Video => "video",
                    TrackKind::Audio => "audio",
                },
                i64::from(track.locked),
                i64::from(track.visible),
                i64::from(track.muted)
            ],
        )?;
        for (clip_position, clip) in track.clips.iter().enumerate() {
            write_clip(transaction, track.id, clip_position, clip)?;
        }
    }
    Ok(())
}

fn write_clip(
    transaction: &Transaction<'_>,
    track_id: TrackId,
    position: usize,
    clip: &Clip,
) -> Result<(), PersistenceError> {
    transaction.execute(
        "INSERT INTO clip(
            id, track_id, position, media_id,
            timeline_value, timeline_scale, source_value, source_scale,
            duration_value, duration_scale, position_x, position_y, scale_x, scale_y,
            rotation_degrees, anchor_x, anchor_y, opacity, crop_left, crop_top,
            crop_right, crop_bottom, speed_value, speed_scale
         ) VALUES(
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
            ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24
         )",
        params![
            clip.id.as_uuid().to_string(),
            track_id.as_uuid().to_string(),
            to_i64_usize(position, "clip.position")?,
            clip.media_id.as_uuid().to_string(),
            clip.timeline_start.value(),
            i64::from(clip.timeline_start.timescale()),
            clip.source_start.value(),
            i64::from(clip.source_start.timescale()),
            clip.source_duration.value(),
            i64::from(clip.source_duration.timescale()),
            clip.transform.position_x,
            clip.transform.position_y,
            clip.transform.scale_x,
            clip.transform.scale_y,
            clip.transform.rotation_degrees,
            clip.transform.anchor_x,
            clip.transform.anchor_y,
            clip.transform.opacity,
            clip.transform.crop_left,
            clip.transform.crop_top,
            clip.transform.crop_right,
            clip.transform.crop_bottom,
            clip.speed.value(),
            i64::from(clip.speed.timescale())
        ],
    )?;
    Ok(())
}

struct RootRow {
    id: ProjectId,
    name: String,
    domain_schema: u32,
    revision: u64,
}

fn read_root(connection: &Connection) -> Result<RootRow, PersistenceError> {
    let raw = connection
        .query_row(
            "SELECT id, name, domain_schema, revision FROM project WHERE singleton = 1",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?
        .ok_or(PersistenceError::MissingProject)?;
    Ok(RootRow {
        id: ProjectId::from_uuid(parse_uuid("project.id", &raw.0)?),
        name: raw.1,
        domain_schema: to_u32(raw.2, "project.domain_schema")?,
        revision: to_u64(raw.3, "project.revision")?,
    })
}

fn read_media(
    connection: &Connection,
) -> Result<BTreeMap<MediaAssetId, MediaAsset>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, source_path, proxy_path, proxy_source_sha256, proxy_source_bytes
             FROM media ORDER BY id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<i64>>(4)?,
        ))
    })?;
    let mut media = BTreeMap::new();
    for row in rows {
        let (raw_id, source_path, proxy_path, proxy_source_sha256, proxy_source_bytes) = row?;
        let proxy_source_fingerprint = match (proxy_source_sha256, proxy_source_bytes) {
            (Some(sha256), Some(byte_length)) => Some(ProxySourceFingerprint {
                sha256,
                byte_length: to_u64(byte_length, "media.proxy_source_bytes")?,
            }),
            (None, None) => None,
            _ => {
                return Err(PersistenceError::Integrity(
                    "proxy source fingerprint columns must both be present or absent".to_owned(),
                ));
            }
        };
        let id = MediaAssetId::from_uuid(parse_uuid("media.id", &raw_id)?);
        media.insert(
            id,
            MediaAsset {
                id,
                source_path,
                proxy_path,
                proxy_source_fingerprint,
            },
        );
    }
    Ok(media)
}

fn read_sequences(connection: &Connection) -> Result<StoredSequences, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, name, frame_rate_value, frame_rate_scale, canvas_width, canvas_height
             FROM sequence ORDER BY id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
        ))
    })?;
    let mut sequences = BTreeMap::new();
    let mut frame_rates = BTreeMap::new();
    let mut canvases = BTreeMap::new();
    for row in rows {
        let (raw_id, name, frame_rate_value, frame_rate_scale, canvas_width, canvas_height) = row?;
        let id = SequenceId::from_uuid(parse_uuid("sequence.id", &raw_id)?);
        let frame_rate = RationalTime::new(
            frame_rate_value,
            to_u32(frame_rate_scale, "sequence.frame_rate_scale")?,
        )?;
        sequences.insert(
            id,
            Sequence {
                id,
                name,
                markers: Vec::new(),
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: Vec::new(),
            },
        );
        frame_rates.insert(id, frame_rate);
        canvases.insert(
            id,
            SequenceCanvas::new(
                to_u32(canvas_width, "sequence.canvas_width")?,
                to_u32(canvas_height, "sequence.canvas_height")?,
            )
            .map_err(ProjectError::from)?,
        );
    }
    Ok((sequences, frame_rates, canvases))
}

fn read_markers(
    connection: &Connection,
    sequences: &mut BTreeMap<SequenceId, Sequence>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, sequence_id, time_value, time_scale, label
         FROM marker ORDER BY sequence_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    for row in rows {
        let (raw_id, raw_sequence_id, time_value, time_scale, label) = row?;
        let sequence_id =
            SequenceId::from_uuid(parse_uuid("marker.sequence_id", &raw_sequence_id)?);
        let sequence = sequences
            .get_mut(&sequence_id)
            .ok_or(PersistenceError::Orphan {
                child: "marker",
                parent: "sequence",
                id: raw_sequence_id,
            })?;
        sequence.markers.push(Marker {
            id: MarkerId::from_uuid(parse_uuid("marker.id", &raw_id)?),
            time: read_time(time_value, time_scale, "marker.time_scale")?,
            label,
        });
    }
    Ok(())
}

fn read_transitions(
    connection: &Connection,
    sequences: &mut BTreeMap<SequenceId, Sequence>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, sequence_id, outgoing_clip_id, incoming_clip_id, duration_value, duration_scale, alignment, kind
         FROM transition ORDER BY sequence_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
        ))
    })?;
    for row in rows {
        let (
            raw_id,
            raw_sequence_id,
            raw_outgoing,
            raw_incoming,
            duration_value,
            duration_scale,
            raw_alignment,
            raw_kind,
        ) = row?;
        let sequence_id =
            SequenceId::from_uuid(parse_uuid("transition.sequence_id", &raw_sequence_id)?);
        let sequence = sequences
            .get_mut(&sequence_id)
            .ok_or(PersistenceError::Orphan {
                child: "transition",
                parent: "sequence",
                id: raw_sequence_id,
            })?;
        sequence.transitions.push(Transition {
            id: TransitionId::from_uuid(parse_uuid("transition.id", &raw_id)?),
            outgoing_clip: ClipId::from_uuid(parse_uuid(
                "transition.outgoing_clip_id",
                &raw_outgoing,
            )?),
            incoming_clip: ClipId::from_uuid(parse_uuid(
                "transition.incoming_clip_id",
                &raw_incoming,
            )?),
            duration: read_time(duration_value, duration_scale, "transition.duration_scale")?,
            alignment: parse_transition_alignment(&raw_alignment)?,
            kind: parse_transition_kind(&raw_kind)?,
        });
    }
    Ok(())
}

#[allow(clippy::type_complexity, clippy::too_many_lines)]
fn read_titles(
    connection: &Connection,
    sequences: &mut BTreeMap<SequenceId, Sequence>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, sequence_id, text, font_family, font_size, font_weight, alignment,
         fill_red, fill_green, fill_blue, fill_alpha, stroke_red, stroke_green, stroke_blue, stroke_alpha,
         stroke_width, background_red, background_green, background_blue, background_alpha,
         start_value, start_scale, duration_value, duration_scale FROM title ORDER BY sequence_id, position")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, f32>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, f32>(7)?,
            row.get::<_, f32>(8)?,
            row.get::<_, f32>(9)?,
            row.get::<_, f32>(10)?,
            row.get::<_, Option<f32>>(11)?,
            row.get::<_, Option<f32>>(12)?,
            row.get::<_, Option<f32>>(13)?,
            row.get::<_, Option<f32>>(14)?,
            row.get::<_, Option<f32>>(15)?,
            row.get::<_, Option<f32>>(16)?,
            row.get::<_, Option<f32>>(17)?,
            row.get::<_, Option<f32>>(18)?,
            row.get::<_, Option<f32>>(19)?,
            row.get::<_, i64>(20)?,
            row.get::<_, i64>(21)?,
            row.get::<_, i64>(22)?,
            row.get::<_, i64>(23)?,
        ))
    })?;
    for row in rows {
        let (
            raw_id,
            raw_sequence_id,
            text,
            font_family,
            font_size,
            font_weight,
            alignment,
            fr,
            fg,
            fb,
            fa,
            sr,
            sg,
            sb,
            sa,
            sw,
            br,
            bg,
            bb,
            ba,
            start_value,
            start_scale,
            duration_value,
            duration_scale,
        ) = row?;
        let sequence_id = SequenceId::from_uuid(parse_uuid("title.sequence_id", &raw_sequence_id)?);
        let sequence = sequences
            .get_mut(&sequence_id)
            .ok_or(PersistenceError::Orphan {
                child: "title",
                parent: "sequence",
                id: raw_sequence_id,
            })?;
        let optional_color = |red, green, blue, alpha| match (red, green, blue, alpha) {
            (Some(red), Some(green), Some(blue), Some(alpha)) => Ok(Some(RgbaColor {
                red,
                green,
                blue,
                alpha,
            })),
            (None, None, None, None) => Ok(None),
            _ => Err(PersistenceError::Integrity(
                "title optional color channels must all be present or absent".to_owned(),
            )),
        };
        let stroke_color = optional_color(sr, sg, sb, sa)?;
        let stroke = match (stroke_color, sw) {
            (Some(color), Some(width)) => Some(TitleStroke { color, width }),
            (None, None) => None,
            _ => {
                return Err(PersistenceError::Integrity(
                    "title stroke color and width must be present together".to_owned(),
                ));
            }
        };
        sequence.titles.push(Title {
            id: TitleId::from_uuid(parse_uuid("title.id", &raw_id)?),
            text,
            font_family,
            font_size,
            font_weight: match font_weight.as_str() {
                "regular" => TitleFontWeight::Regular,
                "bold" => TitleFontWeight::Bold,
                _ => {
                    return Err(PersistenceError::InvalidEnum {
                        field: "title.font_weight",
                        value: font_weight,
                    });
                }
            },
            alignment: match alignment.as_str() {
                "left" => TitleAlignment::Left,
                "center" => TitleAlignment::Center,
                "right" => TitleAlignment::Right,
                _ => {
                    return Err(PersistenceError::InvalidEnum {
                        field: "title.alignment",
                        value: alignment,
                    });
                }
            },
            fill: RgbaColor {
                red: fr,
                green: fg,
                blue: fb,
                alpha: fa,
            },
            stroke,
            background: optional_color(br, bg, bb, ba)?,
            start: read_time(start_value, start_scale, "title.start_scale")?,
            duration: read_time(duration_value, duration_scale, "title.duration_scale")?,
        });
    }
    Ok(())
}

fn read_tracks(
    connection: &Connection,
    sequences: &mut BTreeMap<SequenceId, Sequence>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, sequence_id, kind, locked, visible, muted FROM track ORDER BY sequence_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, bool>(3)?,
            row.get::<_, bool>(4)?,
            row.get::<_, bool>(5)?,
        ))
    })?;
    for row in rows {
        let (raw_id, raw_sequence_id, raw_kind, locked, visible, muted) = row?;
        let sequence_id = SequenceId::from_uuid(parse_uuid("track.sequence_id", &raw_sequence_id)?);
        let sequence = sequences
            .get_mut(&sequence_id)
            .ok_or(PersistenceError::Orphan {
                child: "track",
                parent: "sequence",
                id: raw_sequence_id,
            })?;
        sequence.tracks.push(Track {
            id: TrackId::from_uuid(parse_uuid("track.id", &raw_id)?),
            kind: parse_track_kind(&raw_kind)?,
            clips: Vec::new(),
            locked,
            visible,
            muted,
        });
    }
    Ok(())
}

struct StoredClipRow {
    id: String,
    track_id: String,
    media_id: String,
    timeline_value: i64,
    timeline_scale: i64,
    source_value: i64,
    source_scale: i64,
    duration_value: i64,
    duration_scale: i64,
    transform: ClipTransform,
    speed_value: i64,
    speed_scale: i64,
}

fn read_clips(
    connection: &Connection,
    sequences: &mut BTreeMap<SequenceId, Sequence>,
    media: &BTreeMap<MediaAssetId, MediaAsset>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, track_id, media_id, timeline_value, timeline_scale,
                source_value, source_scale, duration_value, duration_scale,
                position_x, position_y, scale_x, scale_y, rotation_degrees,
                anchor_x, anchor_y, opacity, crop_left, crop_top, crop_right, crop_bottom,
                speed_value, speed_scale
         FROM clip ORDER BY track_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(StoredClipRow {
            id: row.get(0)?,
            track_id: row.get(1)?,
            media_id: row.get(2)?,
            timeline_value: row.get(3)?,
            timeline_scale: row.get(4)?,
            source_value: row.get(5)?,
            source_scale: row.get(6)?,
            duration_value: row.get(7)?,
            duration_scale: row.get(8)?,
            transform: ClipTransform {
                position_x: row.get(9)?,
                position_y: row.get(10)?,
                scale_x: row.get(11)?,
                scale_y: row.get(12)?,
                rotation_degrees: row.get(13)?,
                anchor_x: row.get(14)?,
                anchor_y: row.get(15)?,
                opacity: row.get(16)?,
                crop_left: row.get(17)?,
                crop_top: row.get(18)?,
                crop_right: row.get(19)?,
                crop_bottom: row.get(20)?,
            },
            speed_value: row.get(21)?,
            speed_scale: row.get(22)?,
        })
    })?;
    for row in rows {
        let raw = row?;
        let track_id = TrackId::from_uuid(parse_uuid("clip.track_id", &raw.track_id)?);
        let track = find_track(sequences, track_id).ok_or(PersistenceError::Orphan {
            child: "clip",
            parent: "track",
            id: raw.track_id,
        })?;
        let media_id = MediaAssetId::from_uuid(parse_uuid("clip.media_id", &raw.media_id)?);
        if !media.contains_key(&media_id) {
            return Err(PersistenceError::Orphan {
                child: "clip",
                parent: "media",
                id: raw.media_id,
            });
        }
        track.clips.push(Clip {
            speed: read_time(raw.speed_value, raw.speed_scale, "clip.speed_scale")?,
            id: ClipId::from_uuid(parse_uuid("clip.id", &raw.id)?),
            media_id,
            timeline_start: read_time(
                raw.timeline_value,
                raw.timeline_scale,
                "clip.timeline_scale",
            )?,
            source_start: read_time(raw.source_value, raw.source_scale, "clip.source_scale")?,
            source_duration: read_time(
                raw.duration_value,
                raw.duration_scale,
                "clip.duration_scale",
            )?,
            transform: raw.transform,
        });
    }
    Ok(())
}

fn read_keyframes(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, Vec<PropertyKeyframe>>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT clip_id, property, time_value, time_scale, value, interpolation
         FROM clip_keyframe ORDER BY clip_id, property, time_value * 1.0 / time_scale",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, f32>(4)?,
            row.get::<_, String>(5)?,
        ))
    })?;
    let mut keyframes: BTreeMap<ClipId, Vec<PropertyKeyframe>> = BTreeMap::new();
    for row in rows {
        let (raw_clip_id, property, time_value, time_scale, value, interpolation) = row?;
        let clip_id = ClipId::from_uuid(parse_uuid("clip_keyframe.clip_id", &raw_clip_id)?);
        keyframes
            .entry(clip_id)
            .or_default()
            .push(PropertyKeyframe {
                property: parse_property(&property)?,
                time: read_time(time_value, time_scale, "clip_keyframe.time_scale")?,
                value,
                interpolation: parse_interpolation(&interpolation)?,
            });
    }
    for values in keyframes.values_mut() {
        values.sort_by_key(|keyframe| (keyframe.property, keyframe.time));
    }
    Ok(keyframes)
}

const fn property_name(property: AnimatedProperty) -> &'static str {
    match property {
        AnimatedProperty::PositionX => "position_x",
        AnimatedProperty::PositionY => "position_y",
        AnimatedProperty::ScaleX => "scale_x",
        AnimatedProperty::ScaleY => "scale_y",
        AnimatedProperty::Rotation => "rotation",
        AnimatedProperty::Opacity => "opacity",
        AnimatedProperty::AudioGain => "audio_gain",
        // Never written to `clip_keyframe`; see `effect_keyframes`.
        AnimatedProperty::Effect { .. } => "effect",
    }
}

fn parse_property(value: &str) -> Result<AnimatedProperty, PersistenceError> {
    match value {
        "position_x" => Ok(AnimatedProperty::PositionX),
        "position_y" => Ok(AnimatedProperty::PositionY),
        "scale_x" => Ok(AnimatedProperty::ScaleX),
        "scale_y" => Ok(AnimatedProperty::ScaleY),
        "rotation" => Ok(AnimatedProperty::Rotation),
        "opacity" => Ok(AnimatedProperty::Opacity),
        "audio_gain" => Ok(AnimatedProperty::AudioGain),
        _ => Err(PersistenceError::InvalidEnum {
            field: "clip_keyframe.property",
            value: value.to_owned(),
        }),
    }
}

const fn interpolation_name(interpolation: KeyframeInterpolation) -> &'static str {
    match interpolation {
        KeyframeInterpolation::Hold => "hold",
        KeyframeInterpolation::Linear => "linear",
        KeyframeInterpolation::EaseIn => "ease_in",
        KeyframeInterpolation::EaseOut => "ease_out",
        // The ease itself is in `clip_keyframe_ease`; older copies of Prism
        // read the nearest built-in ease.
        KeyframeInterpolation::EaseInOut | KeyframeInterpolation::Bezier(_) => "ease_in_out",
    }
}

fn parse_interpolation(value: &str) -> Result<KeyframeInterpolation, PersistenceError> {
    match value {
        "hold" => Ok(KeyframeInterpolation::Hold),
        "linear" => Ok(KeyframeInterpolation::Linear),
        "ease_in" => Ok(KeyframeInterpolation::EaseIn),
        "ease_out" => Ok(KeyframeInterpolation::EaseOut),
        "ease_in_out" => Ok(KeyframeInterpolation::EaseInOut),
        _ => Err(PersistenceError::InvalidEnum {
            field: "clip_keyframe.interpolation",
            value: value.to_owned(),
        }),
    }
}

fn find_track(
    sequences: &mut BTreeMap<SequenceId, Sequence>,
    track_id: TrackId,
) -> Option<&mut Track> {
    sequences.values_mut().find_map(|sequence| {
        sequence
            .tracks
            .iter_mut()
            .find(|track| track.id == track_id)
    })
}

fn parse_track_kind(value: &str) -> Result<TrackKind, PersistenceError> {
    match value {
        "video" => Ok(TrackKind::Video),
        "audio" => Ok(TrackKind::Audio),
        _ => Err(PersistenceError::InvalidEnum {
            field: "track.kind",
            value: value.to_owned(),
        }),
    }
}

fn parse_transition_kind(value: &str) -> Result<TransitionKind, PersistenceError> {
    TransitionKind::from_name(value).ok_or_else(|| PersistenceError::InvalidEnum {
        field: "transition.kind",
        value: value.to_owned(),
    })
}

fn parse_transition_alignment(value: &str) -> Result<TransitionAlignment, PersistenceError> {
    match value {
        "start_at_cut" => Ok(TransitionAlignment::StartAtCut),
        "centered" => Ok(TransitionAlignment::Centered),
        "end_at_cut" => Ok(TransitionAlignment::EndAtCut),
        _ => Err(PersistenceError::InvalidEnum {
            field: "transition.alignment",
            value: value.to_owned(),
        }),
    }
}

fn read_time(
    value: i64,
    scale: i64,
    field: &'static str,
) -> Result<RationalTime, PersistenceError> {
    RationalTime::new(value, to_u32(scale, field)?).map_err(PersistenceError::from)
}

fn parse_uuid(field: &'static str, value: &str) -> Result<Uuid, PersistenceError> {
    Uuid::parse_str(value).map_err(|_| PersistenceError::InvalidUuid {
        field,
        value: value.to_owned(),
    })
}

fn to_i64(value: u64, field: &'static str) -> Result<i64, PersistenceError> {
    i64::try_from(value).map_err(|_| PersistenceError::InvalidInteger {
        field,
        value: i64::MAX,
    })
}

fn to_i64_usize(value: usize, field: &'static str) -> Result<i64, PersistenceError> {
    i64::try_from(value).map_err(|_| PersistenceError::InvalidInteger {
        field,
        value: i64::MAX,
    })
}

fn to_u32(value: i64, field: &'static str) -> Result<u32, PersistenceError> {
    u32::try_from(value).map_err(|_| PersistenceError::InvalidInteger { field, value })
}

fn to_u64(value: i64, field: &'static str) -> Result<u64, PersistenceError> {
    u64::try_from(value).map_err(|_| PersistenceError::InvalidInteger { field, value })
}

#[cfg(test)]
mod audio_tests;
#[cfg(test)]
mod ease_style_tests;
#[cfg(test)]
mod effect_mask_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod nest_tests;
#[cfg(test)]
mod point_feather_tests;
#[cfg(test)]
mod tests;
