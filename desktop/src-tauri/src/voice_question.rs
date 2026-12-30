//! A question to the AI, spoken instead of typed (DESIGN.md, "What AI does"). The learner speaks, Whisper writes it
//! down on this computer, and the text is asked like a typed question.
//!
//! - **Any language.** Questions come in English, in the learner's own language, or in both at once ("这里的 wear off
//!   是什么意思？"), so this uses a multilingual model of its own, fetched the first time the microphone is used. Where
//!   the computer is fast enough, a better and much larger one comes by itself afterwards and takes over (`better`).
//! - **A hint.** Whisper is shown the sentence the question is about: without it, English words inside another
//!   language are misheard or left out.
//! - **Words for Look up** are spoken the same way (`Said::Words`), but they are always English, however strong the
//!   accent, and come out as a learner would type them: "wear off", not "Wear off.".
//! - **Nothing is kept.** The sound stays in memory, never on the disk, and is gone once it is written down. Real Talk,
//!   when it listens at the same time, doesn't hear it (`Private`).
//! - **Each question has a number and a recorder of its own.** Starting takes a moment, so a cancel can come before its
//!   start or after the next question's: it ends its own question, and never a later one. A new question ends an older
//!   one that was left behind (the page was loaded again).

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::Duration,
};

use anyhow::{anyhow, Result};

use crate::{
    audio::WHISPER_RATE,
    dictionary,
    models::{self, Model},
    recorder::{Output, Private, Recorder, Status},
    transcribe::Engine,
    voice,
};

/// No question is longer: the microphone goes off, and the page writes down what was said.
const LONGEST: Duration = Duration::from_secs(120);
/// No more is kept than this.
const MOST_SAMPLES: usize = WHISPER_RATE as usize * 150;
/// A language that is neither English nor the learner's own is believed only when it's this likely.
const ANOTHER_LANGUAGE: f32 = 0.8;
/// Up to so many words are a phrase rather than a line.
const A_FEW: usize = 5;
/// What Whisper is shown before words to look up. Two words alone say little: "wear off" was taken for "where off?".
/// A list of such phrases, without a sentence around them, helped most (45 phrases in seven computer voices,
/// 2026-12-29: 225 of 313 right instead of 194, and 129 of 135 in the English voices).
const PHRASES: [&str; 8] = ["fall apart", "let down", "reckless", "pull off", "fed up with", "I'm all ears", "burn out", "awesome"];

type Samples = Arc<Mutex<Vec<f32>>>;

/// Keeps the sound in memory, and out of any other recording.
struct Memory(Samples, Option<Private>);

impl Output for Memory {
    fn write(&mut self, samples: &[f32]) -> Result<()> {
        let mut kept = self.0.lock().unwrap();
        let room = MOST_SAMPLES.saturating_sub(kept.len());
        kept.extend_from_slice(&samples[..samples.len().min(room)]);
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<i64> {
        self.salvage()
    }

    fn discard(self: Box<Self>) {
        self.0.lock().unwrap().clear();
    }

    fn salvage(self: Box<Self>) -> Result<i64> {
        Ok(self.0.lock().unwrap().len() as i64 * 1000 / WHISPER_RATE as i64)
    }

    fn private(&self) -> bool {
        true
    }

    fn microphone_off(&mut self) {
        self.1 = None;
    }
}

/// What the learner says.
#[derive(Clone, Copy)]
pub enum Said<'a> {
    /// A question to the AI. `lang` is the learner's own language, `about` what the question is about.
    Question { lang: &'a str, about: &'a str },
    /// A word, a phrase or a line they heard or read, to look up.
    Words,
}

/// A question being spoken.
struct Speaking {
    id: u64,
    recorder: Arc<Recorder>,
    samples: Samples,
    /// The model is loaded meanwhile, so the text comes soon after the last word. None until the microphone is on.
    engine: Option<JoinHandle<Result<Engine>>>,
    models: PathBuf,
}

/// The questions that were cancelled: each by its own number (another one may still be being written down), or all up
/// to a number when the window was closed.
#[derive(Default)]
struct Cancelled {
    up_to: AtomicU64,
    ids: Mutex<HashSet<u64>>,
}

