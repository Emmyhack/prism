//! The render bar over the timeline ruler.

use super::{FrameRender, RenderBar, frame_count};
use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::preview::PreviewRequest;
use crate::native_ui::render_cache::{frame_identity, needs_render};
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_commands::Command;
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{Project, VideoEffect, VideoEffectKind};
use prism_timeline::RationalTime;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn runs_join_frames_of_one_status_and_leave_out_the_rest() {
    let (n, r, g) = (
        FrameRender::Nothing,
        FrameRender::Needed,
        FrameRender::Rendered,
    );
    let bar = RenderBar {
        frames: vec![g, g, n, r, r, r, g, n],
        ..RenderBar::default()
    };
    assert_eq!(
        bar.runs(),
        vec![(0.0, 0.25, g), (0.375, 0.75, r), (0.75, 0.875, g)]
    );
    assert!(RenderBar::default().runs().is_empty());
}

#[test]
fn frames_cover_the_sequence_with_the_last_one_partly() -> TestResult {
    let ntsc = RationalTime::new(1001, 30_000)?;
    assert_eq!(frame_count(RationalTime::from_integer(2), ntsc), 60);
    assert_eq!(frame_count(ntsc.checked_mul_i64(10)?, ntsc), 10);
    assert_eq!(frame_count(RationalTime::ZERO, ntsc), 0);
    assert_eq!(
        frame_count(RationalTime::from_integer(1), RationalTime::ZERO),
        0
    );
    Ok(())
}

#[test]
fn only_frames_with_effects_layers_or_transitions_need_a_render() {
    let plain = || PreviewRequest {
        playback: true,
        ..PreviewRequest::new(
            PathBuf::from("take.mp4"),
            RationalTime::ZERO,
            RationalTime::ZERO,
        )
    };
    assert!(!needs_render(&plain()), "one clip streams as it is");
    assert!(needs_render(&PreviewRequest {
        effects: "gblur=sigma=4".to_owned(),
        ..plain()
    }));
    assert!(
        needs_render(&PreviewRequest {
            playback: false,
            ..plain()
        }),
        "a held or keyframed frame decodes one at a time"
    );
    assert!(needs_render(&PreviewRequest {
        sampling: Some("blend"),
        ..plain()
    }));
}

fn fixture() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4")
}

