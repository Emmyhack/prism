//! SMPTE timecode (`docs/QUESTIONS.md`, "Drop-frame timecode"; #608): frame
//! counts as `HH:MM:SS:FF`, or at 29.97 and 59.94 fps as drop-frame
//! `HH:MM:SS;FF`, which skips frame numbers 00 and 01 (00 to 03 at 59.94) at
//! the start of every minute but each tenth, so the time it shows keeps up
//! with the clock. Only the numbering changes: no frame is dropped.

use super::RationalTime;

/// How a rate's frames are numbered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timecode {
    /// Frames a second.
    rate: RationalTime,
    /// Frame numbers in each timecode second: the rate rounded, 30 for 29.97.
    base: i64,
    /// Frame numbers skipped at the start of each minute but every tenth;
    /// zero for non-drop-frame.
    dropped: i64,
}

impl Default for Timecode {
    /// Non-drop-frame timecode at 30 fps, a new sequence's rate.
    fn default() -> Self {
        Self {
            rate: RationalTime::from_integer(30),
            base: 30,
            dropped: 0,
        }
    }
}

impl Timecode {
    /// Timecode at `rate` frames a second, drop-frame when `drop_frame` and
    /// the rate allows it (see [`Self::allows_drop_frame`]); `None` for a
    /// rate that is not positive.
    #[must_use]
    pub fn new(rate: RationalTime, drop_frame: bool) -> Option<Self> {
        if !rate.is_positive() {
            return None;
        }
        let timescale = i64::from(rate.timescale());
        // Rounded to the nearest whole rate: 30 for 29.97, 24 for 23.976.
        let base = ((rate.value() * 2 + timescale) / (timescale * 2)).max(1);
        let dropped = if drop_frame {
            Self::dropped_for(rate)
        } else {
            0
        };
        Some(Self {
            rate,
            base,
            dropped,
        })
    }

    /// Frame numbers drop-frame skips each minute at `rate`: 2 at 29.97, 4
    /// at 59.94, and zero (no drop-frame) at every other rate.
    fn dropped_for(rate: RationalTime) -> i64 {
        if rate == RationalTime::NTSC_FRAME_RATE {
            2
        } else if rate.value() == 60_000 && rate.timescale() == 1_001 {
            4
        } else {
            0
        }
    }

    /// Whether `rate` has a drop-frame numbering: 29.97 and 59.94.
    #[must_use]
    pub fn allows_drop_frame(rate: RationalTime) -> bool {
        Self::dropped_for(rate) > 0
    }

    /// Whether this numbering is drop-frame.
    #[must_use]
    pub const fn is_drop_frame(&self) -> bool {
        self.dropped > 0
    }

    /// Frames a second.
    #[must_use]
    pub const fn rate(&self) -> RationalTime {
        self.rate
    }

    /// The frame `time` falls in, counted from 0 (floored).
    #[must_use]
    pub fn frame_at(&self, time: RationalTime) -> i64 {
        // frame = time × rate = (v / t) × (r / s), floored.
        let numerator = i128::from(time.value()) * i128::from(self.rate.value());
        let denominator = i128::from(time.timescale()) * i128::from(self.rate.timescale());
        let frame = numerator.div_euclid(denominator);
        i64::try_from(frame).unwrap_or(if frame < 0 { i64::MIN } else { i64::MAX })
    }

    /// Frame numbers in each timecode second.
    #[must_use]
    pub const fn base(&self) -> i64 {
        self.base
    }

    /// Frames in ten minutes and in each minute but the tenth's first.
    const fn spans(&self) -> (i64, i64) {
        let minute = self.base * 60 - self.dropped;
        (minute * 10 + self.dropped, minute)
    }

