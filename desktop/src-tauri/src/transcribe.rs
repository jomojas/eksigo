//! Transcribing an episode in the background, a chunk at a time, so dictation can start within about
//! 30 seconds while Whisper keeps ahead (DESIGN.md section 3). The first chunk is short so the first
//! sentences come quickly; later chunks are longer, which is faster overall. A chunk keeps only its
//! complete sentences; the next starts where the last kept one ended, so no sentence is cut in two.
//! Each chunk is saved as it is done, so quitting loses nothing and the work resumes on the next start.

use std::{
    collections::VecDeque,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicI64, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};

use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use whisper_rs::{DtwModelPreset, DtwMode, DtwParameters, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

use crate::{
    audio::{self, Reader, WHISPER_RATE},
    db::Db,
    models,
    sentences::{self, Sentence, Word},
    subtitles,
    whisper,
};

/// The `model` of a transcript made from a subtitles file beside the video.
pub const SUBTITLES: &str = "subtitles";

/// The first chunk is short, so the first sentences are ready in seconds even on a slow computer.
const FIRST_CHUNK_MS: i64 = 30_000;
const CHUNK_MS: i64 = 120_000;
/// A sentence ending this close to the end of a chunk may be cut off; it is left for the next chunk.
const SAFE_MARGIN_MS: i64 = 1_500;

// ---------- whisper.cpp ----------

/// Asked often while Whisper works; returning true stops it within a fraction of a second.
pub type ShouldStop = Arc<dyn Fn() -> bool + Send + Sync>;

/// Whisper was stopped by `ShouldStop`, not by a failure.
#[derive(Debug)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stopped")
    }
}

impl std::error::Error for Stopped {}

pub struct Engine {
    pub model_id: &'static str,
    ctx: WhisperContext,
    /// Processor threads one run may use.
    pub threads: i32,
    /// Word times come from aligning the text with the sound (DTW), not from Whisper's own timestamps.
    dtw: bool,
}

/// The attention heads that line text up with sound in each model whisper.cpp knows; None for a model it doesn't.
fn dtw_preset(model: &Path) -> Option<DtwModelPreset> {
    Some(match model.file_name()?.to_str()? {
        "ggml-tiny.en.bin" => DtwModelPreset::TinyEn,
        "ggml-tiny.bin" => DtwModelPreset::Tiny,
        "ggml-base.en.bin" => DtwModelPreset::BaseEn,
        "ggml-base.bin" => DtwModelPreset::Base,
        "ggml-small.en.bin" => DtwModelPreset::SmallEn,
        "ggml-small.bin" => DtwModelPreset::Small,
        "ggml-medium.en.bin" => DtwModelPreset::MediumEn,
        "ggml-medium.bin" => DtwModelPreset::Medium,
        _ => return None,
    })
}

/// How long a word's last sound is taken to last after it starts, when the next word is further off.
const WORD_TAIL_MS: i64 = 300;

impl Engine {
    pub fn load(model: &Path, model_id: &'static str) -> Result<Self> {
        whisper_rs::install_logging_hooks();
        whisper::quit_quietly();
        let mut p = WhisperContextParameters::default();
        if whisper::force_cpu() {
            p.use_gpu(false);
        }
        let preset = dtw_preset(model);
        let dtw = preset.is_some();
        if let Some(model_preset) = preset {
            p.dtw_parameters(DtwParameters { mode: DtwMode::ModelPreset { model_preset }, ..Default::default() });
        }
        let path = model.to_str().ok_or_else(|| anyhow!("the model path isn't valid text"))?;
        let ctx = WhisperContext::new_with_params(path, p).map_err(|e| anyhow!("loading the speech model: {e}"))?;
        Ok(Engine { model_id, ctx, threads: whisper::threads(), dtw })
    }

    pub fn state(&self) -> Result<WhisperState> {
        self.ctx.create_state().map_err(|e| anyhow!("whisper state: {e}"))
    }

