//! The render bar (`docs/QUESTIONS.md`, "Preview render cache"; #584,
//! part 2): a strip along the top of the timeline ruler that is green
//! over frames rendered and still current, red over frames whose effects,
//! layers or transitions need a render, and empty elsewhere.
//!
//! Each frame's status is found the way playback finds it: the Program
//! request playback would send for that frame is built (and kept, not
//! sent), and its identity looked up in the project's render cache. So an
//! edit turns red exactly the frames whose pictures it changes, and the
//! rest stay green. The frames are checked a few milliseconds at a time
//! while Studio polls, from the start again whenever the project, the
//! sequence or a setting that changes frames does; a finished pass stays
//! until then.

use super::active_sequence::ActiveSequence as _;
use super::preview::PreviewRequest;
use super::render_cache::{RenderCache, frame_identity, needs_render};
use super::{NativeExportRuntime, PrismStudio};
use prism_project::{Project, Sequence};
use prism_timeline::RationalTime;
use std::time::{Duration, Instant};

/// How long one poll may spend checking frames.
const BUDGET: Duration = Duration::from_millis(3);

/// What the render bar shows over one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum FrameRender {
    /// Nothing: a gap, or a frame that plays without a render.
    #[default]
    Nothing,
    /// Red: effects, layers or a transition that a render would help.
    Needed,
    /// Green: rendered, and still what the timeline shows.
    Rendered,
}

/// The render bar's frames, checked a few at a time.
#[derive(Debug, Default)]
pub(super) struct RenderBar {
    /// What the frames were checked against; when it changes, a new pass
    /// starts (keeping the old statuses until each frame is checked again).
    signature: String,
    frames: Vec<FrameRender>,
    /// The next frame to check.
    next: usize,
    /// Whether every frame has been checked against `signature`.
    settled: bool,
    /// Bumped by edits and by changes to the cache.
    changes: u64,
}

impl RenderBar {
    /// The bar as runs of one status, from and to as ratios of the
    /// sequence; empty runs (`Nothing`) are left out.
    pub(super) fn runs(&self) -> Vec<(f32, f32, FrameRender)> {
        let mut runs: Vec<(f32, f32, FrameRender)> = Vec::new();
        #[allow(clippy::cast_precision_loss)]
        let count = self.frames.len() as f32;
        let mut start = 0;
        for index in 1..=self.frames.len() {
            if index < self.frames.len() && self.frames[index] == self.frames[start] {
                continue;
            }
            if self.frames[start] != FrameRender::Nothing {
                #[allow(clippy::cast_precision_loss)]
                runs.push((
                    start as f32 / count,
                    index as f32 / count,
                    self.frames[start],
                ));
            }
            start = index;
        }
        runs
    }

    /// Each frame's status, first frame first.
    #[cfg(test)]
    pub(super) fn frames(&self) -> &[FrameRender] {
        &self.frames
    }

    /// Whether every frame has been checked since the last change.
    #[cfg(test)]
    pub(super) fn settled(&self) -> bool {
        self.settled
    }
}

/// How many frames of `frame` cover `length`, the last one partly.
pub(super) fn frame_count(length: RationalTime, frame: RationalTime) -> usize {
    if !frame.is_positive() || !length.is_positive() {
        return 0;
    }
    let numerator = i128::from(length.value()) * i128::from(frame.timescale());
    let denominator = i128::from(length.timescale()) * i128::from(frame.value());
    usize::try_from((numerator + denominator - 1) / denominator).unwrap_or(0)
}

impl NativeExportRuntime {
    /// Tells the render bar that the timeline or the render cache changed.
    pub(super) fn render_bar_changed(&self) {
        let mut bar = self.render_bar.borrow_mut();
        bar.changes = bar.changes.wrapping_add(1);
    }

