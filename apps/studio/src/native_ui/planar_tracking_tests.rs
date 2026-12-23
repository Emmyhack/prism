//! Tests for planar tracking (`super`).

use super::{
    IDENTITY, apply, fit, follow_plane, homography, planar_settings, plane_marks, plane_points,
    plane_region,
};
use prism_project::{MaskPoint, VideoEffectKind};
use std::sync::atomic::AtomicBool;

fn near(a: (f64, f64), b: (f64, f64), tolerance: f64) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) <= tolerance
}

/// A tilt: the unit square's corners pulled to a trapezium.
fn tilt() -> Option<[f64; 9]> {
    homography(
        &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
        &[(0.1, 0.05), (0.8, 0.15), (0.9, 0.85), (0.05, 0.95)],
    )
}

#[test]
fn a_perspective_is_recovered_from_points() -> Result<(), String> {
    let plane = tilt().ok_or("no plane")?;
    let from: Vec<(f64, f64)> = [(0.2, 0.3), (0.7, 0.1), (0.9, 0.8), (0.4, 0.6), (0.1, 0.9)]
        .into_iter()
        .collect();
    let to: Vec<(f64, f64)> = from
        .iter()
        .map(|at| apply(&plane, *at).ok_or("behind"))
        .collect::<Result<_, _>>()?;
    let found = homography(&from, &to).ok_or("no fit")?;
    for at in [(0.5, 0.5), (0.0, 1.0), (0.33, 0.66)] {
        let (want, got) = (
            apply(&plane, at).ok_or("behind")?,
            apply(&found, at).ok_or("behind")?,
        );
        assert!(near(want, got, 1e-9), "{want:?} {got:?}");
    }
    // Points in a line do not fix a plane; three points are too few.
    let line = [(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)];
    assert!(homography(&line, &line).is_none());
    assert!(homography(&from[..3], &to[..3]).is_none());
    Ok(())
}

#[test]
fn a_point_off_the_plane_is_dropped() -> Result<(), String> {
    // The tilt, in pixels of a 200 pixel square.
    let plane = homography(
        &[(0.0, 0.0), (200.0, 0.0), (200.0, 200.0), (0.0, 200.0)],
        &[(20.0, 10.0), (160.0, 30.0), (180.0, 170.0), (10.0, 190.0)],
    )
    .ok_or("no plane")?;
    let from: Vec<(f64, f64)> = (0..8)
        .map(|index| {
            let index = f64::from(index);
            (10.0 + index * 25.0, 20.0 + (index * 37.0) % 160.0)
        })
        .collect();
    let mut to: Vec<(f64, f64)> = from
        .iter()
        .map(|at| apply(&plane, *at).ok_or("behind"))
        .collect::<Result<_, _>>()?;
    // Something passing in front drags one point 20 pixels away.
    to[3].0 += 20.0;
    let (found, kept) = fit(&from, &to).ok_or("no fit")?;
    assert_eq!(
        kept,
        vec![true, true, true, false, true, true, true, true],
        "only the stray point is dropped"
    );
    let at = (100.0, 100.0);
    assert!(near(
        apply(&found, at).ok_or("behind")?,
        apply(&plane, at).ok_or("behind")?,
        1e-6
    ));
    Ok(())
}

