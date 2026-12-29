use super::*;
use crate::model::{Clip, Item, Marker, Timeline, Track, Transition};
use crate::write_xmeml;
use prism_project::{MarkerColor, TrackKind, TransitionKind};

fn at(value: i64, timescale: u32) -> RationalTime {
    RationalTime::new(value, timescale).unwrap_or(RationalTime::ZERO)
}

/// `count` frames at 25 fps.
fn frames(count: i64) -> RationalTime {
    at(count, 25)
}

fn clip(path: &str, start: RationalTime, duration: RationalTime) -> Clip {
    Clip {
        name: path.rsplit('/').next().unwrap_or(path).to_owned(),
        path: path.to_owned(),
        source_start: start,
        duration,
        speed: RationalTime::from_integer(1),
        held: false,
        markers: Vec::new(),
        link: None,
        enabled: true,
    }
}

/// Everything xmeml carries, on whole frames at 25 fps.
fn sample() -> Timeline {
    let marker = |label: &str, time: RationalTime| Marker {
        time,
        duration: frames(12),
        label: label.to_owned(),
        comment: "a <note> & more".to_owned(),
        color: MarkerColor::default(),
    };
    let mut first = clip("/media/shot one.mov", frames(50), frames(75));
    first.link = Some(1);
    first.markers.push(marker("Take", frames(60)));
    let mut fast = clip("/media/shot_two.mov", frames(50), frames(50));
    fast.speed = RationalTime::from_integer(2);
    fast.markers.push(marker("Fast", frames(100)));
    let mut sound = clip("/media/shot one.mov", frames(50), frames(75));
    sound.link = Some(1);
    Timeline {
        name: "Edit & cut".to_owned(),
        frame_rate: at(25, 1),
        drop_frame: false,
        canvas: Some((3840, 2160)),
        markers: vec![marker("Act two", frames(100))],
        tracks: vec![
            Track {
                kind: TrackKind::Video,
                name: "V1".to_owned(),
                enabled: true,
                locked: true,
                items: vec![
                    Item::Gap(frames(25)),
                    Item::Clip(first),
                    Item::Transition(Transition {
                        before_cut: frames(12),
                        after_cut: frames(6),
                        kind: TransitionKind::DipToBlack,
                    }),
                    Item::Clip(fast),
                ],
            },
            Track {
                kind: TrackKind::Audio,
                name: "A1".to_owned(),
                enabled: false,
                locked: false,
                items: vec![
                    Item::Gap(frames(25)),
                    Item::Clip(sound),
                    Item::Gap(frames(10)),
                    Item::Clip(clip("/media/music.wav", frames(0), frames(40))),
                ],
            },
        ],
    }
}

#[test]
fn a_written_timeline_reads_back_the_same() -> Result<(), InterchangeError> {
    let timeline = sample();
    let (text, report) = write_xmeml(&timeline);
    assert!(report.is_empty(), "{:?}", report.lines());
    assert!(text.contains("<pathurl>file:///media/shot%20one.mov</pathurl>"));
    assert!(text.contains("<timebase>25</timebase><ntsc>FALSE</ntsc>"));
    assert!(text.contains("<comment>a &lt;note&gt; &amp; more</comment>"));
    assert!(
        text.contains("<file id=\"file-1\"/>"),
        "the sound refers to the file"
    );
    let (read, report) = read_xmeml(&text)?;
    assert!(report.is_empty(), "{:?}", report.lines());
    assert_eq!(read, timeline);
    Ok(())
}

#[test]
fn ntsc_rates_and_held_frames_come_back() -> Result<(), InterchangeError> {
    let mut timeline = sample();
    let ntsc = at(30_000, 1001);
    timeline.frame_rate = ntsc;
    // 90 frames at 29.97 is 3.003 s; 45 frames is 1.5015 s.
    let ninety = at(3003, 1000);
    let mut still = clip("/media/still.mov", ninety, ninety);
    still.held = true;
    timeline.markers.clear();
    timeline.tracks = vec![Track {
        kind: TrackKind::Video,
        name: "V1".to_owned(),
        enabled: true,
        locked: false,
        items: vec![Item::Gap(at(30_030, 20_000)), Item::Clip(still)],
    }];
    let (text, report) = write_xmeml(&timeline);
    assert_eq!(
        report.lines(),
        ["1 held frame was written as 0% speed, which some editors do not read"]
    );
    assert!(text.contains("<timebase>30</timebase><ntsc>TRUE</ntsc>"));
    assert!(text.contains("<start>45</start>") && text.contains("<end>135</end>"));
    let (read, report) = read_xmeml(&text)?;
    assert!(report.is_empty(), "{:?}", report.lines());
    assert_eq!(read, timeline);
    assert!(text.contains("<displayformat>NDF</displayformat>"));
    // Drop-frame is written and read back.
    timeline.drop_frame = true;
    let (text, _) = write_xmeml(&timeline);
    assert!(text.contains("<string>00:00:00;00</string>"));
    assert!(text.contains("<displayformat>DF</displayformat>"));
    assert_eq!(read_xmeml(&text)?.0, timeline);
    Ok(())
}

