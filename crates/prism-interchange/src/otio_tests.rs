use super::*;

fn time(value: i64, timescale: u32) -> RationalTime {
    RationalTime::new(value, timescale).unwrap_or(RationalTime::ZERO)
}

fn sample() -> Timeline {
    let marker = |label: &str, at: RationalTime, color| Marker {
        time: at,
        duration: time(1, 2),
        label: label.to_owned(),
        comment: "a note".to_owned(),
        color,
    };
    let clip = |path: &str, start, duration, speed, held, link| Clip {
        name: path.rsplit('/').next().unwrap_or(path).to_owned(),
        path: path.to_owned(),
        source_start: start,
        duration,
        speed,
        held,
        markers: Vec::new(),
        link,
    };
    let mut first = clip(
        "/media/shot one.mov",
        time(2, 1),
        time(3, 1),
        RationalTime::from_integer(1),
        false,
        Some(1),
    );
    first
        .markers
        .push(marker("Take", time(3, 1), MarkerColor::Green));
    Timeline {
        name: "Edit".to_owned(),
        frame_rate: RationalTime::new(30_000, 1001).unwrap_or(RationalTime::ZERO),
        markers: vec![marker("Act two", time(4, 1), MarkerColor::Violet)],
        tracks: vec![
            Track {
                kind: TrackKind::Video,
                name: "V1".to_owned(),
                enabled: true,
                locked: false,
                items: vec![
                    Item::Gap(time(1, 1)),
                    Item::Clip(first),
                    Item::Transition(Transition {
                        before_cut: time(1, 2),
                        after_cut: time(1, 2),
                        kind: TransitionKind::DipToBlack,
                    }),
                    Item::Clip(clip(
                        "/media/shot_two.mov",
                        RationalTime::ZERO,
                        time(2, 1),
                        RationalTime::from_integer(2),
                        false,
                        None,
                    )),
                    Item::Clip(clip(
                        "/media/still.mov",
                        time(1, 1),
                        time(1, 1),
                        RationalTime::from_integer(1),
                        true,
                        None,
                    )),
                ],
            },
            Track {
                kind: TrackKind::Audio,
                name: "A1".to_owned(),
                enabled: false,
                locked: true,
                items: vec![
                    Item::Gap(time(1, 1)),
                    Item::Clip(clip(
                        "/media/shot one.mov",
                        time(2, 1),
                        time(3, 1),
                        RationalTime::from_integer(1),
                        false,
                        Some(1),
                    )),
                ],
            },
        ],
    }
}

#[test]
fn a_written_timeline_reads_back_the_same() -> Result<(), InterchangeError> {
    let timeline = sample();
    let text = write_otio(&timeline);
    assert!(text.contains("\"target_url\": \"file:///media/shot%20one.mov\""));
    assert!(text.contains("\"FreezeFrame.1\""));
    assert!(text.contains("\"LinearTimeWarp.1\""));
    let (read, report) = read_otio(&text)?;
    assert_eq!(read, timeline);
    assert!(report.is_empty(), "{:?}", report.lines());
    Ok(())
}

#[test]
fn another_editors_file_reads_with_a_report() -> Result<(), InterchangeError> {
    let text = include_str!("../../../fixtures/interchange/other_editor.otio");
    let (timeline, report) = read_otio(text)?;
    let film = RationalTime::new(24_000, 1001)?;
    assert_eq!(timeline.frame_rate, film);
    assert_eq!(timeline.name, "Edit from another editor");
    let frames = |count: i32| from_frames(f64::from(count), film, FORMAT);
    assert_eq!(timeline.markers.len(), 1);
    assert_eq!(timeline.markers[0].time, frames(48)?);
    assert_eq!(timeline.markers[0].color, MarkerColor::Rose);
    assert_eq!(timeline.markers[0].comment, "Swell here");
    let video = &timeline.tracks[0];
    assert_eq!(video.items.len(), 5);
    let Item::Clip(first) = &video.items[1] else {
        return Err(malformed("the second item is a clip".to_owned()));
    };
    assert_eq!(first.path, "/Volumes/Shoot Day/A001_C002.mov");
    assert_eq!(first.source_start, frames(100)?);
    assert_eq!(first.duration, frames(48)?);
    assert_eq!(first.markers[0].duration, frames(12)?);
    assert_eq!(first.markers[0].color, MarkerColor::Green);
    let Item::Transition(dissolve) = video.items[2] else {
        return Err(malformed("the third item is a transition".to_owned()));
    };
    assert_eq!(dissolve.kind, TransitionKind::Dissolve);
    assert_eq!(dissolve.before_cut, frames(6)?);
    let Item::Clip(fast) = &video.items[3] else {
        return Err(malformed("the fourth item is a clip".to_owned()));
    };
    assert_eq!(fast.speed, RationalTime::from_integer(2));
    // The clip with no media is a gap of its length.
    assert_eq!(video.items[4], Item::Gap(frames(12)?));
    let audio = &timeline.tracks[1];
    assert_eq!(audio.kind, TrackKind::Audio);
    assert!(!audio.enabled);
    let Item::Clip(music) = &audio.items[0] else {
        return Err(malformed("the audio track holds a clip".to_owned()));
    };
    assert_eq!(music.path, "music.wav");
    assert_eq!(music.duration, RationalTime::from_integer(5));
    assert_eq!(
        report.lines(),
        [
            "1 clip with no media file was left as a gap",
            "1 clip effect was left out"
        ]
    );
    Ok(())
}

#[test]
fn urls_and_paths_convert_both_ways() {
    assert_eq!(file_url("/a b/ç.mov"), "file:///a%20b/%C3%A7.mov");
    assert_eq!(file_url("C:\\clips\\x.mov"), "file:///C:/clips/x.mov");
    assert_eq!(file_url("clips/x.mov"), "clips/x.mov");
    assert_eq!(path_of_url("file:///a%20b/%C3%A7.mov"), "/a b/ç.mov");
    assert_eq!(path_of_url("file://localhost/x.mov"), "/x.mov");
    assert_eq!(path_of_url("file:///C:/clips/x.mov"), "C:/clips/x.mov");
    assert_eq!(path_of_url("plain/path.mov"), "plain/path.mov");
    assert_eq!(path_of_url("file:///bad%zzname"), "/bad%zzname");
}

#[test]
fn what_is_not_otio_is_refused() {
    assert!(read_otio("not json").is_err());
    assert!(read_otio("{\"OTIO_SCHEMA\": \"Clip.2\"}").is_err());
    assert!(read_otio("{\"OTIO_SCHEMA\": \"Timeline.1\"}").is_err());
}
