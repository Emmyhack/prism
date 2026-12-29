//! `SubRip` (`.srt`) and `WebVTT` (`.vtt`) captions: reading into
//! [`Caption`]s and writing them back.
//!
//! Reading accepts Windows line endings, a byte-order mark, `.` or `,` before
//! the milliseconds and position hints after the timing line. Times are exact
//! milliseconds. A malformed cue, an end not after its start, empty text or
//! overlapping cues are refused with the cue and line named. Writing numbers
//! cues from 1 and rounds times to the nearest millisecond.

use super::Caption;
use prism_core::CaptionId;
use prism_timeline::RationalTime;
use std::fmt;
use std::fmt::Write as _;

/// Why an SRT file could not be read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SrtError {
    /// 1-based line where the problem was found.
    pub line: usize,
    /// What is wrong.
    pub reason: String,
}

impl fmt::Display for SrtError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for SrtError {}

fn error(line: usize, reason: impl Into<String>) -> SrtError {
    SrtError {
        line,
        reason: reason.into(),
    }
}

/// Parses `HH:MM:SS,mmm` (or `.mmm`) into exact milliseconds.
fn parse_time(text: &str) -> Option<RationalTime> {
    let (clock, millis) = text.trim().split_once([',', '.'])?;
    let mut parts = clock.split(':');
    let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || millis.is_empty() || millis.len() > 3 {
        return None;
    }
    let number = |part: &str| -> Option<i64> {
        (!part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    let (hours, minutes, seconds) = (number(hours)?, number(minutes)?, number(seconds)?);
    if minutes >= 60 || seconds >= 60 {
        return None;
    }
    // "5" after the comma is 500 ms, "05" is 50 ms.
    let millis = number(&format!("{millis:0<3}"))?;
    let total = hours
        .checked_mul(60)?
        .checked_add(minutes)?
        .checked_mul(60)?
        .checked_add(seconds)?
        .checked_mul(1_000)?
        .checked_add(millis)?;
    RationalTime::new(total, 1_000).ok()
}

/// Reads an SRT file's text into captions in time order, with new IDs.
///
/// # Errors
///
/// Returns [`SrtError`] naming the line of the first malformed cue, or of a
/// cue that overlaps the one before it.
pub fn read_srt(text: &str) -> Result<Vec<Caption>, SrtError> {
    read_cues(text, false)
}

/// Reads a `WebVTT` transcript into plain-text captions with exact cue times.
///
/// # Errors
///
/// Returns a line-numbered error for malformed or overlapping cues or an
/// invalid header.
pub fn read_webvtt(text: &str) -> Result<Vec<Caption>, SrtError> {
    read_cues(text, true)
}

fn cue_time(text: &str, webvtt: bool) -> Option<RationalTime> {
    let text = text.trim();
    if webvtt && text.split(':').count() == 2 {
        parse_time(&format!("00:{text}"))
    } else {
        parse_time(text)
    }
}

/// A cue's plain text and the first voice (`<v Name>`) it names, which
/// becomes the caption's speaker (#720).
fn webvtt_text(mut text: &str) -> (String, Option<String>) {
    let mut plain = String::new();
    let mut voice = None;
    while let Some((before, tag)) = text.split_once('<') {
        plain.push_str(before);
        let Some((tag, after)) = tag.split_once('>') else {
            plain.push('<');
            text = tag;
            break;
        };
        if let Some(speaker) = tag.strip_prefix("v ") {
            let name = unescape(speaker.trim());
            if voice.is_none() && crate::speaker_is_valid(&name) {
                voice = Some(name);
            }
        }
        text = after;
    }
    plain.push_str(text);
    (unescape(&plain), voice)
}

fn unescape(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&lrm;", "\u{200e}")
        .replace("&rlm;", "\u{200f}")
        .replace("&amp;", "&")
}

fn read_cues(text: &str, webvtt: bool) -> Result<Vec<Caption>, SrtError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    let mut captions: Vec<(usize, Caption)> = Vec::new();
    let mut index = 0;
    if webvtt {
        if !lines.first().is_some_and(|line| {
            line.strip_prefix("WEBVTT")
                .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with([' ', '\t']))
        }) {
            return Err(error(1, "expected a WEBVTT header"));
        }
        index = lines
            .iter()
            .position(|line| line.trim().is_empty())
            .unwrap_or(lines.len());
    }
    while index < lines.len() {
        if lines[index].trim().is_empty() {
            index += 1;
            continue;
        }
        if webvtt
            && (matches!(lines[index].trim_end(), "NOTE" | "STYLE" | "REGION")
                || lines[index].starts_with("NOTE ")
                || lines[index].starts_with("NOTE\t"))
        {
            while index < lines.len() && !lines[index].trim().is_empty() {
                index += 1;
            }
            continue;
        }
        let start_line = index + 1;
        // An optional cue number, then the timing line.
        if !lines[index].contains("-->") {
            index += 1;
        }
        let timing = lines
            .get(index)
            .filter(|line| line.contains("-->"))
            .ok_or_else(|| {
                error(
                    start_line,
                    "expected a timing line like 00:00:01,000 --> 00:00:02,000",
                )
            })?;
        let timing_line = index + 1;
        let (from, rest) = timing
            .split_once("-->")
            .ok_or_else(|| error(timing_line, "expected -->"))?;
        let to = rest.split_whitespace().next().unwrap_or("");
        let start = cue_time(from, webvtt)
            .ok_or_else(|| error(timing_line, format!("bad start time {:?}", from.trim())))?;
        let end = cue_time(to, webvtt)
            .ok_or_else(|| error(timing_line, format!("bad end time {to:?}")))?;
        let duration = end
            .checked_sub(start)
            .ok()
            .filter(|duration| duration.is_positive())
            .ok_or_else(|| error(timing_line, "the end must be after the start"))?;
        index += 1;
        let mut text_lines = Vec::new();
        while index < lines.len() && !lines[index].trim().is_empty() {
            text_lines.push(lines[index].trim());
            index += 1;
        }
        let text = text_lines.join("\n");
        let (text, speaker) = if webvtt {
            webvtt_text(&text)
        } else {
            (text, None)
        };
        if text.trim().is_empty() {
            return Err(error(timing_line, "the cue has no text"));
        }
        captions.push((
            timing_line,
            Caption {
                id: CaptionId::new(),
                start,
                duration,
                text,
                words: Vec::new(),
                style: None,
                speaker,
            },
        ));
    }
    captions.sort_by_key(|(_, caption)| caption.start);
    for pair in captions.windows(2) {
        let (_, previous) = &pair[0];
        let (line, next) = &pair[1];
        if previous.end().is_ok_and(|end| next.start < end) {
            return Err(error(*line, "this cue overlaps the one before it"));
        }
    }
    Ok(captions.into_iter().map(|(_, caption)| caption).collect())
}