    /// The timecode of frame `frame` (counted from 0); a frame before zero
    /// is shown with a leading `-`. Hours run past 23.
    #[must_use]
    pub fn format(&self, frame: i64) -> String {
        let sign = if frame < 0 { "-" } else { "" };
        let mut number = frame.saturating_abs();
        if self.dropped > 0 {
            let (ten_minutes, minute) = self.spans();
            let tens = number / ten_minutes;
            let within = number % ten_minutes;
            number += 9 * self.dropped * tens;
            if within >= self.dropped {
                number += self.dropped * ((within - self.dropped) / minute);
            }
        }
        let base = self.base;
        let separator = if self.dropped > 0 { ';' } else { ':' };
        format!(
            "{sign}{:02}:{:02}:{:02}{separator}{:02}",
            number / (base * 3600),
            number / (base * 60) % 60,
            number / base % 60,
            number % base
        )
    }

    /// The frame `text` names: `HH:MM:SS:FF`, or fewer fields from the
    /// right (`SS:FF`, `MM:SS:FF`), split by `:`, `;`, `.` or `,`, with an
    /// optional leading `-`. The fields are read in this numbering whatever
    /// the separators; `None` for anything else, a field out of range, or
    /// a frame number drop-frame skips.
    #[must_use]
    pub fn parse(&self, text: &str) -> Option<i64> {
        let text = text.trim();
        let (negative, text) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let fields: Vec<i64> = text
            .split([':', ';', '.', ','])
            .map(|field| {
                (!field.is_empty() && field.bytes().all(|byte| byte.is_ascii_digit()))
                    .then(|| field.parse().ok())
                    .flatten()
            })
            .collect::<Option<_>>()?;
        if !(1..=4).contains(&fields.len()) {
            return None;
        }
        let mut padded = [0_i64; 4];
        padded[4 - fields.len()..].copy_from_slice(&fields);
        let [hours, minutes, seconds, frames] = padded;
        let leading = fields.len() == 1;
        if !leading && (frames >= self.base || seconds > 59 || (fields.len() > 2 && minutes > 59)) {
            return None;
        }
        let total_minutes = hours.checked_mul(60)?.checked_add(minutes)?;
        if self.dropped > 0 && seconds == 0 && frames < self.dropped && total_minutes % 10 != 0 {
            return None;
        }
        let number = total_minutes
            .checked_mul(60)?
            .checked_add(seconds)?
            .checked_mul(self.base)?
            .checked_add(frames)?;
        let frame = number - self.dropped * (total_minutes - total_minutes / 10);
        Some(if negative { -frame } else { frame })
    }
}

#[cfg(test)]
mod tests {
    use super::{RationalTime, Timecode};

    fn ntsc(drop: bool) -> Timecode {
        Timecode::new(RationalTime::NTSC_FRAME_RATE, drop).unwrap_or_default()
    }

    fn rate(value: i64, timescale: u32) -> RationalTime {
        RationalTime::new(value, timescale).unwrap_or(RationalTime::ZERO)
    }

    #[test]
    fn drop_frame_skips_two_numbers_each_minute_but_every_tenth() {
        let drop = ntsc(true);
        assert!(drop.is_drop_frame());
        for (frame, text) in [
            (0, "00:00:00;00"),
            (1799, "00:00:59;29"),
            (1800, "00:01:00;02"),
            (3597, "00:01:59;29"),
            (3598, "00:02:00;02"),
            (17_981, "00:09:59;29"),
            (17_982, "00:10:00;00"),
            (107_892, "01:00:00;00"),
            (2_589_407, "23:59:59;29"),
            (-1, "-00:00:00;01"),
        ] {
            assert_eq!(drop.format(frame), text, "frame {frame}");
            assert_eq!(drop.parse(text), Some(frame), "{text}");
        }
        // Skipped numbers do not exist; tenth minutes keep theirs.
        assert_eq!(drop.parse("00:01:00;00"), None);
        assert_eq!(drop.parse("00:01:00;01"), None);
        assert_eq!(drop.parse("00:10:00;01"), Some(17_983));
        // Separators do not change the reading; non-drop is plain counting.
        assert_eq!(drop.parse("00:01:00:02"), Some(1800));
        let plain = ntsc(false);
        assert_eq!(plain.format(1800), "00:01:00:00");
        assert_eq!(plain.parse("00:01:00;00"), Some(1800));
        assert_eq!(plain.format(107_892), "00:59:56:12", "drifts 3.6 s an hour");
    }

