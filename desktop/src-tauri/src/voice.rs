//! Finding where someone is speaking in 16 kHz mono audio, by how loud it is (no model). Real Talk uses it to cut
//! out the silences (while the other person talks), which also keeps Whisper from inventing text in them, to split
//! what is left into utterances at the pauses, and to end a piece of a long recording at a pause.

use std::ops::Range;

use crate::audio::WHISPER_RATE;

/// Loudness is measured in frames this long (30 ms).
const FRAME: usize = WHISPER_RATE as usize * 30 / 1000;
/// Anything quieter than this is never speech, however quiet the room.
const QUIETEST_SPEECH: f32 = 0.006;
/// The most the room's noise can raise the bar, so someone speaking without a break is still heard.
const LOUDEST_BAR: f32 = 0.025;
/// A pause this long ends an utterance.
const PAUSE: usize = 600 / 30;
/// Less sound than this is a cough, a key or a click, not an utterance.
const SHORTEST: usize = 300 / 30;
/// A longer stretch is split at its quietest moment, so each utterance's language is judged by itself.
const LONGEST: usize = 15_000 / 30;
/// Where in an over-long stretch the split may fall: its last five seconds.
const SPLIT_WINDOW: usize = 5_000 / 30;
/// Kept around an utterance when it is given to Whisper, so its first and last sounds aren't clipped.
const MARGIN: usize = WHISPER_RATE as usize / 5;
/// A quiet stretch this long is somewhere a long recording can be cut.
const CUT: usize = 300 / 30;

/// The loudness of each frame: the spread around its average, so a microphone with a constant offset reads right.
fn loudness(samples: &[f32]) -> Vec<f32> {
    samples
        .chunks(FRAME)
        .map(|f| {
            let mean = f.iter().sum::<f32>() / f.len() as f32;
            (f.iter().map(|s| (s - mean) * (s - mean)).sum::<f32>() / f.len() as f32).sqrt()
        })
        .collect()
}

/// How loud a frame must be to count as speech: three times the room's noise (its quietest tenth), within limits.
fn bar(frames: &[f32]) -> f32 {
    if frames.is_empty() {
        return QUIETEST_SPEECH;
    }
    let mut sorted = frames.to_vec();
    sorted.sort_by(f32::total_cmp);
    (sorted[sorted.len() / 10] * 3.0).clamp(QUIETEST_SPEECH, LOUDEST_BAR)
}

/// The utterances in `samples`, as sample ranges from the first loud frame to the last, in order.
pub fn utterances(samples: &[f32]) -> Vec<Range<usize>> {
    let frames = loudness(samples);
    let bar = bar(&frames);
    let mut spans: Vec<Range<usize>> = Vec::new();
    let mut open: Option<(usize, usize)> = None; // (first loud frame, last loud frame)
    for (i, &level) in frames.iter().enumerate() {
        if level < bar {
            continue;
        }
        open = match open {
            Some((from, last)) if i - last <= PAUSE => Some((from, i)),
            Some((from, last)) => {
                spans.push(from..last + 1);
                Some((i, i))
            }
            None => Some((i, i)),
        };
    }
    if let Some((from, last)) = open {
        spans.push(from..last + 1);
    }

    let mut out = Vec::new();
    for span in spans {
        let mut from = span.start;
        while span.end - from > LONGEST {
            let window = from + LONGEST - SPLIT_WINDOW..from + LONGEST;
            let cut = window.min_by(|&a, &b| frames[a].total_cmp(&frames[b])).unwrap_or(from + LONGEST);
            out.push(from..cut);
            from = cut;
        }
        out.push(from..span.end);
    }
    out.into_iter()
        .filter(|s| frames[s.clone()].iter().filter(|&&l| l >= bar).count() >= SHORTEST)
        .map(|s| s.start * FRAME..(s.end * FRAME).min(samples.len()))
        .collect()
}

/// An utterance with a little of what is around it, as Whisper hears it.
pub fn with_margin(utterance: &Range<usize>, len: usize) -> Range<usize> {
    utterance.start.saturating_sub(MARGIN)..(utterance.end + MARGIN).min(len)
}

