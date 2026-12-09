//! Masks on the Program monitor: dragging a handle of the selected clip's
//! mask saves one undoable change to its size.

use super::effects_ui::{first_sequence, is_video, set};
use super::selection;
use prism_project::{VideoEffect, VideoEffectKind};
use std::time::Duration;

/// The width of `clip`'s last effect, if that is a mask.
fn mask_width(runtime: &super::NativeExportRuntime, clip: prism_core::ClipId) -> Option<f32> {
    let project = runtime.project.borrow();
    match project.as_ref()?.clip_effects(clip).last()?.kind {
        VideoEffectKind::Mask { width, .. } => Some(width),
        _ => None,
    }
}

pub(super) fn exercise(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> Result<(), Box<dyn std::error::Error>> {
    let (selected, playhead) = (ui.get_selected_clip_index(), runtime.playhead.get());
    let (index, clip_id, command, start) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        let sequence_id = first_sequence(project)?;
        let (index, clip) = (0..)
            .map_while(|index| Some((index, selection::clip_at(project, index)?)))
            .find(|(_, clip)| is_video(project, sequence_id, *clip))
            .ok_or("no video clip")?;
        let start = project.sequences[&sequence_id]
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|found| found.id == clip.clip_id)
            .ok_or("clip not found")?
            .timeline_start;
        let mut effects = project.clip_effects(clip.clip_id).to_vec();
        effects.push(VideoEffect::new(
            prism_project::VIDEO_EFFECTS
                .iter()
                .copied()
                .find(|kind| matches!(kind, VideoEffectKind::Mask { .. }))
                .ok_or("no Mask effect")?,
        ));
        (index, clip.clip_id, set(sequence_id, clip, effects), start)
    };
    ui.set_selected_clip_index(index);
    ui.set_selected_effect(-1);
    runtime.commit(ui, command, "Apply effect")?;
    runtime.seek_time(ui, start);
    // The frame decodes, and the clip's frame size is looked up, in the
    // background.
    let mut handles = Vec::new();
    for _ in 0..400 {
        runtime.poll(ui);
        window.draw("PROGRAM_MASK")?;
        handles = window.probe().program_mask_handles;
        if !handles.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(handles.len(), 9, "the mask has a centre, sides and corners");
    assert_eq!(mask_width(runtime, clip_id), Some(0.5));
    let depth = runtime.undo.borrow().len();
    let right = handles[1].center();
    window.drag(right, right + egui::vec2(30.0, 0.0))?;
    let wider = mask_width(runtime, clip_id).ok_or("the mask is gone")?;
    assert!(
        wider > 0.5,
        "dragging the right side widens the mask: {wider}"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one drag, one undo");
    runtime.apply_history(ui, false)?;
    assert_eq!(mask_width(runtime, clip_id), Some(0.5));
    runtime.apply_history(ui, false)?;
    assert_eq!(mask_width(runtime, clip_id), None);
    ui.set_selected_clip_index(selected);
    runtime.seek_time(ui, playhead);
    Ok(())
}