/// Smooth noise: a random grey on a lattice `cell` pixels apart, blended
/// between lattice points.
fn noise(x: f64, y: f64) -> f64 {
    let cell = 5.0;
    let lattice = |column: i64, row: i64| {
        let mut hash = (column.wrapping_mul(374_761_393) ^ row.wrapping_mul(668_265_263))
            .wrapping_mul(1_274_126_177);
        hash ^= hash >> 13;
        #[allow(clippy::cast_precision_loss)]
        let shade = (hash & 255) as f64;
        shade
    };
    let (gx, gy) = (x / cell, y / cell);
    let (fx, fy) = (gx.floor(), gy.floor());
    let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (smooth(gx - fx), smooth(gy - fy));
    #[allow(clippy::cast_possible_truncation)]
    let (column, row) = (fx as i64, fy as i64);
    let top = lattice(column, row) * (1.0 - tx) + lattice(column + 1, row) * tx;
    let bottom = lattice(column, row + 1) * (1.0 - tx) + lattice(column + 1, row + 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// A `width` by `height` picture of a noise-covered plane, seen through
/// `seen`, which carries the plane's points to the picture.
fn plane_frame(width: usize, height: usize, seen: &[f64; 9]) -> Result<Vec<u8>, String> {
    let back = homography(
        &[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]
            .map(|at| apply(seen, at).unwrap_or(at)),
        &[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)],
    )
    .ok_or("no inverse")?;
    let mut pixels = Vec::with_capacity(width * height);
    for row in 0..height {
        for column in 0..width {
            #[allow(clippy::cast_precision_loss)]
            let at = apply(&back, (column as f64, row as f64)).unwrap_or((0.0, 0.0));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            pixels.push(noise(at.0, at.1).round().clamp(0.0, 255.0) as u8);
        }
    }
    Ok(pixels)
}

/// The plane at `step`: its picture corners (of 320 by 240) pulled in as
/// a surface tilts away and slides.
fn view(step: f64) -> Option<[f64; 9]> {
    homography(
        &[(0.0, 0.0), (320.0, 0.0), (320.0, 240.0), (0.0, 240.0)],
        &[
            (step, 0.5 * step),
            (320.0 - 1.5 * step, step),
            (320.0 - 0.5 * step, 240.0 - 0.5 * step),
            (0.5 * step, 240.0),
        ],
    )
}

#[test]
fn a_tilting_surface_is_followed() -> Result<(), String> {
    let (width, height) = (320, 240);
    let frames: Vec<Vec<u8>> = (0..16)
        .map(|step| plane_frame(width, height, &view(f64::from(step)).ok_or("no view")?))
        .collect::<Result<_, _>>()?;
    let region = [0.25, 0.25, 0.75, 0.75];
    let mut seen = 0;
    let tracked = follow_plane(
        frames,
        (width, height),
        region,
        &AtomicBool::new(false),
        |done| seen = done,
    )?;
    assert!(!tracked.lost, "followed to the end");
    assert_eq!((tracked.motions.len(), seen), (16, 16));
    let last = tracked.motions[15].plane.ok_or("no plane")?;
    let truth = view(15.0).ok_or("no view")?;
    for corner in [(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.25, 0.75)] {
        let want = apply(&truth, (corner.0 * 320.0, corner.1 * 240.0)).ok_or("behind")?;
        let got = apply(&last, corner).ok_or("behind")?;
        assert!(
            near((got.0 * 320.0, got.1 * 240.0), want, 1.5),
            "{corner:?}: {got:?} against {want:?}"
        );
    }
    // Marks for thinning start from no movement.
    let marks = plane_marks(&tracked.motions, region, (width, height));
    assert_eq!(marks.len(), 16);
    assert!(marks[0].iter().all(|mark| mark.abs() < 1e-9));
    Ok(())
}

#[test]
fn a_flat_mask_has_too_little_to_follow() {
    let (width, height) = (160, 120);
    let flat = vec![vec![90; width * height]; 3];
    let result = follow_plane(
        flat,
        (width, height),
        [0.2, 0.2, 0.8, 0.8],
        &AtomicBool::new(false),
        |_| {},
    );
    assert_eq!(
        result,
        Err("There is not enough detail inside the mask to track its perspective".to_owned())
    );
    // Points keep clear of the picture's edges.
    let busy: Vec<u8> = (0..width * height)
        .map(|index| {
            #[allow(clippy::cast_precision_loss)]
            let at = ((index % width) as f64, (index / width) as f64);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let shade = noise(at.0, at.1) as u8;
            shade
        })
        .collect();
    let points = plane_points(&busy, (width, height), [-1.0, -1.0, 2.0, 2.0]);
    assert_eq!(points.len(), 12);
    assert!(
        points
            .iter()
            .all(|at| { at.0 >= 14 && at.1 >= 14 && at.0 + 14 < width && at.1 + 14 < height })
    );
}

fn square_path() -> Option<VideoEffectKind> {
    let points = [(0.4, 0.4), (0.6, 0.4), (0.6, 0.6), (0.4, 0.6)].map(|(x, y)| MaskPoint {
        x,
        y,
        in_x: -0.05,
        in_y: 0.0,
        out_x: 0.05,
        out_y: 0.0,
        feather: 0.0,
    });
    VideoEffectKind::path_mask(&points, 0.0, 0.0, 0.0)
}

#[test]
fn a_plane_carries_a_path_and_a_mask() -> Result<(), String> {
    let path = square_path().ok_or("no path")?;
    assert_eq!(
        plane_region(&path),
        Some([0.4f32, 0.4, 0.6, 0.6].map(f64::from))
    );
    let still = planar_settings(&path, &IDENTITY, 1.5);
    assert_eq!(still.len(), 4 * 6, "every point and handle");
    assert!(
        still
            .iter()
            .take(6)
            .zip([0.4, 0.4, -0.05, 0.0, 0.05, 0.0])
            .all(|((_, got), want)| (got - want).abs() < 1e-6),
        "{still:?}"
    );
    // A slide right moves the points and leaves the handles.
    let slide = [1.0, 0.0, 0.1, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let moved = planar_settings(&path, &slide, 1.5);
    assert!((moved[0].1 - 0.5).abs() < 1e-6 && (moved[2].1 + 0.05).abs() < 1e-6);
    // A tilt squeezes the far side: its handles shorten.
    let tilted = tilt().ok_or("no plane")?;
    let leaning = planar_settings(&path, &tilted, 1.0);
    let handle = |index: usize| leaning[index * 6 + 4].1.hypot(leaning[index * 6 + 5].1);
    assert!((handle(0) - handle(3)).abs() > 1e-3, "{leaning:?}");
    let mask = VideoEffectKind::Mask {
        center_x: 0.5,
        center_y: 0.5,
        width: 0.2,
        height: 0.3,
        roundness: 1.0,
        feather: 0.0,
        invert: 0.0,
    };
    // Doubled about the centre: the same centre, twice the size.
    let grow = [2.0, 0.0, -0.5, 0.0, 2.0, -0.5, 0.0, 0.0, 1.0];
    let grown = planar_settings(&mask, &grow, 16.0 / 9.0);
    let want = [(0, 0.5), (1, 0.5), (2, 0.4), (3, 0.6)];
    assert!(
        grown
            .iter()
            .zip(want)
            .all(|(got, want)| got.0 == want.0 && (got.1 - want.1).abs() < 1e-6),
        "{grown:?}"
    );
    Ok(())
}

/// A real decode: a noise-covered picture tilting away through `FFmpeg`'s
/// perspective filter is followed as a plane at the tracker's resolution.
#[test]
fn a_decoded_tilt_is_followed() -> Result<(), Box<dyn std::error::Error>> {
    let Some(ffmpeg) = std::env::var_os("PRISM_FFMPEG") else {
        return Ok(());
    };
    let folder = std::env::temp_dir().join(format!("prism-plane-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let video = folder.join("tilting.mp4");
    let status = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("nullsrc=s=160x120:r=30:d=1,geq=lum='random(1)*255':cb=128:cr=128,scale=320x240")
        .args([
            "-vf",
            "trim=end_frame=1,loop=loop=30:size=1,setpts=N/30/TB,\
             perspective=x0='2*in':y0='in':x1='W-3*in':y1=0:x2=0:y2=H:\
             x3='W-in':y3='H-2*in':sense=destination:eval=frame",
        ])
        .args([
            "-frames:v",
            "31",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-qp",
            "0",
        ])
        .arg(&video)
        .status()?;
    assert!(status.success());
    let decode = super::super::mask_tracking::Decode {
        path: video,
        start_seconds: 0.0,
        frames: 31,
        frame_rate: prism_timeline::RationalTime::from_integer(30),
        crop: [0.0; 4],
        size: (480, 360),
    };
    let region = [0.3, 0.3, 0.7, 0.7];
    let tracked = follow_plane(
        decode.frames()?,
        decode.size,
        region,
        &AtomicBool::new(false),
        |_| {},
    )?;
    std::fs::remove_dir_all(&folder)?;
    assert!(!tracked.lost, "followed to the end");
    assert_eq!(tracked.motions.len(), 31);
    // At frame 30 the picture's corners are where the filter put them.
    let truth = homography(
        &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)],
        &[
            (60.0 / 320.0, 30.0 / 240.0),
            (230.0 / 320.0, 0.0),
            (0.0, 1.0),
            (290.0 / 320.0, 180.0 / 240.0),
        ],
    )
    .ok_or("no truth")?;
    let last = tracked.motions[30].plane.ok_or("no plane")?;
    for corner in [(0.3, 0.3), (0.7, 0.3), (0.7, 0.7), (0.3, 0.7)] {
        let (want, got) = (
            apply(&truth, corner).ok_or("behind")?,
            apply(&last, corner).ok_or("behind")?,
        );
        assert!(
            near(want, got, 0.01),
            "{corner:?}: {got:?} against {want:?}"
        );
    }
    Ok(())
}
