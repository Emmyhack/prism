//! Paused Program frames stacked from every visible video track, as export
//! composites them: bottom track first, each clip with its transform,
//! effects, keyframes, dissolve and blend mode over the picture beneath.
//! Each layer is decoded with its transparency and the layers are combined
//! with the CPU compositor (`prism_compositor::composite_over`), the
//! equation export's blend branches reproduce.

use super::media_tool;
use super::playback_resolution::PreviewScale;
use super::preview_dissolve::{PreviewBlend, dissolve_on_track, transition_rgba};
use prism_compositor::{BlendMode, Rgba, composite_over};
use prism_media::{DecodedVideoFrame, FfmpegReferenceDecoder, MediaProcessControl};
use prism_project::{
    ClipBlendMode, ClipTransform, MediaAsset, Project, Sequence, SequenceCanvas, TrackKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// One track's picture at the playhead.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PreviewLayer {
    pub(super) path: PathBuf,
    pub(super) time: RationalTime,
    /// Keyframes evaluated at the playhead.
    pub(super) transform: ClipTransform,
    /// Compiled effect filters, keyframes evaluated.
    pub(super) effects: String,
    pub(super) mode: ClipBlendMode,
    /// Inside a dissolve: the incoming clip blended over this one.
    pub(super) dissolve: Option<PreviewBlend>,
}

/// Every visible video track's picture at `time`, bottom track first.
/// Tracks with nothing there, or whose media is not in the project, are
/// left out.
pub(super) fn layers_at(
    project: &Project,
    sequence: &Sequence,
    time: RationalTime,
    mut media_path: impl FnMut(&MediaAsset) -> PathBuf,
    mut length: impl FnMut(&MediaAsset) -> Option<RationalTime>,
    frame: RationalTime,
    scale: PreviewScale,
) -> Vec<PreviewLayer> {
    let mut layers = Vec::new();
    for track in sequence
        .tracks
        .iter()
        .filter(|track| track.visible && track.kind == TrackKind::Video)
    {
        if let Some(dissolve) = dissolve_on_track(
            project,
            sequence,
            track,
            time,
            &mut media_path,
            &mut length,
            frame,
            scale,
        ) {
            layers.push(PreviewLayer {
                path: dissolve.outgoing_path,
                time: dissolve.outgoing_time,
                transform: dissolve.outgoing_transform,
                effects: dissolve.outgoing_effects,
                mode: dissolve.mode,
                dissolve: Some(dissolve.blend),
            });
            continue;
        }
        let Some(clip) = track.clips.iter().find(|clip| {
            clip.timeline_end()
                .is_ok_and(|end| clip.timeline_start <= time && time < end)
        }) else {
            continue;
        };
        let Some(asset) = project.media.get(&clip.media_id) else {
            continue;
        };
        let Ok(local) = time.checked_sub(clip.timeline_start) else {
            continue;
        };
        let source_time = match project.clip_hold(clip.id) {
            Some(held) => held,
            None => match project
                .clip_source_offset(clip, local)
                .and_then(|span| clip.source_start.checked_add(span).ok())
            {
                Some(source) => source,
                None => continue,
            },
        };
        layers.push(PreviewLayer {
            path: media_path(asset),
            time: source_time,
            transform: scale.transform(super::preview::picture_transform(
                project,
                sequence.id,
                clip,
                local,
                source_time,
            )),
            effects: prism_render::ffmpeg_preview_effect_filters(
                &project.evaluate_clip_effects(clip, local),
                scale.effect_scale(),
                project.luts(),
                "fx",
            ),
            mode: project.clip_blend_mode(clip.id),
            dissolve: None,
        });
    }
    layers
}

/// Whether `layers` differ from the single-clip Program frame: more than one
/// layer, or a lone clip blending with the black beneath it.
pub(super) fn needs_stacking(layers: &[PreviewLayer]) -> bool {
    layers.len() > 1
        || layers
            .iter()
            .any(|layer| layer.mode != ClipBlendMode::Normal)
}

/// The compositor's equation for `mode`.
const fn compositor_mode(mode: ClipBlendMode) -> BlendMode {
    match mode {
        ClipBlendMode::Normal => BlendMode::Normal,
        ClipBlendMode::Multiply => BlendMode::Multiply,
        ClipBlendMode::Screen => BlendMode::Screen,
        ClipBlendMode::Add => BlendMode::Additive,
        ClipBlendMode::Overlay => BlendMode::Overlay,
    }
}

