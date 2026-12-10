//! The Prism desktop workspace: the runtime behind Studio's egui interface.

use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::stream_preview::{StreamControl, StreamPreview};
use crate::view_preferences::ViewPreferences;
use prism_cache::{CacheError, CacheEvictionPolicy, CacheEvictionWorker, CacheLayout};
use prism_commands::{Command, CommandEngine, EditPlacement, UndoRecord};
use prism_core::{
    ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TitleId, TrackId, TransitionId,
};
use prism_export::{ExportPreset, SequenceMp4ExportRequest};
use prism_media::{
    FfmpegProxyGenerator, FfmpegReferenceDecoder, FfprobeInspector, MediaArtifactKind,
    MediaArtifactWorker, MediaCatalogEntry, MediaFingerprint, MediaItemKind, ProxyProfile,
    ProxyRequest, ProxyStatus, StreamKind, decode_thumbnail_artifact, fingerprint,
};
use prism_project::{
    AnimatedProperty, ClipTransform, KeyframeInterpolation, MediaAsset, Project,
    ProxySourceFingerprint, RgbaColor, Sequence, Title, TitleAlignment, TitleFontWeight,
    TitleStroke, TrackKind, TransitionKind,
};
use prism_studio::desktop::{
    AutosavePreferences, AutosavePreferencesStore, ExportController, ExportStatus, ExportWorker,
    ExportWorkerEvent,
};
use prism_studio::waveform::{WaveformRequest, WaveformWorker};
use prism_timeline::RationalTime;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Path, PathBuf},
    process::{Command as ProcessCommand, Stdio},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    time::{Duration, Instant},
};
use thiserror::Error;
use toolkit::Model;

pub use egui_state::*;

const PROXY_AVAILABLE: &str = "AVAILABLE";
const PROXY_MISSING: &str = "MISSING";
const PROXY_STALE: &str = "STALE";
const BROWSER_THUMBNAIL_VARIANT: &str = "browser:max-edge=160";

fn media_tool(name: &str) -> PathBuf {
    let environment = match name {
        "ffmpeg" => "PRISM_FFMPEG",
        "ffprobe" => "PRISM_FFPROBE",
        "whisper-cli" => "PRISM_WHISPER",
        _ => return PathBuf::from(name),
    };
    if let Some(path) = std::env::var_os(environment).filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    if let Ok(executable) = std::env::current_exe()
        && let Some(executable_directory) = executable.parent()
    {
        let sibling = executable_directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        if sibling.is_file() {
            return sibling;
        }
        if let Some(contents) = executable_directory.parent() {
            let packaged = contents.join("Resources").join("bin").join(name);
            if packaged.is_file() {
                return packaged;
            }
        }
    }
    PathBuf::from(name)
}

fn media_runtime_status() -> Result<String, String> {
    let mut missing = Vec::new();
    let mut resolved = Vec::new();
    for name in ["ffmpeg", "ffprobe"] {
        let path = media_tool(name);
        match ProcessCommand::new(&path)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            Ok(status) if status.success() => resolved.push(path.display().to_string()),
            _ => missing.push(name),
        }
    }
    if !missing.is_empty() {
        return Err(format!("Configure or package: {}", missing.join(", ")));
    }

    let ffmpeg = media_tool("ffmpeg");
    let encoders = ProcessCommand::new(&ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()
        .map_err(|error| format!("Cannot inspect FFmpeg encoders: {error}"))?;
    let muxers = ProcessCommand::new(&ffmpeg)
        .args(["-hide_banner", "-muxers"])
        .output()
        .map_err(|error| format!("Cannot inspect FFmpeg muxers: {error}"))?;
    if !encoders.status.success() || !muxers.status.success() {
        return Err("FFmpeg capability inspection failed".to_owned());
    }
    let encoders = String::from_utf8_lossy(&encoders.stdout);
    let muxers = String::from_utf8_lossy(&muxers.stdout);
    let mut unavailable = Vec::new();
    let forced = std::env::var("PRISM_H264_ENCODER").ok();
    if prism_media::select_h264_encoder(&encoders, forced.as_deref()).is_none() {
        unavailable.push("H.264 encoder (libx264, h264_videotoolbox, h264_mf or libopenh264)");
    }
    if !encoders.lines().any(|line| line.contains(" aac ")) {
        unavailable.push("AAC encoder");
    }
    if !muxers
        .lines()
        .any(|line| line.contains(" mp4 ") || line.contains(",mp4"))
    {
        unavailable.push("MP4 muxer");
    }
    if !unavailable.is_empty() {
        return Err(format!(
            "FFmpeg is missing required export support: {}",
            unavailable.join(", ")
        ));
    }
    Ok(format!(
        "H.264 High / AAC / MP4 ready · {}",
        resolved.join(" · ")
    ))
}

fn update_media_runtime_status(ui: &PrismStudio) {
    match media_runtime_status() {
        Ok(detail) => {
            ui.set_codec_status("READY".into());
            ui.set_codec_detail(detail.into());
        }
        Err(detail) => {
            ui.set_codec_status("MISSING".into());
            ui.set_codec_detail(detail.into());
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1_024;
    const MIB: u64 = KIB * 1_024;
    const GIB: u64 = MIB * 1_024;
    let decimal = |unit: u64| ((bytes % unit).saturating_mul(10) / unit).min(9);
    if bytes >= GIB {
        format!("{}.{:01} GiB", bytes / GIB, decimal(GIB))
    } else if bytes >= MIB {
        format!("{}.{:01} MiB", bytes / MIB, decimal(MIB))
    } else if bytes >= KIB {
        format!("{}.{:01} KiB", bytes / KIB, decimal(KIB))
    } else {
        format!("{bytes} B")
    }
}

fn parse_positive_title_float(text: &str, field: &str) -> Result<f32, String> {
    let value = text
        .trim()
        .parse::<f32>()
        .map_err(|_| format!("{field} must be a number"))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("{field} must be greater than zero"));
    }
    Ok(value)
}

