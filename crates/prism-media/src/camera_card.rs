//! Camera cards (`docs/QUESTIONS.md`, "Camera card ingest"): recognising a
//! card's layout, listing its recordings (several files when the camera split
//! one), joining a split recording without re-encoding, and copying a card
//! with every file checked against the card by SHA-256.

use crate::MediaError;
use crate::supervised_process::{MediaProcessControl, capture};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long one part may take to inspect.
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
/// How far apart, in seconds, one part's end and the next part's start may be
/// for the second to continue the first.
const CONTINUITY: f64 = 0.1;
/// Bytes read and written at a time while copying.
const COPY_BLOCK: usize = 1 << 20;
/// File extensions a card recording can have.
const RECORDING_EXTENSIONS: [&str; 7] = ["mp4", "mov", "mts", "m2ts", "mxf", "avi", "mkv"];

/// A camera's way of laying out its card.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CardLayout {
    /// Sony XAVC (`PRIVATE/M4ROOT/CLIP`).
    SonyXavc,
    /// Sony XDCAM (`XDROOT/Clip`).
    SonyXdcam,
    /// AVCHD (`PRIVATE/AVCHD/BDMV/STREAM`).
    Avchd,
    /// Canon XF (`CONTENTS/CLIPS001`).
    CanonXf,
    /// `GoPro` (`DCIM/100GOPRO`).
    GoPro,
    /// Any other camera's `DCIM` folders (DJI, phones, most cameras).
    Dcim,
}

impl CardLayout {
    /// The layout's name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SonyXavc => "Sony XAVC",
            Self::SonyXdcam => "Sony XDCAM",
            Self::Avchd => "AVCHD",
            Self::CanonXf => "Canon XF",
            Self::GoPro => "GoPro",
            Self::Dcim => "DCIM",
        }
    }
}

/// What a camera says about a recording; each is absent when it does not say.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CardDetails {
    /// Camera maker.
    pub make: Option<String>,
    /// Camera model.
    pub model: Option<String>,
    /// When the recording was made, as the camera states it.
    pub recorded: Option<String>,
}

impl CardDetails {
    fn fill_from(&mut self, other: &Self) {
        for (mine, theirs) in [
            (&mut self.make, &other.make),
            (&mut self.model, &other.model),
            (&mut self.recorded, &other.recorded),
        ] {
            if mine.is_none() {
                mine.clone_from(theirs);
            }
        }
    }
}

/// One recording on a card.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// The name the camera gave it (its first file's name without extension,
    /// or its clip folder's name).
    pub name: String,
    /// The layout it was found in.
    pub layout: CardLayout,
    /// Its media files in playing order; more than one when the camera split it.
    pub parts: Vec<PathBuf>,
    /// Every file that belongs to it, parts and sidecars, to copy with it.
    pub files: Vec<PathBuf>,
    /// What the camera says about it.
    pub details: CardDetails,
    /// Its length in seconds, once inspected.
    pub duration: Option<f64>,
    /// Why it cannot be imported (a missing part or a file that cannot be
    /// read); `None` when it is complete.
    pub problem: Option<String>,
}

impl Recording {
    /// Whether it can be imported.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.problem.is_none()
    }

    /// Whether the camera split it across several files.
    #[must_use]
    pub fn spanned(&self) -> bool {
        self.parts.len() > 1
    }

    fn single(name: String, layout: CardLayout, part: PathBuf, files: Vec<PathBuf>) -> Self {
        let mut all = files;
        all.push(part.clone());
        Self {
            name,
            layout,
            parts: vec![part],
            files: sorted(all),
            details: CardDetails::default(),
            duration: None,
            problem: None,
        }
    }
}

/// A camera card: a folder holding one or more camera layouts.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraCard {
    /// The card's top folder.
    pub root: PathBuf,
    /// The card's name: its top folder's (the volume label for a mounted card).
    pub name: String,
    /// The layouts found on it.
    pub layouts: Vec<CardLayout>,
    /// Its recordings, by layout and then name.
    pub recordings: Vec<Recording>,
}

fn sorted(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.sort();
    files.dedup();
    files
}

fn card_error(reason: impl Into<String>) -> MediaError {
    MediaError::CameraCard {
        reason: reason.into(),
    }
}

/// The entry of `folder` called `name`, ignoring case (cards are written by
/// cameras in capitals and read on case-sensitive systems too).
fn child(folder: &Path, name: &str) -> Option<PathBuf> {
    let exact = folder.join(name);
    if exact.exists() {
        return Some(exact);
    }
    fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(name)
        })
        .map(|entry| entry.path())
}

/// The folder `path` names below `folder`, one name at a time, ignoring case.
fn folder_at(folder: &Path, path: &[&str]) -> Option<PathBuf> {
    path.iter()
        .try_fold(folder.to_path_buf(), |folder, name| child(&folder, name))
        .filter(|found| found.is_dir())
}

/// The files and folders directly in `folder`, by name; hidden ones left out.
fn listing(folder: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            folders.push(path);
        } else if path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    folders.sort();
    (files, folders)
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|wanted| extension.eq_ignore_ascii_case(wanted))
        })
}

fn is_recording_file(path: &Path) -> bool {
    has_extension(path, &RECORDING_EXTENSIONS)
}

fn stream_folders(root: &Path) -> Vec<PathBuf> {
    [
        &["PRIVATE", "AVCHD", "BDMV", "STREAM"][..],
        &["AVCHD", "BDMV", "STREAM"],
        &["BDMV", "STREAM"],
    ]
    .iter()
    .filter_map(|path| folder_at(root, path))
    .collect()
}