/// One frame of `path` at `time`, transformed onto a transparent canvas.
fn decode_layer_frame(
    path: &Path,
    time: RationalTime,
    transform: ClipTransform,
    effects: &str,
    canvas: SequenceCanvas,
    cancelled: &AtomicBool,
) -> Result<DecodedVideoFrame, String> {
    let mut graph = "[0:v:0]setpts=PTS-STARTPTS[layer_raw];".to_owned();
    graph.push_str(
        &prism_render::ffmpeg_clip_transform_filter(
            "layer_raw",
            "layer",
            canvas.width,
            canvas.height,
            transform,
            effects,
        )
        .map_err(|error| error.to_string())?,
    );
    FfmpegReferenceDecoder::new(media_tool("ffmpeg"))
        .decode_video_frame_rgba_filtered_with_control(
            path,
            time,
            canvas.width,
            canvas.height,
            &graph,
            "layer",
            MediaProcessControl {
                timeout: Duration::from_secs(5),
                cancelled,
            },
        )
        .map_err(|error| error.to_string())
}

/// `layer`'s transparent picture, its dissolve already blended in.
fn decode_layer(
    layer: &PreviewLayer,
    canvas: SequenceCanvas,
    cancelled: &AtomicBool,
) -> Result<DecodedVideoFrame, String> {
    let mut frame = decode_layer_frame(
        &layer.path,
        layer.time,
        layer.transform,
        &layer.effects,
        canvas,
        cancelled,
    )?;
    if let Some(blend) = &layer.dissolve {
        let incoming = decode_layer_frame(
            &blend.path,
            blend.time,
            blend.transform,
            &blend.effects,
            canvas,
            cancelled,
        )?;
        if (incoming.width, incoming.height) == (frame.width, frame.height) {
            transition_rgba(
                &mut frame.rgba,
                &incoming.rgba,
                (frame.width, frame.height),
                blend.weight,
                (blend.kind, blend.settings),
            );
        }
    }
    Ok(frame)
}

/// The Program frame for `layers`: each decoded in parallel, then stacked
/// over opaque black.
pub(super) fn decode_stacked(
    layers: &[PreviewLayer],
    canvas: SequenceCanvas,
    cancelled: &AtomicBool,
) -> Result<DecodedVideoFrame, String> {
    let frames = std::thread::scope(|scope| {
        let handles: Vec<_> = layers
            .iter()
            .map(|layer| scope.spawn(move || decode_layer(layer, canvas, cancelled)))
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err("Layer decoder failed".to_owned()))
            })
            .collect::<Result<Vec<_>, String>>()
    })?;
    let mut picture = DecodedVideoFrame {
        width: canvas.width,
        height: canvas.height,
        rgba: [0, 0, 0, u8::MAX].repeat(
            usize::try_from(u64::from(canvas.width) * u64::from(canvas.height))
                .map_err(|error| error.to_string())?,
        ),
    };
    for (layer, frame) in layers.iter().zip(&frames) {
        if (frame.width, frame.height) == (picture.width, picture.height) {
            stack_rgba(&mut picture.rgba, &frame.rgba, layer.mode)?;
        }
    }
    Ok(picture)
}

/// `layer`'s matte: its transparency as an opaque grey picture, white where
/// the layer is opaque and black where it is clear, so a key's edge and
/// holes show plainly.
pub(super) fn decode_matte(
    layer: &PreviewLayer,
    canvas: SequenceCanvas,
    cancelled: &AtomicBool,
) -> Result<DecodedVideoFrame, String> {
    let mut frame = decode_layer(layer, canvas, cancelled)?;
    matte_rgba(&mut frame.rgba);
    Ok(frame)
}

/// Replaces each RGBA pixel by its alpha as opaque grey.
pub(super) fn matte_rgba(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = pixel[3];
        pixel.copy_from_slice(&[alpha, alpha, alpha, u8::MAX]);
    }
}

/// Composites straight-alpha `layer` over `below` (same size, RGBA) with
/// `mode`.
pub(super) fn stack_rgba(
    below: &mut [u8],
    layer: &[u8],
    mode: ClipBlendMode,
) -> Result<(), String> {
    let mode = compositor_mode(mode);
    let unit = |value: u8| f32::from(value) / 255.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    for (out, over) in below.chunks_exact_mut(4).zip(layer.chunks_exact(4)) {
        if over[3] == 0 {
            continue;
        }
        let background = Rgba::new(unit(out[0]), unit(out[1]), unit(out[2]), unit(out[3]))
            .map_err(|error| error.to_string())?;
        let foreground = Rgba::new(unit(over[0]), unit(over[1]), unit(over[2]), unit(over[3]))
            .map_err(|error| error.to_string())?;
        let result =
            composite_over(background, foreground, mode).map_err(|error| error.to_string())?;
        out.copy_from_slice(&[
            byte(result.red),
            byte(result.green),
            byte(result.blue),
            byte(result.alpha),
        ]);
    }
    Ok(())
}

#[cfg(test)]
#[path = "preview_layers_tests.rs"]
mod tests;
