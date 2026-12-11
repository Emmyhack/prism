//! A title's text style (`docs/QUESTIONS.md`, "Title text styles and
//! layers") reaches a real export: the same words with a shadow, italics and
//! an underline export differently from the plain title. Opt-in: needs
//! `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{SequenceId, TitleId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest, plan_sequence_export};
use prism_project::{
    Project, RgbaColor, Sequence, SequenceCanvas, Title, TitleAlignment, TitleFontWeight,
    TitleShadow, TitleStyle,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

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

fn title(start: i64) -> Title {
    Title {
        id: TitleId::new(),
        text: "Prism".to_owned(),
        font_family: "Inter".to_owned(),
        font_size: 48.0,
        font_weight: TitleFontWeight::Bold,
        alignment: TitleAlignment::Center,
        fill: WHITE,
        stroke: None,
        background: None,
        start: RationalTime::from_integer(start),
        duration: RationalTime::from_integer(1),
    }
}

fn styled() -> TitleStyle {
    TitleStyle {
        italic: true,
        underline: true,
        shadow: Some(TitleShadow {
            color: RgbaColor {
                red: 0.6,
                green: 0.3,
                blue: 1.0,
                alpha: 1.0,
            },
            distance: 8.0,
            angle: 45.0,
            softness: 2.0,
        }),
        ..TitleStyle::DEFAULT
    }
}

/// A plain title for the first second, the same title styled for the next.
fn project() -> TestResult<(Project, SequenceId, TitleId)> {
    let sequence_id = SequenceId::new();
    let mut project = Project::new("Title styles");
    let (plain, fancy) = (title(0), title(1));
    let fancy_id = fancy.id;
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: vec![plain, fancy],
            tracks: Vec::new(),
        },
    );
    project.set_title_style(fancy_id, styled());
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    project.validate()?;
    Ok((project, sequence_id, fancy_id))
}

#[test]
fn the_export_plan_carries_each_titles_style() -> TestResult {
    let (project, sequence_id, fancy_id) = project()?;
    let plan = plan_sequence_export(&project, sequence_id)?;
    assert_eq!(plan.title_styles.len(), 1);
    assert_eq!(plan.title_styles.get(&fancy_id), Some(&styled()));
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
    if output.stdout.len() != 320 * 180 * 3 {
        return Err(format!("no frame at {seconds}s").into());
    }
    Ok(output.stdout)
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_styled_title_exports_differently_from_a_plain_one() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-title-style-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (project, sequence_id, _) = project()?;
    let output = folder.join("titles.mp4");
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
    let (plain, fancy) = (frame(&ffmpeg, &output, 0.5)?, frame(&ffmpeg, &output, 1.5)?);
    // The shadow is violet, so the styled frame has blue-heavy pixels the
    // white-on-black plain frame has none of.
    let violet = |rgb: &[u8]| {
        rgb.chunks_exact(3)
            .filter(|pixel| pixel[2] > 150 && pixel[0] < 200 && pixel[1] < 150)
            .count()
    };
    assert!(violet(&fancy) > 200, "violet pixels {}", violet(&fancy));
    assert_eq!(violet(&plain), 0);
    assert_ne!(plain, fancy);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
