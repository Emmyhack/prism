//! Animated titles (`docs/QUESTIONS.md`, "Animated titles and credit
//! rolls") export frame by frame as the shared renderer draws them, which
//! is also what the Program monitor shows: a title that fades in and
//! slides out over a half-opaque line, and a roll. Opt-in: needs
//! `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{SequenceId, TitleId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Project, RgbaColor, Sequence, SequenceCanvas, Title, TitleAlignment, TitleAnimation, TitleEase,
    TitleEdge, TitleFontWeight, TitleMotion, TitleMove, TitleMoveKind, TitleShape, TitleShapeKind,
    TitleStroke, TitleStyle,
};
use prism_render::{CpuFrame, render_styled_titles};
use prism_timeline::RationalTime;
use std::path::PathBuf;
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// A title and the style it is drawn with.
type StyledTitle = (Title, TitleStyle);

const WIDTH: usize = 320;
const HEIGHT: usize = 180;
const WHITE: RgbaColor = RgbaColor {
    red: 1.0,
    green: 1.0,
    blue: 1.0,
    alpha: 1.0,
};

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

fn title(text: &str, start: RationalTime, duration: RationalTime) -> Title {
    Title {
        id: TitleId::new(),
        text: text.to_owned(),
        font_family: "Inter".to_owned(),
        font_size: 28.0,
        font_weight: TitleFontWeight::Bold,
        alignment: TitleAlignment::Center,
        fill: WHITE,
        stroke: None,
        background: None,
        start,
        duration,
    }
}

/// Two titles over two seconds: "Prism" fades in and slides out to the
/// left over a half-opaque line; the credits roll up the whole time.
fn project() -> TestResult<(Project, SequenceId, Vec<StyledTitle>)> {
    let sequence_id = SequenceId::new();
    let mut project = Project::new("Animated titles");
    let half = RationalTime::new(1, 2)?;
    let moving = (
        title("Prism", RationalTime::new(1, 5)?, RationalTime::new(8, 5)?),
        TitleStyle {
            shapes: vec![TitleShape {
                kind: TitleShapeKind::Line,
                center: [0.5, 0.9],
                size: [0.5, 0.01],
                rotation: 0.0,
                corner_radius: 0.0,
                fill: None,
                stroke: Some(TitleStroke {
                    color: RgbaColor {
                        red: 0.545,
                        green: 0.361,
                        blue: 0.965,
                        alpha: 1.0,
                    },
                    width: 6.0,
                }),
                opacity: 0.5,
                sides: 0,
                gradient: None,
            }],
            animation: TitleAnimation {
                entrance: Some(TitleMove {
                    kind: TitleMoveKind::Fade,
                    duration: half,
                    ease: TitleEase::Linear,
                }),
                exit: Some(TitleMove {
                    kind: TitleMoveKind::Slide(TitleEdge::Left),
                    duration: half,
                    ease: TitleEase::EaseIn,
                }),
                motion: TitleMotion::Still,
            },
            ..TitleStyle::DEFAULT
        },
    );
    let credits = (
        title(
            "Directed by\nSomeone\nEdited in Prism",
            RationalTime::ZERO,
            RationalTime::from_integer(2),
        ),
        TitleStyle {
            animation: TitleAnimation {
                motion: TitleMotion::Roll,
                ..TitleAnimation::NONE
            },
            ..TitleStyle::DEFAULT
        },
    );
    let titles = vec![credits, moving];
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: titles.iter().map(|(title, _)| title.clone()).collect(),
            tracks: Vec::new(),
        },
    );
    for (title, style) in &titles {
        project.set_title_style(title.id, style.clone());
    }
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    project.validate()?;
    Ok((project, sequence_id, titles))
}

/// The frame the renderer draws at `time` over black, as 8-bit RGB.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn drawn(titles: &[StyledTitle], time: RationalTime) -> TestResult<Vec<u8>> {
    let mut frame = CpuFrame::transparent(WIDTH, HEIGHT)?;
    for pixel in &mut frame.pixels {
        pixel.alpha = 1.0;
    }
    let styled = titles
        .iter()
        .map(|(title, style)| (title, style.clone()))
        .collect::<Vec<_>>();
    render_styled_titles(&mut frame, &styled, time)?;
    Ok(frame
        .pixels
        .iter()
        .flat_map(|pixel| [pixel.red, pixel.green, pixel.blue])
        .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect())
}

#[allow(clippy::cast_precision_loss)]
fn mean_difference(left: &[u8], right: &[u8]) -> f64 {
    let total: u64 = left
        .iter()
        .zip(right)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    total as f64 / left.len() as f64
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn animated_titles_export_as_the_renderer_draws_them() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-title-animation-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (project, sequence_id, titles) = project()?;
    let output = folder.join("animated.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 8_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    let started = std::time::Instant::now();
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let took = started.elapsed();
    let decoded = Command::new(&ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(&output)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()?
        .stdout;
    let size = WIDTH * HEIGHT * 3;
    assert_eq!(decoded.len(), size * 60, "two seconds at 30 fps");
    let mut worst = 0.0_f64;
    for (index, exported) in decoded.chunks_exact(size).enumerate() {
        let expected = drawn(&titles, RationalTime::new(i64::try_from(index)?, 30)?)?;
        let difference = mean_difference(exported, &expected);
        worst = worst.max(difference);
        // Measured at most 0.17 with FFmpeg 9.1: H.264 rounding only.
        assert!(
            difference < 1.0,
            "frame {index} differs from the renderer by {difference:.2}"
        );
    }
    // The titles move: the fade-in's first frame, its rest and the roll's
    // progress all look different.
    let frame = |index: usize| &decoded[index * size..(index + 1) * size];
    assert!(mean_difference(frame(6), frame(30)) > 1.0, "fading in");
    assert!(mean_difference(frame(30), frame(45)) > 1.0, "rolling");
    std::fs::remove_dir_all(&folder)?;
    println!("exported in {took:.2?}; worst mean difference from the renderer {worst:.3}");
    Ok(())
}