    /// Everything outside the project's clips that changes which frame
    /// playback asks for.
    fn render_bar_signature(
        &self,
        ui: &PrismStudio,
        project: &Project,
        sequence: &Sequence,
    ) -> String {
        let gpu = self.gpu_rendering.get()
            && self
                .program_preview
                .program_gpu()
                .is_some_and(|gpu| gpu.working());
        format!(
            "{:?} {:?} {:?} {:?} {} {} {gpu} {:?} {:?} {}",
            project.id,
            sequence.id,
            sequence.duration().ok(),
            self.frame_duration(),
            self.render_bar.borrow().changes,
            self.use_proxy.get(),
            ui.get_playback_resolution(),
            ui.show_program_captions().then(|| ui.caption_style()),
            self.rendering(),
        )
    }

    /// The request playback sends for the frame starting at `time`, built
    /// but not sent; `None` over a gap or a nest.
    pub(super) fn playing_request(
        &self,
        ui: &PrismStudio,
        project: &Project,
        sequence: &Sequence,
        time: RationalTime,
    ) -> Option<PreviewRequest> {
        let target =
            self.program_target(ui, project, sequence, time, ui.get_playback_resolution())?;
        if super::nest_ui::is_nest_path(&target.path.to_string_lossy()) {
            return None;
        }
        self.program_preview
            .capture(|| self.request_playing_frame(project, sequence, target, time))
            .pop()
    }

    /// What the render bar shows over the frame starting at `time`.
    fn frame_render(
        &self,
        ui: &PrismStudio,
        project: &Project,
        sequence: &Sequence,
        time: RationalTime,
        cache: &RenderCache,
    ) -> FrameRender {
        let Some(request) = self.playing_request(ui, project, sequence, time) else {
            return FrameRender::Nothing;
        };
        if frame_identity(&request).is_some_and(|key| cache.contains(key)) {
            FrameRender::Rendered
        } else if needs_render(&request) {
            FrameRender::Needed
        } else {
            FrameRender::Nothing
        }
    }

    /// Checks render bar frames for a few milliseconds.
    pub(super) fn scan_render_bar(&self, ui: &PrismStudio) {
        self.scan_render_bar_for(ui, BUDGET);
    }

    /// Checks render bar frames for at most `budget` (at least one frame).
    pub(super) fn scan_render_bar_for(&self, ui: &PrismStudio, budget: Duration) {
        let project = self.project.borrow();
        let (Some(cache), Some(project)) = (self.project_render_cache(), project.as_ref()) else {
            *self.render_bar.borrow_mut() = RenderBar::default();
            return;
        };
        let Some(sequence) = project.active_sequence() else {
            return;
        };
        let signature = self.render_bar_signature(ui, project, sequence);
        let frame = self.frame_duration();
        let count = frame_count(sequence.duration().unwrap_or(RationalTime::ZERO), frame);
        let next = {
            let mut bar = self.render_bar.borrow_mut();
            // While a render runs its frames turn green one by one.
            if bar.signature != signature || (bar.settled && self.rendering()) {
                bar.signature = signature;
                bar.frames.resize(count, FrameRender::Nothing);
                bar.next = 0;
                bar.settled = false;
            }
            if bar.settled {
                return;
            }
            bar.next
        };
        let started = Instant::now();
        let mut index = next;
        let mut checked = Vec::new();
        while index < count && (checked.is_empty() || started.elapsed() < budget) {
            #[allow(clippy::cast_possible_wrap)]
            let time = frame
                .checked_mul_i64(index as i64)
                .unwrap_or(RationalTime::ZERO);
            checked.push(self.frame_render(ui, project, sequence, time, &cache));
            index += 1;
        }
        let mut bar = self.render_bar.borrow_mut();
        for (offset, status) in checked.into_iter().enumerate() {
            if let Some(slot) = bar.frames.get_mut(next + offset) {
                *slot = status;
            }
        }
        bar.next = index;
        bar.settled = index >= count;
    }

    /// The render bar's runs, for the ruler.
    pub(super) fn render_bar_runs(&self) -> Vec<(f32, f32, FrameRender)> {
        self.render_bar.borrow().runs()
    }
}

#[cfg(test)]
#[path = "render_bar_tests.rs"]
mod tests;
