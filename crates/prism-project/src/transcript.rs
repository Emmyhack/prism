//! Text-based editing (`docs/QUESTIONS.md`, "Text-based editing"): a
//! sequence's captions read as a transcript of timed words, and the
//! captions that remain when time ranges are cut out of the sequence.
//!
//! Recognised captions carry each word's timing. Imported or typed captions
//! do not, so their words are spread across the caption by length and
//! marked as estimated.

use super::{Caption, CaptionWord};
use prism_timeline::RationalTime;

/// One word of the transcript, in sequence time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TranscriptWord {
    /// Which caption (index into the captions given) it belongs to.
    pub caption: usize,
    /// When it starts.
    pub start: RationalTime,
    /// When it ends, after `start`.
    pub end: RationalTime,
    /// The word with its punctuation.
    pub text: String,
    /// True when the timing was spread by length, not recognised.
    pub estimated: bool,
}

/// Hesitations that text-based editing offers to remove.
const FILLERS: [&str; 10] = [
    "um", "umm", "uh", "uhh", "uhm", "erm", "er", "ah", "hmm", "mm",
];

/// Whether `word` is a hesitation such as "um" or "uh", ignoring case and
/// punctuation.
#[must_use]
pub fn is_filler(word: &str) -> bool {
    let bare: String = word
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    FILLERS.contains(&bare.as_str())
}

/// The words of `caption` (index `index`) in sequence time.
fn caption_words(index: usize, caption: &Caption) -> Vec<TranscriptWord> {
    if !caption.words.is_empty() {
        return caption
            .words
            .iter()
            .filter_map(|word| {
                let start = caption.start.checked_add(word.offset).ok()?;
                let end = start.checked_add(word.duration).ok()?;
                Some(TranscriptWord {
                    caption: index,
                    start,
                    end,
                    text: word.text.clone(),
                    estimated: false,
                })
            })
            .collect();
    }
    let words: Vec<&str> = caption.text.split_whitespace().collect();
    let weight = |word: &str| i64::try_from(word.chars().count()).unwrap_or(1).max(1) + 1;
    let total: i64 = words.iter().map(|word| weight(word)).sum();
    let at = |count: i64| {
        caption
            .duration
            .checked_mul_ratio(
                RationalTime::from_integer(count),
                RationalTime::from_integer(total.max(1)),
            )
            .and_then(|offset| caption.start.checked_add(offset))
            .ok()
    };
    let mut count = 0;
    words
        .into_iter()
        .filter_map(|word| {
            let start = at(count)?;
            count += weight(word);
            let end = at(count)?;
            Some(TranscriptWord {
                caption: index,
                start,
                end,
                text: word.to_owned(),
                estimated: true,
            })
        })
        .collect()
}

/// Every word of `captions` (in time order), in sequence time.
#[must_use]
pub fn transcript_words(captions: &[Caption]) -> Vec<TranscriptWord> {
    captions
        .iter()
        .enumerate()
        .flat_map(|(index, caption)| caption_words(index, caption))
        .collect()
}

/// Silences between words longer than `longest`, as ranges to cut that
/// leave `keep` of quiet after the word before and before the word after.
#[must_use]
pub fn pauses(
    words: &[TranscriptWord],
    longest: RationalTime,
    keep: RationalTime,
) -> Vec<(RationalTime, RationalTime)> {
    words
        .windows(2)
        .filter_map(|pair| {
            let gap = pair[1].start.checked_sub(pair[0].end).ok()?;
            if gap <= longest {
                return None;
            }
            let start = pair[0].end.checked_add(keep).ok()?;
            let end = pair[1].start.checked_sub(keep).ok()?;
            (start < end).then_some((start, end))
        })
        .collect()
}

/// The fillers among `words`, as ranges to cut; touching ones merge.
#[must_use]
pub fn filler_ranges(words: &[TranscriptWord]) -> Vec<(RationalTime, RationalTime)> {
    merge(
        words
            .iter()
            .filter(|word| is_filler(&word.text))
            .map(|word| (word.start, word.end))
            .collect(),
    )
}

