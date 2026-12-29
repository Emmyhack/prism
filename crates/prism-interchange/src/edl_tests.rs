use super::*;
use crate::model::Transition;
use prism_project::TransitionKind;

fn at(value: i64, timescale: u32) -> RationalTime {
    RationalTime::new(value, timescale).unwrap_or(RationalTime::ZERO)
}

fn clip(name: &str, start: RationalTime, duration: RationalTime, speed: i64) -> Clip {
    Clip {
        name: name.to_owned(),
        path: format!("/media/{name}"),
        source_start: start,
        duration,
        speed: RationalTime::from_integer(speed),
        held: false,
        markers: Vec::new(),
        link: None,
        enabled: true,
    }
}

fn track(kind: TrackKind, items: Vec<Item>) -> Track {
    Track {
        kind,
        name: String::new(),
        enabled: true,
        locked: false,
        items,
    }
}

/// At 25 fps: a 1 s gap, A (3 s from 2 s in), a dissolve 10 frames either
/// side of the cut, B at double speed (2 s from 2 s in), then a held frame.
fn sample() -> Timeline {
    let mut held = clip("still.mov", at(5, 1), at(1, 1), 1);
    held.held = true;
    let mut first = clip("a.mov", at(2, 1), at(3, 1), 1);
    first.markers.push(Marker {
        time: at(3, 1),
        duration: RationalTime::ZERO,
        label: "on A".to_owned(),
        comment: String::new(),
        color: MarkerColor::default(),
    });
    Timeline {
        name: "Edit".to_owned(),
        frame_rate: RationalTime::from_integer(25),
        drop_frame: false,
        canvas: None,
        markers: vec![
            Marker {
                time: at(2, 1),
                duration: RationalTime::ZERO,
                label: "Beat".to_owned(),
                comment: String::new(),
                color: MarkerColor::Green,
            },
            Marker {
                time: at(2, 5),
                duration: RationalTime::ZERO,
                label: "In the gap".to_owned(),
                comment: String::new(),
                color: MarkerColor::default(),
            },
        ],
        tracks: vec![
            track(
                TrackKind::Video,
                vec![
                    Item::Gap(at(1, 1)),
                    Item::Clip(first),
                    Item::Transition(Transition {
                        before_cut: at(2, 5),
                        after_cut: at(2, 5),
                        kind: TransitionKind::Dissolve,
                    }),
                    Item::Clip(clip("b.mov", at(2, 1), at(2, 1), 2)),
                    Item::Clip(held),
                ],
            ),
            track(TrackKind::Video, Vec::new()),
            track(TrackKind::Audio, Vec::new()),
        ],
    }
}

#[test]
fn a_track_becomes_events_with_a_dissolve_speed_and_hold() -> Result<(), InterchangeError> {
    let (text, report) = write_edl(&sample())?;
    let expected = "\
TITLE: Edit
FCM: NON-DROP FRAME

001  AX       V     C    00:00:02:00 00:00:04:15 01:00:01:00 01:00:03:15
* FROM CLIP NAME: a.mov
* SOURCE FILE: /media/a.mov
* LOC: 01:00:02:00 GREEN   Beat
002  AX       V     C    00:00:04:15 00:00:04:15 01:00:03:15 01:00:03:15
002  AX       V     D    020 00:00:01:05 00:00:06:00 01:00:03:15 01:00:06:00
* FROM CLIP NAME: a.mov
* TO CLIP NAME: b.mov
* SOURCE FILE: /media/b.mov
M2   AX       050.0                00:00:01:05
003  AX       V     C    00:00:05:00 00:00:05:00 01:00:06:00 01:00:07:00
* FROM CLIP NAME: still.mov
* SOURCE FILE: /media/still.mov
M2   AX       000.0                00:00:05:00
";
    assert_eq!(text, expected);
    assert_eq!(
        report.lines(),
        [
            "1 other video track was left out: an EDL holds one",
            "1 audio track was left out: export the sound separately",
            "1 marker on a clip's media was left out",
            "1 sequence marker outside every clip was left out"
        ]
    );
    Ok(())
}

#[test]
fn drop_frame_sequences_write_drop_frame_timecode() -> Result<(), InterchangeError> {
    let clock = Clock::new(RationalTime::NTSC_FRAME_RATE, true)?;
    // The record side's hour reads as one hour in drop-frame.
    assert_eq!(clock.timecode(107_892), "01:00:00;00");
    let mut timeline = sample();
    timeline.frame_rate = RationalTime::NTSC_FRAME_RATE;
    timeline.drop_frame = true;
    let (text, _) = write_edl(&timeline)?;
    assert!(text.contains("FCM: DROP FRAME\n"), "{text}");
    let event = text
        .lines()
        .find(|line| line.starts_with("001"))
        .unwrap_or_default();
    assert!(
        event.contains("01:00:01;00"),
        "the first clip starts 1 s in: {event}"
    );
    assert!(!text.contains("NON-DROP"));
    Ok(())
}

#[test]
fn ntsc_counts_thirty_frames_a_second_and_rounds_between_frames() -> Result<(), InterchangeError> {
    let clock = Clock::new(RationalTime::new(30_000, 1001)?, false)?;
    // 3600 s at 29.97 fps is 107892.107… frames, rounded down.
    assert_eq!(
        clock.frames(RationalTime::from_integer(3600))?,
        (107_892, true)
    );
    assert_eq!(clock.timecode(107_892), "00:59:56:12");
    assert_eq!(clock.frames(RationalTime::new(1001, 1000)?)?, (30, false));
    let mut timeline = sample();
    timeline.tracks[0].items[0] = Item::Gap(at(1, 100));
    let (_, report) = write_edl(&timeline)?;
    assert!(
        report
            .lines()
            .contains(&"Times between frames were rounded to the nearest frame".to_owned())
    );
    Ok(())
}

#[test]
fn a_disabled_clip_is_left_out_as_black_with_its_dissolve() -> Result<(), InterchangeError> {
    let mut timeline = sample();
    if let Item::Clip(b) = &mut timeline.tracks[0].items[3] {
        b.enabled = false;
    }
    let (text, report) = write_edl(&timeline)?;
    let expected = "\
TITLE: Edit
FCM: NON-DROP FRAME

001  AX       V     C    00:00:02:00 00:00:05:00 01:00:01:00 01:00:04:00
* FROM CLIP NAME: a.mov
* SOURCE FILE: /media/a.mov
* LOC: 01:00:02:00 GREEN   Beat
002  AX       V     C    00:00:05:00 00:00:05:00 01:00:06:00 01:00:07:00
* FROM CLIP NAME: still.mov
* SOURCE FILE: /media/still.mov
M2   AX       000.0                00:00:05:00
";
    assert_eq!(text, expected);
    assert_eq!(
        report.lines()[0],
        "1 disabled clip was left out as black: an EDL cannot switch a clip off"
    );
    Ok(())
}
