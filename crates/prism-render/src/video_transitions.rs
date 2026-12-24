//! Wipe, Push and Slide drawn the same way in preview and export
//! (`docs/QUESTIONS.md`, "Wipe, push and slide transitions").
//!
//! Export draws a transition with `FFmpeg`'s `xfade`: a dissolve or dip
//! with its built-in transition, a moving kind with a `custom` expression
//! written here. [`apply_video_transition`] computes the same expression on
//! the CPU for the Program monitor, so both read `P`, the share of the
//! window still to come (1 at its first frame, falling toward 0), and both
//! truncate each result to 8 bits as `xfade` does. The expressions treat
//! every plane alike, so they hold in any planar RGB layout.

use prism_project::{TransitionDirection, TransitionKind, TransitionSettings};

/// The `xfade` options for `kind` with `settings`, such as
/// `transition=fade` or `transition=custom:expr='…'`.
#[must_use]
pub fn ffmpeg_xfade_transition(kind: TransitionKind, settings: TransitionSettings) -> String {
    let direction = settings.direction;
    let expression = match kind {
        TransitionKind::Wipe => wipe(direction, settings.softness),
        TransitionKind::Push => push(direction),
        TransitionKind::Slide => slide(direction),
        _ => return format!("transition={}", kind.xfade_name()),
    };
    format!("transition=custom:expr='{expression}'")
}

/// The coordinate a direction moves along, counted from where the
/// incoming clip enters, and the frame's extent along it.
const fn axis(direction: TransitionDirection) -> (&'static str, &'static str) {
    match direction {
        TransitionDirection::Left => ("X", "W"),
        TransitionDirection::Right => ("(W-1-X)", "W"),
        TransitionDirection::Up => ("Y", "H"),
        TransitionDirection::Down => ("(H-1-Y)", "H"),
    }
}

fn wipe(direction: TransitionDirection, softness: u8) -> String {
    let (u, extent) = axis(direction);
    if softness == 0 {
        return format!("if(gt({u},{extent}*P),B,A)");
    }
    let s = f64::from(softness) / 100.0;
    // The soft edge's centre runs from past the entering side to before
    // the far side, so the first and last frames are wholly one clip.
    format!("A+(B-A)*clip(({u}-(P*({extent}+{extent}*{s})-{extent}*{s}/2))/({extent}*{s})+0.5,0,1)")
}

/// The pixel of `input` (`a` or `b`) at `(x, y)` on the current plane.
fn sample(input: char, x: &str, y: &str) -> String {
    format!(
        "if(eq(PLANE,0),{input}0({x},{y}),if(eq(PLANE,1),{input}1({x},{y}),if(eq(PLANE,2),{input}2({x},{y}),{input}3({x},{y}))))"
    )
}

/// `(x, y)` with the coordinate along `direction` shifted by `shift`.
fn shifted(direction: TransitionDirection, shift: &str) -> (String, String) {
    match direction {
        TransitionDirection::Left | TransitionDirection::Right => {
            (format!("X{shift}"), "Y".to_owned())
        }
        TransitionDirection::Up | TransitionDirection::Down => {
            ("X".to_owned(), format!("Y{shift}"))
        }
    }
}

/// How far the pictures have moved, in whole pixels.
fn offset(extent: &str) -> String {
    format!("floor((1-P)*{extent})")
}

fn push(direction: TransitionDirection) -> String {
    let (coordinate, extent) = match direction {
        TransitionDirection::Left | TransitionDirection::Right => ("X", "W"),
        TransitionDirection::Up | TransitionDirection::Down => ("Y", "H"),
    };
    let o = offset(extent);
    match direction {
        TransitionDirection::Left | TransitionDirection::Up => {
            let (ax, ay) = shifted(direction, &format!("+{o}"));
            let (bx, by) = shifted(direction, &format!("+{o}-{extent}"));
            format!(
                "if(lt({coordinate},{extent}-{o}),{},{})",
                sample('a', &ax, &ay),
                sample('b', &bx, &by)
            )
        }
        TransitionDirection::Right | TransitionDirection::Down => {
            let (ax, ay) = shifted(direction, &format!("-{o}"));
            let (bx, by) = shifted(direction, &format!("-{o}+{extent}"));
            format!(
                "if(gte({coordinate},{o}),{},{})",
                sample('a', &ax, &ay),
                sample('b', &bx, &by)
            )
        }
    }
}