    /// Timed words in 16 kHz `samples` that start `offset_ms` into the file. `prompt` is the text just
    /// before, which keeps spelling and punctuation consistent across chunks.
    pub fn words(&self, state: &mut WhisperState, samples: &[f32], offset_ms: i64, prompt: &str, stop: &ShouldStop) -> Result<Vec<Word>> {
        if stop() {
            return Err(Stopped.into());
        }
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_n_threads(self.threads);
        p.set_language(Some("en"));
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_token_timestamps(true);
        // Leave out "[Music]", "(laughs)" and the like.
        p.set_suppress_nst(true);
        if !prompt.is_empty() {
            p.set_initial_prompt(prompt);
        }
        // Not `set_abort_callback_safe`: in whisper-rs 0.16 it boxes the closure as one type and reads it
        // back as another, which crashes release builds. `stop` outlives `full`, which is all this needs.
        unsafe extern "C" fn asked(data: *mut std::ffi::c_void) -> bool {
            // SAFETY: `data` is the `&ShouldStop` below, alive until `full` returns.
            unsafe { (*(data as *const ShouldStop))() }
        }
        // SAFETY: as above; the callback only reads.
        unsafe {
            p.set_abort_callback(Some(asked));
            p.set_abort_callback_user_data(stop as *const ShouldStop as *mut std::ffi::c_void);
        }
        let done = state.full(p, samples);
        if stop() {
            return Err(Stopped.into());
        }
        done.map_err(|e| anyhow!("transcribing: {e}"))?;

        let eot = self.ctx.token_eot();
        // Words as bytes first: a token can hold half of a multi-byte character. Each keeps its start, the
        // start of its last token, and Whisper's own end.
        let mut raw: Vec<(i64, i64, i64, Vec<u8>)> = Vec::new();
        for seg in state.as_iter() {
            for i in 0..seg.n_tokens() {
                let Some(tok) = seg.get_token(i) else { continue };
                if tok.token_id() >= eot {
                    continue; // timestamps and other special tokens
                }
                let Ok(bytes) = tok.to_bytes() else { continue };
                if bytes.is_empty() {
                    continue;
                }
                let data = tok.token_data();
                // whisper.cpp times are in 10 ms units. Its own token times drift by a second or more on
                // long chunks; the aligned time (t_dtw) stays on the sound.
                let at = if self.dtw && data.t_dtw >= 0 { data.t_dtw } else { data.t0 };
                let (at, t1) = (offset_ms + at * 10, offset_ms + data.t1 * 10);
                match raw.last_mut() {
                    // A token without a leading space continues the word ("Ok" + "ay", "don" + "'t").
                    Some(w) if bytes[0] != b' ' => {
                        w.1 = w.1.max(at);
                        w.2 = w.2.max(t1);
                        w.3.extend_from_slice(bytes);
                    }
                    _ => raw.push((at, at, t1.max(at), bytes.to_vec())),
                }
            }
        }
        let mut words: Vec<Word> = raw
            .into_iter()
            .map(|(start_ms, last_ms, end_ms, b)| {
                // Aligned times mark where each token starts; a word ends a little after its last one starts.
                let end_ms = if self.dtw { last_ms + WORD_TAIL_MS } else { end_ms };
                Word { start_ms, end_ms, text: String::from_utf8_lossy(&b).trim().to_string() }
            })
            // Only words with letters or digits: no "♪", no stray symbols, no "[Music]" that got through.
            .filter(|w| w.text.chars().any(char::is_alphanumeric) && !(w.text.starts_with(['[', '(']) && w.text.ends_with([']', ')'])))
            .collect();
        if self.dtw {
            // A word ends by the time the next one starts.
            for i in 1..words.len() {
                let next = words[i].start_ms;
                let w = &mut words[i - 1];
                w.end_ms = w.end_ms.min(next).max(w.start_ms);
            }
        }
        Ok(words)
    }

