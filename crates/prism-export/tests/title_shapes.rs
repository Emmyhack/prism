//! Shapes in a title (`docs/QUESTIONS.md`, "Shapes in titles") reach a real
//! export where they were placed: a red rectangle at the top left, a green
//! outlined ellipse at the top right, and black elsewhere. Opt-in: needs
//! `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{SequenceId, TitleId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest, plan_sequence_export};
use prism_project::{
    Project, RgbaColor, Sequence, SequenceCanvas, Title, TitleAlignment, TitleFontWeight,
    TitleShape, TitleShapeKind, TitleStroke, TitleStyle,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const WIDTH: usize = 320;
const HEIGHT: usize = 180;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

fn colour(red: f32, green: f32, blue: f32) -> RgbaColor {
    RgbaColor {
        red,
        green,
        blue,
        alpha: 1.0,
    }
}

fn style() -> TitleStyle {
    TitleStyle {
        shapes: vec![
            TitleShape {
                kind: TitleShapeKind::Rectangle,
                center: [0.25, 0.25],
                size: [0.3, 0.3],
                rotation: 0.0,
                corner_radius: 0.1,
                fill: Some(colour(1.0, 0.0, 0.0)),
                stroke: None,
                opacity: 1.0,
                sides: 0,
                gradient: None,
            },
            TitleShape {
                kind: TitleShapeKind::Ellipse,
                center: [0.75, 0.25],
                size: [0.3, 0.4],
                rotation: 0.0,
                corner_radius: 0.0,
                fill: None,
                stroke: Some(TitleStroke {
                    color: colour(0.0, 1.0, 0.0),
                    width: 8.0,
                }),
                opacity: 1.0,
                sides: 0,
                gradient: None,
            },
        ],
        ..TitleStyle::DEFAULT
    }
}

fn project() -> TestResult<(Project, SequenceId, TitleId)> {
    let sequence_id = SequenceId::new();
    let mut project = Project::new("Title shapes");
    let title = Title {
        id: TitleId::new(),
        text: "Prism".to_owned(),
        font_family: "Inter".to_owned(),
        font_size: 32.0,
        font_weight: TitleFontWeight::Bold,
        alignment: TitleAlignment::Center,
        fill: colour(1.0, 1.0, 1.0),
        stroke: None,
        background: None,
        start: RationalTime::ZERO,
        duration: RationalTime::from_integer(1),
    };
    let title_id = title.id;
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: vec![title],
            tracks: Vec::new(),
        },
    );
    project.set_title_style(title_id, style());
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    project.validate()?;
    Ok((project, sequence_id, title_id))
}

#[test]
fn the_export_plan_carries_the_shapes() -> TestResult {
    let (project, sequence_id, title_id) = project()?;
    let plan = plan_sequence_export(&project, sequence_id)?;
    assert_eq!(
        plan.title_styles
            .get(&title_id)
            .map(|style| style.shapes.len()),
        Some(2)
    );
    Ok(())
}

fn frame(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<Vec<u8>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "format=rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()?;
    if output.stdout.len() != WIDTH * HEIGHT * 3 {
        return Err(format!("no frame at {seconds}s").into());
    }
    Ok(output.stdout)
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn shapes_export_where_they_were_placed() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-title-shapes-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (project, sequence_id, _) = project()?;
    let output = folder.join("shapes.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 8_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let rgb = frame(&ffmpeg, &output, 0.5)?;
    let at = |x: usize, y: usize| {
        let index = (y * WIDTH + x) * 3;
        [rgb[index], rgb[index + 1], rgb[index + 2]]
    };
    // The rectangle's middle (80, 45) is red; the ellipse's middle (240, 45)
    // is empty; its left edge (192 + a few pixels, 45) is green.
    let [red, green, blue] = at(80, 45);
    assert!(
        red > 200 && green < 60 && blue < 60,
        "rectangle {:?}",
        at(80, 45)
    );
    let [red, green, blue] = at(240, 45);
    assert!(
        red < 40 && green < 40 && blue < 40,
        "ellipse inside {:?}",
        at(240, 45)
    );
    let [red, green, blue] = at(196, 45);
    assert!(
        green > 180 && red < 80 && blue < 80,
        "ellipse edge {:?}",
        at(196, 45)
    );
    // Lower right, away from the shapes and the text, stays black.
    let [red, green, blue] = at(300, 100);
    assert!(red < 40 && green < 40 && blue < 40);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// A shape graphic (#721): no text, a triangle on the left and a bar on
/// the right whose fill runs from red at its left to blue at its right.
fn graphic() -> TestResult<(Project, SequenceId)> {
    let (mut project, sequence_id, title_id) = project()?;
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?;
    sequence.titles[0].text.clear();
    project.set_title_style(
        title_id,
        TitleStyle {
            shapes: vec![
                TitleShape {
                    kind: TitleShapeKind::Polygon,
                    sides: 3,
                    center: [0.25, 0.5],
                    size: [0.3, 0.6],
                    ..TitleShape::BAR
                },
                TitleShape {
                    center: [0.75, 0.5],
                    size: [0.4, 0.3],
                    fill: Some(colour(1.0, 0.0, 0.0)),
                    gradient: Some(prism_project::TitleGradient {
                        color: colour(0.0, 0.0, 1.0),
                        angle: 0.0,
                        radial: false,
                    }),
                    ..TitleShape::BAR
                },
            ],
            ..TitleStyle::DEFAULT
        },
    );
    project.validate()?;
    Ok((project, sequence_id))
}

#[test]
fn a_title_without_text_needs_shapes() -> TestResult {
    let (mut project, sequence_id) = graphic()?;
    let title_id = project.sequences[&sequence_id].titles[0].id;
    project.set_title_style(title_id, TitleStyle::DEFAULT);
    assert!(
        project.validate().is_err(),
        "no text and no shapes draws nothing"
    );
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_shape_graphic_exports_its_polygon_and_gradient() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-shape-graphic-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (project, sequence_id) = graphic()?;
    let output = folder.join("graphic.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 8_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let rgb = frame(&ffmpeg, &output, 0.5)?;
    let at = |x: usize, y: usize| {
        let index = (y * WIDTH + x) * 3;
        [rgb[index], rgb[index + 1], rgb[index + 2]]
    };
    let bright = |[red, green, blue]: [u8; 3]| red > 200 && green > 200 && blue > 200;
    let dark = |[red, green, blue]: [u8; 3]| red < 40 && green < 40 && blue < 40;
    // The white triangle (box x 32-128, y 36-144, its point at the top):
    // filled low in the middle, empty at the box's top corners.
    assert!(bright(at(80, 110)), "triangle middle {:?}", at(80, 110));
    assert!(dark(at(40, 44)), "triangle top left {:?}", at(40, 44));
    assert!(dark(at(120, 44)), "triangle top right {:?}", at(120, 44));
    // The bar (x 176-304): red at its left, blue at its right.
    let [red, _, blue] = at(182, 90);
    assert!(red > 180 && blue < 80, "bar left {:?}", at(182, 90));
    let [red, _, blue] = at(298, 90);
    assert!(blue > 180 && red < 80, "bar right {:?}", at(298, 90));
    // No text and no text background: the bottom middle stays black.
    assert!(dark(at(160, 160)), "below the shapes {:?}", at(160, 160));
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
