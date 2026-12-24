//! The Program monitor's multicam angle grid (`docs/QUESTIONS.md`,
//! "Multicam (#508)"): while a multicam clip is under the playhead, every
//! angle's frame at that moment, 2 × 2 for up to four angles and 3 × 3 for
//! more. Frames are decoded small, in the background, all angles at once;
//! during playback at most a few times a second.

use super::active_sequence::ActiveSequence as _;
use super::multicam_ui::clip_to_switch;
use super::toolkit::Image;
use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_core::ClipId;
use prism_media::{DecodedVideoFrame, FfmpegReferenceDecoder, MediaProcessControl};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The size each angle is decoded at, letterboxed.
pub(super) const TILE_WIDTH: u32 = 320;
pub(super) const TILE_HEIGHT: u32 = 180;

/// The shortest time between grid refreshes during playback.
const PLAYING_INTERVAL: Duration = Duration::from_millis(400);

/// What one angle shows at the playhead.
#[derive(Clone)]
pub(crate) enum AngleTile {
    /// Its frame.
    Frame(Image),
    /// The angle was not recording then.
    NotRecording,
    /// Its frame could not be read (offline, or past its end).
    Unavailable,
}

/// The clip and moment a grid shows: the clip, and each angle's file and
/// time, `None` for an angle not recording then.
#[derive(Clone, PartialEq, Eq)]
struct GridKey {
    clip: ClipId,
    angles: Vec<Option<(PathBuf, RationalTime)>>,
}

struct GridJob {
    key: GridKey,
    receiver: mpsc::Receiver<Vec<Option<DecodedVideoFrame>>>,
    cancelled: Arc<AtomicBool>,
}

/// The angle grid's state, kept by the runtime.
pub(crate) struct AngleGrid {
    /// View › Multicam Angles.
    pub(crate) shown: Cell<bool>,
    /// The tiles last decoded, and the clip they belong to.
    tiles: RefCell<Option<(ClipId, Vec<AngleTile>)>>,
    shown_key: RefCell<Option<GridKey>>,
    job: RefCell<Option<GridJob>>,
    last_request: Cell<Option<Instant>>,
}

impl Default for AngleGrid {
    fn default() -> Self {
        Self {
            shown: Cell::new(true),
            tiles: RefCell::default(),
            shown_key: RefCell::default(),
            job: RefCell::default(),
            last_request: Cell::new(None),
        }
    }
}

/// What the grid should show at `time`: the multicam clip there, and each
/// angle's file and time.
fn grid_key(project: &Project, time: RationalTime, selected: Option<ClipId>) -> Option<GridKey> {
    let (_, clip_id, source_id, current) = clip_to_switch(project, time, selected)?;
    let sequence = project.active_sequence()?;
    let clip = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == clip_id)?;
    let source = project.multicam_source(source_id)?;
    let offset = time
        .checked_sub(clip.timeline_start)
        .and_then(|offset| offset.checked_mul_ratio(clip.speed, RationalTime::from_integer(1)))
        .ok()?;
    let played = clip.source_start.checked_add(offset).ok()?;
    let angles = (0..source.angles.len())
        .map(|angle| {
            let at = source.matching_time(current, angle, played)?;
            let asset = project.media.get(&source.angles.get(angle)?.media_id)?;
            Some((PathBuf::from(&asset.source_path), at))
        })
        .collect();
    Some(GridKey {
        clip: clip_id,
        angles,
    })
}