fn parse_title_color(text: &str) -> Result<RgbaColor, String> {
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if hex.len() != 8 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Colors must use #RRGGBBAA hexadecimal notation".to_owned());
    }
    let channel = |start| {
        u8::from_str_radix(&hex[start..start + 2], 16)
            .map(|value| f32::from(value) / 255.0)
            .map_err(|_| "Colors must use #RRGGBBAA hexadecimal notation".to_owned())
    };
    Ok(RgbaColor {
        red: channel(0)?,
        green: channel(2)?,
        blue: channel(4)?,
        alpha: channel(6)?,
    })
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn format_title_color(color: RgbaColor) -> String {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        channel(color.red),
        channel(color.green),
        channel(color.blue),
        channel(color.alpha)
    )
}

fn waveform_bars(points: &[prism_audio::WaveformPoint], bar_count: usize) -> Vec<f32> {
    if points.is_empty() || bar_count == 0 {
        return Vec::new();
    }
    let chunk_size = points.len().div_ceil(bar_count).max(1);
    points
        .chunks(chunk_size)
        .map(|chunk| {
            chunk
                .iter()
                .map(|point| point.min.abs().max(point.max.abs()))
                .fold(0.0_f32, f32::max)
                .clamp(0.0, 1.0)
        })
        .collect()
}

fn waveform_range(bars: &[f32], start_ratio: f32, width_ratio: f32) -> Vec<f32> {
    if bars.is_empty() || width_ratio <= 0.0 {
        return Vec::new();
    }
    let len = bars.len();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )]
    let start = (start_ratio.clamp(0.0, 1.0) * len as f32).floor() as usize;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )]
    let end = ((start_ratio + width_ratio).clamp(0.0, 1.0) * len as f32).ceil() as usize;
    bars[start.min(len)..end.clamp(start.saturating_add(1), len)].to_vec()
}

fn luma_scope(rgba: &[u8], bin_count: usize, sample_ceiling: usize) -> Vec<f32> {
    if bin_count == 0 || sample_ceiling == 0 || rgba.len() < 4 {
        return Vec::new();
    }
    let pixel_count = rgba.len() / 4;
    let stride = pixel_count.div_ceil(sample_ceiling).max(1);
    let mut bins = vec![0_u32; bin_count];
    for pixel in rgba.chunks_exact(4).step_by(stride) {
        let luma =
            (u32::from(pixel[0]) * 54 + u32::from(pixel[1]) * 183 + u32::from(pixel[2]) * 19) >> 8;
        let index = (usize::try_from(luma).unwrap_or(255) * bin_count / 256).min(bin_count - 1);
        bins[index] = bins[index].saturating_add(1);
    }
    let peak = bins.iter().copied().max().unwrap_or(0);
    if peak == 0 {
        return vec![0.0; bin_count];
    }
    #[allow(clippy::cast_precision_loss)]
    bins.into_iter()
        .map(|count| count as f32 / peak as f32)
        .collect()
}

fn pixel_luma(pixel: &[u8]) -> f32 {
    let value =
        (u32::from(pixel[0]) * 54 + u32::from(pixel[1]) * 183 + u32::from(pixel[2]) * 19) >> 8;
    #[allow(clippy::cast_precision_loss)]
    let normalized = value as f32 / 255.0;
    normalized
}

fn luma_waveform(
    rgba: &[u8],
    width: u32,
    height: u32,
    column_count: usize,
    sample_ceiling: usize,
) -> Vec<LumaScopeColumn> {
    channel_waveform(
        rgba,
        width,
        height,
        column_count,
        sample_ceiling,
        pixel_luma,
    )
}

/// The RGB parade: red, green and blue waveforms of `column_count` columns
/// each, one after another.
fn rgb_parade(
    rgba: &[u8],
    width: u32,
    height: u32,
    column_count: usize,
    sample_ceiling: usize,
) -> Vec<LumaScopeColumn> {
    #[allow(clippy::cast_precision_loss)]
    let channel = |index: usize| move |pixel: &[u8]| f32::from(pixel[index]) / 255.0;
    let per_channel = sample_ceiling / 3;
    let mut parade = channel_waveform(rgba, width, height, column_count, per_channel, channel(0));
    parade.extend(channel_waveform(
        rgba,
        width,
        height,
        column_count,
        per_channel,
        channel(1),
    ));
    parade.extend(channel_waveform(
        rgba,
        width,
        height,
        column_count,
        per_channel,
        channel(2),
    ));
    parade
}

/// Per column of the picture, the lowest and highest `value` (0 to 1) of the
/// sampled pixels.
fn channel_waveform(
    rgba: &[u8],
    width: u32,
    height: u32,
    column_count: usize,
    sample_ceiling: usize,
    value: impl Fn(&[u8]) -> f32,
) -> Vec<LumaScopeColumn> {
    let Ok(width) = usize::try_from(width) else {
        return Vec::new();
    };
    let Ok(height) = usize::try_from(height) else {
        return Vec::new();
    };
    if width == 0
        || height == 0
        || column_count == 0
        || sample_ceiling == 0
        || rgba.len() < width.saturating_mul(height).saturating_mul(4)
    {
        return Vec::new();
    }
    let samples_per_column = sample_ceiling.div_ceil(column_count).max(1);
    let row_stride = height.div_ceil(samples_per_column).max(1);
    (0..column_count)
        .map(|column| {
            let x = column.saturating_mul(width) / column_count;
            let mut low = 1.0_f32;
            let mut high = 0.0_f32;
            for y in (0..height).step_by(row_stride) {
                let offset = (y.saturating_mul(width).saturating_add(x)).saturating_mul(4);
                let sample = value(&rgba[offset..offset + 4]);
                low = low.min(sample);
                high = high.max(sample);
            }
            LumaScopeColumn { low, high }
        })
        .collect()
}

