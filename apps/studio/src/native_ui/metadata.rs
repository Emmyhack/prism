//! The Metadata panel's facts about the selected media: file, container,
//! video and audio streams. The file is inspected once on a background
//! thread when it is first selected and the result is cached by path, so a
//! relinked file is inspected again.

use super::{MetadataRow, NativeExportRuntime, PrismStudio, format_bytes, media_tool};
use crate::metadata_sets::{self, MetadataSet};
use prism_media::{FfprobeInspector, MediaMetadata, StreamKind};
use prism_timeline::RationalTime;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Inspection = Result<MediaMetadata, String>;

/// Cached inspections by source path, and the one in progress.
#[derive(Default)]
pub(super) struct MetadataState {
    cache: RefCell<BTreeMap<String, Inspection>>,
    pending: RefCell<Option<(String, Receiver<Inspection>)>>,
}

fn row(label: &str, value: impl Into<String>) -> MetadataRow {
    MetadataRow {
        label: label.into(),
        value: value.into().into(),
        heading: false,
    }
}

fn heading(label: &str) -> MetadataRow {
    MetadataRow {
        label: label.into(),
        value: "".into(),
        heading: true,
    }
}

/// `count/scale` as a frame rate with up to three decimals, e.g. "29.97 fps".
fn frames_per_second(rate: RationalTime) -> String {
    let fps = rate.as_seconds_f64();
    let text = format!("{fps:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} fps")
}

/// The Video section's rows for one video stream.
fn video_rows(rows: &mut Vec<MetadataRow>, codec: String, video: &prism_media::VideoMetadata) {
    rows.push(heading("Video"));
    rows.push(row("Codec", codec));
    if let (Some(width), Some(height)) = (video.width, video.height) {
        rows.push(row("Frame size", format!("{width} × {height}")));
    }
    if video.frame_rate_evidence == prism_media::FrameRateEvidence::VariableLikely {
        // Uneven frame spacing: say so, with the average, and how to fix it
        // (`docs/QUESTIONS.md`, "Variable frame rate").
        if let Some(rate) = video.average_frame_rate {
            rows.push(row(
                "Frame rate",
                format!("Variable, {} on average", frames_per_second(rate)),
            ));
        }
        rows.push(row(
            "Conform",
            "File › Conform Frame Rate makes it constant",
        ));
    } else if let Some(rate) = video.nominal_frame_rate.or(video.average_frame_rate) {
        rows.push(row("Frame rate", frames_per_second(rate)));
    }
    if let Some(format) = &video.pixel_format {
        rows.push(row("Pixel format", format.clone()));
    }
    if let Some(primaries) = &video.color_primaries {
        rows.push(row("Colour primaries", primaries.clone()));
    }
    if let Some(transfer) = &video.color_transfer {
        rows.push(row("Transfer", transfer.clone()));
    }
    if let Some(space) = &video.color_space {
        rows.push(row("Colour matrix", space.clone()));
    }
    if let Some(degrees) = video.rotation_degrees.filter(|degrees| *degrees != 0) {
        rows.push(row("Rotation", format!("{degrees}°")));
    }
    if let Some(timecode) = &video.timecode {
        rows.push(row("Start timecode", timecode.clone()));
    }
}

/// The field order in use (#624), and whether Interpret Footage set it by
/// hand (#652); nothing when neither the file nor the project says.
pub(super) fn field_order_row(
    rows: &mut Vec<MetadataRow>,
    path: &Path,
    file: Option<prism_media::FieldOrder>,
) {
    let name = |order| match order {
        prism_media::FieldOrder::Progressive => "Progressive",
        prism_media::FieldOrder::UpperFirst => "Upper field first",
        prism_media::FieldOrder::LowerFirst => "Lower field first",
    };
    let in_use = prism_media::known_field_order(path).or(file);
    let by_hand = in_use.is_some() && in_use != prism_media::inspected_field_order(path).or(file);
    if let Some(order) = in_use {
        rows.push(row(
            "Field order",
            if by_hand {
                format!("{} · set in Interpret Footage", name(order))
            } else {
                name(order).to_owned()
            },
        ));
    }
}