    /// What is said in `samples`, as text in `lang`, without times. For a model that knows the language.
    pub fn text(&self, state: &mut WhisperState, samples: &[f32], lang: &str, prompt: &str) -> Result<String> {
        let mut p = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
        p.set_n_threads(self.threads);
        p.set_language(Some(lang));
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_suppress_nst(true);
        if !prompt.is_empty() {
            // Whisper can't be given a zero character, which a subtitle file may hold.
            p.set_initial_prompt(&prompt.replace('\0', " "));
        }
        state.full(p, samples).map_err(|e| anyhow!("transcribing: {e}"))?;
        // As bytes first: a character can be split between two segments.
        let mut out = Vec::new();
        for seg in state.as_iter() {
            out.extend_from_slice(seg.to_bytes().map_err(|e| anyhow!("transcribing: {e}"))?);
        }
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    /// How likely each language is for what is said in `samples`. Needs a multilingual model: an English-only one
    /// can't tell languages apart.
    pub fn languages(&self, state: &mut WhisperState, samples: &[f32]) -> Result<Vec<(&'static str, f32)>> {
        if !self.ctx.is_multilingual() {
            return Err(anyhow!("the {} model can't tell languages apart", self.model_id));
        }
        let threads = self.threads.max(1) as usize;
        state.pcm_to_mel(samples, threads).map_err(|e| anyhow!("detecting the language: {e}"))?;
        let (_, probs) = state.lang_detect(0, threads).map_err(|e| anyhow!("detecting the language: {e}"))?;
        Ok(probs.iter().enumerate().filter_map(|(i, &p)| whisper_rs::get_lang_str(i as i32).map(|l| (l, p))).collect())
    }
}

// ---------- audio as Whisper wants it, decoded as needed ----------

/// 16 kHz mono samples from a file, decoded a few seconds at a time from a starting point.
pub struct Pcm {
    reader: Reader,
    pending: Vec<f32>,
    out: Vec<f32>,
    /// Where `out[0]` is in the file.
    base_ms: i64,
    pub eof: bool,
    /// Checked between blocks, so a stop doesn't wait for minutes of audio to be decoded.
    pub stop: Option<ShouldStop>,
}

impl Pcm {
    pub fn open(path: &Path, from_ms: i64) -> Result<Self> {
        let mut reader = Reader::open(path)?;
        reader.seek_ms(from_ms.max(0) as u64)?;
        Ok(Pcm { reader, pending: Vec::new(), out: Vec::new(), base_ms: from_ms.max(0), eof: false, stop: None })
    }

    fn end_ms(&self) -> i64 {
        self.base_ms + self.out.len() as i64 * 1000 / WHISPER_RATE as i64
    }

    /// Decodes until `ms` is covered or the file ends.
    fn fill(&mut self, ms: i64) -> Result<()> {
        while !self.eof && self.end_ms() < ms {
            if self.stop.as_ref().is_some_and(|stop| stop()) {
                return Err(Stopped.into());
            }
            let block = 10 * self.reader.rate.max(8_000) as usize;
            while self.pending.len() < block {
                if !self.reader.read_into(&mut self.pending)? {
                    self.eof = true;
                    break;
                }
            }
            if self.reader.rate == 0 {
                return Err(anyhow!("no audio could be decoded from the file"));
            }
            let piece = std::mem::take(&mut self.pending);
            if !piece.is_empty() {
                self.out.extend(audio::resample(piece, self.reader.rate, WHISPER_RATE)?);
            }
        }
        Ok(())
    }

    /// Samples from `from_ms` to `to_ms` (or the end of the file), dropping what comes before.
    pub fn take(&mut self, from_ms: i64, to_ms: i64) -> Result<&[f32]> {
        self.fill(to_ms)?;
        let at = |ms: i64, base: i64| (((ms - base).max(0)) * WHISPER_RATE as i64 / 1000) as usize;
        let drop = at(from_ms, self.base_ms).min(self.out.len());
        self.out.drain(..drop);
        self.base_ms += drop as i64 * 1000 / WHISPER_RATE as i64;
        let end = at(to_ms, self.base_ms).min(self.out.len());
        Ok(&self.out[..end])
    }

