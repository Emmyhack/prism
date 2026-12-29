use super::*;
use crate::model::{Clip, Item, Marker, Timeline, Track, Transition};
use crate::write_fcpxml;
use prism_project::{MarkerColor, TrackKind, TransitionKind};

fn at(value: i64, timescale: u32) -> RationalTime {
    RationalTime::new(value, timescale).unwrap_or(RationalTime::ZERO)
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

/// Everything FCPXML carries: markers here have the default colour and no
/// track is locked.
fn sample() -> Timeline {
    let marker = |label: &str, time: RationalTime| Marker {
        time,
        duration: at(1, 2),
        label: label.to_owned(),
        comment: "a <note> & more".to_owned(),
        color: MarkerColor::default(),
    };
    let mut first = clip("/media/shot one.mov", at(2, 1), at(3, 1));
    first.link = Some(1);
    first.markers.push(marker("Take", at(3, 1)));
    let mut fast = clip("/media/shot_two.mov", at(2, 1), at(2, 1));
    fast.speed = RationalTime::from_integer(2);
    fast.markers.push(marker("Fast", at(4, 1)));
    let mut still = clip("/media/still.mov", at(1, 1), at(1, 1));
    still.held = true;
    let mut sound = clip("/media/shot one.mov", at(2, 1), at(3, 1));
    sound.link = Some(1);
    Timeline {
        name: "Edit & cut".to_owned(),
        frame_rate: at(30_000, 1001),
        drop_frame: false,
        canvas: Some((3840, 2160)),
        markers: vec![marker("Act two", at(4, 1))],
        tracks: vec![
            Track {
                kind: TrackKind::Video,
                name: "V1".to_owned(),
                enabled: true,
                locked: false,
                items: vec![
                    Item::Gap(at(1, 1)),
                    Item::Clip(first),
                    Item::Transition(Transition {
                        before_cut: at(1, 2),
                        after_cut: at(1, 4),
                        kind: TransitionKind::DipToBlack,
                    }),
                    Item::Clip(fast),
                    Item::Clip(still),
                ],
            },
            Track {
                kind: TrackKind::Audio,
                name: "A1".to_owned(),
                enabled: false,
                locked: false,
                items: vec![Item::Gap(at(1, 1)), Item::Clip(sound)],
            },
        ],
    }
}

#[test]
fn a_written_timeline_reads_back_the_same() -> Result<(), InterchangeError> {
    let timeline = sample();
    let (text, report) = write_fcpxml(&timeline);
    assert!(report.is_empty(), "{:?}", report.lines());
    assert!(text.contains("src=\"file:///media/shot%20one.mov\""));
    assert!(text.contains("frameDuration=\"1001/30000s\" width=\"3840\" height=\"2160\""));
    assert!(text.contains("note=\"a &lt;note&gt; &amp; more\""));
    let (read, report) = read_fcpxml(&text)?;
    assert!(report.is_empty(), "{:?}", report.lines());
    assert_eq!(read, timeline);
    Ok(())
}

#[test]
fn drop_frame_timecode_reads_back() -> Result<(), InterchangeError> {
    let mut timeline = sample();
    timeline.drop_frame = true;
    let (text, _) = write_fcpxml(&timeline);
    assert!(text.contains("tcFormat=\"DF\""));
    assert_eq!(read_fcpxml(&text)?.0, timeline);
    // Only 29.97 and 59.94 have drop-frame; a DF tag at 25 fps is ignored.
    let pal = text.replace("frameDuration=\"1001/30000s\"", "frameDuration=\"1/25s\"");
    assert!(!read_fcpxml(&pal)?.0.drop_frame);
    Ok(())
}

#[test]
fn locks_and_marker_colours_are_reported() {
    let mut timeline = sample();
    timeline.tracks[0].locked = true;
    timeline.markers[0].color = MarkerColor::Violet;
    let (_, report) = write_fcpxml(&timeline);
    assert_eq!(
        report.lines(),
        [
            "1 track lock was left out: FCPXML has no locked tracks",
            "1 marker colour was left out: FCPXML markers have no colour"
        ]
    );
}

#[test]
fn a_final_cut_timeline_becomes_tracks() -> Result<(), InterchangeError> {
    let text = include_str!("../../../fixtures/interchange/final_cut.fcpxml");
    let (timeline, report) = read_fcpxml(text)?;
    let frames = |count: i64| at(count * 1001, 24_000);
    assert_eq!(timeline.name, "Interview cut");
    assert_eq!(timeline.frame_rate, at(24_000, 1001));
    assert_eq!(timeline.canvas, Some((1920, 1080)));
    // The primary storyline's gap marker, from the 01:00:00:00 start.
    assert_eq!(timeline.markers.len(), 1);
    assert_eq!(timeline.markers[0].time, frames(108));
    let names: Vec<(&str, TrackKind)> = timeline
        .tracks
        .iter()
        .map(|track| (track.name.as_str(), track.kind))
        .collect();
    assert_eq!(
        names,
        [
            ("V1", TrackKind::Video),
            ("V2", TrackKind::Video),
            ("V3", TrackKind::Video),
            ("A1", TrackKind::Audio),
            ("A2", TrackKind::Audio)
        ]
    );
    let clips = |track: &Track| -> Vec<Clip> {
        track
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Clip(clip) => Some(clip.clone()),
                _ => None,
            })
            .collect()
    };
    // V1: the interview, a gap, then the retimed clip (the synced clip and
    // the missing one became gaps at the end, which are dropped).
    let primary = &timeline.tracks[0];
    assert_eq!(primary.items.len(), 3);
    let interview = &clips(primary)[0];
    assert_eq!(interview.path, "/Volumes/Shoot Day/Interview.mov");
    assert_eq!(interview.source_start, frames(24));
    assert_eq!(interview.duration, frames(96));
    assert_eq!(interview.link, Some(1));
    assert_eq!(interview.markers.len(), 2);
    assert_eq!(interview.markers[0].time, frames(48));
    assert_eq!(interview.markers[0].comment, "use this");
    assert_eq!(interview.markers[1].label, "Chapter two");
    let fast = &clips(primary)[1];
    assert_eq!(fast.path, "/Volumes/Shoot Day/Wide.mov");
    assert_eq!(fast.speed, RationalTime::from_integer(2));
    assert_eq!(fast.source_start, frames(24));
    assert_eq!(primary.items[1], Item::Gap(frames(24)));
    // V2: the connected B-roll, one second in.
    assert_eq!(timeline.tracks[1].items[0], Item::Gap(frames(24)));
    // V3: the secondary storyline with its dissolve of 6 frames each side.
    let storyline = &timeline.tracks[2];
    assert_eq!(
        storyline.items[1],
        Item::Transition(Transition {
            before_cut: frames(6),
            after_cut: frames(6),
            kind: TransitionKind::Dissolve,
        })
    );
    // A1: the interview's own sound, linked to its picture.
    let heard = &clips(&timeline.tracks[3])[0];
    assert_eq!(
        (heard.path.as_str(), heard.link),
        (interview.path.as_str(), Some(1))
    );
    // A2: the music, then the retimed clip's connected sound.
    let audio = clips(&timeline.tracks[4]);
    assert_eq!(audio.len(), 2);
    assert_eq!(audio[0].path, "/Volumes/Shoot Day/Music.wav");
    assert_eq!(timeline.tracks[4].items[1], Item::Gap(frames(24)));
    assert_eq!(
        report.lines(),
        [
            "1 compound, multicam, synchronised or generated clip was left as a gap",
            "1 clip with no media file was left as a gap"
        ]
    );
    Ok(())
}