fn vectorscope(rgba: &[u8], axis_bins: usize, sample_ceiling: usize) -> Vec<f32> {
    if axis_bins == 0 || sample_ceiling == 0 || rgba.len() < 4 {
        return Vec::new();
    }
    let pixel_count = rgba.len() / 4;
    let stride = pixel_count.div_ceil(sample_ceiling).max(1);
    let mut bins = vec![0_u32; axis_bins.saturating_mul(axis_bins)];
    for pixel in rgba.chunks_exact(4).step_by(stride) {
        let red = f32::from(pixel[0]) / 255.0;
        let green = f32::from(pixel[1]) / 255.0;
        let blue = f32::from(pixel[2]) / 255.0;
        let chroma_u = (-0.1146 * red - 0.3854 * green + 0.5 * blue + 0.5).clamp(0.0, 1.0);
        let chroma_v = (0.5 * red - 0.4542 * green - 0.0458 * blue + 0.5).clamp(0.0, 1.0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss
        )]
        let x = (chroma_u * axis_bins as f32).floor() as usize;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss
        )]
        let y = ((1.0 - chroma_v) * axis_bins as f32).floor() as usize;
        let index = y.min(axis_bins - 1).saturating_mul(axis_bins) + x.min(axis_bins - 1);
        bins[index] = bins[index].saturating_add(1);
    }
    let peak = bins.iter().copied().max().unwrap_or(0);
    if peak == 0 {
        return vec![0.0; bins.len()];
    }
    #[allow(clippy::cast_precision_loss)]
    bins.into_iter()
        .map(|count| count as f32 / peak as f32)
        .collect()
}

fn proxy_status(
    source: &Path,
    proxy: Option<&Path>,
    recorded: Option<&ProxySourceFingerprint>,
) -> &'static str {
    let recorded = recorded.map(|fingerprint| MediaFingerprint {
        sha256: fingerprint.sha256.clone(),
        byte_length: fingerprint.byte_length,
    });
    match prism_media::proxy_status(source, proxy, recorded.as_ref()) {
        Ok(ProxyStatus::Available) => PROXY_AVAILABLE,
        Ok(ProxyStatus::Missing) => PROXY_MISSING,
        Ok(ProxyStatus::Stale) | Err(_) => PROXY_STALE,
    }
}

