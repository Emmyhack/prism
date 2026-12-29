//! `SQLite` storage schema creation, migrations and version/integrity checks.

use super::audio::AUDIO_TABLES;
use super::captions::{CAPTION_TABLE, CAPTION_WORD_TABLE};
use super::effects::{CLIP_EFFECT_LIMITS_NEXT, CLIP_EFFECT_PARAMS, CLIP_EFFECT_TABLE, LUT_TABLE};
use super::holds::CLIP_HOLD_TABLE;
use super::links::CLIP_LINK_TABLE;
use super::marker_colors::MARKER_COLOR_TABLE;
use super::source_markers::SOURCE_MARKER_TABLE;
use super::sync_lock::SYNC_OFF_TABLE;
use super::{Connection, OptionalExtension, PersistenceError, STORAGE_SCHEMA_VERSION};

#[allow(clippy::too_many_lines)]
pub(super) fn initialize(connection: &Connection) -> Result<(), PersistenceError> {
    connection.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = DELETE;
         CREATE TABLE IF NOT EXISTS project (
             singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
             id TEXT NOT NULL,
             name TEXT NOT NULL,
             domain_schema INTEGER NOT NULL,
             revision INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS media (
             id TEXT PRIMARY KEY,
             source_path TEXT NOT NULL,
             proxy_path TEXT,
             proxy_source_sha256 TEXT,
             proxy_source_bytes INTEGER
         );
         CREATE TABLE IF NOT EXISTS sequence (
             id TEXT PRIMARY KEY,
             name TEXT NOT NULL,
             frame_rate_value INTEGER NOT NULL DEFAULT 30 CHECK(frame_rate_value > 0),
             frame_rate_scale INTEGER NOT NULL DEFAULT 1 CHECK(frame_rate_scale > 0),
             canvas_width INTEGER NOT NULL DEFAULT 1920 CHECK(canvas_width > 0),
             canvas_height INTEGER NOT NULL DEFAULT 1080 CHECK(canvas_height > 0)
         );
         CREATE TABLE IF NOT EXISTS track (
             id TEXT PRIMARY KEY,
             sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
             position INTEGER NOT NULL,
             kind TEXT NOT NULL CHECK(kind IN ('video', 'audio')),
             locked INTEGER NOT NULL CHECK(locked IN (0, 1)),
             visible INTEGER NOT NULL DEFAULT 1 CHECK(visible IN (0, 1)),
             muted INTEGER NOT NULL DEFAULT 0 CHECK(muted IN (0, 1)),
             UNIQUE(sequence_id, position)
         );
         CREATE TABLE IF NOT EXISTS marker (
             id TEXT PRIMARY KEY,
             sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
             position INTEGER NOT NULL,
             time_value INTEGER NOT NULL,
             time_scale INTEGER NOT NULL CHECK(time_scale > 0),
             label TEXT NOT NULL,
             UNIQUE(sequence_id, position)
         );
         CREATE TABLE IF NOT EXISTS transition (
             id TEXT PRIMARY KEY,
             sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
             position INTEGER NOT NULL,
             outgoing_clip_id TEXT NOT NULL,
             incoming_clip_id TEXT NOT NULL,
             duration_value INTEGER NOT NULL CHECK(duration_value > 0),
             duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
             alignment TEXT NOT NULL DEFAULT 'centered' CHECK(alignment IN ('start_at_cut', 'centered', 'end_at_cut')),
             kind TEXT NOT NULL CHECK(kind IN ('dissolve', 'dip_to_black', 'dip_to_white', 'dip_to_color', 'wipe', 'push', 'slide', 'iris_round', 'iris_box', 'clock_wipe', 'constant_power', 'constant_gain', 'exponential_fade')),
             UNIQUE(sequence_id, position)
         );
         CREATE TABLE IF NOT EXISTS title (
             id TEXT PRIMARY KEY,
             sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
             position INTEGER NOT NULL,
             text TEXT NOT NULL,
             font_family TEXT NOT NULL,
             font_size REAL NOT NULL CHECK(font_size > 0),
             font_weight TEXT NOT NULL CHECK(font_weight IN ('regular', 'bold')),
             alignment TEXT NOT NULL CHECK(alignment IN ('left', 'center', 'right')),
             fill_red REAL NOT NULL, fill_green REAL NOT NULL, fill_blue REAL NOT NULL, fill_alpha REAL NOT NULL,
             stroke_red REAL, stroke_green REAL, stroke_blue REAL, stroke_alpha REAL, stroke_width REAL,
             background_red REAL, background_green REAL, background_blue REAL, background_alpha REAL,
             start_value INTEGER NOT NULL,
             start_scale INTEGER NOT NULL CHECK(start_scale > 0),
             duration_value INTEGER NOT NULL CHECK(duration_value > 0),
             duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
             UNIQUE(sequence_id, position)
         );
         CREATE TABLE IF NOT EXISTS clip (
             id TEXT PRIMARY KEY,
             track_id TEXT NOT NULL REFERENCES track(id) ON DELETE CASCADE,
             position INTEGER NOT NULL,
             media_id TEXT NOT NULL REFERENCES media(id),
             timeline_value INTEGER NOT NULL,
             timeline_scale INTEGER NOT NULL CHECK(timeline_scale > 0),
             source_value INTEGER NOT NULL,
             source_scale INTEGER NOT NULL CHECK(source_scale > 0),
             duration_value INTEGER NOT NULL CHECK(duration_value > 0),
             duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
             position_x REAL NOT NULL DEFAULT 0,
             position_y REAL NOT NULL DEFAULT 0,
             scale_x REAL NOT NULL DEFAULT 1 CHECK(scale_x > 0),
             scale_y REAL NOT NULL DEFAULT 1 CHECK(scale_y > 0),
             rotation_degrees REAL NOT NULL DEFAULT 0,
             anchor_x REAL NOT NULL DEFAULT 0.5 CHECK(anchor_x >= 0 AND anchor_x <= 1),
             anchor_y REAL NOT NULL DEFAULT 0.5 CHECK(anchor_y >= 0 AND anchor_y <= 1),
             opacity REAL NOT NULL DEFAULT 1 CHECK(opacity >= 0 AND opacity <= 1),
             crop_left REAL NOT NULL DEFAULT 0 CHECK(crop_left >= 0 AND crop_left <= 1),
             crop_top REAL NOT NULL DEFAULT 0 CHECK(crop_top >= 0 AND crop_top <= 1),
             crop_right REAL NOT NULL DEFAULT 0 CHECK(crop_right >= 0 AND crop_right <= 1),
             crop_bottom REAL NOT NULL DEFAULT 0 CHECK(crop_bottom >= 0 AND crop_bottom <= 1),
             speed_value INTEGER NOT NULL DEFAULT 1 CHECK(speed_value > 0),
             speed_scale INTEGER NOT NULL DEFAULT 1 CHECK(speed_scale > 0),
             UNIQUE(track_id, position)
         );
         CREATE TABLE IF NOT EXISTS clip_keyframe (
             clip_id TEXT NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
             property TEXT NOT NULL CHECK(property IN ('position_x', 'position_y', 'scale_x', 'scale_y', 'rotation', 'opacity', 'audio_gain')),
             time_value INTEGER NOT NULL CHECK(time_value >= 0),
             time_scale INTEGER NOT NULL CHECK(time_scale > 0),
             value REAL NOT NULL,
             interpolation TEXT NOT NULL CHECK(interpolation IN ('hold', 'linear', 'ease_in', 'ease_out', 'ease_in_out')),
             PRIMARY KEY(clip_id, property, time_value, time_scale)
         );",
    )?;
    connection.execute_batch(CLIP_LINK_TABLE)?;
    connection.execute_batch(AUDIO_TABLES)?;
    connection.execute_batch(SYNC_OFF_TABLE)?;
    connection.execute_batch(SOURCE_MARKER_TABLE)?;
    connection.execute_batch(CLIP_HOLD_TABLE)?;
    connection.execute_batch(CAPTION_TABLE)?;
    connection.execute_batch(CAPTION_WORD_TABLE)?;
    connection.execute_batch(CLIP_EFFECT_TABLE)?;
    connection.execute_batch(MARKER_COLOR_TABLE)?;
    add_effect_params(connection)?;
    add_limits_next(connection)?;
    connection.execute_batch(LUT_TABLE)?;
    connection.execute_batch(super::media_log::TABLE)?;
    connection.execute_batch(super::stabilisation::TABLE)?;
    connection.execute_batch(super::multicam::TABLES)?;
    connection.execute_batch(super::frame_sampling::TABLE)?;
    connection.execute_batch(super::clip_pitch::TABLE)?;
    connection.execute_batch(super::clip_groups::TABLE)?;
    add_audio_effect_columns(connection)?;
    connection.execute_batch(super::effect_keyframes::EFFECT_KEYFRAME_TABLE)?;
    connection.execute_batch(super::audio_effects::TABLE)?;
    connection.execute_batch(super::audio_effects::TRACK_TABLE)?;
    connection.execute_batch(super::marker_colors::MARKER_DURATION_TABLE)?;
    connection.execute_batch(super::marker_colors::MARKER_COMMENT_TABLE)?;
    connection.execute_batch(super::media_bins::TABLES)?;
    connection.execute_batch(super::blend_modes::TABLE)?;
    connection.execute_batch(super::audio_types::TABLE)?;
    connection.execute_batch(super::time_remap::TABLE)?;
    connection.execute_batch(super::keyframe_ease::TABLE)?;
    connection.execute_batch(super::title_styles::TABLE)?;
    connection.execute_batch(super::title_shapes::TABLE)?;
    connection.execute_batch(super::title_keyframes::TABLE)?;
    connection.execute_batch(super::media_transcripts::TABLES)?;
    connection.execute_batch(super::captions::SPEAKER_TABLE)?;
    connection.execute_batch(super::caption_styles::TABLE)?;
    connection.execute_batch(super::caption_tracks::TABLES)?;
    connection.execute_batch(super::caption_tracks::SHOWN_TABLE)?;
    connection.execute_batch(super::caption_tracks::LANGUAGE_TABLE)?;
    connection.execute_batch(super::caption_styles::TRACK_TABLE)?;
    connection.execute_batch(super::caption_styles::CAPTION_TABLE)?;
    super::caption_styles::add_font_columns(connection)?;
    connection.execute_batch(super::audio_plugins::TABLES)?;
    super::audio_plugins::add_plugin_columns(connection)?;
    connection.execute_batch(super::drop_frame::TABLE)?;
    connection.execute_batch(super::track_names::TABLE)?;
    connection.execute_batch(super::field_orders::TABLE)?;
    connection.execute_batch(super::pixel_aspects::TABLE)?;
    connection.execute_batch(super::frame_rates::TABLE)?;
    connection.execute_batch(super::clip_enable::TABLE)?;
    connection.execute_batch(super::transition_settings::TABLE)?;
    connection.execute_batch(super::title_animations::TABLE)?;
    connection.execute_batch("PRAGMA user_version = 41;")?;
    Ok(())
}