/// The pixel aspect in use (#656), and whether Interpret Footage set it by
/// hand; nothing when the pixels are square as the file says, or neither
/// the file nor the project says.
pub(super) fn pixel_aspect_row(
    rows: &mut Vec<MetadataRow>,
    path: &Path,
    file: Option<prism_media::PixelAspect>,
) {
    let in_use = prism_media::known_pixel_aspect(path).or(file);
    let by_hand = in_use.is_some() && in_use != prism_media::inspected_pixel_aspect(path).or(file);
    let Some(aspect) = in_use.filter(|aspect| by_hand || !aspect.is_square()) else {
        return;
    };
    let value = super::interpret_footage::pixel_aspect_value(aspect.num(), aspect.den());
    rows.push(row(
        "Pixel aspect",
        if by_hand {
            format!("{value} · set in Interpret Footage")
        } else {
            value
        },
    ));
}

/// The rows the Metadata panel shows for a file at `path` of `size` bytes.
pub(super) fn metadata_rows(
    path: &str,
    size: Option<u64>,
    inspection: Option<&Inspection>,
) -> Vec<MetadataRow> {
    let name = Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let mut rows = vec![heading("File"), row("Name", name), row("Location", path)];
    rows.push(row(
        "Size",
        size.map_or_else(|| "Unavailable".to_owned(), format_bytes),
    ));
    let metadata = match inspection {
        None => {
            rows.push(row("Details", "Reading the file…"));
            return rows;
        }
        Some(Err(error)) => {
            rows.push(row("Details", format!("Could not read the file: {error}")));
            return rows;
        }
        Some(Ok(metadata)) => metadata,
    };
    rows.push(row("Container", metadata.format_names.join(", ")));
    if let Some(duration) = metadata.duration {
        rows.push(row(
            "Duration",
            format!("{:.3} s", duration.as_seconds_f64()),
        ));
    }
    for stream in &metadata.streams {
        let codec = stream.codec.clone().unwrap_or_else(|| "unknown".to_owned());
        match &stream.kind {
            StreamKind::Video(video) => {
                video_rows(&mut rows, codec, video);
                field_order_row(&mut rows, Path::new(path), video.field_order);
                pixel_aspect_row(&mut rows, Path::new(path), video.pixel_aspect);
            }
            StreamKind::Audio(audio) => {
                rows.push(heading("Audio"));
                rows.push(row("Codec", codec));
                if let Some(rate) = audio.sample_rate {
                    rows.push(row("Sample rate", format!("{rate} Hz")));
                }
                let channels = match (audio.channels, &audio.channel_layout) {
                    (Some(count), Some(layout)) => format!("{count} ({layout})"),
                    (Some(count), None) => count.to_string(),
                    (None, Some(layout)) => layout.clone(),
                    (None, None) => "unknown".to_owned(),
                };
                rows.push(row("Channels", channels));
            }
            StreamKind::Other { .. } => {}
        }
    }
    let xmp = metadata
        .tags
        .iter()
        .filter(|(key, _)| {
            let key = key.to_ascii_lowercase();
            key.contains("xmp")
                || key.starts_with("dc:")
                || key.starts_with("iptc:")
                || key.starts_with("photoshop:")
        })
        .collect::<Vec<_>>();
    if !xmp.is_empty() {
        rows.push(heading("XMP"));
        rows.extend(xmp.into_iter().map(|(key, value)| row(key, value.clone())));
    }
    let camera = &metadata.camera;
    let details = [
        ("Make", &camera.make),
        ("Model", &camera.model),
        ("Software", &camera.software),
        ("Recorded", &camera.recorded),
        // "Location" is the file's folder in the File section.
        ("Recorded at", &camera.location),
        ("Written by", &camera.encoder),
    ];
    if details.iter().any(|(_, value)| value.is_some()) {
        rows.push(heading("Camera"));
        for (label, value) in details {
            if let Some(value) = value {
                rows.push(row(label, value.clone()));
            }
        }
    }
    rows
}