impl Cancelled {
    fn has(&self, id: u64) -> bool {
        self.up_to.load(Ordering::SeqCst) >= id || self.ids.lock().unwrap().contains(&id)
    }

    fn add(&self, id: u64) {
        self.ids.lock().unwrap().insert(id);
    }
}

#[derive(Default)]
pub struct VoiceQuestion {
    /// The last number given out.
    last: AtomicU64,
    cancelled: Arc<Cancelled>,
    speaking: Mutex<Option<Speaking>>,
}

fn over() -> anyhow::Error {
    anyhow!("The recording was cancelled.")
}

impl VoiceQuestion {
    /// The number for a new question, higher than any before.
    pub fn number(&self) -> u64 {
        self.last.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn is_over(&self, id: u64) -> bool {
        self.cancelled.has(id)
    }

    /// `models`: the folder with the speech models.
    pub fn start(&self, id: u64, models: PathBuf, on_status: impl Fn(Status) + Send + 'static) -> Result<()> {
        let (recorder, samples) = (Arc::new(Recorder::default()), Samples::default());
        {
            let mut speaking = self.speaking.lock().unwrap();
            if self.is_over(id) || speaking.as_ref().is_some_and(|s| s.id >= id) {
                return Err(over());
            }
            if let Some(old) = speaking.take() {
                self.cancelled.add(old.id);
                old.recorder.cancel();
            }
            *speaking = Some(Speaking { id, recorder: recorder.clone(), samples: samples.clone(), engine: None, models: models.clone() });
        }
        let (before, during) = (self.cancelled.clone(), self.cancelled.clone());
        let open = move || {
            // Cancelled meanwhile: the microphone doesn't turn on.
            if before.has(id) {
                return Err(over());
            }
            Ok(Box::new(Memory(samples, Some(Private::begin()))) as Box<dyn Output>)
        };
        let started = recorder.start_into(PathBuf::new(), open, Some(LONGEST), move |s| {
            if !during.has(id) {
                on_status(s);
            }
        });
        let mut speaking = self.speaking.lock().unwrap();
        if let Err(e) = started {
            speaking.take_if(|s| s.id == id);
            return Err(e);
        }
        let Some(mine) = speaking.as_mut().filter(|s| s.id == id) else {
            recorder.cancel();
            return Err(over());
        };
        mine.engine = Some(std::thread::spawn(move || load(&models)));
        Ok(())
    }

    /// Finishes, and returns what was said: empty when nothing was. Takes a second or so: run it off the main thread.
    pub fn stop(&self, id: u64, said: Said) -> Result<String> {
        let mine = self.speaking.lock().unwrap().take_if(|s| s.id == id && s.engine.is_some());
        let Some(Speaking { recorder, samples, engine: Some(engine), models, .. }) = mine else {
            return Err(anyhow!("Nothing is being recorded."));
        };
        recorder.stop()?;
        let samples = std::mem::take(&mut *samples.lock().unwrap());
        // Silence isn't given to Whisper, which would make something up.
        let Some(samples) = spoken(&samples) else { return Ok(String::new()) };
        let engine = engine.join().map_err(|_| anyhow!("The speech model couldn't be loaded."))??;
        let text = write_down(&engine, samples, said).or_else(|e| {
            if engine.model_id == models::QUESTIONS.id {
                return Err(e);
            }
            // Too little memory for the larger one, most likely. What was said isn't lost, and the smaller one goes on
            // until the app is opened again.
            drop(engine);
            BETTER_FAILED.store(true, Ordering::Relaxed);
            write_down(&load(&models).map_err(|_| e)?, samples, said)
        })?;
        // The window was closed meanwhile: it isn't asked.
        if self.is_over(id) { Err(over()) } else { Ok(text) }
    }

    /// Ends question `id`, started or not yet.
    pub fn cancel(&self, id: u64) {
        self.cancelled.add(id);
        if let Some(s) = self.speaking.lock().unwrap().take_if(|s| s.id == id) {
            s.recorder.cancel();
        }
    }

    /// Ends every question there is, also one that is about to start or being written down: the window was closed.
    pub fn cancel_all(&self) {
        self.cancelled.up_to.fetch_max(self.last.load(Ordering::SeqCst), Ordering::SeqCst);
        if let Some(s) = self.speaking.lock().unwrap().take_if(|s| self.is_over(s.id)) {
            s.recorder.cancel();
        }
    }
}

/// From the first thing said to the last.
fn spoken(samples: &[f32]) -> Option<&[f32]> {
    let said = voice::utterances(samples);
    let all = said.first()?.start..said.last()?.end;
    Some(&samples[voice::with_margin(&all, samples.len())])
}

fn write_down(engine: &Engine, samples: &[f32], said: Said) -> Result<String> {
    // Whisper takes nothing shorter than a second.
    let mut samples = samples.to_vec();
    samples.resize(samples.len().max(WHISPER_RATE as usize * 11 / 10), 0.0);
    let mut state = engine.state()?;
    let text = match said {
        Said::Words => {
            let text = as_typed(&engine.text(&mut state, &samples, "en", &(PHRASES.join(", ") + ","))?);
            // One of the hint's own: really said, or only the nearest that Whisper had at hand. Without it, it tells.
            if from_the_hint(&text) { as_typed(&engine.text(&mut state, &samples, "en", "")?) } else { text }
        }
        Said::Question { lang, about } => {
            let spoken_in = language(&engine.languages(&mut state, &samples)?, lang);
            let text = engine.text(&mut state, &samples, &spoken_in, &hint(&spoken_in, about))?;
            if repeats(&text, about) {
                // Noise, for which Whisper says its hint back, or the learner really reading the sentence out.
                engine.text(&mut state, &samples, &spoken_in, "")?
            } else {
                text
            }
        }
    };
    Ok(if text.chars().any(char::is_alphanumeric) { text } else { String::new() })
}

fn from_the_hint(text: &str) -> bool {
    let said = dictionary::tokens(text).join(" ");
    PHRASES.iter().any(|p| said.contains(&p.to_lowercase()))
}

/// Words to look up as they'd be typed. Whisper makes a sentence of everything: "Wear off.". A few words lose its full
/// stop and its capital, unless it is "I" or a name ("New York", "BBC"); a longer line stays as it is.
fn as_typed(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_matches(['"', '“', '”']);
    if text.split(' ').count() > A_FEW {
        return text.to_string();
    }
    let text = text.trim_end_matches(['.', ',', '…']);
    let (first, rest) = text.split_once(' ').unwrap_or((text, ""));
    let capital = |w: &str| w.chars().next().is_some_and(char::is_uppercase);
    let own = first == "I" || first.starts_with("I'") || first.chars().skip(1).any(char::is_uppercase) || rest.split(' ').any(|w| capital(w) && w != "I" && !w.starts_with("I'"));
    if own {
        return text.to_string();
    }
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |c| c.to_lowercase().chain(letters).collect())
}