    pub fn finished_at(&self, ms: i64) -> bool {
        self.eof && ms >= self.end_ms()
    }
}

// ---------- the chunk loop ----------

pub struct Chunk {
    pub sentences: Vec<Sentence>,
    /// Everything before this point is transcribed.
    pub done_ms: i64,
    pub finished: bool,
}

/// Transcribes `path` from `from_ms`. `on_chunk` saves each chunk and says whether to go on.
/// `stop` interrupts it in the middle of a chunk, with the error `Stopped`.
pub fn run(engine: &Engine, path: &Path, from_ms: i64, prompt: &str, stop: &ShouldStop, mut on_chunk: impl FnMut(Chunk) -> Result<bool>) -> Result<()> {
    let mut state = engine.state()?;
    let mut pcm = Pcm::open(path, from_ms)?;
    pcm.stop = Some(stop.clone());
    let mut start = from_ms;
    let mut prompt = prompt.to_string();
    let mut first = from_ms == 0;
    // Where the previous chunk's last sentence ends, so this chunk's first never starts before it.
    let mut prev_end = from_ms;

    loop {
        let len = if first { FIRST_CHUNK_MS } else { CHUNK_MS };
        first = false;
        let end = start + len;
        let samples = pcm.take(start, end)?.to_vec();
        let last = pcm.finished_at(end);
        if samples.len() < (WHISPER_RATE / 10) as usize {
            on_chunk(Chunk { sentences: Vec::new(), done_ms: start.max(pcm.end_ms()), finished: true })?;
            return Ok(());
        }
        let real_end = start + samples.len() as i64 * 1000 / WHISPER_RATE as i64;
        let words = engine.words(&mut state, &samples, start, &prompt, stop)?;

        let mut sentences = sentences::split(&words);
        let next_start = if last {
            real_end
        } else {
            // Keep the complete sentences; the last one may run past the end of the chunk.
            let safe = |s: &Sentence| s.words.last().is_some_and(|w| w.end_ms <= real_end - SAFE_MARGIN_MS);
            if sentences.len() > 1 {
                sentences.pop();
            }
            while sentences.last().is_some_and(|s| !safe(s)) {
                sentences.pop();
            }
            match sentences.last() {
                Some(s) => s.words.last().unwrap().end_ms,
                // Nothing complete (music, silence, one very long sentence): move on by most of the chunk.
                None => real_end - 5_000,
            }
        };
        if let Some(s) = sentences.first_mut() {
            s.start_ms = s.start_ms.max(prev_end);
        }
        if let Some(s) = sentences.last_mut() {
            s.end_ms = s.end_ms.min(next_start.max(s.words.last().unwrap().end_ms));
            prompt = s.text.clone();
            prev_end = s.end_ms;
        }
        let go_on = on_chunk(Chunk { sentences, done_ms: next_start, finished: last })?;
        if last || !go_on {
            return Ok(());
        }
        start = next_start;
    }
}

// ---------- the database ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub item_id: i64,
    pub title: String,
    /// "none", "queued", "model" (downloading the model), "running", "done" or "failed".
    pub state: String,
    pub done_ms: i64,
    pub duration_ms: Option<i64>,
    pub sentences: i64,
    pub error: Option<String>,
}