fn slide(direction: TransitionDirection) -> String {
    let (coordinate, extent) = match direction {
        TransitionDirection::Left | TransitionDirection::Right => ("X", "W"),
        TransitionDirection::Up | TransitionDirection::Down => ("Y", "H"),
    };
    let o = offset(extent);
    match direction {
        TransitionDirection::Left | TransitionDirection::Up => {
            let (bx, by) = shifted(direction, &format!("+{o}-{extent}"));
            format!(
                "if(gte({coordinate},{extent}-{o}),{},A)",
                sample('b', &bx, &by)
            )
        }
        TransitionDirection::Right | TransitionDirection::Down => {
            let (bx, by) = shifted(direction, &format!("-{o}+{extent}"));
            format!("if(lt({coordinate},{o}),{},A)", sample('b', &bx, &by))
        }
    }
}

/// Whether a transition in `direction` runs along x.
#[must_use]
pub const fn moves_horizontally(direction: TransitionDirection) -> bool {
    matches!(
        direction,
        TransitionDirection::Left | TransitionDirection::Right
    )
}

/// For a wipe at `progress`, the incoming picture's share at each
/// coordinate along its direction (x for left and right, y for up and
/// down): 0 or 1 for a hard edge, between them across a soft one. A
/// picture's value is the outgoing one plus this share of the difference,
/// truncated.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn wipe_weights(
    (width, height): (usize, usize),
    progress: f32,
    settings: TransitionSettings,
) -> Vec<f64> {
    let p = f64::from((1.0 - progress).clamp(0.0, 1.0));
    let size = if moves_horizontally(settings.direction) {
        width
    } else {
        height
    };
    let extent = size as f64;
    (0..size)
        .map(|along| {
            let u = match settings.direction {
                TransitionDirection::Left | TransitionDirection::Up => along as f64,
                TransitionDirection::Right | TransitionDirection::Down => {
                    extent - 1.0 - along as f64
                }
            };
            if settings.softness == 0 {
                if u > extent * p { 1.0 } else { 0.0 }
            } else {
                let s = f64::from(settings.softness) / 100.0;
                let edge = p * (extent + extent * s) - extent * s / 2.0;
                ((u - edge) / (extent * s) + 0.5).clamp(0.0, 1.0)
            }
        })
        .collect()
}

/// How far a push or slide at `progress` has moved the pictures, in
/// pixels along `direction`.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn moved_by(
    (width, height): (usize, usize),
    progress: f32,
    direction: TransitionDirection,
) -> usize {
    let p = f64::from((1.0 - progress).clamp(0.0, 1.0));
    let size = if moves_horizontally(direction) {
        width
    } else {
        height
    };
    (((1.0 - p) * size as f64).floor() as usize).min(size)
}

/// For a dissolve or dip at `progress`, the 8.8 fixed-point shares of the
/// outgoing frame, the incoming frame and the dip colour (summing to 256),
/// and that colour as RGBA (alpha dips through opaque). Each channel is
/// `(out × s0 + in × s1 + colour × s2 + 128) >> 8`. `None` for the moving
/// kinds.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn mix_shares(kind: TransitionKind, progress: f32) -> Option<([u32; 3], [u32; 4])> {
    if kind.moves() {
        return None;
    }
    let Some(colour) = kind.dip_colour() else {
        let over = (progress.clamp(0.0, 1.0) * 256.0).round() as u32;
        return Some(([256 - over, over, 0], [0; 4]));
    };
    let [from, to, _] = kind
        .video_weights(progress)
        .map(|share| (share * 256.0).round() as u32);
    let through = 256_u32.saturating_sub(from + to);
    Some((
        [from, to, through],
        [
            u32::from(colour[0]),
            u32::from(colour[1]),
            u32::from(colour[2]),
            255,
        ],
    ))
}