/// The layouts `folder` holds as a card's top folder.
fn layouts_at(folder: &Path) -> Vec<CardLayout> {
    let mut layouts = Vec::new();
    if folder_at(folder, &["PRIVATE", "M4ROOT", "CLIP"]).is_some() {
        layouts.push(CardLayout::SonyXavc);
    }
    if folder_at(folder, &["XDROOT", "Clip"]).is_some() {
        layouts.push(CardLayout::SonyXdcam);
    }
    if !stream_folders(folder).is_empty() {
        layouts.push(CardLayout::Avchd);
    }
    if folder_at(folder, &["CONTENTS", "CLIPS001"]).is_some() {
        layouts.push(CardLayout::CanonXf);
    }
    if let Some(dcim) = folder_at(folder, &["DCIM"]) {
        let (_, folders) = listing(&dcim);
        if folders.iter().any(|folder| gopro_folder(folder)) {
            layouts.push(CardLayout::GoPro);
        }
        if folders.iter().any(|folder| !gopro_folder(folder)) {
            layouts.push(CardLayout::Dcim);
        }
    }
    layouts
}

fn gopro_folder(folder: &Path) -> bool {
    folder.file_name().is_some_and(|name| {
        name.to_string_lossy()
            .to_ascii_uppercase()
            .ends_with("GOPRO")
    })
}

/// The top folder of the camera card `path` is on (`path` itself or the
/// nearest folder above it with a camera layout).
#[must_use]
pub fn find_card_root(path: &Path) -> Option<PathBuf> {
    let is_card = |folder: &Path| folder.is_dir() && !layouts_at(folder).is_empty();
    let nearest = path.ancestors().find(|folder| is_card(folder))?;
    // AVCHD nests its layout (`PRIVATE/AVCHD/BDMV`), so the folders just
    // above a match can match too: the card's top is the highest of them.
    let top = nearest
        .ancestors()
        .skip(1)
        .take(2)
        .filter(|folder| is_card(folder))
        .last()
        .unwrap_or(nearest);
    Some(top.to_path_buf())
}