fn next_proxy_version(base: &Path) -> Result<PathBuf, String> {
    let parent = base
        .parent()
        .ok_or_else(|| "Proxy destination has no parent directory".to_owned())?;
    let stem = base
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("Prism.proxy");
    let (stem, first_version) = stem
        .rsplit_once(".v")
        .and_then(|(root, version)| {
            version
                .parse::<u32>()
                .ok()
                .map(|version| (root, version + 1))
        })
        .unwrap_or((stem, 2));
    for version in first_version..=9_999 {
        let candidate = parent.join(format!("{stem}.v{version}.mp4"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("No available versioned proxy filename was found".to_owned())
}

#[derive(Debug, Eq, PartialEq)]
struct NativeExportStatus {
    label: &'static str,
    output: String,
    progress: i32,
    error: String,
    can_cancel: bool,
    can_retry: bool,
    can_remove: bool,
}

impl From<&ExportStatus> for NativeExportStatus {
    fn from(status: &ExportStatus) -> Self {
        Self {
            label: status.label,
            output: status.output.clone(),
            progress: i32::from(status.progress_percent.unwrap_or(0)),
            error: status.error.clone().unwrap_or_default(),
            can_cancel: status.can_cancel,
            can_retry: status.can_retry,
            can_remove: status.can_remove,
        }
    }
}

fn apply_export_status(ui: &PrismStudio, status: Option<&ExportStatus>) {
    if let Some(status) = status {
        let status = NativeExportStatus::from(status);
        ui.set_export_status(status.label.into());
        ui.set_export_output(status.output.into());
        ui.set_export_progress(status.progress);
        ui.set_export_error(status.error.into());
        ui.set_export_can_cancel(status.can_cancel);
        ui.set_export_can_retry(status.can_retry);
        ui.set_export_can_remove(status.can_remove);
    } else {
        ui.set_export_status("READY".into());
        ui.set_export_progress(-1);
        ui.set_export_error("".into());
        ui.set_export_can_cancel(false);
        ui.set_export_can_retry(false);
        ui.set_export_can_remove(false);
    }
}

fn program_clip_index(project: &Project, position: RationalTime) -> Option<i32> {
    let sequence = project.active_sequence()?;
    sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .enumerate()
        .find_map(|(index, (track, clip))| {
            (track.kind == TrackKind::Video
                && track.visible
                && position >= clip.timeline_start
                && position < clip.timeline_end().ok()?)
            .then(|| i32::try_from(index).ok())
            .flatten()
        })
}

fn split_all_commands(project: &Project, position: RationalTime) -> Result<Vec<Command>, String> {
    split_crossing_commands(project, position, None)
}

fn split_crossing_commands(
    project: &Project,
    position: RationalTime,
    targets: Option<&str>,
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let mut commands = Vec::new();
    // A linked split also splits its straddling partners, so each group is
    // split once, through its first straddling member.
    let mut covered = BTreeSet::new();
    let targeted = targets.map(|text| targeting::targeted_tracks(sequence, text));
    for track in sequence.tracks.iter().filter(|track| {
        !track.locked && targeted.as_ref().is_none_or(|ids| ids.contains(&track.id))
    }) {
        for clip in &track.clips {
            let end = clip.timeline_end().map_err(|e| e.to_string())?;
            if position > clip.timeline_start && position < end && covered.insert(clip.id) {
                let command =
                    link_edits::split_command(project, sequence, track.id, clip, position);
                if let Command::SplitClip { linked_ids, .. } = &command {
                    covered.extend(linked_ids.iter().map(|entry| entry.clip_id));
                }
                commands.push(command);
            }
        }
    }
    if commands.is_empty() {
        return Err(if targets.is_some() {
            "No unlocked targeted clip crosses the playhead"
        } else {
            "No unlocked clip crosses the playhead"
        }
        .into());
    }
    Ok(commands)
}

fn aligned_av_commands(
    project: &Project,
    index: i32,
    action: &str,
    position: RationalTime,
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let (track, clip) = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .nth(usize::try_from(index).map_err(|_| "Select a timeline clip first")?)
        .ok_or("Selected clip is no longer available")?;
    if project.link_of_clip(clip.id).is_some() {
        // The engine applies these edits to the whole link group.
        return match action {
            "timeline.split_av" => Ok(vec![link_edits::split_command(
                project, sequence, track.id, clip, position,
            )]),
            "timeline.move_av" => Ok(vec![Command::MoveClip {
                sequence_id: sequence.id,
                track_id: track.id,
                clip_id: clip.id,
                timeline_start: position,
            }]),
            "timeline.delete_av" => Ok(vec![Command::DeleteClip {
                sequence_id: sequence.id,
                track_id: track.id,
                clip_id: clip.id,
            }]),
            "timeline.ripple_delete_av" => Ok(vec![Command::RippleDelete {
                sequence_id: sequence.id,
                track_id: track.id,
                clip_id: clip.id,
            }]),
            _ => Err("Unsupported linked A/V edit".into()),
        };
    }
    Err("This clip is not linked; select its picture and sound and choose Clip › Link".into())
}

/// The other member of clip `index`'s link group, which edits with it. Only
/// linked clips pair up: clips that merely line up (older projects, script
/// edits, or a pair the user unlinked) edit on their own; Clip › Link pairs
/// them.
fn aligned_av_companion_index(project: &Project, index: i32) -> Option<usize> {
    let sequence = project.active_sequence()?;
    let selected = usize::try_from(index).ok()?;
    let clip = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .nth(selected)?;
    let link = project.link_of_clip(clip.id)?;
    sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .position(|other| other.id != clip.id && link.clips.contains(&other.id))
}

fn move_selected_commands(
    project: &Project,
    index: i32,
    timeline_start: RationalTime,
) -> Result<Vec<Command>, String> {
    if aligned_av_companion_index(project, index).is_some() {
        return aligned_av_commands(project, index, "timeline.move_av", timeline_start);
    }
    let sequence = project
        .active_sequence()
        .ok_or_else(|| "No sequence available".to_owned())?;
    let (track, clip) = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .nth(usize::try_from(index).map_err(|_| "Select a clip first".to_owned())?)
        .ok_or_else(|| "Selected clip unavailable".to_owned())?;
    Ok(vec![Command::MoveClip {
        sequence_id: sequence.id,
        track_id: track.id,
        clip_id: clip.id,
        timeline_start,
    }])
}

fn duplicate_selected_commands(project: &Project, index: i32) -> Result<Vec<Command>, String> {
    let sequence = project
        .active_sequence()
        .ok_or_else(|| "No sequence available".to_owned())?;
    let selected = usize::try_from(index).map_err(|_| "Select a clip first".to_owned())?;
    let clips = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .collect::<Vec<_>>();
    let (track, clip) = clips
        .get(selected)
        .copied()
        .ok_or_else(|| "Selected clip is unavailable".to_owned())?;
    let companion = aligned_av_companion_index(project, index);
    let timeline_start = if companion.is_some() {
        sequence.duration().map_err(|error| error.to_string())?
    } else {
        track
            .clips
            .iter()
            .filter_map(|clip| clip.timeline_end().ok())
            .max()
            .unwrap_or(RationalTime::ZERO)
    };
    if project.link_of_clip(clip.id).is_some() {
        return Ok(vec![link_edits::duplicate_command(
            project,
            sequence,
            track.id,
            clip,
            timeline_start,
        )]);
    }
    let mut targets = vec![(track, clip)];
    if let Some(companion) = companion {
        targets.push(clips[companion]);
    }
    Ok(targets
        .into_iter()
        .map(|(track, clip)| Command::DuplicateClip {
            sequence_id: sequence.id,
            track_id: track.id,
            clip_id: clip.id,
            new_clip_id: ClipId::new(),
            timeline_start,
            linked_ids: Vec::new(),
            new_link_id: None,
        })
        .collect())
}

fn slip_selected_commands(
    project: &Project,
    index: i32,
    source_delta: RationalTime,
) -> Result<Vec<Command>, String> {
    let sequence = project
        .active_sequence()
        .ok_or_else(|| "No sequence available".to_owned())?;
    let selected = usize::try_from(index).map_err(|_| "Select a clip first".to_owned())?;
    let clips = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .collect::<Vec<_>>();
    let (track, clip) = clips
        .get(selected)
        .copied()
        .ok_or_else(|| "Selected clip unavailable".to_owned())?;
    let mut targets = vec![(track.id, clip.id)];
    let peers = link_edits::linked_peers(project, sequence, clip.id);
    // Slip does not follow links in the engine; Studio slips each member.
    targets.extend(peers.iter().map(|(track_id, peer)| (*track_id, peer.id)));
    Ok(targets
        .into_iter()
        .map(|(track_id, clip_id)| Command::SlipClip {
            sequence_id: sequence.id,
            track_id,
            clip_id,
            source_delta,
        })
        .collect())
}

fn append_source_commands(
    project: &Project,
    media_id: MediaAssetId,
    source_start: RationalTime,
    source_duration: RationalTime,
) -> Result<Vec<Command>, String> {
    let sequence = project
        .active_sequence()
        .ok_or_else(|| "Import media to create a sequence first".to_owned())?;
    let (has_video, has_audio, _) = media_stream_summary(project, media_id);
    if !has_video && !has_audio {
        return Err("Selected media has no timeline stream classification".to_owned());
    }
    let timeline_start = sequence.duration().map_err(|error| error.to_string())?;
    let mut commands = Vec::new();
    let mut placed = Vec::new();
    for kind in [TrackKind::Video, TrackKind::Audio]
        .into_iter()
        .filter(|kind| {
            (*kind == TrackKind::Video && has_video) || (*kind == TrackKind::Audio && has_audio)
        })
    {
        let track_id = sequence
            .tracks
            .iter()
            .find(|track| track.kind == kind && !track.locked)
            .map_or_else(
                || {
                    let id = TrackId::new();
                    commands.push(Command::CreateTrack {
                        sequence_id: sequence.id,
                        id,
                        kind,
                    });
                    id
                },
                |track| track.id,
            );
        let id = ClipId::new();
        placed.push(id);
        commands.push(Command::InsertClip {
            sequence_id: sequence.id,
            track_id,
            id,
            media_id,
            timeline_start,
            source_start,
            source_duration,
        });
    }
    if placed.len() >= 2 {
        commands.push(Command::LinkClips {
            sequence_id: sequence.id,
            link_id: LinkId::new(),
            clip_ids: placed,
        });
    }
    Ok(commands)
}

#[derive(Clone, Copy)]
struct SourceEditMode {
    overwrite: bool,
    stream: Option<TrackKind>,
}

impl From<bool> for SourceEditMode {
    fn from(overwrite: bool) -> Self {
        Self {
            overwrite,
            stream: None,
        }
    }
}

/// Plan both source streams before committing a single transaction.
fn source_edit_commands(
    project: &Project,
    media_id: MediaAssetId,
    source_start: RationalTime,
    source_duration: RationalTime,
    position: RationalTime,
    mode: SourceEditMode,
    targets: &[TrackId],
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    if !source_duration.is_positive()
        || source_start < RationalTime::ZERO
        || position < RationalTime::ZERO
    {
        return Err("Use a positive source range and a nonnegative playhead position".into());
    }
    source_start
        .checked_add(source_duration)
        .map_err(|e| e.to_string())?;
    let end = position
        .checked_add(source_duration)
        .map_err(|e| e.to_string())?;
    if !project.media.contains_key(&media_id) {
        return Err("Selected source is unavailable".into());
    }
    let (video, audio, _) = media_stream_summary(project, media_id);
    if !video && !audio {
        return Err("Selected source has no classified streams".into());
    }
    let (video, audio) = match mode.stream {
        Some(TrackKind::Video) if !video => return Err("The source has no video stream".into()),
        Some(TrackKind::Audio) if !audio => return Err("The source has no audio stream".into()),
        Some(TrackKind::Video) => (true, false),
        Some(TrackKind::Audio) => (false, true),
        None => (video, audio),
    };
    let mut commands = Vec::new();
    let destinations = source_edit_destinations(sequence, video, audio, targets, &mut commands)?;
    let placements: Vec<EditPlacement> = destinations
        .iter()
        .map(|track_id| EditPlacement {
            track_id: *track_id,
            clip_id: ClipId::new(),
            media_id,
            source_start,
            source_duration,
        })
        .collect();
    let link_id = (placements.len() >= 2).then(LinkId::new);
    commands.push(if mode.overwrite {
        Command::OverwriteEdit {
            sequence_id: sequence.id,
            time: position,
            split_ids: link_edits::overwrite_split_ids(sequence, &destinations, position, end),
            placements,
            link_id,
        }
    } else {
        let split_ids = link_edits::insert_split_ids(project, sequence, position, &destinations);
        Command::InsertEdit {
            sequence_id: sequence.id,
            time: position,
            split_link_ids: link_edits::insert_split_link_ids(
                project, sequence, position, &split_ids,
            ),
            split_ids,
            placements,
            link_id,
        }
    });
    Ok(commands)
}

/// The destination track for each source stream: the first targeted track of
/// its kind, else the first track of its kind, else a new track.
fn source_edit_destinations(
    sequence: &Sequence,
    video: bool,
    audio: bool,
    targets: &[TrackId],
    commands: &mut Vec<Command>,
) -> Result<Vec<TrackId>, String> {
    [TrackKind::Video, TrackKind::Audio]
        .into_iter()
        .filter(|kind| (*kind == TrackKind::Video && video) || (*kind == TrackKind::Audio && audio))
        .map(|kind| {
            if let Some(track) = sequence
                .tracks
                .iter()
                .find(|track| track.kind == kind && targets.contains(&track.id))
            {
                if track.locked {
                    return Err("Unlock the patched source destination before editing".into());
                }
                return Ok(track.id);
            }
            if let Some(track) = sequence.tracks.iter().find(|track| track.kind == kind) {
                if track.locked {
                    return Err(
                        "Unlock the first destination video/audio track before editing".into(),
                    );
                }
                return Ok(track.id);
            }
            let id = TrackId::new();
            commands.push(Command::CreateTrack {
                sequence_id: sequence.id,
                id,
                kind,
            });
            Ok(id)
        })
        .collect()
}

fn media_usage(project: &Project) -> BTreeMap<MediaAssetId, usize> {
    let mut counts = BTreeMap::new();
    if let Some(sequence) = project.active_sequence() {
        for clip in sequence.tracks.iter().flat_map(|track| &track.clips) {
            *counts.entry(clip.media_id).or_default() += 1;
        }
    }
    counts
}

/// How long a source can play: `None` for a still image, which loops for any
/// length, else its probed duration.
fn source_length(path: &Path) -> Result<Option<RationalTime>, String> {
    if prism_media::is_still_image(path) {
        return Ok(None);
    }
    FfprobeInspector::new(media_tool("ffprobe"))
        .inspect(path)
        .map_err(|error| error.to_string())?
        .duration
        .map(Some)
        .ok_or_else(|| "Prism could not read this media's length".to_owned())
}

fn media_stream_summary(
    project: &Project,
    media_id: MediaAssetId,
) -> (bool, bool, Option<RationalTime>) {
    if let Some(streams) = nest_ui::streams(project, media_id) {
        return streams;
    }
    let mut has_video = false;
    let mut has_audio = false;
    let mut source_end = None;
    for (kind, clip) in project.sequences.values().flat_map(|sequence| {
        sequence
            .tracks
            .iter()
            .flat_map(|track| track.clips.iter().map(move |clip| (track.kind, clip)))
    }) {
        if clip.media_id != media_id {
            continue;
        }
        has_video |= kind == TrackKind::Video;
        has_audio |= kind == TrackKind::Audio;
        if let Ok(end) = clip.source_start.checked_add(clip.source_duration) {
            source_end = Some(source_end.map_or(end, |current: RationalTime| current.max(end)));
        }
    }
    if !has_video && !has_audio {
        // Not on the timeline (never placed, or removed): ask the file.
        if let Some(asset) = project.media.get(&media_id) {
            let path = Path::new(&asset.source_path);
            if prism_media::is_still_image(path) {
                return (true, false, None);
            }
            if let Ok(metadata) = FfprobeInspector::new(media_tool("ffprobe")).inspect(path) {
                has_video = metadata
                    .streams
                    .iter()
                    .any(|stream| matches!(stream.kind, StreamKind::Video(_)));
                has_audio = metadata
                    .streams
                    .iter()
                    .any(|stream| matches!(stream.kind, StreamKind::Audio(_)));
                source_end = metadata.duration;
            }
        }
    }
    (has_video, has_audio, source_end)
}

fn aligned_av_range_commands(
    project: &Project,
    index: i32,
    timeline_start: RationalTime,
    source_start: RationalTime,
    duration: RationalTime,
    available: RationalTime,
) -> Result<Vec<Command>, String> {
    if source_start.is_negative() || !duration.is_positive() {
        return Err("Source In must be nonnegative and duration must be greater than zero".into());
    }
    if source_start
        .checked_add(duration)
        .map_err(|error| error.to_string())?
        > available
    {
        return Err("The requested A/V range exceeds the original source duration".into());
    }
    if let Some(commands) =
        linked_range_commands(project, index, timeline_start, source_start, duration)?
    {
        return Ok(commands);
    }
    aligned_av_commands(project, index, "timeline.move_av", timeline_start)?
        .into_iter()
        .map(|command| {
            if let Command::MoveClip {
                sequence_id,
                track_id,
                clip_id,
                timeline_start,
            } = command
            {
                Ok(Command::TrimClip {
                    sequence_id,
                    track_id,
                    clip_id,
                    timeline_start,
                    source_start,
                    source_duration: duration,
                })
            } else {
                Err("Unsupported paired range operation".into())
            }
        })
        .collect()
}

/// A linked group changes its source range together: trims only carry timeline
/// deltas to partners, so Studio unlinks, trims every aligned member and
/// relinks under the same ID in one transaction. `None` for unlinked clips.
fn linked_range_commands(
    project: &Project,
    index: i32,
    timeline_start: RationalTime,
    source_start: RationalTime,
    duration: RationalTime,
) -> Result<Option<Vec<Command>>, String> {
    let Some(sequence) = project.active_sequence() else {
        return Ok(None);
    };
    let Some((track, clip)) = usize::try_from(index).ok().and_then(|index| {
        sequence
            .tracks
            .iter()
            .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
            .nth(index)
    }) else {
        return Ok(None);
    };
    let Some(link) = project.link_of_clip(clip.id) else {
        return Ok(None);
    };
    let peers = link_edits::linked_peers(project, sequence, clip.id);
    if peers.iter().any(|(_, peer)| {
        peer.timeline_start != clip.timeline_start
            || peer.source_start != clip.source_start
            || peer.source_duration != clip.source_duration
            || peer.speed != clip.speed
    }) {
        return Err("Linked clips are not aligned; edit their ranges individually".into());
    }
    let mut commands = vec![Command::UnlinkClips {
        sequence_id: sequence.id,
        link_id: link.id,
    }];
    for (track_id, clip_id) in std::iter::once((track.id, clip.id))
        .chain(peers.iter().map(|(track_id, peer)| (*track_id, peer.id)))
    {
        commands.push(Command::TrimClip {
            sequence_id: sequence.id,
            track_id,
            clip_id,
            timeline_start,
            source_start,
            source_duration: duration,
        });
    }
    commands.push(Command::LinkClips {
        sequence_id: sequence.id,
        link_id: link.id,
        clip_ids: link.clips.iter().copied().collect(),
    });
    Ok(Some(commands))
}

// A selected clip outside the playhead matches its source In point.
fn matched_source(
    project: &Project,
    index: i32,
    playhead: RationalTime,
) -> Option<(usize, RationalTime)> {
    let sequence = project.active_sequence()?;
    let clip = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .nth(usize::try_from(index).ok()?)?;
    let media_index = project.media.keys().position(|id| *id == clip.media_id)?;
    let end = clip.timeline_end().ok()?;
    let offset = if playhead >= clip.timeline_start && playhead < end {
        project.clip_source_offset(clip, playhead.checked_sub(clip.timeline_start).ok()?)?
    } else {
        RationalTime::ZERO
    };
    Some((media_index, clip.source_start.checked_add(offset).ok()?))
}

fn navigation_target(
    project: &Project,
    position: RationalTime,
    command: &str,
) -> Option<RationalTime> {
    let sequence = project.active_sequence()?;
    let duration = sequence.duration().ok()?;
    match command {
        "playback.start" => Some(RationalTime::ZERO),
        "playback.end" => Some(duration),
        "playback.previous_edit" | "playback.next_edit" => {
            let mut boundaries = vec![RationalTime::ZERO, duration];
            for track in &sequence.tracks {
                if (track.kind == TrackKind::Video && !track.visible)
                    || (track.kind == TrackKind::Audio && track.muted)
                {
                    continue;
                }
                for clip in &track.clips {
                    boundaries.push(clip.timeline_start);
                    if let Ok(end) = clip.timeline_end() {
                        boundaries.push(end);
                    }
                }
            }
            if command == "playback.next_edit" {
                Some(
                    boundaries
                        .into_iter()
                        .filter(|time| *time > position)
                        .min()
                        .unwrap_or(duration),
                )
            } else {
                Some(
                    boundaries
                        .into_iter()
                        .filter(|time| *time < position)
                        .max()
                        .unwrap_or(RationalTime::ZERO),
                )
            }
        }
        _ => None,
    }
}

fn export_preset(index: i32) -> Result<ExportPreset, String> {
    match index {
        0 => Ok(ExportPreset::Youtube1080p),
        1 => Ok(ExportPreset::Youtube4k),
        2 => Ok(ExportPreset::Vertical1080p),
        3 => Ok(ExportPreset::Square1080p),
        _ => Err("Choose a supported export preset".to_owned()),
    }
}

fn update_export_summary(ui: &PrismStudio, project: &Project) {
    // Anything to hear or see: visible video, unmuted audio (a podcast
    // exports over a black picture) or a title.
    let target = project
        .active_sequence()
        .filter(|sequence| active_sequence::has_output(sequence));
    ui.set_can_export(false);
    let Some(sequence) = target else {
        ui.set_export_video_summary("Video / no visible video track".into());
        ui.set_export_audio_summary("Audio / no audible track".into());
        ui.set_export_preflight("Add clips before exporting.".into());
        return;
    };
    let video_tracks = sequence
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Video && track.visible && !track.clips.is_empty())
        .count();
    let audio_tracks = sequence
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Audio && !track.muted && !track.clips.is_empty())
        .count();
    let video_duration = sequence.duration().ok();
    if video_tracks == 0 {
        ui.set_export_video_summary(
            format!(
                "Video / black picture under the audio · {}",
                video_duration.map(display_timecode).unwrap_or_default()
            )
            .into(),
        );
    } else {
        ui.set_export_video_summary(
            format!(
                "Video / {video_tracks} active tracks · {} clips · {}",
                sequence
                    .tracks
                    .iter()
                    .filter(|track| track.kind == TrackKind::Video && track.visible)
                    .map(|track| track.clips.len())
                    .sum::<usize>(),
                video_duration.map(display_timecode).unwrap_or_default()
            )
            .into(),
        );
    }
    if audio_tracks > 0 {
        ui.set_export_audio_summary(format!("Audio / AAC · {audio_tracks} active tracks").into());
    } else {
        ui.set_export_audio_summary("Audio / video-only export".into());
    }
    ui.set_can_export(video_duration.is_some_and(RationalTime::is_positive));
    ui.set_export_preflight(
        "Ready. Export creates a new file without replacing existing media.".into(),
    );
    // Export renders at the sequence's frame size, so the preset must match.
    if let (Some(canvas), Ok(preset)) = (
        project.sequence_canvas(sequence.id),
        export_preset(ui.get_export_preset_index()),
    ) {
        ui.set_sequence_width(i32::try_from(canvas.width).unwrap_or(0));
        ui.set_sequence_height(i32::try_from(canvas.height).unwrap_or(0));
        let (width, height, _, _) = preset.settings();
        if (width, height) != (canvas.width, canvas.height) {
            ui.set_can_export(false);
            let hint = match sequence_settings::matching_preset(canvas.width, canvas.height) {
                Some(index) => format!(
                    "Choose the {} preset, or change Sequence › Frame Size.",
                    ["1080p", "4K UHD", "Vertical", "Square"]
                        .get(usize::try_from(index).unwrap_or(0))
                        .unwrap_or(&"matching")
                ),
                None => "Change Sequence › Frame Size to one of the preset sizes.".to_owned(),
            };
            ui.set_export_preflight(
                format!(
                    "This sequence is {} × {} but the preset is {width} × {height}. {hint}",
                    canvas.width, canvas.height
                )
                .into(),
            );
        }
    }
}

// A curated list of executable UI actions. Eligibility is recomputed at execution,
// so an open launcher never bypasses clip selection, lock state, or job state.
fn capture_view(ui: &PrismStudio) -> ViewPreferences {
    ViewPreferences {
        layout: ui.get_layout_preset().to_string(),
        monitor_height: ui.get_monitor_height(),
        inspector_open: ui.get_inspector_open(),
        inspector_tab: ui.get_inspector_tab().to_string(),
        inspector_section: ui.get_inspector_section().to_string(),
        browser_tab: ui.get_browser_tab().to_string(),
        snapping: ui.get_snap_enabled(),
        show_work_area: ui.show_work_area(),
        show_program_captions: ui.show_program_captions(),
        caption_size: ui.caption_size() as u8,
        caption_background: ui.caption_style().background,
        caption_alignment: ui.caption_alignment(),
        guides: ui.get_show_safe_guides(),
        program_buttons: ui.get_program_buttons(),
        media_sort: ui.get_media_sort(),
        media_filter: ui.get_media_filter(),
        scope_mode: ui.get_program_scope_mode(),
        monitor_scope: ui.get_show_monitor_scope(),
        keyboard_preset: ui.get_keyboard_preset().to_string(),
        workspace: ui.get_workspace_name().to_string(),
        targeted_tracks: targeting::parse(&ui.get_track_targets())
            .into_iter()
            .collect(),
        export_loudness: ui.get_export_loudness_index(),
        custom_lufs: ui.export_loudness_custom().lufs,
        custom_true_peak_dbtp: ui.export_loudness_custom().true_peak_ceiling_dbtp,
        loudness_report: ui.export_loudness_report(),
        ..Default::default()
    }
}

fn apply_view(ui: &PrismStudio, view: &ViewPreferences) {
    let height = ui
        .window()
        .size()
        .to_logical(ui.window().scale_factor())
        .height;
    ui.set_layout_preset(view.layout.clone().into());
    ui.set_workspace_name(view.workspace.clone().into());
    ui.set_monitor_height(
        view.monitor_height
            .clamp(220.0, (height - 360.0).max(220.0)),
    );
    // Older saved views kept History and Jobs beside the inspector; they are
    // tabs of the Project group now.
    let legacy_tab = matches!(view.inspector_tab.as_str(), "History" | "Jobs");
    ui.set_inspector_open(view.inspector_open && !legacy_tab);
    ui.set_inspector_tab(
        if legacy_tab {
            "Properties"
        } else {
            view.inspector_tab.as_str()
        }
        .into(),
    );
    ui.set_inspector_section(view.inspector_section.clone().into());
    ui.set_browser_tab(
        if legacy_tab {
            view.inspector_tab.as_str()
        } else {
            view.browser_tab.as_str()
        }
        .into(),
    );
    ui.set_snap_enabled(view.snapping);
    ui.set_show_work_area(view.show_work_area);
    ui.set_show_program_captions(view.show_program_captions);
    ui.set_caption_size(view.caption_size);
    ui.set_caption_background(view.caption_background);
    ui.set_caption_alignment(view.caption_alignment);
    ui.set_show_safe_guides(view.guides);
    ui.set_program_buttons(view.program_buttons.clone());
    ui.set_media_sort(view.media_sort);
    ui.set_media_filter(view.media_filter);
    ui.set_program_scope_mode(view.scope_mode);
    ui.set_show_monitor_scope(view.monitor_scope);
    ui.set_keyboard_preset(view.keyboard_preset.clone().into());
    ui.set_track_targets(view.targeted_tracks.join(",").into());
    ui.set_export_loudness_index(view.export_loudness);
    ui.set_export_loudness_custom(prism_export::LoudnessTarget {
        lufs: view.custom_lufs,
        true_peak_ceiling_dbtp: view.custom_true_peak_dbtp,
    });
    ui.set_export_loudness_text("".into());
    ui.set_export_loudness_report(view.loudness_report);
    ui.set_precision_open(false);
    ui.set_media_tools_open(false);
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
}

mod active_sequence;
mod audio_effects_ui;
mod blend_ui;
mod captions_ui;
mod clip_markers;
mod clip_mixer;
mod clip_reverse;
mod clip_speed;
mod clipboard;
mod colour_ui;
mod effect_presets;
mod effects_ui;
mod egui_ui;
mod frame_export;
mod frame_hold;
mod graphic_templates;
mod launcher;
mod link_edits;
mod lut_ui;
mod marker_colors_ui;
mod marker_navigation;
mod mask_keyframes;
mod mask_tracking;
mod media_browser;
mod metadata;
mod mix_playback;
mod mixer;
mod nest_preview;
mod nest_ui;
mod paste_attributes;
mod selection;
mod snapping;
mod targeting;
mod text_panel;
mod time_remap_ui;
pub(crate) mod toolkit;
// Kept one item per line; `rustfmt` would triple its length.
#[rustfmt::skip]
mod egui_state;
mod loudness_ui;
mod toolkit_plain;
mod track_layout;
mod transcription_ui;
mod workspaces;
use snapping::Drag;
mod media_drop;
mod path_shapes;
mod playback_resolution;
mod preview;
mod preview_dissolve;
mod preview_layers;
mod program_loop;
mod program_mask;
mod program_path_mask;
mod program_pen;
mod program_titles;
pub(crate) mod program_toolbar;
mod project;
mod project_bins;
mod project_edit;
mod recent;
mod recovery;
mod runtime;
mod runtime_edit;
mod runtime_source;
mod runtime_timeline;
mod runtime_titles;
mod runtime_view;
mod sequence_marks;
mod sequence_settings;
mod shuttle;
mod sound_ui;
mod source_bounds;
mod source_match;
mod source_playback;
mod timeline_keyframes;
mod track_edit;

use launcher::{filter_launcher, launch_default_export, launcher_actions};
use preview::{
    PreviewWorker, ProxyGeneration, display_timecode, display_timecode_at_rate, parse_timing,
    program_preview_target, timing_text,
};
use project::import_media_into_project;
use project_edit::{apply_project_summary, insert_stream_media_into_project};
use runtime::NativeExportRuntime;

#[cfg(test)]
use project_edit::bind_editor_callbacks;
#[cfg(test)]
use project_edit::{insert_media_into_project, insert_video_into_project};

pub use preview::NativeUiError;
pub use project_edit::launch;

#[cfg(test)]
mod blend_ui_tests;
#[cfg(test)]
mod captions_ui_tests;
#[cfg(test)]
mod clip_markers_tests;
#[cfg(test)]
mod clip_reverse_tests;
#[cfg(test)]
mod effects_ui_tests;
#[cfg(test)]
mod familiarity_tests;
#[cfg(test)]
mod frame_hold_tests;
#[cfg(test)]
mod journey_more_tests;
#[cfg(test)]
mod journey_social_tests;
#[cfg(test)]
mod journey_tests;
#[cfg(test)]
mod link_edit_tests;
#[cfg(test)]
mod loudness_ui_tests;
#[cfg(test)]
mod marquee_tests;
#[cfg(test)]
mod mixer_tests;
#[cfg(test)]
mod paste_attributes_tests;
#[cfg(test)]
mod program_mask_tests;
#[cfg(test)]
mod program_titles_tests;
#[cfg(test)]
mod scope_tests;
#[cfg(test)]
mod speed_tests;
#[cfg(test)]
mod sync_lock_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod text_panel_tests;
#[cfg(test)]
mod transcription_ui_tests;
#[cfg(test)]
mod visual_pipeline_tests;
#[cfg(test)]
mod workspace_exercises;
#[cfg(test)]
mod workspace_tests;
#[cfg(test)]
mod workspace_unit_tests;