/// The middle of the longest quiet stretch in `samples`, if one is long enough to cut there.
pub fn pause_in(samples: &[f32]) -> Option<usize> {
    let frames = loudness(samples);
    let bar = bar(&frames);
    let mut best: Option<Range<usize>> = None;
    let mut from = None;
    for i in 0..=frames.len() {
        let quiet = i < frames.len() && frames[i] < bar;
        match (quiet, from) {
            (true, None) => from = Some(i),
            (false, Some(f)) => {
                if i - f >= CUT && best.as_ref().is_none_or(|b| i - f > b.len()) {
                    best = Some(f..i);
                }
                from = None;
            }
            _ => {}
        }
    }
    best.map(|b| ((b.start + b.end) / 2 * FRAME).min(samples.len()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const RATE: usize = WHISPER_RATE as usize;

    /// `ms` of a tone at `amp`, standing in for a voice.
    pub(crate) fn tone(ms: usize, amp: f32) -> Vec<f32> {
        (0..RATE * ms / 1000).map(|i| (i as f32 * 220.0 * std::f32::consts::TAU / RATE as f32).sin() * amp).collect()
    }

    /// `ms` of the faint hiss of a quiet room.
    pub(crate) fn hush(ms: usize) -> Vec<f32> {
        (0..RATE * ms / 1000).map(|i| if i % 2 == 0 { 0.001 } else { -0.001 }).collect()
    }

    fn ms(r: &Range<usize>) -> (usize, usize) {
        (r.start * 1000 / RATE, r.end * 1000 / RATE)
    }

    fn near(r: &Range<usize>, from: usize, to: usize) -> bool {
        let (a, b) = ms(r);
        a.abs_diff(from) <= 40 && b.abs_diff(to) <= 40
    }

    #[test]
    fn silence_is_cut_out_and_speech_split_at_the_pauses() {
        // Hush, two seconds of speech, a long pause (the other person), one second, a short breath, one more.
        let audio = [hush(3_000), tone(2_000, 0.2), hush(4_000), tone(1_000, 0.1), hush(300), tone(900, 0.1), hush(2_000)].concat();
        let u = utterances(&audio);
        assert_eq!(u.len(), 2, "{:?}", u.iter().map(ms).collect::<Vec<_>>());
        assert!(near(&u[0], 3_000, 5_000), "{:?}", ms(&u[0]));
        assert!(near(&u[1], 9_000, 11_200), "a short breath doesn't split: {:?}", ms(&u[1]));
        assert!(utterances(&hush(10_000)).is_empty());
        assert!(utterances(&vec![0.0; RATE]).is_empty());
        assert!(utterances(&[]).is_empty());
    }

    #[test]
    fn clicks_are_not_utterances_and_a_noisy_room_still_works() {
        assert!(utterances(&[hush(1_000), tone(120, 0.5), hush(1_000)].concat()).is_empty());
        // A fan louder than the quietest speech: the bar rises above it.
        let fan = tone(2_000, 0.01);
        let audio = [fan.clone(), tone(1_000, 0.2), fan].concat();
        let u = utterances(&audio);
        assert_eq!(u.len(), 1);
        assert!(near(&u[0], 2_000, 3_000), "{:?}", ms(&u[0]));
        // A microphone with a constant offset is still quiet when nobody speaks.
        assert!(utterances(&vec![0.2; RATE]).is_empty());
    }

    #[test]
    fn speech_without_a_pause_is_split_at_its_quietest_moment() {
        let audio = [tone(12_000, 0.2), tone(300, 0.03), tone(20_000, 0.2)].concat();
        let u = utterances(&audio);
        assert!(u.len() >= 3, "{:?}", u.iter().map(ms).collect::<Vec<_>>());
        assert!(u.iter().all(|r| r.len() <= LONGEST * FRAME));
        assert!(ms(&u[0]).1.abs_diff(12_150) <= 200, "at the dip: {:?}", ms(&u[0]));
        assert_eq!(u[0].end, u[1].start);
    }

    #[test]
    fn a_margin_stays_inside_the_audio() {
        assert_eq!(with_margin(&(0..100), 200), 0..200);
        assert_eq!(with_margin(&(10_000..20_000), 30_000), 10_000 - MARGIN..20_000 + MARGIN);
    }

    #[test]
    fn a_recording_is_cut_in_a_pause() {
        let audio = [tone(800, 0.2), hush(600), tone(600, 0.2)].concat();
        let cut = pause_in(&audio).unwrap() * 1000 / RATE;
        assert!((900..=1_300).contains(&cut), "{cut}");
        assert_eq!(pause_in(&tone(2_000, 0.2)), None);
        assert!(pause_in(&hush(2_000)).is_some());
    }
}