/// Sorts `ranges`, drops empty ones and merges those that touch or overlap.
#[must_use]
pub fn merge(mut ranges: Vec<(RationalTime, RationalTime)>) -> Vec<(RationalTime, RationalTime)> {
    ranges.retain(|(start, end)| start < end);
    ranges.sort();
    let mut merged: Vec<(RationalTime, RationalTime)> = Vec::new();
    for (start, end) in ranges {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// Where `time` lands once `ranges` (merged) are cut and the gaps closed.
fn closed(time: RationalTime, ranges: &[(RationalTime, RationalTime)]) -> Option<RationalTime> {
    let mut shift = RationalTime::ZERO;
    for (start, end) in ranges {
        if time <= *start {
            break;
        }
        let cut = (*end).min(time).checked_sub(*start).ok()?;
        shift = shift.checked_add(cut).ok()?;
    }
    time.checked_sub(shift).ok()
}

/// Whether a word's middle falls in one of `ranges`.
fn removed(word: &TranscriptWord, ranges: &[(RationalTime, RationalTime)]) -> bool {
    let twice = |time: RationalTime| time.checked_mul_i64(2).ok();
    let Some(middle) = word.start.checked_add(word.end).ok() else {
        return false;
    };
    ranges.iter().any(|(start, end)| {
        twice(*start).is_some_and(|start| start <= middle)
            && twice(*end).is_some_and(|end| middle < end)
    })
}

/// The captions left when `ranges` are cut from the sequence: words in a
/// range go, a caption with none left goes, and with `ripple` everything
/// after a range moves back by its length, as Extract moves the clips.
/// Without `ripple` (Lift) the rest keeps its time.
#[must_use]
pub fn cut_captions(
    captions: &[Caption],
    ranges: &[(RationalTime, RationalTime)],
    ripple: bool,
) -> Vec<Caption> {
    let ranges = merge(ranges.to_vec());
    let place = |time: RationalTime| {
        if ripple {
            closed(time, &ranges)
        } else {
            Some(time)
        }
    };
    captions
        .iter()
        .enumerate()
        .filter_map(|(index, caption)| {
            let words = caption_words(index, caption);
            let kept: Vec<&TranscriptWord> = words
                .iter()
                .filter(|word| !removed(word, &ranges))
                .collect();
            if kept.len() == words.len() {
                let start = place(caption.start)?;
                let end = place(caption.end().ok()?)?;
                let mut moved = caption.clone();
                moved.start = start;
                moved.duration = end.checked_sub(start).ok()?;
                if moved.duration != caption.duration {
                    // A cut inside the caption but between its words.
                    moved.words = retime(&kept, start, &place)?;
                    if caption.words.is_empty() {
                        moved.words.clear();
                    }
                }
                return moved.duration.is_positive().then_some(moved);
            }
            let (first, last) = (kept.first()?, kept.last()?);
            let start = place(first.start)?;
            let end = place(last.end)?;
            let text = kept
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let words = if caption.words.is_empty() {
                Vec::new()
            } else {
                retime(&kept, start, &place)?
            };
            let caption = Caption {
                id: caption.id,
                start,
                duration: end.checked_sub(start).ok()?,
                text,
                words,
                style: caption.style,
                speaker: None,
            };
            caption.is_valid().then_some(caption)
        })
        .collect()
}

/// How long a regrouped caption stays after its last word, when the next
/// one does not start sooner.
fn group_hold() -> RationalTime {
    RationalTime::new(1, 2).unwrap_or(RationalTime::ZERO)
}

/// Captions of at most `per_caption` words each (one for single-word
/// captions), in the words' own time. A group runs on into the next caption
/// unless a pause of half a second or more or the end of a sentence comes
/// between them, so regrouping can go from one word back to two. Each
/// caption stays up after its last word until the next starts, at most half
/// a second. The first group from a caption keeps that caption's id;
/// recognised timing is kept, and a group with any estimated word is
/// estimated. `new_id` names the other groups.
#[must_use]
pub fn regroup_captions(
    captions: &[Caption],
    per_caption: usize,
    new_id: &mut dyn FnMut() -> prism_core::CaptionId,
) -> Vec<Caption> {
    let per_caption = per_caption.max(1);
    let mut groups: Vec<(usize, Vec<TranscriptWord>)> = Vec::new();
    for word in transcript_words(captions) {
        let joins = groups.last().is_some_and(|(_, group)| {
            group.len() < per_caption
                && group.last().is_some_and(|previous| {
                    previous.caption == word.caption
                        || (!ends_sentence(&previous.text)
                            && word
                                .start
                                .checked_sub(previous.end)
                                .is_ok_and(|gap| gap < group_hold()))
                })
        });
        match groups.last_mut() {
            Some((_, group)) if joins => group.push(word),
            _ => groups.push((word.caption, vec![word])),
        }
    }
    let mut regrouped = Vec::with_capacity(groups.len());
    // Captions whose id a group has taken, and captions with words in a
    // group; a caption with neither (no readable words) stays as it was.
    let mut kept: Vec<bool> = vec![false; captions.len()];
    let mut covered: Vec<bool> = vec![false; captions.len()];
    for (position, (index, words)) in groups.iter().enumerate() {
        let (Some(first), Some(last), Some(caption)) =
            (words.first(), words.last(), captions.get(*index))
        else {
            continue;
        };
        let next = groups
            .get(position + 1)
            .and_then(|(_, words)| words.first())
            .map(|word| word.start);
        let held = last.end.checked_add(group_hold()).unwrap_or(last.end);
        let end = next.map_or(held, |next| held.min(next)).max(last.end);
        let Ok(duration) = end.checked_sub(first.start) else {
            continue;
        };
        let timed = if words.iter().any(|word| word.estimated) {
            Vec::new()
        } else {
            let refs: Vec<&TranscriptWord> = words.iter().collect();
            retime(&refs, first.start, &Some).unwrap_or_default()
        };
        let id = if kept[*index] {
            new_id()
        } else {
            kept[*index] = true;
            caption.id
        };
        let grouped = Caption {
            id,
            start: first.start,
            duration,
            text: words
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            words: timed,
            style: caption.style,
            speaker: None,
        };
        if grouped.is_valid() {
            for word in words {
                if let Some(slot) = covered.get_mut(word.caption) {
                    *slot = true;
                }
            }
            regrouped.push(grouped);
        }
    }
    for (caption, covered) in captions.iter().zip(&covered) {
        if !covered {
            regrouped.push(caption.clone());
        }
    }
    regrouped.sort_by_key(|caption| caption.start);
    regrouped
}

/// Whether a word closes a sentence.
fn ends_sentence(word: &str) -> bool {
    word.trim_end_matches(['"', '\'', ')', '”', '’'])
        .ends_with(['.', '!', '?', '…'])
}

/// `words` as caption words from `start`, each placed by `place`.
fn retime(
    words: &[&TranscriptWord],
    start: RationalTime,
    place: &dyn Fn(RationalTime) -> Option<RationalTime>,
) -> Option<Vec<CaptionWord>> {
    words
        .iter()
        .map(|word| {
            let from = place(word.start)?;
            let to = place(word.end)?;
            Some(CaptionWord {
                offset: from.checked_sub(start).ok()?,
                duration: to.checked_sub(from).ok()?,
                text: word.text.clone(),
            })
        })
        .filter(|word| word.as_ref().is_none_or(|word| word.duration.is_positive()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_core::CaptionId;

    fn ms(value: i64) -> RationalTime {
        RationalTime::new(value, 1000).unwrap_or(RationalTime::ZERO)
    }

    /// "So um we start" over 0-2 s, each word timed; then "Next part" at 4 s.
    fn captions() -> Vec<Caption> {
        let word = |offset, duration, text: &str| CaptionWord {
            offset: ms(offset),
            duration: ms(duration),
            text: text.to_owned(),
        };
        vec![
            Caption {
                id: CaptionId::new(),
                start: ms(0),
                duration: ms(2000),
                text: "So um we start".to_owned(),
                words: vec![
                    word(0, 300, "So"),
                    word(400, 300, "um"),
                    word(800, 400, "we"),
                    word(1300, 600, "start"),
                ],
                style: None,
                speaker: None,
            },
            Caption {
                id: CaptionId::new(),
                start: ms(4000),
                duration: ms(1000),
                text: "Next part".to_owned(),
                words: Vec::new(),
                style: None,
                speaker: None,
            },
        ]
    }

    #[test]
    fn words_come_timed_or_spread_by_length() {
        let words = transcript_words(&captions());
        assert_eq!(words.len(), 6);
        assert_eq!((words[1].start, words[1].end), (ms(400), ms(700)));
        assert!(!words[1].estimated && words[4].estimated);
        // "Next" (4 + 1) and "part" (4 + 1) share the second caption evenly.
        assert_eq!((words[4].start, words[4].end), (ms(4000), ms(4500)));
        assert!(is_filler("Um,") && is_filler("uh") && !is_filler("umbrella"));
        assert_eq!(filler_ranges(&words), vec![(ms(400), ms(700))]);
        assert_eq!(
            pauses(&words, ms(1000), ms(150)),
            vec![(ms(2050), ms(3850))]
        );
    }

    #[test]
    fn cutting_drops_words_and_closes_the_gap() {
        let captions = captions();
        // Extract "um" (400-700 ms): later words and captions move 300 ms back.
        let cut = cut_captions(&captions, &[(ms(400), ms(700))], true);
        assert_eq!(cut[0].text, "So we start");
        assert_eq!(cut[0].id, captions[0].id);
        assert_eq!(cut[0].duration, ms(1600));
        assert_eq!(cut[0].words[1].offset, ms(500));
        assert_eq!(cut[1].start, ms(3700));
        assert!(cut[1].words.is_empty(), "estimated words stay estimated");
        // Lift keeps times.
        let lifted = cut_captions(&captions, &[(ms(400), ms(700))], false);
        assert_eq!(lifted[1].start, ms(4000));
        assert_eq!(lifted[0].words[1].offset, ms(800));
        // A pause cut between captions moves only the later one.
        let paused = cut_captions(&captions, &[(ms(2050), ms(3850))], true);
        assert_eq!(paused[0], captions[0]);
        assert_eq!(paused[1].start, ms(2200));
        // Cutting every word removes the caption.
        let gone = cut_captions(&captions, &[(ms(4000), ms(5000))], true);
        assert_eq!(gone.len(), 1);
        assert!(gone.iter().all(Caption::is_valid));
    }

    #[test]
    fn regrouping_makes_single_word_captions_that_hold_until_the_next() {
        let captions = captions();
        let mut fresh = CaptionId::new;
        let single = regroup_captions(&captions, 1, &mut fresh);
        let texts: Vec<&str> = single.iter().map(|caption| caption.text.as_str()).collect();
        assert_eq!(texts, ["So", "um", "we", "start", "Next", "part"]);
        assert_eq!(single[0].id, captions[0].id);
        assert_eq!(single[4].id, captions[1].id);
        assert_ne!(single[1].id, captions[0].id);
        // "So" (0-300 ms) holds until "um" starts at 400 ms.
        assert_eq!((single[0].start, single[0].duration), (ms(0), ms(400)));
        // "start" ends at 1.9 s and holds half a second.
        assert_eq!((single[3].start, single[3].duration), (ms(1300), ms(1100)));
        assert_eq!(single[3].words[0].offset, ms(0));
        // Estimated words stay estimated; "Next" holds until "part".
        assert!(single[4].words.is_empty());
        assert_eq!(single[4].duration, ms(500));
        assert!(single.iter().all(Caption::is_valid));
        assert!(
            single
                .windows(2)
                .all(|pair| pair[0].end().is_ok_and(|end| end <= pair[1].start))
        );
        let pairs = regroup_captions(&captions, 2, &mut fresh);
        let texts: Vec<&str> = pairs.iter().map(|caption| caption.text.as_str()).collect();
        assert_eq!(texts, ["So um", "we start", "Next part"]);
        assert_eq!(pairs[1].words.len(), 2);
        // Single words regroup back into pairs across their captions.
        let rejoined = regroup_captions(&single, 2, &mut fresh);
        let texts: Vec<&str> = rejoined
            .iter()
            .map(|caption| caption.text.as_str())
            .collect();
        assert_eq!(texts, ["So um", "we start", "Next part"]);
        assert_eq!(rejoined[0].id, captions[0].id);
        // A sentence end keeps the next caption apart.
        let mut stop = captions.clone();
        stop[1].start = ms(2000);
        stop[0].text = "So um we start.".to_owned();
        stop[0].words[3].text = "start.".to_owned();
        let threes = regroup_captions(&stop, 3, &mut fresh);
        let texts: Vec<&str> = threes.iter().map(|caption| caption.text.as_str()).collect();
        assert_eq!(texts, ["So um we", "start.", "Next part"]);
        // Regrouping by a caption's own size keeps its words and timing.
        let whole = regroup_captions(&captions, 10, &mut fresh);
        assert_eq!(whole[0].words, captions[0].words);
        assert_eq!(whole[0].start, captions[0].start);
    }
}