/// Lists the recordings on the card whose top folder is `root`, from file
/// names and sidecar files alone; [`settle_card`] then inspects them.
///
/// # Errors
///
/// Returns [`MediaError::CameraCard`] when `root` holds no camera layout.
pub fn read_card(root: &Path) -> Result<CameraCard, MediaError> {
    let layouts = layouts_at(root);
    if layouts.is_empty() {
        return Err(card_error(format!(
            "{} is not a camera card",
            root.display()
        )));
    }
    let mut recordings = Vec::new();
    for layout in &layouts {
        match layout {
            CardLayout::SonyXavc => {
                if let Some(folder) = folder_at(root, &["PRIVATE", "M4ROOT", "CLIP"]) {
                    recordings.extend(sony_recordings(root, &folder, *layout));
                }
            }
            CardLayout::SonyXdcam => {
                if let Some(folder) = folder_at(root, &["XDROOT", "Clip"]) {
                    recordings.extend(sony_recordings(root, &folder, *layout));
                }
            }
            CardLayout::Avchd => {
                for folder in stream_folders(root) {
                    recordings.extend(avchd_recordings(&folder));
                }
            }
            CardLayout::CanonXf => {
                if let Some(folder) = folder_at(root, &["CONTENTS", "CLIPS001"]) {
                    recordings.extend(canon_recordings(&folder));
                }
            }
            CardLayout::GoPro | CardLayout::Dcim => {
                let Some(dcim) = folder_at(root, &["DCIM"]) else {
                    continue;
                };
                for folder in listing(&dcim).1 {
                    match (layout, gopro_folder(&folder)) {
                        (CardLayout::GoPro, true) => recordings.extend(gopro_recordings(&folder)),
                        (CardLayout::Dcim, false) => recordings.extend(dcim_recordings(&folder)),
                        _ => {}
                    }
                }
            }
        }
    }
    let name = root.file_name().map_or_else(
        || "Card".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    Ok(CameraCard {
        root: root.to_path_buf(),
        name,
        layouts,
        recordings,
    })
}

/// Sony XAVC and XDCAM: one file per recording, `C0001.MP4` with its
/// `C0001M01.XML` metadata, plus a thumbnail beside the clip folder.
fn sony_recordings(root: &Path, folder: &Path, layout: CardLayout) -> Vec<Recording> {
    let (files, _) = listing(folder);
    let thumbnails = [
        folder_at(root, &["PRIVATE", "M4ROOT", "THMBNL"]),
        folder_at(root, &["XDROOT", "Thmbnl"]),
    ];
    files
        .iter()
        .filter(|file| is_recording_file(file))
        .map(|part| {
            let name = stem(part);
            let prefix = name.to_ascii_uppercase();
            let mut extra: Vec<PathBuf> = files
                .iter()
                .filter(|file| *file != part)
                .filter(|file| stem(file).to_ascii_uppercase().starts_with(&prefix))
                .cloned()
                .collect();
            for thumbnails in thumbnails.iter().flatten() {
                extra.extend(
                    listing(thumbnails)
                        .0
                        .into_iter()
                        .filter(|file| stem(file).to_ascii_uppercase().starts_with(&prefix)),
                );
            }
            let details = extra
                .iter()
                .filter(|file| has_extension(file, &["xml"]))
                .map(|file| sidecar_details(file))
                .next()
                .unwrap_or_default();
            let mut recording = Recording::single(name, layout, part.clone(), extra);
            recording.details = details;
            recording
        })
        .collect()
}

/// AVCHD: each `STREAM/00000.MTS` with its `CLIPINF/00000.CPI`, plus the
/// index and playlist files every recording needs. A camera that splits a
/// long recording writes parts whose timing runs on; [`settle_card`] joins
/// those.
fn avchd_recordings(stream: &Path) -> Vec<Recording> {
    let Some(bdmv) = stream.parent() else {
        return Vec::new();
    };
    let (mut shared, folders) = listing(bdmv);
    for folder in &folders {
        let name = folder
            .file_name()
            .map(|name| name.to_string_lossy().to_ascii_uppercase())
            .unwrap_or_default();
        if name == "PLAYLIST" || name == "BACKUP" {
            shared.extend(listing(folder).0);
        }
    }
    let clip_info = child(bdmv, "CLIPINF").map(|folder| listing(&folder).0);
    listing(stream)
        .0
        .into_iter()
        .filter(|file| is_recording_file(file))
        .map(|part| {
            let name = stem(&part);
            let mut extra = shared.clone();
            extra.extend(
                clip_info
                    .iter()
                    .flatten()
                    .filter(|file| stem(file).eq_ignore_ascii_case(&name))
                    .cloned(),
            );
            Recording::single(name, CardLayout::Avchd, part, extra)
        })
        .collect()
}

/// Canon XF: one folder per recording (`CLIPS001/AA0001/`) holding its parts
/// `AA000101.MXF`, `AA000102.MXF`… and its metadata.
fn canon_recordings(clips: &Path) -> Vec<Recording> {
    listing(clips)
        .1
        .into_iter()
        .filter_map(|folder| {
            let (files, _) = listing(&folder);
            let parts: Vec<PathBuf> = files
                .iter()
                .filter(|file| is_recording_file(file))
                .cloned()
                .collect();
            if parts.is_empty() {
                return None;
            }
            let name = folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let details = files
                .iter()
                .filter(|file| has_extension(file, &["xml"]))
                .map(|file| sidecar_details(file))
                .next()
                .unwrap_or_default();
            let numbers: Vec<Option<u32>> = parts
                .iter()
                .map(|part| {
                    let stem = stem(part);
                    stem.get(stem.len().saturating_sub(2)..)
                        .and_then(|digits| digits.parse().ok())
                })
                .collect();
            let problem = missing_part(&numbers, 1, &parts);
            Some(Recording {
                name,
                layout: CardLayout::CanonXf,
                parts,
                files: sorted(files),
                details,
                duration: None,
                problem,
            })
        })
        .collect()
}

/// Names the first part missing from `numbers` (each part's number, in
/// order), which should run on from `first`.
fn missing_part(numbers: &[Option<u32>], first: u32, parts: &[PathBuf]) -> Option<String> {
    let mut expected = first;
    for (number, part) in numbers.iter().zip(parts) {
        let Some(number) = *number else {
            return Some(format!(
                "{} is not numbered as a part",
                part.file_name()?.to_string_lossy()
            ));
        };
        if number != expected {
            return Some(format!("part {expected} is missing"));
        }
        expected += 1;
    }
    None
}

/// A `GoPro` file name's recording number, chapter and style: `GOPR0042` is
/// chapter 0 of 42 and `GP010042` its chapter 1 (older cameras);
/// `GX010042` and `GH020042` are chapters 1 and 2 of 42 (newer cameras; `GL`
/// names their low-resolution copies).
fn gopro_name(stem: &str) -> Option<(u32, u32, bool)> {
    let upper = stem.to_ascii_uppercase();
    if !upper.is_ascii() || upper.len() != 8 {
        return None;
    }
    if let Some(number) = upper.strip_prefix("GOPR") {
        return Some((number.parse().ok()?, 0, false));
    }
    let letters = upper.get(..2)?;
    if !letters.starts_with('G') || !letters.chars().all(|letter| letter.is_ascii_uppercase()) {
        return None;
    }
    let chapter = upper.get(2..4)?.parse().ok()?;
    let number = upper.get(4..)?.parse().ok()?;
    Some((number, chapter, letters != "GP"))
}

/// `GoPro`: chapters of one recording share its number.
fn gopro_recordings(folder: &Path) -> Vec<Recording> {
    let (files, _) = listing(folder);
    let mut keys: Vec<(u32, bool)> = files
        .iter()
        .filter(|file| has_extension(file, &["mp4"]))
        .filter_map(|file| gopro_name(&stem(file)).map(|(number, _, new)| (number, new)))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter()
        .map(|(number, new)| {
            let mut chapters: Vec<(u32, PathBuf)> = files
                .iter()
                .filter(|file| has_extension(file, &["mp4"]))
                .filter_map(|file| {
                    let (n, chapter, style) = gopro_name(&stem(file))?;
                    (n == number && style == new).then(|| (chapter, file.clone()))
                })
                .collect();
            chapters.sort();
            let numbers: Vec<Option<u32>> =
                chapters.iter().map(|(chapter, _)| Some(*chapter)).collect();
            let parts: Vec<PathBuf> = chapters.into_iter().map(|(_, part)| part).collect();
            let problem = missing_part(&numbers, u32::from(new), &parts);
            let sidecars = files.iter().filter(|file| {
                !has_extension(file, &["mp4"])
                    && gopro_name(&stem(file))
                        .is_some_and(|(n, _, style)| n == number && style == new)
            });
            let mut all: Vec<PathBuf> = sidecars.cloned().collect();
            all.extend(parts.iter().cloned());
            Recording {
                name: parts.first().map(|part| stem(part)).unwrap_or_default(),
                layout: CardLayout::GoPro,
                parts,
                files: sorted(all),
                details: CardDetails::default(),
                duration: None,
                problem,
            }
        })
        .collect()
}

/// Other `DCIM` folders: every video file is a recording, with any file of
/// the same name beside it (subtitles, thumbnails, low-resolution copies).
fn dcim_recordings(folder: &Path) -> Vec<Recording> {
    let (files, _) = listing(folder);
    files
        .iter()
        .filter(|file| is_recording_file(file))
        .map(|part| {
            let name = stem(part);
            let extra = files
                .iter()
                .filter(|file| *file != part && stem(file).eq_ignore_ascii_case(&name))
                .cloned()
                .collect();
            Recording::single(name, CardLayout::Dcim, part.clone(), extra)
        })
        .collect()
}

fn sidecar_details(path: &Path) -> CardDetails {
    fs::read_to_string(path)
        .map(|text| parse_sidecar(&text))
        .unwrap_or_default()
}

/// The maker, model and recording date a camera's XML metadata names, in
/// Sony's (`<Device manufacturer modelName>`, `<CreationDate value>`) or
/// element-per-value form.
fn parse_sidecar(text: &str) -> CardDetails {
    let mut details = CardDetails::default();
    let Ok(document) = roxmltree::Document::parse(text) else {
        return details;
    };
    let set = |slot: &mut Option<String>, value: Option<&str>| {
        if slot.is_none() {
            *slot = value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
        }
    };
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let text = node.text();
        match node.tag_name().name().to_ascii_lowercase().as_str() {
            "device" => {
                set(&mut details.make, node.attribute("manufacturer"));
                set(&mut details.model, node.attribute("modelName"));
            }
            "manufacturer" | "make" => set(&mut details.make, text),
            "modelname" | "model" => set(&mut details.model, text),
            "creationdate" | "recordingdate" | "startdate" => {
                set(&mut details.recorded, node.attribute("value").or(text));
            }
            _ => {}
        }
    }
    details
}