/// Two one-second clips, each of its own copy of the fixture (or, unless
/// `real`, a stand-in file that is never decoded), one after the other, in
/// a saved project.
fn two_clips(
    name: &str,
    real: bool,
) -> Result<(PrismStudio, Rc<NativeExportRuntime>, PathBuf), Box<dyn std::error::Error>> {
    set_active(None);
    let ui = PrismStudio::new()?;
    let folder = std::env::temp_dir().join(format!("prism-bar-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Render bar");
    for name in ["first.mp4", "second.mp4"] {
        let take = folder.join(name);
        if real {
            std::fs::copy(fixture(), &take)?;
        } else {
            std::fs::write(&take, name.as_bytes())?;
        }
        insert_video_into_project(&mut project, &take, RationalTime::from_integer(1))?;
    }
    let path = folder.join("edit.prism");
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    Ok((ui, runtime, folder))
}

/// Each frame's identity, as playback would ask for it.
fn identities(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
) -> Vec<Option<prism_cache::CacheKey>> {
    let project = runtime.project.borrow();
    let Some((project, sequence)) = project
        .as_ref()
        .and_then(|project| Some((project, project.active_sequence()?)))
    else {
        return Vec::new();
    };
    let frame = runtime.frame_duration();
    (0..frame_count(sequence.duration().unwrap_or(RationalTime::ZERO), frame))
        .map(|index| {
            let time = frame.checked_mul_i64(i64::try_from(index).ok()?).ok()?;
            runtime
                .playing_request(ui, project, sequence, time)
                .and_then(|request| frame_identity(&request))
        })
        .collect()
}

/// The two clips' sequence, track and ids, first clip first.
fn clip_ids(
    runtime: &NativeExportRuntime,
) -> Result<(SequenceId, TrackId, ClipId, ClipId), Box<dyn std::error::Error>> {
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .ok_or("a sequence")?;
    let track = sequence
        .tracks
        .iter()
        .find(|track| track.clips.len() == 2)
        .ok_or("both clips on one track")?;
    let mut clips: Vec<_> = track.clips.iter().collect();
    clips.sort_by_key(|clip| clip.timeline_start);
    Ok((sequence.id, track.id, clips[0].id, clips[1].id))
}

#[test]
fn an_edit_renames_exactly_the_frames_it_changes() -> TestResult {
    type Edit = fn(SequenceId, TrackId, ClipId, ClipId) -> Command;
    /// The frames an edit changes, from the cut and the frame count.
    type Changed = fn(usize, usize) -> std::ops::Range<usize>;
    let edits: [(&str, Edit, Changed); 3] = [
        (
            "an effect on the second clip",
            |sequence_id, track_id, _, second| Command::SetClipEffects {
                sequence_id,
                track_id,
                clip_id: second,
                effects: vec![VideoEffect::new(VideoEffectKind::GaussianBlur {
                    radius: 6.0,
                })],
            },
            |cut, frames| cut..frames,
        ),
        (
            "a transform on the first clip",
            |sequence_id, track_id, first, _| Command::SetClipTransform {
                sequence_id,
                track_id,
                clip_id: first,
                transform: prism_project::ClipTransform {
                    scale_x: 0.5,
                    scale_y: 0.5,
                    ..prism_project::ClipTransform::default()
                },
            },
            |cut, _| 0..cut,
        ),
        (
            "trimming the second clip's end",
            |sequence_id, track_id, _, second| Command::TrimClip {
                sequence_id,
                track_id,
                clip_id: second,
                timeline_start: RationalTime::from_integer(1),
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::new(1, 2).unwrap_or(RationalTime::ZERO),
            },
            // Frames from 1.5 s are gone; the rest are the same.
            |_, frames| (frames * 3 / 4)..frames,
        ),
    ];
    for (name, edit, expected) in edits {
        let (ui, runtime, folder) = two_clips(&name.replace(' ', "-"), false)?;
        let before = identities(&ui, &runtime);
        let frames = before.len();
        let cut = frame_count(RationalTime::from_integer(1), runtime.frame_duration());
        assert_eq!(frames, 60, "{name}");
        assert!(
            before.iter().all(Option::is_some),
            "{name}: every frame is named"
        );
        let (sequence, track, first, second) = clip_ids(&runtime)?;
        runtime.commit_commands(&ui, vec![edit(sequence, track, first, second)], name)?;
        let after = identities(&ui, &runtime);
        let changed: Vec<usize> = (0..frames)
            .filter(|&index| after.get(index).copied().flatten() != before[index])
            .collect();
        assert_eq!(
            changed,
            expected(cut, frames).collect::<Vec<_>>(),
            "{name} renames only its frames"
        );
        std::fs::remove_dir_all(&folder)?;
    }
    Ok(())
}

/// The bar once every frame has been checked.
fn settled_bar(ui: &PrismStudio, runtime: &NativeExportRuntime) -> Vec<FrameRender> {
    runtime.scan_render_bar_for(ui, Duration::from_secs(60));
    assert!(runtime.render_bar.borrow().settled());
    runtime.render_bar.borrow().frames().to_vec()
}

fn render(ui: &PrismStudio, runtime: &NativeExportRuntime, command: &str) {
    ui.invoke_command_invoked(command.into());
    assert!(runtime.rendering(), "{}", ui.get_feedback());
    let started = std::time::Instant::now();
    while runtime.rendering() {
        runtime.poll(ui);
        assert!(
            started.elapsed() < Duration::from_secs(120),
            "the render finishes: {}",
            ui.get_feedback()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "decodes the media fixture with FFmpeg"]
fn rendering_turns_the_bar_green_and_an_edit_reds_only_its_clip() -> TestResult {
    let (ui, runtime, folder) = two_clips("edit", true)?;
    let frame = runtime.frame_duration();
    let frames = frame_count(RationalTime::from_integer(2), frame);
    // The first frame starting in the second clip.
    let cut = frame_count(RationalTime::from_integer(1), frame);
    assert_eq!(
        settled_bar(&ui, &runtime),
        vec![FrameRender::Nothing; frames],
        "plain clips play without a render"
    );

    render(&ui, &runtime, "sequence.render");
    assert_eq!(
        settled_bar(&ui, &runtime),
        vec![FrameRender::Rendered; frames],
        "{}",
        ui.get_feedback()
    );

    // Blur the second clip: its frames need a render, the first's don't.
    let (sequence_id, track_id, clip_id) = {
        let project = runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .ok_or("a sequence")?;
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.clips.len() == 2)
            .ok_or("both clips on one track")?;
        let second = track
            .clips
            .iter()
            .max_by_key(|clip| clip.timeline_start)
            .ok_or("a second clip")?;
        (sequence.id, track.id, second.id)
    };
    runtime.commit_commands(
        &ui,
        vec![Command::SetClipEffects {
            sequence_id,
            track_id,
            clip_id,
            effects: vec![VideoEffect::new(VideoEffectKind::GaussianBlur {
                radius: 6.0,
            })],
        }],
        "Blur",
    )?;
    let bar = settled_bar(&ui, &runtime);
    assert_eq!(bar[..cut], vec![FrameRender::Rendered; cut][..]);
    assert_eq!(
        bar[cut..],
        vec![FrameRender::Needed; frames - cut][..],
        "the blurred clip's frames changed"
    );

    // Render Selection renders just the blurred clip.
    ui.set_selected_clips(clip_id.as_uuid().to_string().into());
    let kept = runtime
        .project_render_cache()
        .ok_or("the project is saved")?
        .size()
        .0;
    render(&ui, &runtime, "sequence.render_selection");
    assert_eq!(
        settled_bar(&ui, &runtime),
        vec![FrameRender::Rendered; frames]
    );
    let cache = runtime
        .project_render_cache()
        .ok_or("the project is saved")?;
    assert_eq!(
        cache.size().0,
        kept + frames - cut,
        "only the clip's frames"
    );

    // Clean Cache removes rendered frames too.
    runtime.clean_cache(&ui)?;
    let started = std::time::Instant::now();
    while runtime.render_clean.borrow().is_some() {
        runtime.poll(&ui);
        assert!(started.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(cache.size(), (0, 0));
    let bar = settled_bar(&ui, &runtime);
    assert!(!bar.contains(&FrameRender::Rendered));
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