#[test]
fn times_parse_in_every_written_form() -> Result<(), InterchangeError> {
    assert_eq!(time("0s")?, RationalTime::ZERO);
    assert_eq!(time("3600s")?, RationalTime::from_integer(3600));
    assert_eq!(time("1001/30000s")?, at(1001, 30_000));
    assert_eq!(time("1.5s")?, at(3, 2));
    assert_eq!(time("-0.25s")?, at(-1, 4));
    assert!(time("12").is_err());
    assert!(time("a/bs").is_err());
    Ok(())
}

#[test]
fn what_is_not_fcpxml_is_refused() {
    assert!(read_fcpxml("not xml").is_err());
    assert!(read_fcpxml("<xmeml version=\"5\"/>").is_err());
    assert!(read_fcpxml("<fcpxml version=\"1.10\"><resources/></fcpxml>").is_err());
}

/// With `PRISM_FCPXML_DTD` naming an FCPXML 1.10 DTD, `xmllint` validates
/// what Prism writes against it. Skipped otherwise.
#[test]
fn written_files_validate_against_the_dtd() -> Result<(), Box<dyn std::error::Error>> {
    let Some(dtd) = std::env::var_os("PRISM_FCPXML_DTD") else {
        return Ok(());
    };
    let (text, _) = write_fcpxml(&sample());
    let file = std::env::temp_dir().join(format!("prism-fcpxml-{}.fcpxml", std::process::id()));
    std::fs::write(&file, text)?;
    let output = std::process::Command::new("xmllint")
        .arg("--noout")
        .arg("--dtdvalid")
        .arg(&dtd)
        .arg(&file)
        .output()?;
    std::fs::remove_file(&file)?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