/// Mixes `incoming` into `outgoing` (both RGBA, `width` × `height`) as
/// `kind` does at `progress`: a dissolve or dip by [`mix_shares`], the
/// curve export renders, and a wipe, push or slide by
/// [`apply_video_transition`], the expression export renders.
pub fn mix_transition(
    outgoing: &mut [u8],
    incoming: &[u8],
    size: (usize, usize),
    progress: f32,
    kind: TransitionKind,
    settings: TransitionSettings,
) {
    let Some((shares, colour)) = mix_shares(kind, progress) else {
        apply_video_transition(outgoing, incoming, size, progress, kind, settings);
        return;
    };
    for (pixel, inc) in outgoing.chunks_exact_mut(4).zip(incoming.chunks_exact(4)) {
        for channel in 0..4 {
            let mixed = (u32::from(pixel[channel]) * shares[0]
                + u32::from(inc[channel]) * shares[1]
                + colour[channel] * shares[2]
                + 128)
                >> 8;
            pixel[channel] = u8::try_from(mixed).unwrap_or(u8::MAX);
        }
    }
}

/// Draws the moving `kind` with `settings` at `progress` (0 at the window's
/// first frame, 1 at its end) into `outgoing`, an RGBA frame `width` ×
/// `height`, from it and `incoming`, exactly as [`ffmpeg_xfade_transition`]
/// draws it in export. Other kinds, and frames of the wrong size, are left
/// unchanged for the caller's blend.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::many_single_char_names
)]
pub fn apply_video_transition(
    outgoing: &mut [u8],
    incoming: &[u8],
    (width, height): (usize, usize),
    progress: f32,
    kind: TransitionKind,
    settings: TransitionSettings,
) {
    let pixels = width * height * 4;
    if !kind.moves()
        || outgoing.len() != pixels
        || incoming.len() != pixels
        || width == 0
        || height == 0
    {
        return;
    }
    let direction = settings.direction;
    let horizontal = moves_horizontally(direction);
    let entering_low = matches!(
        direction,
        TransitionDirection::Right | TransitionDirection::Down
    );
    let push = kind == TransitionKind::Push;
    let wipe = wipe_weights((width, height), progress, settings);
    let offset = moved_by((width, height), progress, direction);
    let source = outgoing.to_vec();
    let truncate = |value: f64| value.clamp(0.0, 255.0) as u8;
    for y in 0..height {
        for x in 0..width {
            let index = (y * width + x) * 4;
            for plane in 0..4 {
                let a = f64::from(source[index + plane]);
                let b = f64::from(incoming[index + plane]);
                let pick = |from: &[u8], px: usize, py: usize| from[(py * width + px) * 4 + plane];
                let value = if kind == TransitionKind::Wipe {
                    let weight = wipe[if horizontal { x } else { y }];
                    truncate(a + (b - a) * weight)
                } else {
                    let (coordinate, size) = if horizontal { (x, width) } else { (y, height) };
                    let o = offset;
                    let at = |along: usize| if horizontal { (along, y) } else { (x, along) };
                    if entering_low {
                        if coordinate >= o {
                            if push {
                                let (px, py) = at(coordinate - o);
                                pick(&source, px, py)
                            } else {
                                a as u8
                            }
                        } else {
                            let (px, py) = at(coordinate + size - o);
                            pick(incoming, px, py)
                        }
                    } else if coordinate < size - o {
                        if push {
                            let (px, py) = at(coordinate + o);
                            pick(&source, px, py)
                        } else {
                            a as u8
                        }
                    } else {
                        let (px, py) = at(coordinate + o - size);
                        pick(incoming, px, py)
                    }
                };
                outgoing[index + plane] = value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_video_transition, ffmpeg_xfade_transition};
    use prism_project::{TransitionDirection, TransitionKind, TransitionSettings};

    fn solid(width: usize, height: usize, rgba: [u8; 4]) -> Vec<u8> {
        rgba.repeat(width * height)
    }

    fn pixel(frame: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let index = (y * width + x) * 4;
        [
            frame[index],
            frame[index + 1],
            frame[index + 2],
            frame[index + 3],
        ]
    }

    fn towards(direction: TransitionDirection) -> TransitionSettings {
        TransitionSettings {
            direction,
            softness: 0,
        }
    }

    #[test]
    fn dissolves_and_dips_keep_their_built_in_transitions() {
        let plain = TransitionSettings::default();
        assert_eq!(
            ffmpeg_xfade_transition(TransitionKind::Dissolve, plain),
            "transition=fade"
        );
        assert_eq!(
            ffmpeg_xfade_transition(TransitionKind::DipToWhite, plain),
            "transition=fadewhite"
        );
        assert!(
            ffmpeg_xfade_transition(TransitionKind::Wipe, plain)
                .starts_with("transition=custom:expr='if(gt(X,W*P),B,A)")
        );
        // Other kinds leave the frame to the caller.
        let mut frame = solid(2, 1, [255, 0, 0, 255]);
        apply_video_transition(
            &mut frame,
            &solid(2, 1, [0, 0, 255, 255]),
            (2, 1),
            0.5,
            TransitionKind::Dissolve,
            plain,
        );
        assert_eq!(pixel(&frame, 2, 0, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn a_left_wipe_reveals_the_incoming_clip_from_the_right() {
        let red = solid(10, 1, [255, 0, 0, 255]);
        let blue = solid(10, 1, [0, 0, 255, 255]);
        let mut frame = red.clone();
        let left = towards(TransitionDirection::Left);
        apply_video_transition(&mut frame, &blue, (10, 1), 0.3, TransitionKind::Wipe, left);
        // P = 0.7: pixels past 7 show the incoming clip (7 itself sits on
        // the edge).
        assert_eq!(pixel(&frame, 10, 6, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&frame, 10, 8, 0), [0, 0, 255, 255]);
        // A soft edge mixes the clips across it.
        let mut soft = red;
        let settings = TransitionSettings {
            direction: TransitionDirection::Left,
            softness: 50,
        };
        apply_video_transition(
            &mut soft,
            &blue,
            (10, 1),
            0.5,
            TransitionKind::Wipe,
            settings,
        );
        let middle = pixel(&soft, 10, 5, 0);
        assert!(middle[0] > 0 && middle[2] > 0, "{middle:?}");
    }

    #[test]
    fn push_moves_both_pictures_and_slide_only_the_incoming_one() {
        // Outgoing: a ramp in red; incoming: blue.
        let width = 10;
        let mut ramp = Vec::new();
        for x in 0..width {
            ramp.extend([u8::try_from(x * 20).unwrap_or(0), 0, 0, 255]);
        }
        let blue = solid(width, 1, [0, 0, 255, 255]);
        let mut pushed = ramp.clone();
        let left = towards(TransitionDirection::Left);
        apply_video_transition(
            &mut pushed,
            &blue,
            (width, 1),
            0.3,
            TransitionKind::Push,
            left,
        );
        // Moved 3 pixels left: pixel 0 shows the ramp's pixel 3.
        assert_eq!(pixel(&pushed, width, 0, 0), [60, 0, 0, 255]);
        assert_eq!(pixel(&pushed, width, 7, 0), [0, 0, 255, 255]);
        let mut slid = ramp;
        let right = towards(TransitionDirection::Right);
        apply_video_transition(
            &mut slid,
            &blue,
            (width, 1),
            0.3,
            TransitionKind::Slide,
            right,
        );
        assert_eq!(pixel(&slid, width, 2, 0), [0, 0, 255, 255]);
        assert_eq!(pixel(&slid, width, 3, 0), [60, 0, 0, 255]);
    }
}