/// What inspecting one part found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartTiming {
    /// When its first packet plays, in seconds.
    pub start: Option<f64>,
    /// Its length in seconds.
    pub duration: Option<f64>,
    /// The time of day its timecode gives for its first frame, in seconds.
    pub timecode: Option<f64>,
    /// What its own tags say about the camera.
    pub details: CardDetails,
}

/// Inspects one part with `ffprobe`.
///
/// # Errors
///
/// Returns [`MediaError`] when `ffprobe` cannot read the file.
pub fn probe_part(
    ffprobe: &Path,
    path: &Path,
    cancelled: &AtomicBool,
) -> Result<PartTiming, MediaError> {
    let mut command = Command::new(ffprobe);
    command
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=start_time,duration:format_tags:stream=codec_type,avg_frame_rate:stream_tags=timecode",
            "-of",
            "json",
        ])
        .arg(path);
    let output = capture(
        &mut command,
        1 << 20,
        1 << 16,
        MediaProcessControl {
            timeout: PROBE_TIMEOUT,
            cancelled,
        },
    )?;
    if !output.status.success() {
        return Err(MediaError::Inspector {
            status: output.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    Ok(part_timing(&json))
}

fn part_timing(json: &serde_json::Value) -> PartTiming {
    let number = |value: &serde_json::Value| value.as_str().and_then(|text| text.parse().ok());
    let format = &json["format"];
    let tags: std::collections::BTreeMap<String, String> = format["tags"]
        .as_object()
        .map(|tags| {
            tags.iter()
                .filter_map(|(key, value)| {
                    Some((key.to_ascii_lowercase(), value.as_str()?.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    let camera = crate::probe::camera_metadata(&tags);
    let streams = json["streams"].as_array().cloned().unwrap_or_default();
    let rate = streams
        .iter()
        .find(|stream| stream["codec_type"] == "video")
        .and_then(|stream| stream["avg_frame_rate"].as_str())
        .and_then(|rate| {
            let (count, scale) = rate.split_once('/')?;
            let rate = prism_timeline::RationalTime::new(count.parse().ok()?, scale.parse().ok()?);
            rate.ok().filter(|rate| rate.is_positive())
        });
    let timecode = streams
        .iter()
        .filter_map(|stream| stream["tags"]["timecode"].as_str())
        .chain(tags.get("timecode").map(String::as_str))
        .next()
        .zip(rate)
        .and_then(|(timecode, rate)| crate::timecode_time(timecode, rate))
        .map(prism_timeline::RationalTime::as_seconds_f64);
    PartTiming {
        start: number(&format["start_time"]),
        duration: number(&format["duration"]),
        timecode,
        details: CardDetails {
            make: camera.make,
            model: camera.model,
            recorded: camera.recorded,
        },
    }
}

/// Whether `next` picks up where `previous` ended: by timecode when both
/// have one, otherwise by their packet times.
fn continues(previous: &PartTiming, next: &PartTiming) -> Option<bool> {
    let duration = previous.duration?;
    if let (Some(earlier), Some(later)) = (previous.timecode, next.timecode) {
        return Some((earlier + duration - later).abs() <= CONTINUITY);
    }
    let start = previous.start?;
    let next = next.start?;
    // A part whose clock starts again (each from zero, as chapters of most
    // cameras do) says nothing about the one before.
    if next <= start + CONTINUITY {
        return None;
    }
    Some((start + duration - next).abs() <= CONTINUITY)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Inspects every part of `card` with `probe`: a part that cannot be read
/// marks its recording incomplete, named parts that do not run on from each
/// other do too, AVCHD recordings whose timing runs on are joined into one,
/// and details the sidecars left out come from the first part's own tags.
pub fn settle_card(
    card: &mut CameraCard,
    probe: &mut dyn FnMut(&Path) -> Result<PartTiming, String>,
) {
    let mut settled: Vec<(Recording, Vec<PartTiming>)> = Vec::new();
    for mut recording in std::mem::take(&mut card.recordings) {
        let mut timings = Vec::new();
        for part in &recording.parts {
            match probe(part) {
                Ok(timing) => timings.push(timing),
                Err(error) => {
                    recording.problem.get_or_insert_with(|| {
                        format!("{} cannot be read: {error}", file_name(part))
                    });
                    timings.push(PartTiming::default());
                }
            }
        }
        if recording.problem.is_none() {
            for (index, pair) in timings.windows(2).enumerate() {
                if continues(&pair[0], &pair[1]) == Some(false) {
                    recording.problem = Some(format!(
                        "{} does not continue {}",
                        file_name(&recording.parts[index + 1]),
                        file_name(&recording.parts[index])
                    ));
                    break;
                }
            }
        }
        if let Some((previous, previous_timings)) = settled.last_mut()
            && recording.layout == CardLayout::Avchd
            && previous.layout == CardLayout::Avchd
            && previous.complete()
            && recording.complete()
            && previous.parts.first().and_then(|part| part.parent())
                == recording.parts.first().and_then(|part| part.parent())
            && previous_timings
                .last()
                .zip(timings.first())
                .and_then(|(earlier, later)| continues(earlier, later))
                == Some(true)
        {
            previous.parts.append(&mut recording.parts);
            previous.files.append(&mut recording.files);
            previous.files = sorted(std::mem::take(&mut previous.files));
            previous_timings.append(&mut timings);
            continue;
        }
        settled.push((recording, timings));
    }
    card.recordings = settled
        .into_iter()
        .map(|(mut recording, timings)| {
            if let Some(first) = timings.first() {
                recording.details.fill_from(&first.details);
            }
            recording.duration = timings
                .iter()
                .map(|timing| timing.duration)
                .sum::<Option<f64>>();
            recording
        })
        .collect();
}

/// Joins a split recording's parts, in order and without re-encoding, into
/// the `QuickTime` movie `output`, tagged with what the camera said about it.
///
/// # Errors
///
/// Returns [`MediaError`] for an existing destination, a missing folder,
/// cancellation, or an `FFmpeg` failure; partial output is removed.
pub fn join_recording(
    ffmpeg: &Path,
    recording: &Recording,
    output: &Path,
    cancelled: &AtomicBool,
) -> Result<PathBuf, MediaError> {
    if output.exists() {
        return Err(MediaError::ProxyDestinationExists(output.to_path_buf()));
    }
    let parent = output
        .parent()
        .filter(|parent| parent.is_dir())
        .ok_or_else(|| MediaError::InvalidProxyOutputParent(output.to_path_buf()))?;
    let tag = format!(".{}.join-{}", file_name(output), std::process::id());
    let list = parent.join(format!("{tag}.txt"));
    let work = parent.join(format!("{tag}.mov"));
    let mut text = String::from("ffconcat version 1.0\n");
    for part in &recording.parts {
        let part = part
            .canonicalize()
            .map_err(|error| card_error(format!("{}: {error}", part.display())))?;
        let quoted = part.to_string_lossy().replace('\'', "'\\''");
        let _ = writeln!(text, "file '{quoted}'");
    }
    fs::write(&list, text)?;
    let mut command = Command::new(ffmpeg);
    command
        .args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-map", "0:v?", "-map", "0:a?", "-c", "copy", "-dn"]);
    let details = &recording.details;
    for (key, value) in [
        ("make", &details.make),
        ("model", &details.model),
        ("creation_time", &details.recorded),
    ] {
        if let Some(value) = value {
            command.arg("-metadata").arg(format!("{key}={value}"));
        }
    }
    command.args(["-f", "mov"]).arg(&work);
    let result = super::reverse::run(&mut command, cancelled)
        .map_err(|error| match error {
            MediaError::ReverseRender { stderr } => card_error(format!(
                "joining {} failed: {}",
                recording.name,
                stderr.trim()
            )),
            other => other,
        })
        .and_then(|()| {
            fs::hard_link(&work, output).map_err(|error| {
                if output.exists() {
                    MediaError::ProxyDestinationExists(output.to_path_buf())
                } else {
                    card_error(error.to_string())
                }
            })
        });
    let _ = fs::remove_file(&work);
    let _ = fs::remove_file(&list);
    result.map(|()| output.to_path_buf())
}

/// What to copy from a card, and where.
#[derive(Clone, Debug)]
pub struct IngestRequest {
    /// The card, as [`read_card`] and [`settle_card`] found it.
    pub card: CameraCard,
    /// Indices of the recordings to copy; `None` copies the whole card.
    pub selected: Option<Vec<usize>>,
    /// The folder the card's copy goes in, as `<destination>/<card name>/`.
    pub destination: PathBuf,
}

/// What an ingest copied.
#[derive(Clone, Debug)]
pub struct IngestOutcome {
    /// The card's copy: `<destination>/<card name>/`.
    pub folder: PathBuf,
    /// The ingest report written in it.
    pub report: PathBuf,
    /// The recordings copied, with paths in the copy; one whose copy failed
    /// is marked incomplete.
    pub recordings: Vec<Recording>,
    /// How many files were copied and matched the card.
    pub verified: usize,
    /// Files that could not be copied or did not match, with why.
    pub failed: Vec<(PathBuf, String)>,
}

/// Every file on the card: hidden files and system folders left out.
fn every_file(folder: &Path, files: &mut Vec<PathBuf>) {
    let (found, folders) = listing(folder);
    files.extend(found);
    for folder in folders {
        let name = file_name(&folder);
        if name != "System Volume Information" && !name.starts_with('$') {
            every_file(&folder, files);
        }
    }
}

/// Copies part of a card (or all of it) into `<destination>/<card name>/`,
/// keeping its layout. Each file is written beside its place, read back and
/// checked against the card by SHA-256 before it takes its name; a file that
/// does not match is removed and reported. A file already there with the same
/// contents counts as copied. `progress` is told the bytes done and in all.
/// The report lists every file with its SHA-256.
///
/// # Errors
///
/// Returns [`MediaError`] when the copy's folder or the report cannot be
/// written, or [`MediaError::OperationCancelled`] when `cancelled` is set
/// (files already checked stay).
pub fn ingest_card(
    request: &IngestRequest,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &AtomicBool,
) -> Result<IngestOutcome, MediaError> {
    let card = &request.card;
    let chosen: Vec<&Recording> = match &request.selected {
        Some(indices) => indices
            .iter()
            .filter_map(|index| card.recordings.get(*index))
            .collect(),
        None => card.recordings.iter().collect(),
    };
    let files = if request.selected.is_some() {
        sorted(
            chosen
                .iter()
                .flat_map(|recording| recording.files.iter().cloned())
                .collect(),
        )
    } else {
        let mut files = Vec::new();
        every_file(&card.root, &mut files);
        sorted(files)
    };
    let folder = request.destination.join(&card.name);
    if folder.starts_with(&card.root) {
        return Err(card_error("the copy cannot go on the card itself"));
    }
    fs::create_dir_all(&folder)?;
    let copy_of = |file: &Path| {
        file.strip_prefix(&card.root)
            .map(|relative| folder.join(relative))
    };
    let total = files
        .iter()
        .filter_map(|file| file.metadata().ok())
        .map(|metadata| metadata.len())
        .sum::<u64>();
    let mut done = 0_u64;
    progress(done, total);
    let mut lines = Vec::new();
    let mut failed = Vec::new();
    let mut verified = 0;
    for file in &files {
        let Ok(destination) = copy_of(file) else {
            continue;
        };
        let relative = destination
            .strip_prefix(&folder)
            .unwrap_or(&destination)
            .display()
            .to_string();
        let size = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        let result = copy_verified(file, &destination, cancelled, &mut |bytes| {
            progress(done + bytes, total);
        });
        done += size;
        progress(done, total);
        match result {
            Ok(hash) => {
                verified += 1;
                lines.push(format!("OK      {hash}  {size:>12}  {relative}"));
            }
            Err(MediaError::OperationCancelled) => return Err(MediaError::OperationCancelled),
            Err(error) => {
                lines.push(format!("FAILED  {relative}: {error}"));
                failed.push((file.clone(), error.to_string()));
            }
        }
    }
    let recordings: Vec<Recording> = chosen
        .into_iter()
        .map(|recording| {
            let mut copy = recording.clone();
            for path in copy.parts.iter_mut().chain(copy.files.iter_mut()) {
                if let Ok(destination) = copy_of(path) {
                    *path = destination;
                }
            }
            if copy.problem.is_none()
                && let Some((file, _)) = failed
                    .iter()
                    .find(|(file, _)| recording.files.contains(file))
            {
                copy.problem = Some(format!("{} did not copy correctly", file_name(file)));
            }
            copy
        })
        .collect();
    let report = write_report(card, &folder, &recordings, &lines)?;
    Ok(IngestOutcome {
        folder,
        report,
        recordings,
        verified,
        failed,
    })
}

fn write_report(
    card: &CameraCard,
    folder: &Path,
    recordings: &[Recording],
    lines: &[String],
) -> Result<PathBuf, MediaError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let stamp = utc_stamp(now);
    let mut text = format!(
        "Prism ingest report\nCard: {}\nFrom: {}\nTo: {}\nWhen: {} UTC\nLayouts: {}\n\nFiles (SHA-256, bytes, path):\n",
        card.name,
        card.root.display(),
        folder.display(),
        stamp.replace('_', " "),
        card.layouts
            .iter()
            .map(|layout| layout.label())
            .collect::<Vec<_>>()
            .join(", "),
    );
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("\nRecordings:\n");
    for recording in recordings {
        let parts = recording.parts.len();
        match &recording.problem {
            None => {
                let _ = writeln!(text, "OK          {} ({parts} part(s))", recording.name);
            }
            Some(problem) => {
                let _ = writeln!(text, "INCOMPLETE  {}: {problem}", recording.name);
            }
        }
    }
    let report = folder.join(format!(
        "Ingest report {}.txt",
        stamp.replace([':', '_'], "-")
    ));
    fs::write(&report, text)?;
    Ok(report)
}

/// `seconds` since 1970 as `YYYY-MM-DD_HH:MM:SS` in UTC.
#[must_use]
pub fn utc_stamp(seconds: u64) -> String {
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let time = seconds % 86_400;
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}_{:02}:{:02}:{:02}",
        time / 3600,
        time % 3600 / 60,
        time % 60
    )
}

pub(crate) fn hash_file(path: &Path, cancelled: &AtomicBool) -> Result<String, MediaError> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut block = vec![0; COPY_BLOCK];
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(MediaError::OperationCancelled);
        }
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        hasher.update(&block[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Checks the file at `copy` against the card's SHA-256 `expected`, removing
/// it when they differ.
fn verify_copy(copy: &Path, expected: &str, cancelled: &AtomicBool) -> Result<(), MediaError> {
    let actual = hash_file(copy, cancelled)?;
    if actual == expected {
        return Ok(());
    }
    let _ = fs::remove_file(copy);
    Err(card_error(
        "the copy does not match the card (SHA-256 differs); it was removed",
    ))
}

/// Copies `source` to `destination` through a hidden file beside it, checks
/// the copy, and returns the card file's SHA-256.
fn copy_verified(
    source: &Path,
    destination: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<String, MediaError> {
    if destination.exists() {
        let expected = hash_file(source, cancelled)?;
        return if hash_file(destination, cancelled)? == expected {
            progress(source.metadata()?.len());
            Ok(expected)
        } else {
            Err(card_error(
                "a different file is already there; it was left alone",
            ))
        };
    }
    let parent = destination
        .parent()
        .ok_or_else(|| card_error("the copy has no folder"))?;
    fs::create_dir_all(parent)?;
    let work = parent.join(format!(
        ".{}.ingest-{}",
        file_name(destination),
        std::process::id()
    ));
    let result = (|| {
        let mut input = fs::File::open(source)?;
        let mut output = fs::File::create(&work)?;
        let mut hasher = Sha256::new();
        let mut block = vec![0; COPY_BLOCK];
        let mut copied = 0_u64;
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err(MediaError::OperationCancelled);
            }
            let read = input.read(&mut block)?;
            if read == 0 {
                break;
            }
            hasher.update(&block[..read]);
            output.write_all(&block[..read])?;
            copied += read as u64;
            progress(copied);
        }
        output.sync_all()?;
        if let Ok(modified) = source.metadata().and_then(|metadata| metadata.modified()) {
            let _ = output.set_modified(modified);
        }
        drop(output);
        let expected = hex(&hasher.finalize());
        verify_copy(&work, &expected, cancelled)?;
        fs::rename(&work, destination)?;
        Ok(expected)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&work);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{
        CardDetails, CardLayout, IngestRequest, PartTiming, continues, copy_verified,
        find_card_root, gopro_name, ingest_card, parse_sidecar, read_card, settle_card, utc_stamp,
        verify_copy,
    };
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn folder(name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let folder =
            std::env::temp_dir().join(format!("prism-card-{name}-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    fn touch(root: &Path, relative: &str, contents: &str) -> TestResult {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, contents)?;
        Ok(())
    }

    fn names(card: &super::CameraCard) -> Vec<(String, usize, Option<String>)> {
        card.recordings
            .iter()
            .map(|recording| {
                (
                    recording.name.clone(),
                    recording.parts.len(),
                    recording.problem.clone(),
                )
            })
            .collect()
    }

    #[test]
    fn gopro_names_give_number_chapter_and_style() {
        assert_eq!(gopro_name("GOPR0042"), Some((42, 0, false)));
        assert_eq!(gopro_name("GP010042"), Some((42, 1, false)));
        assert_eq!(gopro_name("GX020042"), Some((42, 2, true)));
        assert_eq!(gopro_name("gh010007"), Some((7, 1, true)));
        assert_eq!(gopro_name("DJI_0001"), None);
        assert_eq!(gopro_name("GX01004"), None);
    }

    #[test]
    fn sony_and_canon_sidecars_name_the_camera() {
        let sony = r#"<?xml version="1.0" encoding="UTF-8"?>
<NonRealTimeMeta xmlns="urn:schemas-professionalDisc:nonRealTimeMeta:ver.2.20">
  <CreationDate value="2026-03-14T09:26:53+01:00"/>
  <Device manufacturer="Sony" modelName="ILCE-7SM3" serialNo="1"/>
</NonRealTimeMeta>"#;
        assert_eq!(
            parse_sidecar(sony),
            CardDetails {
                make: Some("Sony".into()),
                model: Some("ILCE-7SM3".into()),
                recorded: Some("2026-03-14T09:26:53+01:00".into()),
            }
        );
        let canon = "<ClipInfo><Device><Manufacturer>Canon</Manufacturer>\
            <ModelName>XF605</ModelName></Device><StartDate>2026-01-02</StartDate></ClipInfo>";
        let details = parse_sidecar(canon);
        assert_eq!(details.make.as_deref(), Some("Canon"));
        assert_eq!(details.model.as_deref(), Some("XF605"));
        assert_eq!(details.recorded.as_deref(), Some("2026-01-02"));
        assert_eq!(parse_sidecar("not xml"), CardDetails::default());
    }

    #[test]
    fn a_card_is_found_from_any_folder_inside_it_and_lists_its_recordings() -> TestResult {
        let root = folder("layouts")?;
        let card = root.join("CARD_A");
        touch(&card, "PRIVATE/M4ROOT/CLIP/C0001.MP4", "a")?;
        touch(
            &card,
            "PRIVATE/M4ROOT/CLIP/C0001M01.XML",
            r#"<M><Device manufacturer="Sony" modelName="FX3"/></M>"#,
        )?;
        touch(&card, "PRIVATE/M4ROOT/THMBNL/C0001T01.JPG", "t")?;
        touch(&card, "DCIM/100GOPRO/GX010003.MP4", "1")?;
        touch(&card, "DCIM/100GOPRO/GX020003.MP4", "2")?;
        touch(&card, "DCIM/100GOPRO/GL010003.LRV", "l")?;
        touch(&card, "DCIM/100GOPRO/GX010004.MP4", "1")?;
        touch(&card, "DCIM/100GOPRO/GX030004.MP4", "3")?;
        touch(&card, "DCIM/100MEDIA/DJI_0001.MP4", "d")?;
        touch(&card, "DCIM/100MEDIA/DJI_0001.SRT", "s")?;
        touch(&card, "DCIM/100MEDIA/DJI_0002.JPG", "p")?;
        touch(&card, "CONTENTS/CLIPS001/AA0001/AA000101.MXF", "1")?;
        touch(&card, "CONTENTS/CLIPS001/AA0001/AA000102.MXF", "2")?;
        touch(&card, "CONTENTS/CLIPS001/AA0001/AA0001.XML", "<x/>")?;
        touch(&card, "CONTENTS/CLIPS001/AA0002/AA000202.MXF", "2")?;
        touch(&card, "PRIVATE/AVCHD/BDMV/STREAM/00000.MTS", "m")?;
        touch(&card, "PRIVATE/AVCHD/BDMV/CLIPINF/00000.CPI", "c")?;
        touch(&card, "PRIVATE/AVCHD/BDMV/INDEX.BDM", "i")?;
        let inside = card.join("DCIM/100GOPRO");
        assert_eq!(find_card_root(&inside), Some(card.clone()));
        assert_eq!(find_card_root(&root), None);
        let found = read_card(&card)?;
        assert_eq!(found.name, "CARD_A");
        assert_eq!(
            found.layouts,
            [
                CardLayout::SonyXavc,
                CardLayout::Avchd,
                CardLayout::CanonXf,
                CardLayout::GoPro,
                CardLayout::Dcim
            ]
        );
        assert_eq!(
            names(&found),
            [
                ("C0001".into(), 1, None),
                ("00000".into(), 1, None),
                ("AA0001".into(), 2, None),
                ("AA0002".into(), 1, Some("part 1 is missing".into())),
                ("GX010003".into(), 2, None),
                ("GX010004".into(), 2, Some("part 2 is missing".into())),
                ("DJI_0001".into(), 1, None),
            ]
        );
        let sony = &found.recordings[0];
        assert_eq!(sony.details.model.as_deref(), Some("FX3"));
        assert_eq!(sony.files.len(), 3, "{:?}", sony.files);
        let avchd = &found.recordings[1];
        assert_eq!(avchd.files.len(), 3, "{:?}", avchd.files);
        let gopro = &found.recordings[4];
        assert!(
            gopro
                .files
                .iter()
                .any(|file| file.ends_with("GL010003.LRV"))
        );
        assert_eq!(found.recordings[6].files.len(), 2);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn parts_must_run_on_and_avchd_parts_that_do_are_joined() -> TestResult {
        let card = folder("settle")?;
        for name in ["00000", "00001", "00002", "00003"] {
            touch(&card, &format!("AVCHD/BDMV/STREAM/{name}.MTS"), name)?;
        }
        touch(&card, "DCIM/100GOPRO/GX010005.MP4", "1")?;
        touch(&card, "DCIM/100GOPRO/GX020005.MP4", "2")?;
        touch(&card, "DCIM/100GOPRO/GX010006.MP4", "1")?;
        touch(&card, "DCIM/100GOPRO/GX020006.MP4", "2")?;
        touch(&card, "DCIM/100GOPRO/GX010007.MP4", "1")?;
        let mut found = read_card(&card)?;
        settle_card(&mut found, &mut |path| {
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let timing = |start, timecode| PartTiming {
                start: Some(start),
                duration: Some(10.0),
                timecode,
                details: CardDetails {
                    model: Some("HERO".into()),
                    ..CardDetails::default()
                },
            };
            match name.as_str() {
                // 00000 and 00001 run on; 00002 starts again; 00003 is broken.
                "00000" | "00002" => Ok(timing(1.4, None)),
                "00001" => Ok(timing(11.4, None)),
                "00003" => Err("truncated".into()),
                "GX010005" | "GX010006" => Ok(timing(0.0, Some(100.0))),
                "GX020005" => Ok(timing(0.0, Some(110.0))),
                "GX020006" => Ok(timing(0.0, Some(500.0))),
                _ => Ok(timing(0.0, None)),
            }
        });
        assert_eq!(
            names(&found),
            [
                ("00000".into(), 2, None),
                ("00002".into(), 1, None),
                (
                    "00003".into(),
                    1,
                    Some("00003.MTS cannot be read: truncated".into())
                ),
                ("GX010005".into(), 2, None),
                (
                    "GX010006".into(),
                    2,
                    Some("GX020006.MP4 does not continue GX010006.MP4".into())
                ),
                ("GX010007".into(), 1, None),
            ]
        );
        assert_eq!(found.recordings[0].duration, Some(20.0));
        assert_eq!(found.recordings[0].details.model.as_deref(), Some("HERO"));
        std::fs::remove_dir_all(card)?;
        Ok(())
    }

    #[test]
    fn continuity_uses_timecode_then_packet_times() {
        let part = |start, timecode| PartTiming {
            start: Some(start),
            duration: Some(5.0),
            timecode,
            details: CardDetails::default(),
        };
        assert_eq!(
            continues(&part(0.0, Some(10.0)), &part(0.0, Some(15.0))),
            Some(true)
        );
        assert_eq!(
            continues(&part(0.0, Some(10.0)), &part(0.0, Some(16.0))),
            Some(false)
        );
        assert_eq!(continues(&part(1.0, None), &part(6.0, None)), Some(true));
        assert_eq!(continues(&part(1.0, None), &part(1.0, None)), None);
        assert_eq!(continues(&part(1.0, None), &part(9.0, None)), Some(false));
        assert_eq!(continues(&part(0.0, None), &part(0.0, None)), None);
    }

    #[test]
    fn a_copy_is_checked_and_a_mismatch_removed() -> TestResult {
        let root = folder("copy")?;
        let never = AtomicBool::new(false);
        let source = root.join("card.bin");
        std::fs::write(&source, vec![7_u8; 3_000_000])?;
        let copy = root.join("out/copy.bin");
        let mut seen = 0;
        let hash = copy_verified(&source, &copy, &never, &mut |bytes| seen = bytes)?;
        assert_eq!(seen, 3_000_000);
        assert_eq!(std::fs::read(&copy)?, std::fs::read(&source)?);
        assert_eq!(hash.len(), 64);
        assert_eq!(copy_verified(&source, &copy, &never, &mut |_| {})?, hash);
        std::fs::write(&copy, b"tampered")?;
        assert!(copy_verified(&source, &copy, &never, &mut |_| {}).is_err());
        assert!(
            copy.exists(),
            "a different file already there is left alone"
        );
        assert!(verify_copy(&copy, &hash, &never).is_err());
        assert!(!copy.exists(), "a copy that does not match is removed");
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn ingest_copies_the_chosen_recordings_with_a_report() -> TestResult {
        let root = folder("ingest")?;
        let card = root.join("EOS_DIGITAL");
        touch(&card, "DCIM/100GOPRO/GX010001.MP4", "one")?;
        touch(&card, "DCIM/100GOPRO/GX020001.MP4", "two")?;
        touch(&card, "DCIM/100GOPRO/GL010001.LRV", "low")?;
        touch(&card, "DCIM/100GOPRO/GX010002.MP4", "other")?;
        touch(&card, "MISC/notes.txt", "n")?;
        let found = read_card(&card)?;
        let never = AtomicBool::new(false);
        let destination = root.join("Footage");
        let outcome = ingest_card(
            &IngestRequest {
                card: found.clone(),
                selected: Some(vec![0]),
                destination: destination.clone(),
            },
            &mut |_, _| {},
            &never,
        )?;
        assert_eq!(outcome.folder, destination.join("EOS_DIGITAL"));
        assert_eq!(outcome.verified, 3);
        assert!(outcome.failed.is_empty());
        let copy = &outcome.recordings[0];
        assert_eq!(
            copy.parts,
            [
                outcome.folder.join("DCIM/100GOPRO/GX010001.MP4"),
                outcome.folder.join("DCIM/100GOPRO/GX020001.MP4")
            ]
        );
        assert!(!outcome.folder.join("DCIM/100GOPRO/GX010002.MP4").exists());
        let report = std::fs::read_to_string(&outcome.report)?;
        assert!(report.contains("DCIM/100GOPRO/GL010001.LRV"), "{report}");
        assert!(
            report.contains("OK          GX010001 (2 part(s))"),
            "{report}"
        );
        let whole = ingest_card(
            &IngestRequest {
                card: found,
                selected: None,
                destination,
            },
            &mut |_, _| {},
            &never,
        )?;
        assert_eq!(whole.verified, 5);
        assert_eq!(whole.recordings.len(), 2);
        assert!(whole.folder.join("MISC/notes.txt").exists());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn the_report_stamp_is_utc() {
        assert_eq!(utc_stamp(0), "1970-01-01_00:00:00");
        assert_eq!(utc_stamp(1_798_329_600 + 3_723), "2026-12-27_01:02:03");
    }
}