    #[test]
    fn every_frame_of_a_day_round_trips() {
        // Every frame at 29.97 drop-frame; a prime stride through the
        // others, so each minute and second boundary is still crossed.
        for (timecode, stride) in [
            (ntsc(true), 1),
            (ntsc(false), 7),
            (
                Timecode::new(rate(60_000, 1_001), true).unwrap_or(ntsc(true)),
                7,
            ),
        ] {
            let day = timecode.parse("24:00:00:00").unwrap_or(0);
            assert!(day > 2_500_000);
            let mut last = String::new();
            for frame in (0..day).step_by(stride) {
                let text = timecode.format(frame);
                assert_eq!(timecode.parse(&text), Some(frame), "{text}");
                assert!(text > last, "{text} follows {last}");
                last = text;
            }
        }
    }

    #[test]
    fn fifty_nine_point_nine_four_drops_four_and_other_rates_none() {
        let fast = Timecode::new(rate(60_000, 1_001), true);
        assert_eq!(fast.map(|t| t.format(3600)).as_deref(), Some("00:01:00;04"));
        assert_eq!(
            fast.map(|t| t.format(35_964)).as_deref(),
            Some("00:10:00;00")
        );
        for (value, timescale, base) in [(25, 1, 25), (24_000, 1_001, 24), (24, 1, 24), (50, 1, 50)]
        {
            let timecode = Timecode::new(rate(value, timescale), true);
            assert_eq!(timecode.map(|t| t.is_drop_frame()), Some(false));
            assert_eq!(timecode.map(|t| t.base()), Some(base));
            assert!(!Timecode::allows_drop_frame(rate(value, timescale)));
        }
        assert!(Timecode::allows_drop_frame(RationalTime::NTSC_FRAME_RATE));
        assert_eq!(Timecode::new(RationalTime::ZERO, false), None);
        let pal = Timecode::new(rate(25, 1), false);
        assert_eq!(
            pal.map(|t| t.format(90_000)).as_deref(),
            Some("01:00:00:00")
        );
    }

    #[test]
    fn times_fall_in_their_frames() {
        let drop = ntsc(true);
        // 1 s at 29.97 is 29.97 frames: in frame 29. 1.001 s is frame 30.
        assert_eq!(drop.frame_at(RationalTime::from_integer(1)), 29);
        assert_eq!(drop.frame_at(rate(1001, 1000)), 30);
        assert_eq!(drop.frame_at(RationalTime::from_integer(3600)), 107_892);
        assert_eq!(
            drop.format(drop.frame_at(RationalTime::from_integer(3600))),
            "01:00:00;00"
        );
        assert_eq!(drop.frame_at(rate(-1, 100)), -1);
        assert_eq!(Timecode::default().frame_at(rate(1, 2)), 15);
    }

    #[test]
    fn short_and_malformed_input() {
        let pal = Timecode::new(rate(25, 1), false).unwrap_or(ntsc(false));
        assert_eq!(pal.parse("12"), Some(12), "a bare number is frames");
        assert_eq!(pal.parse("1:00"), Some(25));
        assert_eq!(pal.parse("1:00:00"), Some(1500));
        assert_eq!(pal.parse(" 01.00.00.00 "), Some(90_000));
        assert_eq!(pal.parse("-0:05"), Some(-5));
        for bad in [
            "",
            "1:25",
            "0:60:00",
            "1:2:3:4:5",
            "a:00",
            "1::0",
            "+1",
            "1:-2",
        ] {
            assert_eq!(pal.parse(bad), None, "{bad:?}");
        }
    }
}