pub fn status(conn: &Connection, item_id: i64) -> Result<Status> {
    let row = conn
        .query_row(
            "SELECT COALESCE(t.state, 'none'), COALESCE(t.done_ms, 0), COALESCE(t.duration_ms, CAST(i.duration_s * 1000 AS INTEGER)), t.error,
                    (SELECT count(*) FROM sentences s WHERE s.item_id = i.id), i.title
             FROM items i LEFT JOIN transcripts t ON t.item_id = i.id WHERE i.id = ?1",
            [item_id],
            |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    Ok(match row {
        Some((state, done_ms, duration_ms, error, sentences, title)) => Status { item_id, title, state, done_ms, duration_ms, sentences, error },
        None => Status { item_id, title: String::new(), state: "none".into(), done_ms: 0, duration_ms: None, sentences: 0, error: None },
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSentence {
    pub idx: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

pub fn sentences(conn: &Connection, item_id: i64) -> Result<Vec<StoredSentence>> {
    let mut st = conn.prepare("SELECT idx, start_ms, end_ms, text FROM sentences WHERE item_id = ?1 ORDER BY idx")?;
    let rows = st
        .query_map([item_id], |r| Ok(StoredSentence { idx: r.get(0)?, start_ms: r.get(1)?, end_ms: r.get(2)?, text: r.get(3)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Prepares to transcribe an item: a new transcript, or the unfinished one to resume.
/// Returns where to start and the text just before it.
fn begin(conn: &Connection, item_id: i64, model: &str, duration_ms: Option<i64>) -> Result<(i64, String)> {
    let existing: Option<(String, i64)> = conn
        .query_row("SELECT model, done_ms FROM transcripts WHERE item_id = ?1", [item_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    match existing {
        Some((m, done_ms)) if m == model => {
            conn.execute("UPDATE transcripts SET state = 'running', error = NULL WHERE item_id = ?1", [item_id])?;
            let prompt = conn
                .query_row("SELECT text FROM sentences WHERE item_id = ?1 ORDER BY idx DESC LIMIT 1", [item_id], |r| r.get(0))
                .optional()?
                .unwrap_or_default();
            Ok((done_ms, prompt))
        }
        _ => {
            conn.execute("DELETE FROM sentences WHERE item_id = ?1", [item_id])?;
            conn.execute(
                "INSERT OR REPLACE INTO transcripts (item_id, model, state, done_ms, duration_ms, started_at) VALUES (?1, ?2, 'running', 0, ?3, ?4)",
                params![item_id, model, duration_ms, chrono::Utc::now().timestamp()],
            )?;
            Ok((0, String::new()))
        }
    }
}

fn save_chunk(conn: &mut Connection, item_id: i64, chunk: &Chunk) -> Result<()> {
    let tx = conn.transaction()?;
    let next: i64 = tx.query_row("SELECT COALESCE(MAX(idx) + 1, 0) FROM sentences WHERE item_id = ?1", [item_id], |r| r.get(0))?;
    {
        let mut ins = tx.prepare("INSERT INTO sentences (item_id, idx, start_ms, end_ms, text, words) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
        for (i, s) in chunk.sentences.iter().enumerate() {
            let words: Vec<(i64, i64, &str)> = s.words.iter().map(|w| (w.start_ms, w.end_ms, w.text.as_str())).collect();
            ins.execute(params![item_id, next + i as i64, s.start_ms, s.end_ms, s.text, serde_json::to_string(&words)?])?;
        }
    }
    tx.execute(
        "UPDATE transcripts SET done_ms = ?2, state = CASE WHEN ?3 THEN 'done' ELSE state END,
                                finished_at = CASE WHEN ?3 THEN ?4 ELSE finished_at END,
                                duration_ms = CASE WHEN ?3 THEN MAX(COALESCE(duration_ms, 0), ?2) ELSE duration_ms END
         WHERE item_id = ?1",
        params![item_id, chunk.done_ms, chunk.finished, chrono::Utc::now().timestamp()],
    )?;
    tx.commit()?;
    Ok(())
}

/// Items whose transcription was interrupted by quitting, to resume on start.
pub fn unfinished(conn: &Connection) -> Result<Vec<i64>> {
    let mut st = conn.prepare("SELECT item_id FROM transcripts WHERE state IN ('running', 'queued') ORDER BY started_at")?;
    let rows = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

// ---------- the background worker ----------

enum Msg {
    /// Transcribe this item; `first` puts it ahead of the others (the one the learner is waiting for).
    Request { item_id: i64, first: bool },
    Cancel(i64),
}

pub struct Transcriber {
    tx: mpsc::Sender<Msg>,
    /// The item whose transcription should stop now, mid-chunk; 0 for none.
    stop: Arc<AtomicI64>,
}

impl Transcriber {
    pub fn start(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicI64::new(0));
        let worker = Worker { app, rx, queue: VecDeque::new(), engine: None, stop: stop.clone() };
        std::thread::Builder::new()
            .name("eksigo-transcribe".into())
            .spawn(move || worker.run())
            .expect("starting the transcription thread");
        Transcriber { tx, stop }
    }

    pub fn request(&self, item_id: i64, first: bool) {
        let _ = self.tx.send(Msg::Request { item_id, first });
    }

    /// Stops at once, even in the middle of a chunk, and deletes what was transcribed.
    pub fn cancel(&self, item_id: i64) {
        // The message first, so the worker finds it when Whisper stops.
        let _ = self.tx.send(Msg::Cancel(item_id));
        self.stop.store(item_id, Ordering::SeqCst);
    }
}

struct Worker {
    app: AppHandle,
    rx: mpsc::Receiver<Msg>,
    queue: VecDeque<i64>,
    engine: Option<Engine>,
    stop: Arc<AtomicI64>,
}

enum Next {
    Done,
    /// Another item jumped the queue; this one goes back in line.
    Yield,
    Cancelled,
}

impl Worker {
    fn run(mut self) {
        loop {
            let Some(item_id) = self.queue.pop_front() else {
                match self.rx.recv() {
                    Ok(m) => {
                        self.handle(m, None);
                    }
                    Err(_) => return,
                }
                continue;
            };
            // A bug in one episode mustn't stop the thread: everything after it would wait forever.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.transcribe(item_id))).unwrap_or_else(|p| {
                self.engine = None; // it may have been mid-use; load it afresh
                let why = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned());
                Err(anyhow!("Transcription stopped on an error ({}). Try again, or tell us about this episode.", why.unwrap_or_default()))
            });
            match result {
                Ok(Next::Done) => {}
                Ok(Next::Yield) => self.queue.insert(1.min(self.queue.len()), item_id),
                Ok(Next::Cancelled) => {}
                Err(e) => {
                    let msg = format!("{e:#}");
                    eprintln!("transcribing item {item_id}: {msg}");
                    let db = self.app.state::<Db>();
                    let _ = db.conn().execute("UPDATE transcripts SET state = 'failed', error = ?2 WHERE item_id = ?1", params![item_id, msg]);
                }
            }
            self.emit(item_id, None);
        }
    }

    /// Applies a message. Returns true when it should interrupt `current`.
    fn handle(&mut self, m: Msg, current: Option<i64>) -> bool {
        match m {
            Msg::Request { item_id, first } => {
                if Some(item_id) == current {
                    return false;
                }
                self.queue.retain(|&i| i != item_id);
                let db = self.app.state::<Db>();
                let _ = db.conn().execute(
                    "INSERT INTO transcripts (item_id, model, state, started_at) VALUES (?1, ?2, 'queued', ?3)
                     ON CONFLICT(item_id) DO UPDATE SET state = CASE WHEN state = 'done' THEN 'done' ELSE 'queued' END, error = NULL",
                    params![item_id, models::DEFAULT, chrono::Utc::now().timestamp()],
                );
                if first {
                    self.queue.push_front(item_id);
                } else {
                    self.queue.push_back(item_id);
                }
                self.emit(item_id, None);
                first && current.is_some()
            }
            Msg::Cancel(item_id) => {
                self.queue.retain(|&i| i != item_id);
                let _ = self.stop.compare_exchange(item_id, 0, Ordering::SeqCst, Ordering::SeqCst);
                Some(item_id) == current
            }
        }
    }

    fn emit(&self, item_id: i64, state: Option<&str>) {
        let db = self.app.state::<Db>();
        let st = status(&db.conn(), item_id);
        if let Ok(mut s) = st {
            if let Some(state) = state {
                s.state = state.into();
            }
            let _ = self.app.emit("transcript", s);
        }
    }

    fn transcribe(&mut self, item_id: i64) -> Result<Next> {
        let db = self.app.state::<Db>();
        let (path, duration_s, state): (Option<String>, Option<f64>, String) = {
            let conn = db.conn();
            let Some(row) = conn
                .query_row("SELECT path, duration_s, state FROM items WHERE id = ?1", [item_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?
            else {
                return Ok(Next::Cancelled); // removed from the Library
            };
            if status(&conn, item_id)?.state == "done" {
                return Ok(Next::Done);
            }
            row
        };
        if state != "ready" {
            return Err(anyhow!("The audio isn't downloaded yet"));
        }
        let path = path.ok_or_else(|| anyhow!("The audio isn't downloaded yet"))?;

        // English subtitles beside the file are the transcript, with no need for Whisper.
        if let Some(sentences) = subtitles::load(Path::new(&path)) {
            let duration_ms = duration_s.map(|d| (d * 1000.0) as i64);
            let mut conn = db.conn();
            begin(&conn, item_id, SUBTITLES, duration_ms)?;
            let done_ms = duration_ms.unwrap_or_else(|| sentences.last().map_or(0, |s| s.end_ms));
            save_chunk(&mut conn, item_id, &Chunk { sentences, done_ms, finished: true })?;
            eprintln!("item {item_id}: transcript from the subtitles file");
            return Ok(Next::Done);
        }

        let model = models::find(models::DEFAULT)?;
        self.load_engine(model, item_id)?;
        let engine = self.engine.take().expect("loaded above");
        let result = self.transcribe_with(&engine, item_id, &path, model, duration_s);
        self.engine = Some(engine);
        result
    }

    fn transcribe_with(&mut self, engine: &Engine, item_id: i64, path: &str, model: &models::Model, duration_s: Option<f64>) -> Result<Next> {
        let app = self.app.clone();
        let db = app.state::<Db>();
        let (from_ms, prompt) = begin(&db.conn(), item_id, model.id, duration_s.map(|d| (d * 1000.0) as i64))?;
        self.emit(item_id, None);

        let started = Instant::now();
        let mut next = Next::Done;
        let mut first_chunk = true;
        let rx = &self.rx;
        let mut pending: Vec<Msg> = Vec::new();
        let flag = self.stop.clone();
        let stop: ShouldStop = Arc::new(move || flag.load(Ordering::Relaxed) == item_id);
        let result = run(engine, Path::new(path), from_ms, &prompt, &stop, |chunk| {
            save_chunk(&mut app.state::<Db>().conn(), item_id, &chunk)?;
            if first_chunk {
                first_chunk = false;
                eprintln!("item {item_id}: first sentences after {:?}", started.elapsed());
            }
            if let Ok(s) = status(&app.state::<Db>().conn(), item_id) {
                let _ = app.emit("transcript", s);
            }
            // Between chunks, see whether the learner asked for something else.
            while let Ok(m) = rx.try_recv() {
                pending.push(m);
            }
            Ok(pending.is_empty() || !pending.iter().any(|m| matches!(m, Msg::Cancel(i) if *i == item_id) || matches!(m, Msg::Request { item_id: i, first: true } if *i != item_id)))
        });
        match result {
            // Stopped mid-chunk: the Cancel message that asked for it is waiting.
            Err(e) if e.is::<Stopped>() => {
                while let Ok(m) = rx.try_recv() {
                    pending.push(m);
                }
                if !pending.iter().any(|m| matches!(m, Msg::Cancel(i) if *i == item_id)) {
                    pending.push(Msg::Cancel(item_id));
                }
            }
            r => r.with_context(|| format!("transcribing {}", Path::new(path).file_name().map(|n| n.to_string_lossy()).unwrap_or_default()))?,
        }

        for m in pending {
            if let Msg::Cancel(i) = m
                && i == item_id
            {
                let _ = db.conn().execute("DELETE FROM transcripts WHERE item_id = ?1", [item_id]);
                let _ = db.conn().execute("DELETE FROM sentences WHERE item_id = ?1", [item_id]);
                let _ = self.stop.compare_exchange(item_id, 0, Ordering::SeqCst, Ordering::SeqCst);
                next = Next::Cancelled;
                continue;
            }
            if self.handle(m, Some(item_id)) && !matches!(next, Next::Cancelled) {
                next = Next::Yield;
            }
        }
        if matches!(next, Next::Yield) {
            let _ = db.conn().execute("UPDATE transcripts SET state = 'queued' WHERE item_id = ?1 AND state = 'running'", [item_id]);
        }
        eprintln!("item {item_id}: transcription stopped or finished after {:?}", started.elapsed());
        Ok(next)
    }

    /// The loaded model, downloading it first if this computer doesn't have it yet.
    fn load_engine(&mut self, model: &'static models::Model, item_id: i64) -> Result<()> {
        if self.engine.as_ref().is_some_and(|e| e.model_id == model.id) {
            return Ok(());
        }
        let dir = model_dir(&self.app)?;
        let file = match models::installed(&dir, model) {
            Some(p) => p,
            None => {
                self.emit(item_id, Some("model"));
                let app = self.app.clone();
                let cancel = AtomicBool::new(false);
                tauri::async_runtime::block_on(models::download(&dir, model, &cancel, &move |p| {
                    let _ = app.emit("model-download", p);
                }))
                .context("Downloading the speech model")?
            }
        };
        self.engine = Some(Engine::load(&file, model.id)?);
        Ok(())
    }
}

pub fn model_dir(app: &AppHandle) -> Result<std::path::PathBuf> {
    Ok(app.path().app_data_dir()?.join("models"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcripts_resume_where_they_stopped() {
        let db = Db::open_in_memory().unwrap();
        let mut conn = db.conn();
        conn.execute("INSERT INTO items (id, title, source, state, added_at) VALUES (1, 't', 's', 'ready', 0)", []).unwrap();
        assert_eq!(status(&conn, 1).unwrap().state, "none");

        assert_eq!(begin(&conn, 1, "base.en", Some(60_000)).unwrap(), (0, String::new()));
        let s = |text: &str, start| Sentence {
            start_ms: start,
            end_ms: start + 2_000,
            text: text.into(),
            words: vec![Word { start_ms: start, end_ms: start + 2_000, text: text.into() }],
        };
        save_chunk(&mut conn, 1, &Chunk { sentences: vec![s("One.", 0), s("Two.", 3_000)], done_ms: 5_000, finished: false }).unwrap();
        let st = status(&conn, 1).unwrap();
        assert_eq!((st.state.as_str(), st.done_ms, st.sentences), ("running", 5_000, 2));

        // Quit and start again: resume at 5 s with the last sentence as context.
        assert_eq!(begin(&conn, 1, "base.en", Some(60_000)).unwrap(), (5_000, "Two.".to_string()));
        save_chunk(&mut conn, 1, &Chunk { sentences: vec![s("Three.", 5_000)], done_ms: 60_000, finished: true }).unwrap();
        let st = status(&conn, 1).unwrap();
        assert_eq!((st.state.as_str(), st.sentences), ("done", 3));
        let all = sentences(&conn, 1).unwrap();
        assert_eq!(all.iter().map(|s| (s.idx, s.text.as_str())).collect::<Vec<_>>(), [(0, "One."), (1, "Two."), (2, "Three.")]);

        // Another model starts over.
        assert_eq!(begin(&conn, 1, "small.en", None).unwrap().0, 0);
        assert_eq!(sentences(&conn, 1).unwrap().len(), 0);

        // Removing the item removes its transcript.
        conn.execute("DELETE FROM items WHERE id = 1", []).unwrap();
        assert_eq!(status(&conn, 1).unwrap().state, "none");
    }

    /// Stop takes effect in the middle of a chunk:
    /// `EKSIGO_TEST_MODEL=ggml-base.en.bin EKSIGO_TEST_AUDIO=episode.mp3 cargo test --release stops_mid_chunk -- --ignored`.
    #[test]
    #[ignore = "needs EKSIGO_TEST_MODEL and EKSIGO_TEST_AUDIO"]
    fn stops_mid_chunk() {
        let engine = Engine::load(Path::new(&std::env::var("EKSIGO_TEST_MODEL").unwrap()), "test").unwrap();
        let audio = std::env::var("EKSIGO_TEST_AUDIO").unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let f = flag.clone();
        let stop: ShouldStop = Arc::new(move || f.load(Ordering::Relaxed));
        // Start from a minute in, so the first chunk is a long one, and ask to stop after half a second.
        let asker = flag.clone();
        let asked_at = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            asker.store(true, Ordering::Relaxed);
            Instant::now()
        });
        let mut chunks = 0;
        let r = run(&engine, Path::new(&audio), 60_000, "", &stop, |_| {
            chunks += 1;
            Ok(true)
        });
        let stopped_at = Instant::now();
        let delay = stopped_at - asked_at.join().unwrap();
        println!("stopped {delay:?} after being asked, {chunks} chunks done");
        assert!(r.unwrap_err().is::<Stopped>());
        assert!(delay < std::time::Duration::from_millis(300), "took {delay:?}");
    }

    #[test]
    fn audio_is_read_in_pieces_from_any_point() {
        let dir = audio::tests::temp_dir("pcm");
        let wav = audio::tests::ramp_wav(&dir, 8_000, 10);
        let mut pcm = Pcm::open(&wav, 2_000).unwrap();
        assert_eq!(pcm.take(2_000, 5_000).unwrap().len(), 48_000, "3 s at 16 kHz");
        assert_eq!(pcm.take(4_000, 20_000).unwrap().len(), 96_000, "to the end: 6 s");
        assert!(pcm.finished_at(20_000));
        std::fs::remove_dir_all(dir).ok();
    }
}