#[allow(clippy::too_many_lines)]
pub(super) fn upgrade_storage_schema(connection: &Connection) -> Result<(), PersistenceError> {
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 1 {
        connection.execute_batch(
            "ALTER TABLE track ADD COLUMN visible INTEGER NOT NULL DEFAULT 1 CHECK(visible IN (0, 1));
             ALTER TABLE track ADD COLUMN muted INTEGER NOT NULL DEFAULT 0 CHECK(muted IN (0, 1));
             PRAGMA user_version = 2;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 2 {
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS marker (
                 id TEXT PRIMARY KEY,
                 sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
                 position INTEGER NOT NULL,
                 time_value INTEGER NOT NULL,
                 time_scale INTEGER NOT NULL CHECK(time_scale > 0),
                 label TEXT NOT NULL,
                 UNIQUE(sequence_id, position)
             );
             PRAGMA user_version = 3;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 3 {
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS transition (
                 id TEXT PRIMARY KEY,
                 sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
                 position INTEGER NOT NULL,
                 outgoing_clip_id TEXT NOT NULL,
                 incoming_clip_id TEXT NOT NULL,
                 duration_value INTEGER NOT NULL CHECK(duration_value > 0),
                 duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
                 kind TEXT NOT NULL CHECK(kind IN ('dissolve')),
                 UNIQUE(sequence_id, position)
             );
             PRAGMA user_version = 4;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 4 {
        connection.execute_batch(
            "ALTER TABLE media ADD COLUMN proxy_path TEXT;
             PRAGMA user_version = 5;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 5 {
        connection.execute_batch(
            "ALTER TABLE media ADD COLUMN proxy_source_sha256 TEXT;
             ALTER TABLE media ADD COLUMN proxy_source_bytes INTEGER;
             PRAGMA user_version = 6;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 6 {
        connection.execute_batch(
            "ALTER TABLE sequence ADD COLUMN frame_rate_value INTEGER NOT NULL DEFAULT 30 CHECK(frame_rate_value > 0);
             ALTER TABLE sequence ADD COLUMN frame_rate_scale INTEGER NOT NULL DEFAULT 1 CHECK(frame_rate_scale > 0);
             PRAGMA user_version = 7;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 7 {
        connection.execute_batch(
            "ALTER TABLE transition ADD COLUMN alignment TEXT NOT NULL DEFAULT 'centered' CHECK(alignment IN ('start_at_cut', 'centered', 'end_at_cut'));
             PRAGMA user_version = 8;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 8 {
        connection.execute_batch(
            "ALTER TABLE clip ADD COLUMN position_x REAL NOT NULL DEFAULT 0;
             ALTER TABLE clip ADD COLUMN position_y REAL NOT NULL DEFAULT 0;
             ALTER TABLE clip ADD COLUMN scale_x REAL NOT NULL DEFAULT 1 CHECK(scale_x > 0);
             ALTER TABLE clip ADD COLUMN scale_y REAL NOT NULL DEFAULT 1 CHECK(scale_y > 0);
             ALTER TABLE clip ADD COLUMN rotation_degrees REAL NOT NULL DEFAULT 0;
             ALTER TABLE clip ADD COLUMN anchor_x REAL NOT NULL DEFAULT 0.5 CHECK(anchor_x >= 0 AND anchor_x <= 1);
             ALTER TABLE clip ADD COLUMN anchor_y REAL NOT NULL DEFAULT 0.5 CHECK(anchor_y >= 0 AND anchor_y <= 1);
             ALTER TABLE clip ADD COLUMN opacity REAL NOT NULL DEFAULT 1 CHECK(opacity >= 0 AND opacity <= 1);
             ALTER TABLE clip ADD COLUMN crop_left REAL NOT NULL DEFAULT 0 CHECK(crop_left >= 0 AND crop_left <= 1);
             ALTER TABLE clip ADD COLUMN crop_top REAL NOT NULL DEFAULT 0 CHECK(crop_top >= 0 AND crop_top <= 1);
             ALTER TABLE clip ADD COLUMN crop_right REAL NOT NULL DEFAULT 0 CHECK(crop_right >= 0 AND crop_right <= 1);
             ALTER TABLE clip ADD COLUMN crop_bottom REAL NOT NULL DEFAULT 0 CHECK(crop_bottom >= 0 AND crop_bottom <= 1);
             PRAGMA user_version = 9;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 9 {
        connection.execute_batch(
            "CREATE TABLE title (
                 id TEXT PRIMARY KEY,
                 sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
                 position INTEGER NOT NULL,
                 text TEXT NOT NULL,
                 font_family TEXT NOT NULL,
                 font_size REAL NOT NULL CHECK(font_size > 0),
                 font_weight TEXT NOT NULL CHECK(font_weight IN ('regular', 'bold')),
                 alignment TEXT NOT NULL CHECK(alignment IN ('left', 'center', 'right')),
                 fill_red REAL NOT NULL, fill_green REAL NOT NULL, fill_blue REAL NOT NULL, fill_alpha REAL NOT NULL,
                 stroke_red REAL, stroke_green REAL, stroke_blue REAL, stroke_alpha REAL, stroke_width REAL,
                 background_red REAL, background_green REAL, background_blue REAL, background_alpha REAL,
                 start_value INTEGER NOT NULL,
                 start_scale INTEGER NOT NULL CHECK(start_scale > 0),
                 duration_value INTEGER NOT NULL CHECK(duration_value > 0),
                 duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
                 UNIQUE(sequence_id, position)
             );
             PRAGMA user_version = 10;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 10 {
        connection.execute_batch(
            "ALTER TABLE sequence ADD COLUMN canvas_width INTEGER NOT NULL DEFAULT 1920 CHECK(canvas_width > 0);
             ALTER TABLE sequence ADD COLUMN canvas_height INTEGER NOT NULL DEFAULT 1080 CHECK(canvas_height > 0);
             PRAGMA user_version = 11;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 11 {
        connection.execute_batch(
            "CREATE TABLE clip_keyframe (
                 clip_id TEXT NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
                 property TEXT NOT NULL CHECK(property IN ('position_x', 'position_y', 'scale_x', 'scale_y', 'rotation', 'opacity', 'audio_gain')),
                 time_value INTEGER NOT NULL CHECK(time_value >= 0),
                 time_scale INTEGER NOT NULL CHECK(time_scale > 0),
                 value REAL NOT NULL,
                 interpolation TEXT NOT NULL CHECK(interpolation IN ('hold', 'linear', 'ease_in', 'ease_out', 'ease_in_out')),
                 PRIMARY KEY(clip_id, property, time_value, time_scale)
             );
             PRAGMA user_version = 12;",
        )?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 12 {
        // Existing projects have no links; the new table starts empty.
        connection.execute_batch(CLIP_LINK_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 13;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 13 {
        // Existing projects have neutral audio controls; the tables start empty.
        connection.execute_batch(AUDIO_TABLES)?;
        connection.execute_batch("PRAGMA user_version = 14;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 14 {
        // Clip speed: existing clips play at normal speed. Columns that are
        // already there (a file that had its version lowered) are kept.
        let has_speed: bool = connection.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('clip') WHERE name = 'speed_value'",
            [],
            |row| row.get(0),
        )?;
        if !has_speed {
            connection.execute_batch(
                "ALTER TABLE clip ADD COLUMN speed_value INTEGER NOT NULL DEFAULT 1 CHECK(speed_value > 0);
                 ALTER TABLE clip ADD COLUMN speed_scale INTEGER NOT NULL DEFAULT 1 CHECK(speed_scale > 0);",
            )?;
        }
        connection.execute_batch("PRAGMA user_version = 15;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 15 {
        // Sync-lock: every existing track stays locked; the table starts empty.
        connection.execute_batch(SYNC_OFF_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 16;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 16 {
        // Clip markers: existing projects have none; the table starts empty.
        connection.execute_batch(SOURCE_MARKER_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 17;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 17 {
        // Frame hold: existing clips play normally; the table starts empty.
        connection.execute_batch(CLIP_HOLD_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 18;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 18 {
        // Captions: existing projects have none; the table starts empty.
        connection.execute_batch(CAPTION_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 19;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 19 {
        // Video effects: existing clips have none; the table starts empty.
        connection.execute_batch(CLIP_EFFECT_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 20;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 20 {
        // Marker colours: every existing marker stays amber; the table starts empty.
        connection.execute_batch(MARKER_COLOR_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 21;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 21 {
        // Colour Wheels and Curves keep their values in a new column; every
        // existing effect leaves it empty. A table made by the v19 to v20
        // step of this same upgrade may already have it.
        add_effect_params(connection)?;
        connection.execute_batch("PRAGMA user_version = 22;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 22 {
        // LUTs: existing projects have none; the table starts empty.
        connection.execute_batch(LUT_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 23;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 23 {
        connection.execute_batch(super::media_log::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 24;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if matches!(version, 24 | 25) {
        add_audio_effect_columns(connection)?;
        connection.execute_batch("PRAGMA user_version = 26;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 26 {
        // Effect keyframes: existing projects have none; the table starts empty.
        connection.execute_batch(super::effect_keyframes::EFFECT_KEYFRAME_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 27;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 27 {
        // Audio clip effects: existing clips have none; the table starts empty.
        connection.execute_batch(super::audio_effects::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 28;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 28 {
        // The existing effect keyframe table now supports audio clip parameters.
        connection.execute_batch("PRAGMA user_version = 29;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 29 {
        // Older six-value wheel rows are extended with neutral brightness on read.
        connection.execute_batch("PRAGMA user_version = 30;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 30 {
        connection.execute_batch(super::marker_colors::MARKER_DURATION_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 31;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 31 {
        connection.execute_batch(super::marker_colors::MARKER_COMMENT_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 32;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 32 {
        connection.execute_batch(super::media_bins::TABLES)?;
        connection.execute_batch("PRAGMA user_version = 33;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 33 {
        // Blend modes: every existing clip stays Normal; the table starts empty.
        connection.execute_batch(super::blend_modes::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 34;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 34 {
        // Audio clip types: every existing clip is untyped; the table starts empty.
        connection.execute_batch(super::audio_types::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 35;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 35 {
        // Time remaps: every existing clip plays at its constant speed.
        connection.execute_batch(super::time_remap::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 36;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 36 {
        // Path masks of several shapes: their `params` may start with a
        // shapes word. Every existing path mask is one shape, so no row
        // changes.
        connection.execute_batch("PRAGMA user_version = 37;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 37 {
        // Auto-ducking: no track is voice and none ducks.
        add_audio_effect_columns(connection)?;
        connection.execute_batch("PRAGMA user_version = 38;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 38 {
        // Custom keyframe eases: every existing keyframe keeps its built-in
        // ease; the table starts empty.
        connection.execute_batch(super::keyframe_ease::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 39;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 39 {
        // Title styles: every existing title is plain; the table starts empty.
        connection.execute_batch(super::title_styles::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 40;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 40 {
        let has_custom_fields: bool = connection.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('media_log') WHERE name = 'custom_fields_json'",
            [],
            |row| row.get(0),
        )?;
        if !has_custom_fields {
            connection.execute_batch(
                "ALTER TABLE media_log ADD COLUMN custom_fields_json TEXT NOT NULL DEFAULT '{}'",
            )?;
        }
        connection.execute_batch("PRAGMA user_version = 41;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 41 {
        connection.execute_batch("CREATE TABLE IF NOT EXISTS audio_submix (id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 8), name TEXT NOT NULL, gain REAL NOT NULL, pan REAL NOT NULL); CREATE TABLE IF NOT EXISTS track_submix (track_id TEXT PRIMARY KEY REFERENCES track(id) ON DELETE CASCADE, submix_id INTEGER NOT NULL REFERENCES audio_submix(id) ON DELETE CASCADE); PRAGMA user_version = 42;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 42 {
        connection.execute_batch("CREATE TABLE IF NOT EXISTS track_audio_automation_mode (track_id TEXT PRIMARY KEY REFERENCES track(id) ON DELETE CASCADE, mode TEXT NOT NULL CHECK(mode IN ('touch', 'latch', 'write'))); CREATE TABLE IF NOT EXISTS track_gain_keyframe (track_id TEXT NOT NULL REFERENCES track(id) ON DELETE CASCADE, time_value INTEGER NOT NULL CHECK(time_value >= 0), time_scale INTEGER NOT NULL CHECK(time_scale > 0), gain REAL NOT NULL, interpolation TEXT NOT NULL CHECK(interpolation IN ('hold', 'linear')), PRIMARY KEY(track_id, time_value, time_scale)); PRAGMA user_version = 43;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 43 {
        // Media labels: every existing asset is unlabelled.
        let has_label: bool = connection.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('media_log') WHERE name = 'label'",
            [],
            |row| row.get(0),
        )?;
        if !has_label {
            connection.execute_batch(
                "ALTER TABLE media_log ADD COLUMN label TEXT CHECK(label IS NULL OR label IN ('amber', 'red', 'rose', 'violet', 'blue', 'cyan', 'green', 'yellow'))",
            )?;
        }
        connection.execute_batch("PRAGMA user_version = 44;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 44 {
        // Audio crossfades: transitions may also be the three audio kinds.
        // SQLite cannot widen a CHECK in place, so the table is rebuilt.
        // Older test files may lack the table, and rows are copied as they
        // are, so foreign keys are checked again only once it is rebuilt.
        rebuild_transitions(
            connection,
            "constant_power",
            "'dissolve', 'constant_power', 'constant_gain', 'exponential_fade'",
        )?;
        connection.execute_batch("PRAGMA user_version = 45;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 45 {
        // Shapes in titles: every existing title has none.
        connection.execute_batch(super::title_shapes::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 46;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 46 {
        // Masks that limit an effect: every existing mask cuts the clip.
        add_limits_next(connection)?;
        connection.execute_batch("PRAGMA user_version = 47;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 47 {
        // Track inserts: every existing track has none.
        connection.execute_batch(super::audio_effects::TRACK_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 48;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 48 {
        // Word timing: existing captions have none.
        connection.execute_batch(CAPTION_WORD_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 49;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 49 {
        // Caption styles: existing sequences keep the standard look.
        connection.execute_batch(super::caption_styles::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 50;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 50 {
        // Caption tracks: existing sequences keep one default track.
        connection.execute_batch(super::caption_tracks::TABLES)?;
        connection.execute_batch("PRAGMA user_version = 51;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 51 {
        // A caption track shown with the active one: none in older projects.
        connection.execute_batch(super::caption_tracks::SHOWN_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 52;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 52 {
        // Caption track languages: none set in older projects.
        connection.execute_batch(super::caption_tracks::LANGUAGE_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 53;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 53 {
        // Caption track styles: every track uses its sequence's style.
        connection.execute_batch(super::caption_styles::TRACK_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 54;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 54 {
        // Captions' own styles: every caption uses its track's style.
        connection.execute_batch(super::caption_styles::CAPTION_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 55;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 55 {
        // Dip transitions: transitions may also dip to black or white.
        rebuild_transitions(connection, "dip_to_black", TRANSITION_KINDS)?;
        connection.execute_batch("PRAGMA user_version = 56;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 56 {
        // Wipe, push and slide: transitions may also move, with their
        // direction and softness beside them.
        rebuild_transitions(connection, "slide", TRANSITION_KINDS)?;
        connection.execute_batch(super::transition_settings::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 57;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 57 {
        // Animated titles and line shapes: titles may move, shapes may be
        // lines and have an opacity (fully opaque in older projects).
        super::title_shapes::add_lines_and_opacity(connection)?;
        connection.execute_batch(super::title_animations::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 58;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 58 {
        // Stabilise: each analysed source's camera path.
        connection.execute_batch(super::stabilisation::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 59;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 59 {
        // Path mask points have a feather of their own: none in older
        // projects.
        let has_effects: bool = connection.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'clip_effect'",
            [],
            |row| row.get(0),
        )?;
        if has_effects {
            super::effects::add_point_feathers(connection)?;
        }
        connection.execute_batch("PRAGMA user_version = 60;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 60 {
        // Multicam sources and the angle each multicam clip plays.
        connection.execute_batch(super::multicam::TABLES)?;
        connection.execute_batch("PRAGMA user_version = 61;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 61 {
        // Frame sampling (#565): every existing clip keeps the nearest frame;
        // the table starts empty.
        connection.execute_batch(super::frame_sampling::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 62;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 62 {
        // Maintain Audio Pitch (#572): every existing clip keeps its pitch;
        // the table starts empty.
        connection.execute_batch(super::clip_pitch::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 63;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 63 {
        // Caption fonts (#578): existing caption styles draw in Inter.
        super::caption_styles::add_font_columns(connection)?;
        connection.execute_batch("PRAGMA user_version = 64;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 64 {
        // CLAP plugin effects (#585): audio effects may name a plugin entry;
        // older projects have none.
        connection.execute_batch(super::audio_plugins::TABLES)?;
        super::audio_plugins::add_plugin_columns(connection)?;
        connection.execute_batch("PRAGMA user_version = 65;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 65 {
        // Drop-frame timecode (#608): older sequences stay non-drop-frame.
        connection.execute_batch(super::drop_frame::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 66;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 66 {
        // Iris, clock wipes and Dip to Colour (#614): transitions may take
        // the new kinds, and settings a colour (black in older projects).
        rebuild_transitions(connection, "clock_wipe", TRANSITION_KINDS)?;
        super::transition_settings::add_colour_column(connection)?;
        connection.execute_batch("PRAGMA user_version = 67;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 67 {
        // Clip groups (#613): older projects have none.
        connection.execute_batch(super::clip_groups::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 68;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 68 {
        // Track names (#629): older tracks have none.
        connection.execute_batch(super::track_names::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 69;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 69 {
        // Interpret Footage field orders (#652): older sources have none.
        connection.execute_batch(super::field_orders::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 70;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 70 {
        // Interpret Footage pixel aspects (#656): older sources have none.
        connection.execute_batch(super::pixel_aspects::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 71;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 71 {
        // Interpret Footage frame rates (#668): older sources have none.
        connection.execute_batch(super::frame_rates::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 72;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 72 {
        // Clip Enable (#682): every older clip is enabled.
        connection.execute_batch(super::clip_enable::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 73;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 73 {
        // Title keyframes (#714): older titles have none.
        connection.execute_batch(super::title_keyframes::TABLE)?;
        connection.execute_batch("PRAGMA user_version = 74;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 74 {
        // Source transcripts (#718): older media have none.
        connection.execute_batch(super::media_transcripts::TABLES)?;
        connection.execute_batch("PRAGMA user_version = 75;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 75 {
        // Caption speakers (#720): older captions have none.
        connection.execute_batch(super::captions::SPEAKER_TABLE)?;
        connection.execute_batch("PRAGMA user_version = 76;")?;
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 76 {
        // Polygons and gradient fills in title shapes (#721).
        super::title_shapes::add_polygons_and_gradients(connection)?;
        connection.execute_batch("PRAGMA user_version = 77;")?;
    }
    Ok(())
}

/// The transition kinds the current schema stores.
pub(crate) const TRANSITION_KINDS: &str = "'dissolve', 'dip_to_black', 'dip_to_white', 'dip_to_color', 'wipe', 'push', 'slide', 'iris_round', 'iris_box', 'clock_wipe', 'constant_power', 'constant_gain', 'exponential_fade'";

/// Rebuilds the transition table so its kind may be any of `kinds`, unless
/// its definition already names `newest`. `SQLite` cannot widen a CHECK in
/// place. Older test files may lack the table, and rows are copied as they
/// are, so foreign keys are checked again only once it is rebuilt.
fn rebuild_transitions(
    connection: &Connection,
    newest: &str,
    kinds: &str,
) -> Result<(), PersistenceError> {
    let needs_rebuild: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'transition' AND sql NOT LIKE ?1",
        [format!("%{newest}%")],
        |row| row.get(0),
    )?;
    if !needs_rebuild {
        return Ok(());
    }
    let enforced: bool = connection.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
    connection.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let rebuilt = connection.execute_batch(&format!(
        "BEGIN;
         CREATE TABLE transition_rebuilt (
             id TEXT PRIMARY KEY,
             sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
             position INTEGER NOT NULL,
             outgoing_clip_id TEXT NOT NULL,
             incoming_clip_id TEXT NOT NULL,
             duration_value INTEGER NOT NULL CHECK(duration_value > 0),
             duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
             alignment TEXT NOT NULL DEFAULT 'centered' CHECK(alignment IN ('start_at_cut', 'centered', 'end_at_cut')),
             kind TEXT NOT NULL CHECK(kind IN ({kinds})),
             UNIQUE(sequence_id, position)
         );
         INSERT INTO transition_rebuilt (id, sequence_id, position, outgoing_clip_id, incoming_clip_id, duration_value, duration_scale, alignment, kind)
             SELECT id, sequence_id, position, outgoing_clip_id, incoming_clip_id, duration_value, duration_scale, alignment, kind FROM transition;
         DROP TABLE transition;
         ALTER TABLE transition_rebuilt RENAME TO transition;
         COMMIT;"
    ));
    if rebuilt.is_err() {
        let _ = connection.execute_batch("ROLLBACK;");
    }
    if enforced {
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
    }
    rebuilt.map_err(PersistenceError::from)
}

fn add_limits_next(connection: &Connection) -> Result<(), PersistenceError> {
    let has_column: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('clip_effect') WHERE name = 'limits_next'",
        [],
        |row| row.get(0),
    )?;
    if !has_column {
        connection.execute_batch(CLIP_EFFECT_LIMITS_NEXT)?;
    }
    Ok(())
}

/// Adds track audio effects with neutral values for existing projects.
fn add_audio_effect_columns(connection: &Connection) -> Result<(), PersistenceError> {
    for (column, ddl) in [
        (
            "limiter_db",
            "ALTER TABLE track_audio ADD COLUMN limiter_db REAL;",
        ),
        (
            "stereo_width",
            "ALTER TABLE track_audio ADD COLUMN stereo_width REAL NOT NULL DEFAULT 1.0;",
        ),
        (
            "voice",
            "ALTER TABLE track_audio ADD COLUMN voice INTEGER NOT NULL DEFAULT 0 CHECK(voice IN (0, 1));",
        ),
        (
            "duck_depth_db",
            "ALTER TABLE track_audio ADD COLUMN duck_depth_db REAL;",
        ),
        (
            "duck_threshold_db",
            "ALTER TABLE track_audio ADD COLUMN duck_threshold_db REAL;",
        ),
        (
            "duck_fade_ms",
            "ALTER TABLE track_audio ADD COLUMN duck_fade_ms REAL;",
        ),
        (
            "invert_polarity",
            "ALTER TABLE track_audio ADD COLUMN invert_polarity INTEGER NOT NULL DEFAULT 0 CHECK(invert_polarity IN (0, 1));",
        ),
    ] {
        let exists: bool = connection.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('track_audio') WHERE name = ?1",
            [column],
            |row| row.get(0),
        )?;
        if !exists {
            connection.execute_batch(ddl)?;
        }
    }
    Ok(())
}

/// Adds `clip_effect.params` unless the table already has it.
fn add_effect_params(connection: &Connection) -> Result<(), PersistenceError> {
    let has_params: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('clip_effect') WHERE name = 'params'",
        [],
        |row| row.get(0),
    )?;
    if !has_params {
        connection.execute_batch(CLIP_EFFECT_PARAMS)?;
    }
    Ok(())
}

pub(super) fn check_storage_version(connection: &Connection) -> Result<(), PersistenceError> {
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 0 {
        return Err(PersistenceError::MissingProject);
    }
    if version > STORAGE_SCHEMA_VERSION {
        return Err(PersistenceError::UnsupportedStorageSchema {
            found: version,
            supported: STORAGE_SCHEMA_VERSION,
        });
    }
    Ok(())
}

pub(super) fn check_writable_storage_version(
    connection: &Connection,
) -> Result<(), PersistenceError> {
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > STORAGE_SCHEMA_VERSION {
        return Err(PersistenceError::UnsupportedStorageSchema {
            found: version,
            supported: STORAGE_SCHEMA_VERSION,
        });
    }
    Ok(())
}

pub(super) fn validate_database(connection: &Connection) -> Result<(), PersistenceError> {
    let check: String = connection.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(PersistenceError::Integrity(check));
    }
    let foreign_key_error = connection
        .query_row("PRAGMA foreign_key_check", [], |row| {
            row.get::<_, String>(0)
        })
        .optional()?;
    if let Some(table) = foreign_key_error {
        return Err(PersistenceError::Integrity(format!(
            "foreign-key violation in table {table}"
        )));
    }
    Ok(())
}
