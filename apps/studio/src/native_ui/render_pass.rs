//! Sequence › Render In to Out (`docs/QUESTIONS.md`, "Preview render
//! cache"; #584): Program plays the marked range (or the whole sequence)
//! one frame at a time, waiting for each, with no sound, and keeps every
//! frame it draws in the project's render cache. Playback then shows those
//! frames instead of decoding and compositing them, for as long as nothing
//! that makes them changes. Stop (Space) ends a render early and keeps
//! what was drawn. Sequence › Delete Render Files empties the cache.

use super::active_sequence::ActiveSequence as _;
use super::render_cache::{DEFAULT_LIMIT_BYTES, RenderCache};
use super::{NativeExportRuntime, PrismStudio};
use prism_timeline::RationalTime;
use std::time::Instant;

/// A render in progress.
#[derive(Clone, Copy, Debug)]
pub(super) struct RenderPass {
    /// The frame being drawn.
    next: RationalTime,
    /// Where the range ends.
    end: RationalTime,
    /// Frames drawn so far, and in all.
    done: u64,
    total: u64,
    started: Instant,
}

/// Bytes as megabytes, for messages.
#[allow(clippy::cast_precision_loss)]
fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

impl NativeExportRuntime {
    /// The project's render cache, when the project is saved.
    pub(super) fn project_render_cache(&self) -> Option<RenderCache> {
        self.cache_root()
            .map(|root| RenderCache::new(&root, DEFAULT_LIMIT_BYTES))
    }

    /// Whether a render pass is running.
    pub(super) fn rendering(&self) -> bool {
        self.render_pass.get().is_some()
    }

    /// Starts rendering In to Out, or the whole sequence when nothing is
    /// marked.
    pub(super) fn render_in_to_out(&self, ui: &PrismStudio) -> Result<(), String> {
        let cache = self
            .project_render_cache()
            .ok_or("Save the project before rendering: rendered frames live beside it")?;
        let length = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence()?.duration().ok())
            .filter(|length| length.is_positive())
            .ok_or("Open a sequence with clips to render")?;
        let (start, end) = self.marked_range().unwrap_or((RationalTime::ZERO, length));
        if self.playing.get() {
            self.stop_playback(ui);
        }
        let frame = self.frame_duration();
        let span = end.checked_sub(start).unwrap_or(RationalTime::ZERO);
        let total = (span.as_seconds_f64() / frame.as_seconds_f64()).ceil();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let total = (total as u64).max(1);
        self.program_preview.set_render_cache(Some(cache));
        self.program_preview.set_keep_frames(true);
        self.render_pass.set(Some(RenderPass {
            next: start,
            end,
            done: 0,
            total,
            started: Instant::now(),
        }));
        // Playing without the clock: each frame is asked for when the last
        // one arrives.
        self.playing.set(true);
        ui.set_playing(true);
        ui.set_feedback(
            crate::i18n::tr_with("Rendering · 0 of {} frames", &total.to_string()).into(),
        );
        self.seek_time(ui, start);
        Ok(())
    }

    /// Moves a render on after Program shows a frame.
    pub(super) fn continue_render(&self, ui: &PrismStudio) {
        let Some(mut pass) = self.render_pass.get() else {
            return;
        };
        pass.done += 1;
        pass.next = pass
            .next
            .checked_add(self.frame_duration())
            .unwrap_or(pass.end);
        if pass.next >= pass.end || pass.done >= pass.total {
            self.render_pass.set(Some(pass));
            self.finish_render(ui);
            return;
        }
        self.render_pass.set(Some(pass));
        ui.set_feedback(
            crate::i18n::tr_args(
                "Rendering · {} of {} frames",
                &[&pass.done.to_string(), &pass.total.to_string()],
            )
            .into(),
        );
        self.seek_time(ui, pass.next);
    }

    /// Ends a render, keeping what was drawn, and says how it went.
    pub(super) fn finish_render(&self, ui: &PrismStudio) {
        let Some(pass) = self.render_pass.take() else {
            return;
        };
        self.program_preview.set_keep_frames(false);
        self.playing.set(false);
        ui.set_playing(false);
        let cache = self.program_preview.render_cache();
        if let Some(cache) = &cache {
            cache.trim();
        }
        let (_, bytes) = cache.as_ref().map_or((0, 0), RenderCache::size);
        let seconds = format!("{:.1}", pass.started.elapsed().as_secs_f64());
        let message = if pass.done >= pass.total {
            crate::i18n::tr_args(
                "Rendered {} frames in {} s · {} of rendered frames kept",
                &[&pass.done.to_string(), &seconds, &megabytes(bytes)],
            )
        } else {
            crate::i18n::tr_args(
                "Render stopped after {} of {} frames · they are kept",
                &[&pass.done.to_string(), &pass.total.to_string()],
            )
        };
        self.update_cache_state(ui);
        ui.set_feedback(message.into());
    }

    /// Sequence › Delete Render Files: empties the render cache.
    pub(super) fn delete_render_files(&self, ui: &PrismStudio) -> Result<(), String> {
        let cache = self
            .project_render_cache()
            .ok_or("Save the project first: it has no render files yet")?;
        let (count, bytes) = cache.size();
        if count > 0 {
            std::fs::remove_dir_all(cache.folder()).map_err(|error| {
                crate::i18n::tr_with("Could not delete the render files: {}", &error.to_string())
            })?;
        }
        self.update_cache_state(ui);
        ui.set_feedback(
            crate::i18n::tr_args(
                "Deleted {} rendered frames ({})",
                &[&count.to_string(), &megabytes(bytes)],
            )
            .into(),
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "render_pass_tests.rs"]
mod tests;