/// The language to write down: English or the learner's own, unless it is clearly another one. A short question is
/// easily taken for a language close to the one it's in.
fn language(likely: &[(&'static str, f32)], own: &str) -> String {
    let own = own.split(['-', '_']).next().unwrap_or("en").to_ascii_lowercase();
    let of = |l: &str| likely.iter().find(|x| x.0 == l).map_or(0.0, |x| x.1);
    match likely.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        Some(&(l, p)) if p >= ANOTHER_LANGUAGE => l.to_string(),
        _ if of(&own) > of("en") => own,
        _ => "en".to_string(),
    }
}

/// What Whisper is shown before the question. For Chinese also a question in simplified characters, or it may write
/// traditional ones.
fn hint(lang: &str, about: &str) -> String {
    let about: String = about.chars().take(600).collect();
    if lang == "zh" { format!("这个词是什么意思？为什么这样说？{about}") } else { about }
}

/// Whether `text` is a stretch of `about`, four words or more.
fn repeats(text: &str, about: &str) -> bool {
    let (said, about) = (dictionary::tokens(text), dictionary::tokens(about));
    said.len() >= 4 && about.windows(said.len()).any(|w| w == said.as_slice())
}

/// The more accurate model, for computers that are fast enough for it: Macs with Apple's own chips, where it writes a
/// question down in two or three seconds. A processor alone (Windows, older Macs) takes four times as long or more.
pub fn better() -> Option<&'static Model> {
    cfg!(all(target_os = "macos", target_arch = "aarch64")).then_some(models::QUESTIONS_BETTER)
}