/// Decodes each angle's frame, all at once.
fn decode_tiles(
    angles: &[Option<(PathBuf, RationalTime)>],
    cancelled: &AtomicBool,
) -> Vec<Option<DecodedVideoFrame>> {
    let filter = format!(
        "[0:v:0]scale={TILE_WIDTH}:{TILE_HEIGHT}:force_original_aspect_ratio=decrease,\
         pad={TILE_WIDTH}:{TILE_HEIGHT}:(ow-iw)/2:(oh-ih)/2[grid]"
    );
    let decoder = FfmpegReferenceDecoder::new(media_tool("ffmpeg"));
    std::thread::scope(|scope| {
        let workers: Vec<_> = angles
            .iter()
            .map(|angle| {
                let (decoder, filter) = (&decoder, &filter);
                scope.spawn(move || {
                    let (path, time) = angle.as_ref()?;
                    if !path.is_file() {
                        return None;
                    }
                    decoder
                        .decode_video_frame_rgba_filtered_with_control(
                            path,
                            *time,
                            TILE_WIDTH,
                            TILE_HEIGHT,
                            filter,
                            "grid",
                            MediaProcessControl {
                                timeout: Duration::from_secs(5),
                                cancelled,
                            },
                        )
                        .ok()
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().ok().flatten())
            .collect()
    })
}

impl NativeExportRuntime {
    /// The grid's tiles for the multicam clip under the playhead, if the
    /// grid is shown and there is one.
    pub(crate) fn angle_tiles(&self) -> Option<Vec<AngleTile>> {
        if !self.multicam.grid.shown.get() {
            return None;
        }
        let tiles = self.multicam.grid.tiles.borrow();
        let (clip, tiles) = tiles.as_ref()?;
        let current = self.multicam.grid.shown_key.borrow();
        (current.as_ref().map(|key| key.clip) == Some(*clip)).then(|| tiles.clone())
    }

    /// Keeps the grid in step with the playhead; called from the poll loop.
    pub(super) fn poll_multicam_grid(&self, ui: &PrismStudio) {
        let grid = &self.multicam.grid;
        let finished = grid
            .job
            .borrow()
            .as_ref()
            .map(|job| job.receiver.try_recv());
        match finished {
            Some(Ok(frames)) => {
                if let Some(job) = grid.job.borrow_mut().take() {
                    let tiles = job
                        .key
                        .angles
                        .iter()
                        .zip(frames)
                        .map(|(angle, frame)| match (angle, frame) {
                            (None, _) => AngleTile::NotRecording,
                            (Some(_), Some(frame)) => AngleTile::Frame(Image::from_rgba(
                                &frame.rgba,
                                frame.width,
                                frame.height,
                            )),
                            (Some(_), None) => AngleTile::Unavailable,
                        })
                        .collect();
                    *grid.tiles.borrow_mut() = Some((job.key.clip, tiles));
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                grid.job.borrow_mut().take();
            }
            Some(Err(mpsc::TryRecvError::Empty)) => return,
            None => {}
        }
        if !grid.shown.get() {
            return;
        }
        let selected = usize::try_from(ui.get_selected_clip_index())
            .ok()
            .and_then(|index| {
                self.project
                    .borrow()
                    .as_ref()?
                    .active_sequence()?
                    .tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .nth(index)
                    .map(|clip| clip.id)
            });
        let key = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| grid_key(project, self.playhead.get(), selected));
        let Some(key) = key else {
            grid.shown_key.borrow_mut().take();
            return;
        };
        if grid.shown_key.borrow().as_ref() == Some(&key) {
            return;
        }
        let waited = grid
            .last_request
            .get()
            .is_none_or(|last| last.elapsed() >= PLAYING_INTERVAL);
        if self.playing.get() && !waited {
            return;
        }
        *grid.shown_key.borrow_mut() = Some(key.clone());
        grid.last_request.set(Some(Instant::now()));
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let angles = key.angles.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(decode_tiles(&angles, &worker_cancelled));
        });
        *grid.job.borrow_mut() = Some(GridJob {
            key,
            receiver,
            cancelled,
        });
    }

    /// Whether the grid is still decoding.
    #[cfg(test)]
    pub(super) fn angle_grid_busy(&self) -> bool {
        self.multicam.grid.job.borrow().is_some()
    }
}

impl Drop for GridJob {
    fn drop(&mut self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Release);
    }
}
