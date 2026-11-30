use super::*;

pub(super) fn import_media_into_project(
    project: &mut Project,
    path: &Path,
) -> Result<UndoRecord, String> {
    let metadata = FfprobeInspector::new(media_tool("ffprobe"))
        .inspect(path)
        .map_err(|error| error.to_string())?;
    let has_video = metadata
        .streams
        .iter()
        .any(|stream| matches!(stream.kind, StreamKind::Video(_)));
    let has_audio = metadata
        .streams
        .iter()
        .any(|stream| matches!(stream.kind, StreamKind::Audio(_)));
    let source_frame_rate = metadata
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => video.nominal_frame_rate.or(video.average_frame_rate),
            _ => None,
        });
    if !has_video && !has_audio {
        return Err(format!(
            "{} has no supported video or audio stream",
            path.display()
        ));
    }
    let duration = import_duration(path, has_video, metadata.duration)?;
    insert_stream_media_into_project(
        project,
        path,
        duration,
        has_video,
        has_audio,
        source_frame_rate,
    )
}

/// Clip length given to an imported still image; trim it like any clip.
pub(super) const STILL_IMAGE_DURATION: RationalTime = RationalTime::from_integer(5);

/// The clip length for an imported file: its container duration, or
/// [`STILL_IMAGE_DURATION`] for a still image, which has none (playback and
/// export loop it for any length).
pub(super) fn import_duration(
    path: &Path,
    has_video: bool,
    container: Option<RationalTime>,
) -> Result<RationalTime, String> {
    if has_video && prism_media::is_still_image(path) {
        return Ok(STILL_IMAGE_DURATION);
    }
    container
        .filter(|duration| duration.is_positive())
        .ok_or_else(|| format!("{} has no valid duration", path.display()))
}