/// The better model loaded, but couldn't write.
static BETTER_FAILED: AtomicBool = AtomicBool::new(false);

/// The models that are on this computer, the best first.
fn here(dir: &Path) -> impl Iterator<Item = (&'static Model, PathBuf)> + '_ {
    better().filter(|_| !BETTER_FAILED.load(Ordering::Relaxed)).into_iter().chain([models::QUESTIONS]).filter_map(|m| Some((m, models::installed(dir, m)?)))
}

/// Whether there is a model to write with. The small one, always: it takes over when the better one can't.
pub fn ready(dir: &Path) -> bool {
    models::installed(dir, models::QUESTIONS).is_some()
}

/// The best model that loads.
fn load(dir: &Path) -> Result<Engine> {
    let mut problem = anyhow!("The speech model isn't on this computer yet.");
    for (m, path) in here(dir) {
        match Engine::load(&path, m.id) {
            Ok(engine) => return Ok(engine),
            Err(e) => problem = e,
        }
    }
    Err(problem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_or_the_learners_own_language_unless_clearly_another() {
        assert_eq!(language(&[("en", 0.5), ("cy", 0.3), ("zh", 0.1)], "zh"), "en");
        assert_eq!(language(&[("en", 0.2), ("nn", 0.44), ("zh", 0.3)], "zh-CN"), "zh");
        assert_eq!(language(&[("en", 0.05), ("gl", 0.6), ("es", 0.3)], "es"), "es");
        assert_eq!(language(&[("en", 0.02), ("de", 0.95), ("es", 0.01)], "es"), "de");
        assert_eq!(language(&[], "ja"), "en");
    }

    #[test]
    fn the_hint_said_back_is_noticed() {
        let about = "He was supposed to be here, but the effect will wear off after a while.";
        assert!(repeats("He was supposed to be here, but the effect will wear off after a while.", about));
        assert!(repeats("the effect will wear off", about));
        assert!(!repeats("wear off", about), "asking about the words themselves");
        assert!(!repeats("What does the effect will wear off mean?", about));
        assert!(!repeats("", about));
    }

    #[test]
    fn silence_is_nothing_said_and_the_ends_are_cut() {
        assert!(spoken(&vec![0.0; 32_000]).is_none());
        let mut s = vec![0.0f32; 48_000];
        for (i, x) in s[16_000..32_000].iter_mut().enumerate() {
            *x = (i as f32 * 0.2).sin() * 0.3;
        }
        let kept = spoken(&s).unwrap().len();
        assert!((16_000..26_000).contains(&kept), "{kept}");
    }

    #[test]
    fn a_forgotten_microphone_doesnt_fill_the_memory() {
        let kept = Samples::default();
        let mut m = Memory(kept.clone(), Some(Private::begin()));
        for _ in 0..200 {
            m.write(&[0.1; WHISPER_RATE as usize]).unwrap();
        }
        assert_eq!(kept.lock().unwrap().len(), MOST_SAMPLES);
        // Other recordings leave out what is said until this one is over. (No other test holds a `Private`.)
        assert!(m.private() && Private::now());
        Box::new(m).discard();
        assert!(kept.lock().unwrap().is_empty());
        assert!(Private::now(), "its last words may still be on their way to another recording");
        std::thread::sleep(Duration::from_millis(350));
        assert!(!Private::now());
    }

    #[test]
    fn a_question_cancelled_before_it_started_never_turns_the_microphone_on() {
        let q = VoiceQuestion::default();
        q.cancel(7);
        assert!(q.start(7, PathBuf::new(), |_| panic!("no sound is taken")).is_err());
        assert!(q.speaking.lock().unwrap().is_none());
    }

    #[test]
    fn a_question_is_ended_only_by_its_own_number_or_the_window() {
        let q = VoiceQuestion::default();
        let (old, new) = (q.number(), q.number());
        assert!(new > old);
        *q.speaking.lock().unwrap() =
            Some(Speaking { id: new, recorder: Arc::default(), samples: Samples::default(), engine: Some(std::thread::spawn(|| Err(anyhow!("none")))), models: PathBuf::new() });
        let still = || q.speaking.lock().unwrap().is_some();
        q.cancel(old);
        assert!(still());
        assert!(q.stop(old, Said::Words).is_err() && still(), "stopping the old one doesn't stop it either");
        assert!(q.start(old, PathBuf::new(), |_| ()).is_err() && still(), "nor does a late start");
        let next = q.number();
        q.cancel(next);
        assert!(!q.is_over(new), "an older one may still be being written down");
        let next = q.number();
        q.cancel_all();
        assert!(!still());
        assert!(q.start(next, PathBuf::new(), |_| ()).is_err(), "about to start when the window closed");
        assert!(!q.is_over(q.number()), "the next one can start");
    }

    #[test]
    fn words_to_look_up_come_as_they_would_be_typed() {
        for (heard, typed) in [
            ("Wear off.", "wear off"),
            (" Hold up. ", "hold up"),
            ("I'm beat.", "I'm beat"),
            ("I bet.", "I bet"),
            ("New York.", "New York"),
            ("BBC.", "BBC"),
            ("What's up?", "what's up?"),
            ("Should I bail?", "should I bail?"),
            ("\"Serendipity.\"", "serendipity"),
            ("I can't believe he bailed on me again.", "I can't believe he bailed on me again."),
            ("", ""),
        ] {
            assert_eq!(as_typed(heard), typed);
        }
    }

    #[test]
    fn a_phrase_of_the_hint_is_heard_again_without_it() {
        assert!(from_the_hint("let down") && from_the_hint("I'm all ears") && from_the_hint("Let down, pull off."));
        assert!(!from_the_hint("lay low") && !from_the_hint("wear off") && !from_the_hint(""));
    }

    #[test]
    fn the_better_model_takes_over_when_it_is_here() {
        let dir = std::env::temp_dir().join(format!("eksigo-voice-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let comes = |m: &Model| std::fs::File::create(models::path(&dir, m)).unwrap().set_len(m.bytes).unwrap();
        let ids = || here(&dir).map(|(m, _)| m.id).collect::<Vec<_>>();
        assert!(!ready(&dir));
        comes(models::QUESTIONS);
        assert!(ready(&dir));
        assert_eq!(ids(), ["small"]);
        comes(models::QUESTIONS_BETTER);
        assert_eq!(ids(), if better().is_some() { vec!["large-v3", "small"] } else { vec!["small"] });
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The real model on recordings: `EKSIGO_TEST_MODEL=… EKSIGO_TEST_WAVS=a.wav,b.wav EKSIGO_TEST_ABOUT=… cargo test
    /// --release -- --ignored --nocapture writes_down_questions`.
    #[test]
    #[ignore = "needs the model and recordings"]
    fn writes_down_questions() {
        let env = |k: &str| std::env::var(k).unwrap();
        let engine = Engine::load(Path::new(&env("EKSIGO_TEST_MODEL")), "test").unwrap();
        for f in env("EKSIGO_TEST_WAVS").split(',') {
            let samples = crate::audio::load_for_whisper(Path::new(f)).unwrap();
            let t = std::time::Instant::now();
            // Without EKSIGO_TEST_ABOUT they are words for Look up.
            let about = std::env::var("EKSIGO_TEST_ABOUT").ok();
            let said = about.as_deref().map_or(Said::Words, |about| Said::Question { lang: "zh", about });
            let text = spoken(&samples).map(|s| write_down(&engine, s, said).unwrap());
            println!("{f}: {text:?} in {:?}", t.elapsed());
        }
    }
}
