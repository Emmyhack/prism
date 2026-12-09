//! Time remaps in export (`docs/QUESTIONS.md`, "Time remapping"). A remap is
//! piecewise linear, so each stretch between two points plays at one speed
//! or holds one frame: export renders it as ordinary speed or hold segments.

use super::ExportError;
use super::sequence_export::SequenceVideoSegment;
use prism_project::{Clip, Project};
use prism_timeline::{RationalTime, RetimePoint};

const NORMAL: RationalTime = RationalTime::from_integer(1);

/// One stretch of a remapped clip.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RemapPiece {
    /// Clip-local timeline start.
    pub local_start: RationalTime,
    /// Timeline length.
    pub duration: RationalTime,
    /// Source time at `local_start`, from the clip's source start.
    pub source_offset: RationalTime,
    /// Source played per timeline second; 1 when `held`.
    pub speed: RationalTime,
    /// Whether the stretch holds one frame.
    pub held: bool,
}

/// The pieces of `clip`'s remap that fall in clip-local `from..to`, or
/// `None` when the clip is not remapped.
pub(super) fn remap_pieces(
    project: &Project,
    clip: &Clip,
    from: RationalTime,
    to: RationalTime,
) -> Result<Option<Vec<RemapPiece>>, ExportError> {
    let Some(points) = project.clip_time_remap(clip.id) else {
        return Ok(None);
    };
    let mut pieces = Vec::new();
    for pair in points.windows(2) {
        let start = pair[0].timeline_time.max(from);
        let end = pair[1].timeline_time.min(to);
        if end <= start {
            continue;
        }
        let (speed, held) = piece_speed(pair[0], pair[1])?;
        pieces.push(RemapPiece {
            local_start: start,
            duration: end.checked_sub(start)?,
            source_offset: source_at(pair[0], pair[1], start)?,
            speed,
            held,
        });
    }
    Ok(Some(pieces))
}

/// The piece of `clip`'s remap playing at clip-local `local`, for frame-by-
/// frame segments, or `None` when the clip is not remapped.
pub(super) fn remap_piece_at(
    project: &Project,
    clip: &Clip,
    local: RationalTime,
    duration: RationalTime,
) -> Result<Option<RemapPiece>, ExportError> {
    let Some(points) = project.clip_time_remap(clip.id) else {
        return Ok(None);
    };
    let pair = points
        .windows(2)
        .find(|pair| local < pair[1].timeline_time)
        .or_else(|| points.windows(2).last())
        .ok_or(ExportError::InvalidTrackLayout)?;
    let (speed, held) = piece_speed(pair[0], pair[1])?;
    Ok(Some(RemapPiece {
        local_start: local,
        duration,
        source_offset: source_at(pair[0], pair[1], local)?,
        speed,
        held,
    }))
}

/// Pushes `clip`'s remapped stretches in timeline `timeline_start` for
/// `duration` as speed and hold segments. Returns false, pushing nothing,
/// when the clip is not remapped.
pub(super) fn push_remapped_segments(
    segments: &mut Vec<SequenceVideoSegment>,
    project: &Project,
    clip: &Clip,
    timeline_start: RationalTime,
    duration: RationalTime,
) -> Result<bool, ExportError> {
    let from = timeline_start.checked_sub(clip.timeline_start)?;
    let Some(pieces) = remap_pieces(project, clip, from, from.checked_add(duration)?)? else {
        return Ok(false);
    };
    for piece in pieces {
        segments.push(SequenceVideoSegment::Clip {
            clip_id: clip.id,
            media_id: clip.media_id,
            timeline_start: clip.timeline_start.checked_add(piece.local_start)?,
            source_start: clip.source_start.checked_add(piece.source_offset)?,
            duration: piece.duration,
            speed: piece.speed,
            transform: clip.transform,
            held: piece.held,
            effects: project.clip_effects(clip.id).to_vec(),
        });
    }
    Ok(true)
}

fn piece_speed(from: RetimePoint, to: RetimePoint) -> Result<(RationalTime, bool), ExportError> {
    let ds = to.source_time.checked_sub(from.source_time)?;
    if ds.is_zero() {
        return Ok((NORMAL, true));
    }
    let dt = to.timeline_time.checked_sub(from.timeline_time)?;
    Ok((NORMAL.checked_mul_ratio(ds, dt)?, false))
}

/// Source time at clip-local `local` on the line from `from` to `to`.
fn source_at(
    from: RetimePoint,
    to: RetimePoint,
    local: RationalTime,
) -> Result<RationalTime, ExportError> {
    let ds = to.source_time.checked_sub(from.source_time)?;
    if ds.is_zero() {
        return Ok(from.source_time);
    }
    let dt = to.timeline_time.checked_sub(from.timeline_time)?;
    let elapsed = local.checked_sub(from.timeline_time)?;
    Ok(from
        .source_time
        .checked_add(elapsed.checked_mul_ratio(ds, dt)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_core::{ClipId, MediaAssetId};

    #[test]
    fn a_remap_becomes_speed_and_hold_pieces() -> Result<(), Box<dyn std::error::Error>> {
        let s = RationalTime::from_integer;
        let clip = Clip {
            id: ClipId::new(),
            media_id: MediaAssetId::new(),
            timeline_start: s(10),
            source_start: s(1),
            source_duration: s(4),
            speed: NORMAL,
            transform: prism_project::ClipTransform::default(),
        };
        let mut project = Project::new("Pieces");
        let point = |t: i64, source: RationalTime| RetimePoint {
            timeline_time: s(t),
            source_time: source,
        };
        project.set_clip_time_remap(
            clip.id,
            Some(vec![
                point(0, s(0)),
                point(2, s(1)),
                point(3, s(1)),
                point(4, s(4)),
            ]),
        );
        let half = RationalTime::new(1, 2)?;
        let pieces = remap_pieces(&project, &clip, half, s(4))?.ok_or("not remapped")?;
        assert_eq!(pieces.len(), 3);
        assert_eq!(
            pieces[0],
            RemapPiece {
                local_start: half,
                duration: RationalTime::new(3, 2)?,
                source_offset: RationalTime::new(1, 4)?,
                speed: half,
                held: false,
            }
        );
        assert!(pieces[1].held && pieces[1].source_offset == s(1));
        assert_eq!(pieces[2].speed, s(3));
        let at = remap_piece_at(&project, &clip, RationalTime::new(7, 2)?, half)?
            .ok_or("not remapped")?;
        assert_eq!(at.source_offset, RationalTime::new(5, 2)?);
        assert_eq!(at.speed, s(3));
        let plain = Clip {
            id: ClipId::new(),
            ..clip
        };
        assert_eq!(remap_pieces(&project, &plain, s(0), s(4))?, None);
        Ok(())
    }
}