impl NativeExportRuntime {
    /// The selected media's source path, if any.
    pub(super) fn selected_media_path(&self, ui: &PrismStudio) -> Option<String> {
        let index = usize::try_from(ui.get_selected_media_index()).ok()?;
        let project = self.project.borrow();
        let asset = project.as_ref()?.media.values().nth(index)?;
        Some(asset.source_path.clone())
    }

    /// Shows the selected media's metadata, inspecting it in the background
    /// the first time.
    pub(super) fn request_metadata(&self, ui: &PrismStudio) {
        let Some(path) = self.selected_media_path(ui) else {
            ui.set_metadata_rows(super::toolkit::list(Vec::new()));
            return;
        };
        let known = self.metadata.cache.borrow().contains_key(&path);
        let waiting = self
            .metadata
            .pending
            .borrow()
            .as_ref()
            .is_some_and(|(pending, _)| *pending == path);
        if !known && !waiting {
            let (sender, receiver) = mpsc::channel();
            let probe_path = path.clone();
            std::thread::spawn(move || {
                let result = FfprobeInspector::new(media_tool("ffprobe"))
                    .inspect(Path::new(&probe_path))
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            *self.metadata.pending.borrow_mut() = Some((path.clone(), receiver));
        }
        self.show_metadata(ui, &path);
    }

    /// Takes a finished inspection and refreshes the panel.
    pub(super) fn poll_metadata(&self, ui: &PrismStudio) {
        let finished = {
            let pending = self.metadata.pending.borrow();
            let Some((path, receiver)) = pending.as_ref() else {
                return;
            };
            match receiver.try_recv() {
                Ok(result) => Some((path.clone(), result)),
                Err(TryRecvError::Disconnected) => {
                    Some((path.clone(), Err("inspection stopped".to_owned())))
                }
                Err(TryRecvError::Empty) => None,
            }
        };
        if let Some((path, result)) = finished {
            self.metadata.pending.borrow_mut().take();
            self.metadata
                .cache
                .borrow_mut()
                .insert(path.clone(), result);
            if self.selected_media_path(ui).as_deref() == Some(path.as_str()) {
                self.show_metadata(ui, &path);
            }
        }
    }

    pub(super) fn show_metadata(&self, ui: &PrismStudio, path: &str) {
        let size = std::fs::metadata(path).ok().map(|file| file.len());
        let cache = self.metadata.cache.borrow();
        let mut rows = metadata_rows(path, size, cache.get(path));
        let sidecar = super::xmp_sidecar::read_sidecar(Path::new(path));
        if !sidecar.is_empty() {
            rows.push(heading("XMP sidecar"));
            rows.extend(sidecar.into_iter().map(|(key, value)| row(&key, value)));
        }
        if let Some(found) = self.insight(path) {
            rows.push(heading("Media intelligence"));
            let tags = found.tags().join(", ");
            rows.push(row(
                "Tags",
                if tags.is_empty() {
                    "None".to_owned()
                } else {
                    tags
                },
            ));
            if found.transcribed {
                let words = found.transcript.trim();
                let shown = if words.is_empty() {
                    "No speech heard".to_owned()
                } else if words.chars().count() > 400 {
                    format!("{}…", words.chars().take(400).collect::<String>())
                } else {
                    words.to_owned()
                };
                rows.push(row("Spoken words", shown));
            }
        }
        ui.set_metadata_rows(super::toolkit::list(rows));
    }

    /// Your metadata sets, read from their file the first time.
    pub(super) fn metadata_sets(&self) -> Vec<MetadataSet> {
        let mut sets = self.metadata_sets.borrow_mut();
        sets.get_or_insert_with(|| {
            self.metadata_set_store
                .borrow()
                .as_deref()
                .and_then(|store| metadata_sets::load(store).ok())
                .unwrap_or_default()
        })
        .clone()
    }

    fn store_metadata_sets(&self, sets: Vec<MetadataSet>) -> Result<(), String> {
        if let Some(store) = self.metadata_set_store.borrow().as_deref() {
            metadata_sets::save(store, &sets).map_err(|error| error.to_string())?;
        }
        *self.metadata_sets.borrow_mut() = Some(sets);
        Ok(())
    }

    /// Saves `set`, replacing one of the same name.
    pub(super) fn save_metadata_set(&self, set: MetadataSet) -> Result<(), String> {
        self.store_metadata_sets(metadata_sets::with_saved(self.metadata_sets(), set)?)
    }

    /// Deletes the set named `name`.
    pub(super) fn delete_metadata_set(&self, name: &str) -> Result<(), String> {
        self.store_metadata_sets(metadata_sets::without(self.metadata_sets(), name))
    }

    /// Writes the selected media's logging fields to its XMP sidecar.
    pub(super) fn write_selected_sidecar(&self, ui: &PrismStudio) -> Result<PathBuf, String> {
        let media_id = self.selected_media_id(ui)?;
        let (path, log) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let asset = project.media.get(&media_id).ok_or("Media unavailable")?;
            (
                PathBuf::from(&asset.source_path),
                project.media_log(media_id).cloned().unwrap_or_default(),
            )
        };
        let label = log.label.map(super::marker_colors_ui::marker_color_label);
        let written = super::xmp_sidecar::write_sidecar(&path, &log, label)
            .map_err(|error| error.to_string())?;
        self.show_metadata(ui, &path.to_string_lossy());
        Ok(written)
    }

    /// Reads the selected media's XMP sidecar into its logging fields
    /// (#732), one undoable step; reports what happened.
    pub(super) fn read_selected_sidecar(&self, ui: &PrismStudio) -> Result<String, String> {
        let media_id = self.selected_media_id(ui)?;
        let (path, current) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let asset = project.media.get(&media_id).ok_or("Media unavailable")?;
            (
                PathBuf::from(&asset.source_path),
                project.media_log(media_id).cloned().unwrap_or_default(),
            )
        };
        let log = super::xmp_sidecar::read_into(&path, &current)?;
        let name = super::xmp_sidecar::sidecar_path(&path)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        if log == current {
            return Ok(format!("The logging fields already match {name}"));
        }
        self.commit(
            ui,
            prism_commands::Command::SetMediaLog { id: media_id, log },
            "Read XMP sidecar",
        )?;
        self.show_metadata(ui, &path.to_string_lossy());
        Ok(format!("Read the logging fields from {name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::{frames_per_second, metadata_rows};
    use prism_media::{
        AudioMetadata, FrameRateEvidence, MediaMetadata, StreamKind, StreamMetadata, VideoMetadata,
    };
    use prism_timeline::RationalTime;

    #[test]
    fn a_variable_frame_rate_is_named_with_its_average() -> Result<(), Box<dyn std::error::Error>> {
        let metadata = MediaMetadata {
            format_names: vec!["mov".to_owned()],
            duration: Some(RationalTime::from_integer(2)),
            streams: vec![StreamMetadata {
                index: 0,
                codec: Some("h264".to_owned()),
                time_base: None,
                kind: StreamKind::Video(VideoMetadata {
                    width: Some(1920),
                    height: Some(1080),
                    pixel_format: None,
                    nominal_frame_rate: Some(RationalTime::from_integer(30)),
                    average_frame_rate: Some(RationalTime::new(2_980, 100)?),
                    frame_rate_evidence: FrameRateEvidence::VariableLikely,
                    color_primaries: None,
                    color_transfer: None,
                    color_space: None,
                    rotation_degrees: None,
                    timecode: None,
                    field_order: None,
                    pixel_aspect: None,
                }),
            }],
            camera: prism_media::CameraMetadata::default(),
            tags: std::collections::BTreeMap::default(),
        };
        let rows = metadata_rows("/footage/phone.mp4", None, Some(&Ok(metadata)));
        let find = |label: &str| {
            rows.iter()
                .find(|row| row.label.as_str() == label)
                .map(|row| row.value.to_string())
        };
        assert_eq!(
            find("Frame rate").as_deref(),
            Some("Variable, 29.8 fps on average")
        );
        assert!(find("Conform").is_some_and(|text| text.contains("Conform Frame Rate")));
        Ok(())
    }

    #[test]
    fn rows_describe_the_file_and_each_stream() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            frames_per_second(RationalTime::new(30_000, 1_001)?),
            "29.97 fps"
        );
        assert_eq!(frames_per_second(RationalTime::new(25, 1)?), "25 fps");
        let metadata = MediaMetadata {
            format_names: vec!["mov".to_owned(), "mp4".to_owned()],
            duration: Some(RationalTime::new(3, 2)?),
            streams: vec![
                StreamMetadata {
                    index: 0,
                    codec: Some("h264".to_owned()),
                    time_base: None,
                    kind: StreamKind::Video(VideoMetadata {
                        width: Some(1920),
                        height: Some(1080),
                        pixel_format: Some("yuv420p".to_owned()),
                        nominal_frame_rate: Some(RationalTime::new(30_000, 1_001)?),
                        average_frame_rate: None,
                        frame_rate_evidence: FrameRateEvidence::Unknown,
                        color_primaries: None,
                        color_transfer: None,
                        color_space: None,
                        rotation_degrees: None,
                        timecode: Some("01:00:00:00".to_owned()),
                        field_order: None,
                        pixel_aspect: None,
                    }),
                },
                StreamMetadata {
                    index: 1,
                    codec: Some("aac".to_owned()),
                    time_base: None,
                    kind: StreamKind::Audio(AudioMetadata {
                        sample_rate: Some(48_000),
                        channels: Some(2),
                        channel_layout: Some("stereo".to_owned()),
                    }),
                },
            ],
            camera: prism_media::CameraMetadata {
                make: Some("Apple".to_owned()),
                model: Some("iPhone 15 Pro".to_owned()),
                recorded: Some("2026-11-30T10:20:30.000000Z".to_owned()),
                ..prism_media::CameraMetadata::default()
            },
            tags: std::collections::BTreeMap::default(),
        };
        let rows = metadata_rows("/footage/interview.mp4", Some(2_048), Some(&Ok(metadata)));
        let find = |label: &str| {
            rows.iter()
                .find(|row| row.label.as_str() == label)
                .map(|row| row.value.to_string())
        };
        assert_eq!(find("Name").as_deref(), Some("interview.mp4"));
        assert_eq!(find("Frame size").as_deref(), Some("1920 × 1080"));
        assert_eq!(find("Frame rate").as_deref(), Some("29.97 fps"));
        assert_eq!(find("Channels").as_deref(), Some("2 (stereo)"));
        assert_eq!(find("Start timecode").as_deref(), Some("01:00:00:00"));
        assert_eq!(find("Sample rate").as_deref(), Some("48000 Hz"));
        assert_eq!(find("Model").as_deref(), Some("iPhone 15 Pro"));
        assert_eq!(
            find("Recorded").as_deref(),
            Some("2026-11-30T10:20:30.000000Z")
        );
        assert_eq!(find("Software"), None, "absent details get no row");
        assert_eq!(
            rows.iter().filter(|row| row.heading).count(),
            4,
            "File, Video, Audio, Camera"
        );
        let reading = metadata_rows("/footage/interview.mp4", None, None);
        assert_eq!(
            reading.last().map(|row| row.value.to_string()).as_deref(),
            Some("Reading the file…")
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires PRISM_FFPROBE"]
    fn a_real_file_is_described_from_its_inspection() -> Result<(), Box<dyn std::error::Error>> {
        let ffprobe = std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?;
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/media/av-ntsc-48k.mp4");
        let inspection = prism_media::FfprobeInspector::new(std::path::PathBuf::from(ffprobe))
            .inspect(&fixture)
            .map_err(|error| error.to_string());
        let path = fixture.display().to_string();
        let size = std::fs::metadata(&fixture)?.len();
        let rows = metadata_rows(&path, Some(size), Some(&inspection));
        let find = |label: &str| {
            rows.iter()
                .find(|row| row.label.as_str() == label)
                .map(|row| row.value.to_string())
        };
        assert_eq!(find("Name").as_deref(), Some("av-ntsc-48k.mp4"));
        assert!(
            find("Frame size").is_some_and(|size| size.contains(" × ")),
            "{rows:?}"
        );
        assert_eq!(find("Frame rate").as_deref(), Some("29.97 fps"), "{rows:?}");
        assert_eq!(find("Sample rate").as_deref(), Some("48000 Hz"), "{rows:?}");
        Ok(())
    }
}
