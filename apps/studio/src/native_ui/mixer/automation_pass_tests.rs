use super::{Pass, Stretch, curve_at, point};
use prism_effects::KeyframeInterpolation::{Hold, Linear};
use prism_project::{TrackAutomationMode, TrackGainKeyframe};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn ms(value: i64) -> RationalTime {
    super::millis(value)
}

/// Ticks the pass every 50 ms from `from` up to and including `to`.
fn play(pass: &mut Pass, from: i64, to: i64) {
    for at in (from..=to).step_by(50) {
        pass.tick(ms(at));
    }
}

fn values(stretch: &Stretch) -> Vec<(i64, f32)> {
    stretch
        .points
        .iter()
        .map(|point| {
            #[allow(clippy::cast_possible_truncation)]
            let at = (point.time.as_seconds_f64() * 1000.0).round() as i64;
            (at, point.value)
        })
        .collect()
}

fn only(stretches: &[Stretch]) -> TestResult<&Stretch> {
    match stretches {
        [stretch] => Ok(stretch),
        _ => Err(format!("expected one stretch, got {}", stretches.len()).into()),
    }
}

/// A 10 s sequence whose track sits at unity from 0 s to 6 s.
fn unity() -> (Vec<TrackGainKeyframe>, f32) {
    (
        vec![point(ms(0), 1.0, Linear), point(ms(6000), 1.0, Linear)],
        0.8,
    )
}

#[test]
fn the_curve_reads_like_the_mix_engine() {
    let points = [
        point(ms(1000), 1.0, Linear),
        point(ms(2000), 0.0, Hold),
        point(ms(3000), 0.5, Linear),
    ];
    assert!((curve_at(&[], 0.7, ms(500)) - 0.7).abs() < 1e-6);
    assert!((curve_at(&points, 0.7, ms(0)) - 1.0).abs() < 1e-6);
    assert!((curve_at(&points, 0.7, ms(1500)) - 0.5).abs() < 1e-6);
    assert!(curve_at(&points, 0.7, ms(2500)).abs() < 1e-6);
    assert!((curve_at(&points, 0.7, ms(9000)) - 0.5).abs() < 1e-6);
}

#[test]
fn write_records_from_play_to_stop_and_keeps_steps_sharp() -> TestResult {
    let mut pass = Pass::new(TrackAutomationMode::Write, unity(), ms(10_000), ms(0));
    play(&mut pass, 0, 950);
    pass.set(0.5);
    play(&mut pass, 1000, 2000);
    let stretches = pass.finish(ms(2000));
    let stretch = only(&stretches)?;
    assert_eq!((stretch.start, stretch.end), (ms(0), ms(2250)));
    // The old value holds to the tick before the move, and the stretch
    // glides back onto the existing curve that follows Stop.
    assert_eq!(
        values(stretch),
        [(0, 1.0), (950, 1.0), (1000, 0.5), (2000, 0.5), (2250, 1.0)]
    );
    Ok(())
}

#[test]
fn touch_writes_while_held_then_glides_back() -> TestResult {
    let mut pass = Pass::new(TrackAutomationMode::Touch, unity(), ms(10_000), ms(0));
    play(&mut pass, 0, 1000);
    pass.touch(ms(1000));
    pass.set(0.5);
    play(&mut pass, 1050, 1500);
    pass.release(ms(1500));
    play(&mut pass, 1550, 3000);
    assert!((pass.fader() - 1.0).abs() < 1e-6, "back on the curve");
    let stretches = pass.finish(ms(3000));
    let stretch = only(&stretches)?;
    assert_eq!((stretch.start, stretch.end), (ms(1000), ms(1750)));
    let written = values(stretch);
    assert_eq!(written.first(), Some(&(1000, 1.0)));
    assert_eq!(written.get(1), Some(&(1050, 0.5)));
    assert_eq!(written.last(), Some(&(1750, 1.0)));
    // The glide rises steadily between release and landing.
    let glide: Vec<f32> = written
        .iter()
        .filter(|(at, _)| (1500..=1750).contains(at))
        .map(|(_, value)| *value)
        .collect();
    assert!(glide.windows(2).all(|pair| pair[0] <= pair[1]), "{glide:?}");
    Ok(())
}

#[test]
fn latch_holds_after_release_until_stop() -> TestResult {
    let mut pass = Pass::new(TrackAutomationMode::Latch, unity(), ms(10_000), ms(0));
    play(&mut pass, 0, 1000);
    pass.touch(ms(1000));
    pass.set(0.25);
    play(&mut pass, 1050, 1500);
    pass.release(ms(1500));
    play(&mut pass, 1550, 3000);
    assert!((pass.fader() - 0.25).abs() < 1e-6);
    let stretches = pass.finish(ms(3000));
    assert_eq!(
        values(only(&stretches)?),
        [(1000, 1.0), (1050, 0.25), (3000, 0.25), (3250, 1.0)]
    );
    Ok(())
}

#[test]
fn a_step_in_touch_holds_half_a_second() -> TestResult {
    let mut pass = Pass::new(TrackAutomationMode::Touch, unity(), ms(10_000), ms(0));
    play(&mut pass, 0, 1000);
    pass.step(0.5, ms(1000));
    play(&mut pass, 1050, 2500);
    let stretches = pass.finish(ms(2500));
    let stretch = only(&stretches)?;
    assert_eq!((stretch.start, stretch.end), (ms(1000), ms(1750)));
    let written = values(stretch);
    assert!(written.contains(&(1500, 0.5)), "{written:?}");
    Ok(())
}

#[test]
fn read_writes_nothing_and_the_last_stretch_ends_at_the_sequence_end() -> TestResult {
    let mut pass = Pass::new(TrackAutomationMode::Read, unity(), ms(10_000), ms(0));
    pass.touch(ms(100));
    pass.set(0.5);
    play(&mut pass, 100, 500);
    assert!(pass.finish(ms(500)).is_empty());
    // Without automation after Stop, the written value simply carries on.
    let mut pass = Pass::new(
        TrackAutomationMode::Write,
        (Vec::new(), 0.5),
        ms(1000),
        ms(800),
    );
    play(&mut pass, 800, 1200);
    let stretches = pass.finish(ms(1200));
    let stretch = only(&stretches)?;
    assert_eq!((stretch.start, stretch.end), (ms(800), ms(1000)));
    assert_eq!(values(stretch), [(800, 0.5), (1000, 0.5)]);
    Ok(())
}

#[test]
fn a_jump_back_closes_the_stretch_and_writes_on() {
    let mut pass = Pass::new(TrackAutomationMode::Write, unity(), ms(10_000), ms(2000));
    play(&mut pass, 2000, 3000);
    pass.tick(ms(1000));
    play(&mut pass, 1050, 1500);
    let stretches = pass.finish(ms(1500));
    let spans: Vec<_> = stretches.iter().map(|s| (s.start, s.end)).collect();
    assert_eq!(spans, [(ms(2000), ms(3250)), (ms(1000), ms(1750))]);
}

#[test]
fn the_preview_holds_the_fader_from_now() -> TestResult {
    let mut pass = Pass::new(TrackAutomationMode::Latch, unity(), ms(10_000), ms(0));
    pass.touch(ms(500));
    pass.set(0.5);
    play(&mut pass, 500, 1000);
    let preview = pass.preview(ms(1000));
    let stretch = only(&preview)?;
    assert_eq!((stretch.start, stretch.end), (ms(500), ms(10_000)));
    assert_eq!(
        stretch.points.last().map(|p| (p.value, p.interpolation)),
        Some((0.5, Hold))
    );
    Ok(())
}