#[test]
fn what_xmeml_cannot_carry_is_reported() {
    let mut timeline = sample();
    timeline.tracks[0].name = "Interview".to_owned();
    timeline.markers[0].color = MarkerColor::Violet;
    timeline.markers[0].time = at(1, 3);
    let (_, report) = write_xmeml(&timeline);
    assert_eq!(
        report.lines(),
        [
            // The marker's start and end.
            "2 times between frames were rounded to the nearest frame: xmeml counts whole frames",
            "1 marker colour was left out: xmeml markers have no colour",
            "1 track name was left out: xmeml tracks are numbered, not named"
        ]
    );
    timeline.frame_rate = at(25, 2);
    let (text, report) = write_xmeml(&timeline);
    assert!(text.contains("<timebase>13</timebase>"));
    assert_eq!(
        report.lines()[0],
        "the frame rate of 12.500 fps was written as 13 fps: xmeml counts whole frames"
    );
}

#[test]
fn a_premiere_timeline_becomes_tracks() -> Result<(), InterchangeError> {
    let text = include_str!("../../../fixtures/interchange/premiere.xml");
    let (timeline, report) = read_xmeml(text)?;
    let film = |count: i64| at(count * 1001, 24_000);
    assert_eq!(timeline.name, "Interview & B-roll");
    assert_eq!(timeline.frame_rate, at(24_000, 1001));
    assert_eq!(timeline.canvas, Some((1920, 1080)));
    assert_eq!(
        report.lines(),
        ["1 generator (colour matte, title or the like) was left out as a gap"]
    );
    assert_eq!(timeline.markers.len(), 1);
    assert_eq!(timeline.markers[0].time, film(192));
    assert_eq!(timeline.markers[0].duration, film(24));
    let shapes: Vec<(TrackKind, bool, bool, usize)> = timeline
        .tracks
        .iter()
        .map(|track| (track.kind, track.enabled, track.locked, track.items.len()))
        .collect();
    assert_eq!(
        shapes,
        [
            (TrackKind::Video, true, false, 5),
            (TrackKind::Video, false, true, 0),
            (TrackKind::Audio, true, false, 1)
        ]
    );
    let items = &timeline.tracks[0].items;
    // The interview runs to the dissolve's centre.
    let Item::Clip(interview) = &items[0] else {
        return Err(InterchangeError::Io("no interview".into()));
    };
    assert_eq!(interview.path, "/Volumes/Shoot/interview a.mov");
    assert_eq!(interview.name, "Interview A");
    assert_eq!(interview.source_start, film(240));
    assert_eq!(interview.duration, film(96));
    assert_eq!(interview.link, Some(1));
    assert_eq!(interview.markers[0].time, film(260));
    assert_eq!(interview.markers[0].comment, "use this <one>");
    assert_eq!(
        items[1],
        Item::Transition(Transition {
            before_cut: film(12),
            after_cut: film(12),
            kind: TransitionKind::Dissolve,
        })
    );
    let Item::Clip(street) = &items[2] else {
        return Err(InterchangeError::Io("no street".into()));
    };
    assert_eq!(street.duration, film(96));
    assert_eq!(street.speed, RationalTime::from_integer(2));
    assert_eq!(street.source_start, film(48));
    // The colour matte's place is a gap, and the last clip reuses file-1.
    assert_eq!(items[3], Item::Gap(film(24)));
    let Item::Clip(last) = &items[4] else {
        return Err(InterchangeError::Io("no last clip".into()));
    };
    assert_eq!(last.path, interview.path);
    assert_eq!(last.link, None);
    // Switched off in Premiere, it comes in disabled (#684).
    assert!(!last.enabled && interview.enabled && street.enabled);
    let Item::Clip(sound) = &timeline.tracks[2].items[0] else {
        return Err(InterchangeError::Io("no sound".into()));
    };
    assert_eq!(sound.link, Some(1));
    Ok(())
}

#[test]
fn other_documents_are_refused() {
    assert!(matches!(
        read_xmeml("<fcpxml version=\"1.10\"/>"),
        Err(InterchangeError::Malformed { .. })
    ));
    assert!(matches!(
        read_xmeml("<xmeml version=\"5\"></xmeml>"),
        Err(InterchangeError::Malformed { .. })
    ));
    assert!(matches!(
        read_xmeml(
            "<xmeml version=\"5\"><sequence><rate><timebase>x</timebase></rate></sequence></xmeml>"
        ),
        Err(InterchangeError::Malformed { .. })
    ));
}