/// Exact time to `HH:MM:SS` plus `separator` and milliseconds, rounded to
/// the nearest millisecond.
fn format_time(time: RationalTime, separator: char) -> String {
    let millis = (time.as_seconds_f64() * 1_000.0).round().max(0.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let millis = millis as u64;
    format!(
        "{:02}:{:02}:{:02}{separator}{:03}",
        millis / 3_600_000,
        millis / 60_000 % 60,
        millis / 1_000 % 60,
        millis % 1_000
    )
}

/// Writes numbered cues in time order. A blank line ends a cue in both
/// formats, so blank lines inside a caption are left out.
fn write_cues(
    out: &mut String,
    captions: &[Caption],
    separator: char,
    text: impl Fn(&str) -> String,
    voices: bool,
) {
    let mut sorted: Vec<&Caption> = captions.iter().collect();
    sorted.sort_by_key(|caption| caption.start);
    for (number, caption) in sorted.iter().enumerate() {
        let end = caption.end().unwrap_or(caption.start);
        let mut lines: Vec<String> = caption
            .text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(&text)
            .collect();
        // WebVTT names who speaks with a voice tag (#720).
        if let (true, Some(speaker), Some(first)) =
            (voices, caption.speaker.as_deref(), lines.first_mut())
        {
            *first = format!("<v {}>{first}", text(speaker));
        }
        let _ = write!(
            out,
            "{}\n{} --> {}\n{}\n\n",
            number + 1,
            format_time(caption.start, separator),
            format_time(end, separator),
            lines.join("\n")
        );
    }
}

/// Writes captions as SRT text, numbered from 1 in time order.
#[must_use]
pub fn write_srt(captions: &[Caption]) -> String {
    let mut out = String::new();
    write_cues(&mut out, captions, ',', str::to_owned, false);
    out
}

/// Writes captions as `WebVTT` text: a `WEBVTT` header, then cues numbered
/// from 1 in time order with `.` before the milliseconds. `&`, `<` and `>`
/// in the text are escaped so they read back as written.
#[must_use]
pub fn write_webvtt(captions: &[Caption]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    write_cues(
        &mut out,
        captions,
        '.',
        |line| {
            line.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        },
        true,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: i64) -> RationalTime {
        RationalTime::new(value, 1_000).unwrap_or(RationalTime::ZERO)
    }

    #[test]
    fn reads_and_writes_srt_round_trip() -> Result<(), SrtError> {
        let text = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\nHello\r\nthere\r\n\r\n2\r\n00:00:03.25 --> 00:00:04,000 X1:10 Y1:20\r\nAgain\r\n";
        let captions = read_srt(text)?;
        assert_eq!(captions.len(), 2);
        assert_eq!(
            (captions[0].start, captions[0].duration),
            (ms(1_000), ms(1_500))
        );
        assert_eq!(captions[0].text, "Hello\nthere");
        assert_eq!(
            (captions[1].start, captions[1].duration),
            (ms(3_250), ms(750))
        );
        let written = write_srt(&captions);
        assert_eq!(
            written,
            "1\n00:00:01,000 --> 00:00:02,500\nHello\nthere\n\n2\n00:00:03,250 --> 00:00:04,000\nAgain\n\n"
        );
        let again = read_srt(&written)?;
        assert_eq!(
            again
                .iter()
                .map(|c| (c.start, c.duration, c.text.clone()))
                .collect::<Vec<_>>(),
            captions
                .iter()
                .map(|c| (c.start, c.duration, c.text.clone()))
                .collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    fn cue_numbers_are_optional_and_cues_are_sorted() -> Result<(), SrtError> {
        let text = "00:00:05,000 --> 00:00:06,000\nLater\n\n00:00:01,000 --> 00:00:02,000\nFirst\n";
        let captions = read_srt(text)?;
        assert_eq!(captions[0].text, "First");
        assert_eq!(captions[1].text, "Later");
        Ok(())
    }

    #[test]
    fn malformed_cues_name_their_line() {
        let cases = [
            ("1\nnot a timing line\nText\n", 1, "expected a timing line"),
            (
                "1\n00:00:01,000 --> 00:61:00,000\nText\n",
                2,
                "bad end time",
            ),
            (
                "1\n00:00:02,000 --> 00:00:01,000\nText\n",
                2,
                "after the start",
            ),
            ("1\n00:00:01,000 --> 00:00:02,000\n\n", 2, "no text"),
            (
                "1\n00:00:01,000 --> 00:00:03,000\nA\n\n2\n00:00:02,000 --> 00:00:04,000\nB\n",
                6,
                "overlaps",
            ),
        ];
        for (text, line, reason) in cases {
            let result = read_srt(text);
            assert!(result.is_err(), "{text:?} should be refused");
            if let Err(error) = result {
                assert_eq!(error.line, line, "{text:?}: {error}");
                assert!(error.reason.contains(reason), "{text:?}: {error}");
            }
        }
    }

    #[test]
    fn writing_rounds_to_milliseconds() {
        let caption = Caption {
            id: CaptionId::new(),
            start: RationalTime::new(1, 3).unwrap_or(RationalTime::ZERO),
            duration: RationalTime::from_integer(1),
            text: "Third".to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        };
        assert!(write_srt(&[caption]).starts_with("1\n00:00:00,333 --> 00:00:01,333\n"));
    }
}

#[cfg(test)]
mod webvtt_tests {
    use super::{Caption, read_webvtt, write_srt, write_webvtt};
    use prism_core::CaptionId;
    use prism_timeline::RationalTime;

    #[test]
    fn writes_webvtt_that_reads_back_exactly() -> Result<(), Box<dyn std::error::Error>> {
        let caption =
            |start: i64, length: i64, text: &str| -> Result<Caption, Box<dyn std::error::Error>> {
                Ok(Caption {
                    id: CaptionId::new(),
                    start: RationalTime::new(start, 1_000)?,
                    duration: RationalTime::new(length, 1_000)?,
                    text: text.to_owned(),
                    words: Vec::new(),
                    style: None,
                    speaker: None,
                })
            };
        let captions = vec![
            caption(3_723_250, 1_500, "Later")?,
            caption(1_000, 1_250, "Fish & <chips>\n\nA --> B")?,
        ];
        let written = write_webvtt(&captions);
        assert_eq!(
            written,
            "WEBVTT\n\n1\n00:00:01.000 --> 00:00:02.250\nFish &amp; &lt;chips&gt;\nA --&gt; B\n\n2\n01:02:03.250 --> 01:02:04.750\nLater\n\n"
        );
        let again = read_webvtt(&written)?;
        assert_eq!(again.len(), 2);
        assert_eq!(again[0].text, "Fish & <chips>\nA --> B");
        assert_eq!(
            (again[1].start, again[1].duration),
            (captions[0].start, captions[0].duration)
        );
        assert!(write_srt(&captions).contains("Fish & <chips>\nA --> B\n\n"));
        assert_eq!(write_webvtt(&[]), "WEBVTT\n\n");
        Ok(())
    }

    #[test]
    fn reads_a_timed_transcript_and_rejects_overlapping_cues()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = "\u{feff}WEBVTT Transcript\r\n\r\nNOTE ignored\r\n\r\nfirst\r\n00:01.250 --> 00:02.500 align:start\r\n<v Ada>Hello &amp; welcome\r\n<i>Everyone</i>\r\n";
        let captions = read_webvtt(source)?;
        assert_eq!(captions.len(), 1);
        assert_eq!(captions[0].start, RationalTime::new(5, 4)?);
        assert_eq!(captions[0].duration, RationalTime::new(5, 4)?);
        assert_eq!(captions[0].text, "Hello & welcome\nEveryone");
        assert_eq!(captions[0].speaker.as_deref(), Some("Ada"));
        // Written back, the speaker is a voice tag again.
        let written = write_webvtt(&captions);
        assert!(
            written.contains("<v Ada>Hello &amp; welcome\nEveryone"),
            "{written}"
        );
        assert_eq!(read_webvtt(&written)?[0].speaker.as_deref(), Some("Ada"));
        assert!(!write_srt(&captions).contains("Ada"), "SRT has no voices");

        let overlap = format!("{source}\r\n00:02.000 --> 00:03.000\r\nOverlap");
        assert!(read_webvtt(&overlap).is_err());
        assert!(read_webvtt("00:02.000 --> 00:03.000\nMissing header").is_err());
        Ok(())
    }
}
