//! Real Talk (DESIGN.md section 2, "Real Talk: your own conversations"; designs D26–D28): what the learner says in a
//! conversation on the computer, turned into text here and marked by the AI (realtalk_feedback.rs). The listening
//! itself is in listening.rs.
//!
//! - **Pieces.** While it records, the audio is written a few minutes at a time (`Pieces`). Each piece is worked
//!   through as soon as it is finished and then deleted (`process_piece`), so little audio is ever on disk. A piece
//!   left by a crash or quit is worked through at the next start. Audio that can't be deleted or completed is never
//!   forgotten: each pass of the worker (`work_through`) tries again.
//! - **Only English is kept.** The silences are cut out (voice.rs) and each utterance's language is detected by a
//!   small multilingual model. Only what is heard as English reaches the English model: told the language is English,
//!   Whisper translates Chinese speech, which would then be marked as the learner's own English.
//! - **Kept:** the text, utterance by utterance with times in the conversation, on this computer only.

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use whisper_rs::WhisperState;

use crate::{
    activity, audio,
    audio::WHISPER_RATE,
    db::Db,
    realtalk_feedback::{self, Feedback, Line},
    recorder::{self, WavWriter},
    sentences::Word,
    speak::LEARNER_PROMPT,
    transcribe::{Engine, ShouldStop},
    voice,
};

/// Listening stops by itself after this much.
pub const LONGEST_MS: i64 = 3 * 3600 * 1000;
/// Less English than this isn't sent to the AI.
pub const ENOUGH_ENGLISH_MS: i64 = 30_000;
/// A recording shorter than this with nothing said is a slip of the finger, not a conversation.
pub const SLIP_MS: i64 = 2_000;

/// A piece is ended at the first pause after this long…
/// (Short, so what was said is soon written down and on its way to the AI.)
const PIECE: usize = 30 * WHISPER_RATE as usize;
/// …and without one by this long.
const PIECE_AT_MOST: usize = 90 * WHISPER_RATE as usize;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn ms_of(samples: usize) -> i64 {
    (samples as i64 * 1000) / WHISPER_RATE as i64
}

// ---------------------------------------------------------------- only English

/// English must be at least this likely…
const ENGLISH_AT_LEAST: f32 = 0.4;
/// …and this many times as likely as any other language.
const ENGLISH_CLEARLY: f32 = 2.0;

/// Whether an utterance is kept, from how likely each language is: only when English is clearly the most likely, so
/// one that mixes languages is kept only when it is mostly English. In doubt, it is dropped.
pub fn is_english(languages: &[(&str, f32)]) -> bool {
    let english = languages.iter().find(|l| l.0 == "en").map_or(0.0, |l| l.1);
    let other = languages.iter().filter(|l| l.0 != "en").fold(0f32, |m, l| m.max(l.1));
    english >= ENGLISH_AT_LEAST && english >= ENGLISH_CLEARLY * other
}

// ---------------------------------------------------------------- hearing a piece

/// What listens to an utterance.
pub trait Ear {
    /// How likely each language is.
    fn languages(&mut self, samples: &[f32]) -> Result<Vec<(&'static str, f32)>>;
    /// The words, written down word for word as English. Only ever called for what `is_english` kept.
    fn english_words(&mut self, samples: &[f32]) -> Result<Vec<Word>>;
}

/// Something the learner said in English; times are in the conversation.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Utterance {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    #[serde(skip)]
    pub words: Vec<Word>,
}

/// What a recognition model writes for noise: its own prompt, said back.
fn echoes_the_prompt(words: &[Word]) -> bool {
    let said = crate::dictionary::tokens(&words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
    let prompt = crate::dictionary::tokens(LEARNER_PROMPT);
    said.len() >= 5 && prompt.windows(said.len()).any(|w| w == said.as_slice())
}

/// The English in a piece of audio that starts `piece_ms` into the conversation.
pub fn hear(samples: &[f32], piece_ms: i64, ear: &mut dyn Ear) -> Result<Vec<Utterance>> {
    let mut out = Vec::new();
    for speech in voice::utterances(samples) {
        let heard: Range<usize> = voice::with_margin(&speech, samples.len());
        if !is_english(&ear.languages(&samples[heard.clone()])?) {
            continue;
        }
        let mut words = ear.english_words(&samples[heard.clone()])?;
        if words.is_empty() || echoes_the_prompt(&words) {
            continue;
        }
        let (from, to) = (piece_ms + ms_of(heard.start), piece_ms + ms_of(heard.end));
        for w in &mut words {
            w.start_ms = (from + w.start_ms).clamp(from, to);
            w.end_ms = (from + w.end_ms).clamp(w.start_ms, to);
        }
        out.push(Utterance {
            start_ms: piece_ms + ms_of(speech.start),
            end_ms: piece_ms + ms_of(speech.end),
            text: words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
            words,
        });
    }
    Ok(out)
}

/// The real ear: the small multilingual model for the language, the learner's English model for the words.
pub struct WhisperEar {
    language: (Engine, WhisperState),
    english: (Engine, WhisperState),
}

impl WhisperEar {
    pub fn load(language: &Path, english: &Path, english_id: &'static str) -> Result<Self> {
        // Half the processor: a call, and maybe an episode being transcribed, are running beside this.
        let threads = (crate::whisper::threads() / 2).max(2);
        let open = |model: &Path, id| -> Result<(Engine, WhisperState)> {
            let mut engine = Engine::load(model, id)?;
            engine.threads = threads;
            let state = engine.state()?;
            Ok((engine, state))
        };
        Ok(WhisperEar { language: open(language, crate::models::LANGUAGE.id)?, english: open(english, english_id)? })
    }
}

/// Whisper takes nothing shorter than a second.
fn at_least_a_second(samples: &[f32]) -> Vec<f32> {
    let mut s = samples.to_vec();
    s.resize(s.len().max(WHISPER_RATE as usize * 11 / 10), 0.0);
    s
}

impl Ear for WhisperEar {
    fn languages(&mut self, samples: &[f32]) -> Result<Vec<(&'static str, f32)>> {
        let (engine, state) = &mut self.language;
        engine.languages(state, &at_least_a_second(samples))
    }

    fn english_words(&mut self, samples: &[f32]) -> Result<Vec<Word>> {
        let (engine, state) = &mut self.english;
        let never: ShouldStop = Arc::new(|| false);
        let words = engine.words(state, &at_least_a_second(samples), 0, LEARNER_PROMPT, &never)?;
        // Noise that got past the voice detector: Whisper itself thinks nothing was said.
        let segments: Vec<f32> = state.as_iter().map(|s| s.no_speech_probability()).collect();
        if !segments.is_empty() && segments.iter().all(|&p| p > 0.8) {
            return Ok(Vec::new());
        }
        Ok(words)
    }
}

// ---------------------------------------------------------------- the pieces on disk

/// Where a conversation's pieces of audio wait to be worked through.
pub fn audio_dir(data_dir: &Path, id: i64) -> PathBuf {
    data_dir.join("realtalk").join(id.to_string())
}

/// A piece is named by where it starts in the conversation: `<ms>.rec` while being written, `<ms>.wav` once done.
fn piece_ms(path: &Path) -> Option<i64> {
    path.file_stem()?.to_str()?.parse().ok()
}

/// The finished pieces of a conversation, oldest first.
pub fn pieces(dir: &Path) -> Vec<PathBuf> {
    files(dir, "wav")
}

fn files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == extension) && piece_ms(p).is_some()).collect())
        .unwrap_or_default();
    out.sort_by_key(|p| piece_ms(p));
    out
}

/// The recording of a conversation, written piece after piece with nothing lost between them (recorder.rs).
pub struct Pieces {
    dir: PathBuf,
    open: Option<WavWriter>,
    /// Samples in the pieces before this one.
    before: usize,
    /// Samples in this one.
    here: usize,
    /// Told when a piece is ready to be worked through.
    on_piece: Box<dyn Fn() + Send>,
}

impl Pieces {
    pub fn create(dir: PathBuf, on_piece: impl Fn() + Send + 'static) -> Result<Self> {
        let mut p = Pieces { dir, open: None, before: 0, here: 0, on_piece: Box::new(on_piece) };
        p.open_next()?;
        Ok(p)
    }

    fn path(&self, extension: &str) -> PathBuf {
        self.dir.join(format!("{}.{extension}", ms_of(self.before)))
    }

    fn open_next(&mut self) -> Result<()> {
        self.open = Some(WavWriter::create(&self.path("rec"))?);
        Ok(())
    }

    fn append(&mut self, samples: &[f32]) -> Result<()> {
        let writer = self.open.as_mut().ok_or_else(|| anyhow!("The recording stopped unexpectedly."))?;
        writer.write(samples)?;
        writer.flush()?;
        self.here += samples.len();
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        let Some(writer) = self.open.take() else { return Ok(()) };
        writer.finish()?;
        if self.here == 0 {
            std::fs::remove_file(self.path("rec"))?;
            return Ok(());
        }
        std::fs::rename(self.path("rec"), self.path("wav"))?;
        self.before += self.here;
        self.here = 0;
        (self.on_piece)();
        Ok(())
    }
}

impl recorder::Output for Pieces {
    fn write(&mut self, samples: &[f32]) -> Result<()> {
        if self.here + samples.len() >= PIECE
            && let Some(cut) = voice::pause_in(samples)
        {
            self.append(&samples[..cut])?;
            self.close()?;
            self.open_next()?;
            return self.append(&samples[cut..]);
        }
        self.append(samples)?;
        if self.here >= PIECE_AT_MOST {
            self.close()?;
            self.open_next()?;
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<i64> {
        self.close()?;
        Ok(ms_of(self.before))
    }

    /// What was heard is kept even when saving failed partway: only the pieces already written are there.
    fn discard(mut self: Box<Self>) {
        let _ = self.close();
    }

    fn salvage(mut self: Box<Self>) -> Result<i64> {
        self.close()?;
        Ok(ms_of(self.before))
    }
}

/// Why a stopped conversation isn't ready yet (shown on its page; translated there).
pub const CANT_SAVE: &str = "Part of the audio couldn't be saved yet. Free some space on this computer, then try again.";
pub const CANT_LOAD: &str = "The speech models couldn't be loaded. Eksigo keeps trying.";
const STOPPED_ON_AN_ERROR: &str = "Writing it down stopped on an error.";

/// Deletes a piece of audio. False when it is still there.
fn remove_audio(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            eprintln!("real talk: a piece of audio couldn't be deleted yet: {e}");
            false
        }
    }
}

/// The text of a piece couldn't be kept (a full disk): nothing is wrong with its audio, which stays until it can be.
#[derive(Debug)]
struct NotKept;

impl std::fmt::Display for NotKept {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "the text couldn't be kept")
    }
}

/// Works through one piece: writes down its English, keeps it, and **deletes the audio**. False when the text is kept
/// but the audio couldn't be deleted. An audio file that can't be read is deleted too, as it never could be; if the
/// models fail (an error), it stays to be tried again.
pub fn process_piece(db: &Db, id: i64, path: &Path, ear: &mut dyn Ear) -> Result<bool> {
    let start = piece_ms(path).ok_or_else(|| anyhow!("not a piece of a conversation"))?;
    let exists: bool =
        db.conn().query_row("SELECT EXISTS (SELECT 1 FROM conversations WHERE id = ?1 AND state != 'deleted')", [id], |r| r.get(0)).context(NotKept)?;
    let samples = match audio::load_for_whisper(path) {
        Ok(s) if exists => s,
        Ok(_) => Vec::new(),
        Err(e) => {
            eprintln!("real talk: a piece couldn't be read: {e:#}");
            Vec::new()
        }
    };
    if !samples.is_empty() {
        // Without holding the database: this takes a while.
        let heard = hear(&samples, start, ear)?;
        save_piece(&mut db.conn(), id, start, start + ms_of(samples.len()), &heard).context(NotKept)?;
    }
    Ok(remove_audio(path))
}

/// Completes the pieces a stopped conversation still has half written (a full disk or a failed rename when it was
/// closed, or the app quitting), so they can be worked through. Returns the conversations where that didn't work.
fn complete_pieces(conn: &Connection, data_dir: &Path) -> Result<Vec<i64>> {
    let mut st = conn.prepare("SELECT id FROM conversations WHERE state = 'processing'")?;
    let ids: Vec<i64> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut left = Vec::new();
    for id in ids {
        let mut failed = false;
        for part in files(&audio_dir(data_dir, id), "rec") {
            if let Err(e) = recorder::repair(&part).and_then(|_| Ok(std::fs::rename(&part, part.with_extension("wav"))?)) {
                eprintln!("real talk: a piece couldn't be completed yet: {e:#}");
                failed = true;
            }
        }
        if failed {
            left.push(id);
        } else {
            conn.execute("UPDATE conversations SET error = NULL WHERE id = ?1 AND error = ?2", params![id, CANT_SAVE])?;
        }
    }
    Ok(left)
}

fn note(conn: &Connection, id: i64, error: &str) -> Result<()> {
    conn.execute("UPDATE conversations SET error = ?2 WHERE id = ?1 AND state != 'deleted'", params![id, error])?;
    Ok(())
}

/// What the worker remembers between passes.
#[derive(Default)]
pub struct Backlog {
    /// Pieces that are done with but whose audio couldn't be deleted yet. They aren't worked through again, and
    /// don't hold their conversation back.
    held: HashSet<PathBuf>,
    /// The piece that last failed to be written down, and how many times.
    failed: Option<(PathBuf, u32)>,
}

/// One pass of the worker: completes and writes down what is waiting, closes the conversations that are ready, and
/// deletes audio that should be gone. It returns the conversations closed. It never goes round on the same piece:
/// after a failure the next try is the next pass. `changed` is told when the pages have something new to show.
pub fn work_through<E: Ear>(
    db: &Db,
    data_dir: &Path,
    backlog: &mut Backlog,
    ear: &mut Option<E>,
    load: &dyn Fn() -> Result<E>,
    changed: &dyn Fn(),
) -> Result<Vec<i64>> {
    backlog.held.retain(|p| !remove_audio(p));
    let incomplete = complete_pieces(&db.conn(), data_dir)?;
    let mut unkept = None;
    loop {
        // Its own statement, so the database is free again while the piece is worked through.
        let next = next_piece(&db.conn(), data_dir, &backlog.held)?;
        let Some((id, path)) = next else { break };
        if ear.is_none() {
            match load() {
                Ok(e) => *ear = Some(e),
                Err(e) => {
                    eprintln!("real talk: the speech models: {e:#}");
                    note(&db.conn(), id, CANT_LOAD)?;
                    changed();
                    break;
                }
            }
        }
        let listening = ear.as_mut().expect("loaded above");
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| process_piece(db, id, &path, listening)))
            .unwrap_or_else(|_| Err(anyhow!(STOPPED_ON_AN_ERROR)));
        let deleted = match result {
            Ok(deleted) => deleted,
            Err(e) => {
                eprintln!("real talk: writing a piece down: {e:#}");
                // Tried again at every pass, however often: dropping the audio would lose what was said.
                if e.is::<NotKept>() {
                    unkept = Some(id);
                    break;
                }
                *ear = None;
                let times = match &backlog.failed {
                    Some((p, n)) if *p == path => n + 1,
                    _ => 1,
                };
                backlog.failed = Some((path.clone(), times));
                // After three it is given up, so audio never piles up behind it.
                if times < 3 {
                    note(&db.conn(), id, STOPPED_ON_AN_ERROR)?;
                    changed();
                    break;
                }
                remove_audio(&path)
            }
        };
        if !deleted {
            backlog.held.insert(path);
        }
        changed();
    }
    for id in incomplete.into_iter().chain(unkept) {
        // On a full disk this can't be kept either.
        if let Err(e) = note(&db.conn(), id, CANT_SAVE) {
            eprintln!("real talk: noting why it waits: {e:#}");
        }
        changed();
    }
    let closed = finish_processed(&mut db.conn(), data_dir, &backlog.held)?;
    if sweep(&db.conn(), data_dir)? > 0 {
        changed();
    }
    Ok(closed)
}

/// Keeps what was said in one piece, in place of anything kept for it before (the app quit before the audio was
/// deleted).
fn save_piece(conn: &mut Connection, id: i64, piece: i64, end_ms: i64, heard: &[Utterance]) -> Result<()> {
    let tx = conn.transaction()?;
    let exists: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM conversations WHERE id = ?1 AND state != 'deleted')", [id], |r| r.get(0))?;
    if !exists {
        return Ok(()); // deleted while it was being worked through
    }
    tx.execute("DELETE FROM utterances WHERE conversation_id = ?1 AND piece_ms = ?2", params![id, piece])?;
    for u in heard {
        let words: Vec<(i64, i64, &str)> = u.words.iter().map(|w| (w.start_ms, w.end_ms, w.text.as_str())).collect();
        tx.execute(
            "INSERT OR REPLACE INTO utterances (conversation_id, piece_ms, start_ms, end_ms, text, words) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, piece, u.start_ms, u.end_ms, u.text, serde_json::to_string(&words)?],
        )?;
    }
    tx.execute(
        "UPDATE conversations SET done_ms = MAX(done_ms, ?2), ms = MAX(ms, ?2), error = NULL,
           english_ms = (SELECT COALESCE(SUM(end_ms - start_ms), 0) FROM utterances WHERE conversation_id = ?1)
         WHERE id = ?1",
        params![id, end_ms],
    )?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------- conversations

/// A conversation as the list and its page show it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: i64,
    pub started_at: i64,
    pub ms: i64,
    pub english_ms: i64,
    pub done_ms: i64,
    /// "listening", "processing" or "asking" (*Getting it ready*), "waiting", "done" or "short". A row may also be
    /// "deleted": removed for the learner, kept until its audio is gone, and never returned.
    pub state: String,
    pub title: String,
    pub error: Option<String>,
}

/// One conversation with everything on its page.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    #[serde(flatten)]
    pub conversation: Conversation,
    pub feedback: Option<Feedback>,
    /// What they said, sentence by sentence, each with its review.
    pub lines: Vec<Line>,
    /// Some of its audio is still on this computer.
    pub audio_left: bool,
}

pub fn create(conn: &Connection, started_at: i64) -> Result<i64> {
    conn.execute("INSERT INTO conversations (started_at, state) VALUES (?1, 'listening')", [started_at])?;
    Ok(conn.last_insert_rowid())
}

const COLUMNS: &str = "id, started_at, ms, english_ms, done_ms, state, title, error";

fn conversation_from(r: &rusqlite::Row) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: r.get(0)?,
        started_at: r.get(1)?,
        ms: r.get(2)?,
        english_ms: r.get(3)?,
        done_ms: r.get(4)?,
        state: r.get(5)?,
        title: r.get(6)?,
        error: r.get(7)?,
    })
}

pub fn get(conn: &Connection, id: i64) -> Result<Conversation> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM conversations WHERE id = ?1 AND state != 'deleted'"), [id], conversation_from)
        .optional()?
        .ok_or_else(|| anyhow!("That conversation isn't there any more."))
}

/// The conversations that have been saved, newest first (the one being listened to isn't one yet).
pub fn list(conn: &Connection) -> Result<Vec<Conversation>> {
    let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM conversations WHERE state NOT IN ('listening', 'deleted') ORDER BY started_at DESC, id DESC"))?;
    let rows = st.query_map([], conversation_from)?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// (conversations, English ms) since `from`, for "this week".
pub fn since(conn: &Connection, from: i64) -> Result<(i64, i64)> {
    Ok(conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(english_ms), 0) FROM conversations WHERE started_at >= ?1 AND state NOT IN ('listening', 'deleted')",
        [from],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

pub fn utterances(conn: &Connection, id: i64) -> Result<Vec<Utterance>> {
    let mut st = conn.prepare("SELECT start_ms, end_ms, text, words FROM utterances WHERE conversation_id = ?1 ORDER BY start_ms")?;
    let rows = st
        .query_map([id], |r| {
            let words: String = r.get(3)?;
            let words: Vec<(i64, i64, String)> = serde_json::from_str(&words).unwrap_or_default();
            Ok(Utterance {
                start_ms: r.get(0)?,
                end_ms: r.get(1)?,
                text: r.get(2)?,
                words: words.into_iter().map(|(start_ms, end_ms, text)| Word { start_ms, end_ms, text }).collect(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn detail(conn: &Connection, data_dir: &Path, id: i64) -> Result<Detail> {
    let conversation = get(conn, id)?;
    let (feedback, lines) = realtalk_feedback::reviewed(conn, id)?;
    Ok(Detail { conversation, feedback, lines, audio_left: has_audio(&audio_dir(data_dir, id)) })
}

/// Whether a folder of audio has anything in it. One that can't be looked into counts: it can't be said to be empty.
fn has_audio(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Ok(mut files) => files.next().is_some(),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// How long the conversation being listened to is by now, so it is known even after a crash.
pub fn set_length(conn: &Connection, id: i64, ms: i64) -> Result<()> {
    conn.execute("UPDATE conversations SET ms = MAX(ms, ?2) WHERE id = ?1", params![id, ms])?;
    Ok(())
}

/// Listening has stopped: what's left is to work through the last pieces.
pub fn stopped(conn: &Connection, id: i64, ms: i64) -> Result<()> {
    conn.execute("UPDATE conversations SET ms = MAX(ms, ?2), state = 'processing' WHERE id = ?1 AND state = 'listening'", params![id, ms])?;
    Ok(())
}

/// Removes a conversation: its text and feedback at once, and any audio still waiting. If the audio can't be deleted
/// now (another program holds it), the empty row stays as the note that it still has to be (`sweep`).
pub fn delete(conn: &Connection, data_dir: &Path, id: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM utterances WHERE conversation_id = ?1", [id])?;
    tx.execute("UPDATE conversations SET state = 'deleted', title = '', feedback = NULL, parts = NULL, error = NULL WHERE id = ?1", [id])?;
    tx.commit()?;
    sweep(conn, data_dir)?;
    Ok(())
}

/// The folders of audio whose conversation no longer needs it: deleted, finished, or not there at all.
fn unneeded(conn: &Connection, data_dir: &Path) -> Result<Vec<PathBuf>> {
    let Ok(entries) = std::fs::read_dir(data_dir.join("realtalk")) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let needed = match entry.file_name().to_str().and_then(|n| n.parse::<i64>().ok()) {
            Some(id) => conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM conversations WHERE id = ?1 AND state IN ('listening', 'processing'))",
                [id],
                |r| r.get(0),
            )?,
            None => false,
        };
        if !needed {
            out.push(entry.path());
        }
    }
    Ok(out)
}

/// Deletes the audio nothing needs any more, then forgets the deleted conversations whose audio is gone. Run at the
/// start and at every pass of the worker, so what couldn't be deleted is tried again. Returns how much was removed.
pub fn sweep(conn: &Connection, data_dir: &Path) -> Result<usize> {
    let mut removed = 0;
    for path in unneeded(conn, data_dir)? {
        let result = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        match result {
            Ok(()) => removed += 1,
            Err(e) => eprintln!("real talk: audio couldn't be deleted yet: {e}"),
        }
    }
    let mut st = conn.prepare("SELECT id FROM conversations WHERE state = 'deleted'")?;
    let deleted: Vec<i64> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for id in deleted {
        if !audio_dir(data_dir, id).exists() {
            conn.execute("DELETE FROM conversations WHERE id = ?1", [id])?;
        }
    }
    Ok(removed)
}

/// Whether audio that should be gone is still here, for the page to say so.
pub fn audio_stuck(conn: &Connection, data_dir: &Path) -> Result<bool> {
    Ok(unneeded(conn, data_dir)?.iter().any(|p| !p.is_dir() || has_audio(p)))
}

/// The next piece waiting to be worked through, the oldest conversation's first, leaving out the `held` ones.
pub fn next_piece(conn: &Connection, data_dir: &Path, held: &HashSet<PathBuf>) -> Result<Option<(i64, PathBuf)>> {
    let mut st = conn.prepare("SELECT id FROM conversations WHERE state IN ('listening', 'processing') ORDER BY id")?;
    let ids: Vec<i64> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids.into_iter().find_map(|id| pieces(&audio_dir(data_dir, id)).into_iter().find(|p| !held.contains(p)).map(|p| (id, p))))
}

/// Closes the conversations whose pieces are all done: the learner's English minutes count as speaking, and the text
/// is to be sent, unless there is too little of it. Returns the ones closed.
pub fn finish_processed(conn: &mut Connection, data_dir: &Path, held: &HashSet<PathBuf>) -> Result<Vec<i64>> {
    let rows: Vec<(i64, i64, i64)> = {
        let mut st = conn.prepare("SELECT id, started_at, english_ms FROM conversations WHERE state = 'processing' ORDER BY id")?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?
    };
    let mut done = Vec::new();
    for (id, started_at, english_ms) in rows {
        let dir = audio_dir(data_dir, id);
        if pieces(&dir).iter().any(|p| !held.contains(p)) || !files(&dir, "rec").is_empty() {
            continue;
        }
        let day = chrono::DateTime::from_timestamp(started_at, 0).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string());
        let tx = conn.transaction()?;
        tx.execute(
            // However many answers were broken while it was going on, it is asked about once more now.
            "UPDATE conversations SET state = CASE WHEN english_ms < ?2 THEN 'short' ELSE 'asking' END, done_ms = ms, error = NULL,
               bad_answers = MIN(bad_answers, ?3) WHERE id = ?1",
            params![id, ENOUGH_ENGLISH_MS, realtalk_feedback::BAD_ANSWERS - 1],
        )?;
        activity::add(&tx, &day.unwrap_or_else(activity::today), "speaking", english_ms / 1000)?;
        tx.commit()?;
        let _ = std::fs::remove_dir(&dir);
        done.push(id);
    }
    Ok(done)
}

/// On start, after a crash or quit: a conversation still "listening" has stopped, the piece being written is
/// completed so it can be worked through, and audio belonging to no unfinished conversation is deleted.
pub fn recover(conn: &Connection, data_dir: &Path) -> Result<()> {
    // An earlier build checked the microphone by recording into a file, which a crash would leave.
    remove_audio(&data_dir.join("microphone-check.wav"));
    conn.execute("UPDATE conversations SET state = 'processing' WHERE state = 'listening'", [])?;
    for id in complete_pieces(conn, data_dir)? {
        note(conn, id, CANT_SAVE)?;
    }
    sweep(conn, data_dir)?;
    // The length as far as the audio goes (16 kHz 16-bit: 32 bytes a millisecond).
    let mut st = conn.prepare("SELECT id FROM conversations WHERE state = 'processing'")?;
    let ids: Vec<i64> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for id in ids {
        for piece in pieces(&audio_dir(data_dir, id)) {
            let long = std::fs::metadata(&piece).map(|m| m.len().saturating_sub(44) as i64 / 32).unwrap_or(0);
            set_length(conn, id, piece_ms(&piece).unwrap_or(0) + long)?;
        }
    }
    Ok(())
}

/// A new conversation's start time.
pub fn started_now() -> i64 {
    now()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio::tests::temp_dir, recorder::Output, voice::tests::{hush, tone}};

    #[test]
    fn only_clear_english_is_kept() {
        let keep = |l: &[(&str, f32)]| is_english(l);
        assert!(keep(&[("en", 0.97), ("zh", 0.01)]));
        assert!(keep(&[("en", 0.7), ("zh", 0.25)]), "mostly English");
        assert!(keep(&[("en", 0.45), ("cy", 0.1), ("zh", 0.05)]), "an accent spreads the rest thin");
        assert!(!keep(&[("zh", 0.96), ("en", 0.02)]), "Chinese");
        assert!(!keep(&[("en", 0.55), ("zh", 0.4)]), "half and half");
        assert!(!keep(&[("zh", 0.5), ("en", 0.45)]));
        assert!(!keep(&[("en", 0.3), ("nn", 0.1)]), "too unsure to call it English");
        assert!(!keep(&[("ja", 0.2), ("ko", 0.2)]));
        assert!(!keep(&[]));
        assert!(!keep(&[("en", f32::NAN)]));
    }

    /// Says what language each utterance is by how loud it is: loud is English, soft is Chinese.
    #[derive(Default)]
    struct FakeEar {
        transcribed: Vec<f32>,
        broken: bool,
    }

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0f32, |m, v| m.max(v.abs()))
    }

    impl Ear for FakeEar {
        fn languages(&mut self, samples: &[f32]) -> Result<Vec<(&'static str, f32)>> {
            Ok(if peak(samples) > 0.15 { vec![("en", 0.95), ("zh", 0.02)] } else { vec![("zh", 0.95), ("en", 0.02)] })
        }

        fn english_words(&mut self, samples: &[f32]) -> Result<Vec<Word>> {
            if self.broken {
                return Err(anyhow!("the model failed"));
            }
            self.transcribed.push(peak(samples));
            let word = |start_ms, text: &str| Word { start_ms, end_ms: start_ms + 300, text: text.into() };
            Ok(vec![word(200, "he"), word(600, "go")])
        }
    }

    fn write_piece(dir: &Path, ms: i64, samples: &[f32]) -> PathBuf {
        let path = dir.join(format!("{ms}.wav"));
        let mut w = WavWriter::create(&path).unwrap();
        w.write(samples).unwrap();
        w.finish().unwrap();
        path
    }

    /// English, then Chinese, then English again.
    fn two_languages() -> Vec<f32> {
        [hush(1_000), tone(2_000, 0.3), hush(1_500), tone(2_000, 0.08), hush(1_500), tone(1_000, 0.3), hush(1_000)].concat()
    }

    #[test]
    fn chinese_is_never_given_to_the_english_model() {
        let mut ear = FakeEar::default();
        let heard = hear(&two_languages(), 60_000, &mut ear).unwrap();
        assert_eq!(heard.len(), 2);
        assert_eq!(ear.transcribed.len(), 2);
        assert!(ear.transcribed.iter().all(|&p| p > 0.15), "only the English was written down");
        // Times are in the conversation: the piece started a minute in.
        assert!((heard[0].start_ms - 61_000).abs() <= 40 && (heard[0].end_ms - 63_000).abs() <= 40, "{:?}", heard[0]);
        assert!((heard[1].start_ms - 68_000).abs() <= 40);
        assert!((heard[0].words[0].start_ms - 61_000).abs() <= 40, "200 ms into the audio with its margin");
        assert_eq!(heard[0].text, "he go");
    }

    #[test]
    fn a_prompt_said_back_over_noise_is_dropped() {
        let words = |t: &str| t.split_whitespace().map(|w| Word { start_ms: 0, end_ms: 1, text: w.into() }).collect::<Vec<_>>();
        assert!(echoes_the_prompt(&words("he don't like it, you know,")));
        assert!(!echoes_the_prompt(&words("you know")), "short things people really say");
        assert!(!echoes_the_prompt(&words("I goed to the shop yesterday")));
    }

    fn setup(name: &str) -> (Db, PathBuf, i64) {
        let db = Db::open_in_memory().unwrap();
        let data = temp_dir(name);
        let id = create(&db.conn(), 1_800_000_000).unwrap();
        std::fs::create_dir_all(audio_dir(&data, id)).unwrap();
        (db, data, id)
    }

    #[test]
    fn each_pieces_audio_is_deleted_once_it_is_written_down() {
        let (db, data, id) = setup("rt-delete");
        let dir = audio_dir(&data, id);
        let first = write_piece(&dir, 0, &two_languages());
        let second = write_piece(&dir, 10_000, &two_languages());
        assert_eq!(next_piece(&db.conn(), &data, &HashSet::new()).unwrap(), Some((id, first.clone())), "the oldest first");

        // A model that fails keeps the audio, to try again.
        let mut broken = FakeEar { broken: true, ..Default::default() };
        assert!(process_piece(&db, id, &first, &mut broken).is_err());
        assert!(first.exists());

        process_piece(&db, id, &first, &mut FakeEar::default()).unwrap();
        assert!(!first.exists(), "deleted as soon as it is written down");
        assert!(second.exists());
        let c = get(&db.conn(), id).unwrap();
        assert_eq!(utterances(&db.conn(), id).unwrap().len(), 2);
        assert!((c.english_ms - 3_000).abs() <= 80, "{}", c.english_ms);
        assert_eq!(c.done_ms, 10_000);

        // The app quit after saving but before deleting: done again, nothing doubled.
        write_piece(&dir, 0, &two_languages());
        process_piece(&db, id, &first, &mut FakeEar::default()).unwrap();
        assert_eq!(utterances(&db.conn(), id).unwrap().len(), 2);

        // A file that isn't audio can never be written down: deleted too.
        let junk = dir.join("90000.wav");
        std::fs::write(&junk, b"not a recording").unwrap();
        process_piece(&db, id, &junk, &mut FakeEar::default()).unwrap();
        assert!(!junk.exists());

        process_piece(&db, id, &second, &mut FakeEar::default()).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "no audio is left");
        std::fs::remove_dir_all(data).ok();
    }

    /// The real models on real audio: what is kept of a recording that switches languages.
    #[test]
    #[ignore = "needs EKSIGO_TEST_LANGUAGE_MODEL, EKSIGO_TEST_MODEL and EKSIGO_TEST_AUDIO"]
    fn only_the_english_of_a_real_recording_is_written_down() {
        let var = |name| PathBuf::from(std::env::var(name).unwrap());
        let mut ear = WhisperEar::load(&var("EKSIGO_TEST_LANGUAGE_MODEL"), &var("EKSIGO_TEST_MODEL"), "base.en").unwrap();
        let samples = audio::load_for_whisper(&var("EKSIGO_TEST_AUDIO")).unwrap();
        for u in voice::utterances(&samples) {
            let p = ear.languages(&samples[voice::with_margin(&u, samples.len())]).unwrap();
            let english = p.iter().find(|(l, _)| *l == "en").map_or(0.0, |(_, p)| *p);
            println!("at {} ms: English {english:.2}, kept: {}", ms_of(u.start), is_english(&p));
        }
        for u in hear(&samples, 0, &mut ear).unwrap() {
            println!("{} ms: {}", u.start_ms, u.text);
        }
    }

    #[test]
    fn a_long_recording_is_written_in_pieces_with_nothing_lost() {
        let dir = temp_dir("rt-pieces");
        let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let t = told.clone();
        let mut p = Box::new(Pieces::create(dir.clone(), move || {
            t.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }).unwrap());
        // Two-second blocks as the recorder gives them: speech, with a pause now and then.
        let speech = tone(2_000, 0.2);
        let pause = [tone(800, 0.2), hush(500), tone(700, 0.2)].concat();
        for i in 0..150 {
            p.write(if i % 10 == 9 { &pause } else { &speech }).unwrap();
        }
        // Without any pause at all, a piece still ends.
        for _ in 0..150 {
            p.write(&speech).unwrap();
        }
        assert!(files(&dir, "rec").len() == 1, "one piece being written");
        let total = p.finish().unwrap();
        assert_eq!(total, 600_000);
        let done = pieces(&dir);
        assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), done.len());
        let mut at = 0;
        for path in &done {
            assert_eq!(piece_ms(path).unwrap(), at, "each starts where the last ended");
            let len = ms_of(audio::load_for_whisper(path).unwrap().len());
            assert!(len <= 92_000, "a minute and a half, give or take the block it was in: {len}");
            at += len;
        }
        assert_eq!(at, 600_000);
        // The first ended in a pause, soon after half a minute.
        let first = piece_ms(&done[1]).unwrap();
        assert!((30_000..52_000).contains(&first) && first % 20_000 != 0, "{first}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn conversations_are_kept_closed_and_deleted_with_their_audio() {
        let (db, data, id) = setup("rt-store");
        assert!(list(&db.conn()).unwrap().is_empty(), "still being listened to");
        set_length(&db.conn(), id, 60_000).unwrap();
        stopped(&db.conn(), id, 50_000).unwrap();
        let c = get(&db.conn(), id).unwrap();
        assert_eq!((c.state.as_str(), c.ms), ("processing", 60_000));

        // A piece still waiting: not closed yet.
        let piece = write_piece(&audio_dir(&data, id), 0, &hush(1_000));
        assert!(finish_processed(&mut db.conn(), &data, &HashSet::new()).unwrap().is_empty());
        std::fs::remove_file(piece).unwrap();
        db.conn().execute("UPDATE conversations SET english_ms = 29000 WHERE id = ?1", [id]).unwrap();
        assert_eq!(finish_processed(&mut db.conn(), &data, &HashSet::new()).unwrap(), [id]);
        assert_eq!(get(&db.conn(), id).unwrap().state, "short", "under 30 s of English: nothing sent");
        assert!(!audio_dir(&data, id).exists());

        // Enough English goes to the AI, and counts as speaking once.
        let long = create(&db.conn(), 1_800_000_100).unwrap();
        stopped(&db.conn(), long, 600_000).unwrap();
        db.conn().execute("UPDATE conversations SET english_ms = 90500 WHERE id = ?1", [long]).unwrap();
        finish_processed(&mut db.conn(), &data, &HashSet::new()).unwrap();
        finish_processed(&mut db.conn(), &data, &HashSet::new()).unwrap();
        assert_eq!(get(&db.conn(), long).unwrap().state, "asking");
        let spoken: i64 = db.conn().query_row("SELECT SUM(seconds) FROM practice_days WHERE kind = 'speaking'", [], |r| r.get(0)).unwrap();
        assert_eq!(spoken, 29 + 90);
        assert_eq!(list(&db.conn()).unwrap().iter().map(|c| c.id).collect::<Vec<_>>(), [long, id]);
        assert_eq!(since(&db.conn(), 1_800_000_050).unwrap(), (1, 90_500));

        // Deleting takes the text and the audio with it, and the number isn't used again.
        std::fs::create_dir_all(audio_dir(&data, long)).unwrap();
        write_piece(&audio_dir(&data, long), 0, &hush(100));
        db.conn()
            .execute("INSERT INTO utterances (conversation_id, piece_ms, start_ms, end_ms, text, words) VALUES (?1, 0, 0, 1, 'x', '[]')", [long])
            .unwrap();
        delete(&db.conn(), &data, long).unwrap();
        assert!(get(&db.conn(), long).is_err() && !audio_dir(&data, long).exists());
        let rows: i64 = db.conn().query_row("SELECT COUNT(*) FROM utterances", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0);
        assert!(create(&db.conn(), 0).unwrap() > long);
        std::fs::remove_dir_all(data).ok();
    }

    #[test]
    fn what_a_crash_left_is_written_down_at_the_next_start() {
        let (db, data, id) = setup("rt-recover");
        let dir = audio_dir(&data, id);
        write_piece(&dir, 0, &two_languages());
        // The piece being written when the app quit: no sizes in its header yet.
        let mut w = WavWriter::create(&dir.join("10000.rec")).unwrap();
        w.write(&tone(3_000, 0.3)).unwrap();
        w.flush().unwrap();
        drop(w);
        // Audio of a conversation that is gone.
        std::fs::create_dir_all(audio_dir(&data, 99)).unwrap();
        write_piece(&audio_dir(&data, 99), 0, &hush(100));

        recover(&db.conn(), &data).unwrap();
        let c = get(&db.conn(), id).unwrap();
        assert_eq!((c.state.as_str(), c.ms), ("processing", 13_000));
        assert!(!audio_dir(&data, 99).exists());
        loop {
            // Its own statement, so the database is free again before the piece is worked through.
            let next = next_piece(&db.conn(), &data, &HashSet::new()).unwrap();
            let Some((id, path)) = next else { break };
            process_piece(&db, id, &path, &mut FakeEar::default()).unwrap();
        }
        assert_eq!(utterances(&db.conn(), id).unwrap().len(), 3);
        assert_eq!(finish_processed(&mut db.conn(), &data, &HashSet::new()).unwrap(), [id]);
        assert!(!dir.exists());
        std::fs::remove_dir_all(data).ok();
    }

    #[test]
    fn a_file_the_microphone_check_left_is_removed_at_the_start() {
        let db = Db::open_in_memory().unwrap();
        let data = temp_dir("rt-probe");
        let left = data.join("microphone-check.wav");
        std::fs::write(&left, b"audio from a check the app quit in").unwrap();
        recover(&db.conn(), &data).unwrap();
        assert!(!left.exists());
        std::fs::remove_dir_all(data).ok();
    }

    /// Makes a folder's files impossible to delete or rename (as a lock does on Windows), or possible again.
    #[cfg(unix)]
    fn lock(dir: &Path, locked: bool) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(if locked { 0o500 } else { 0o700 })).unwrap();
    }

    fn rows(db: &Db) -> i64 {
        db.conn().query_row("SELECT COUNT(*) FROM conversations", [], |r| r.get(0)).unwrap()
    }

    fn pass(db: &Db, data: &Path, backlog: &mut Backlog) -> Vec<i64> {
        work_through(db, data, backlog, &mut None, &|| Ok(FakeEar::default()), &|| {}).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn audio_that_cant_be_deleted_with_its_conversation_is_not_forgotten() {
        let (db, data, id) = setup("rt-orphan");
        let dir = audio_dir(&data, id);
        write_piece(&dir, 0, &hush(100));
        stopped(&db.conn(), id, 5_000).unwrap();
        lock(&dir, true);

        delete(&db.conn(), &data, id).unwrap();
        assert!(get(&db.conn(), id).is_err() && list(&db.conn()).unwrap().is_empty(), "gone for the learner");
        assert_eq!(since(&db.conn(), 0).unwrap(), (0, 0));
        assert_eq!(rows(&db), 1, "but noted while its audio is there");
        assert!(audio_stuck(&db.conn(), &data).unwrap());
        assert_eq!(next_piece(&db.conn(), &data, &HashSet::new()).unwrap(), None, "never written down");

        // Still locked at the next pass: nothing changes. Then it works, while the app runs.
        pass(&db, &data, &mut Backlog::default());
        assert!(dir.exists());
        lock(&dir, false);
        pass(&db, &data, &mut Backlog::default());
        assert!(!dir.exists() && !audio_stuck(&db.conn(), &data).unwrap());
        assert_eq!(rows(&db), 0);
        std::fs::remove_dir_all(data).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_piece_that_cant_be_deleted_is_not_worked_through_again_and_again() {
        let (db, data, id) = setup("rt-stuck");
        let dir = audio_dir(&data, id);
        write_piece(&dir, 0, &two_languages());
        stopped(&db.conn(), id, 10_000).unwrap();
        lock(&dir, true);
        let loads = std::cell::Cell::new(0);
        let mut backlog = Backlog::default();
        let load = || {
            loads.set(loads.get() + 1);
            Ok(FakeEar::default())
        };

        // The pass ends, the text is kept, and the conversation moves on.
        let mut ear = None;
        assert_eq!(work_through(&db, &data, &mut backlog, &mut ear, &load, &|| {}).unwrap(), [id]);
        assert_eq!(ear.as_ref().map(|e: &FakeEar| e.transcribed.len()), Some(2), "written down once");
        assert!(detail(&db.conn(), &data, id).unwrap().audio_left);
        assert!(audio_stuck(&db.conn(), &data).unwrap());
        work_through(&db, &data, &mut backlog, &mut ear, &load, &|| {}).unwrap();
        assert_eq!((loads.get(), ear.unwrap().transcribed.len()), (1, 2));

        lock(&dir, false);
        pass(&db, &data, &mut backlog);
        assert!(!detail(&db.conn(), &data, id).unwrap().audio_left && !dir.exists());
        assert!(backlog.held.is_empty());
        std::fs::remove_dir_all(data).ok();
    }

    #[test]
    fn a_piece_that_keeps_failing_is_tried_once_a_pass_then_dropped() {
        let (db, data, id) = setup("rt-failing");
        let piece = write_piece(&audio_dir(&data, id), 0, &two_languages());
        stopped(&db.conn(), id, 10_000).unwrap();
        let loads = std::cell::Cell::new(0);
        let mut backlog = Backlog::default();
        let mut ear = None;
        let load = || {
            loads.set(loads.get() + 1);
            Ok(FakeEar { broken: true, ..Default::default() })
        };
        for n in 1..=2 {
            assert!(work_through(&db, &data, &mut backlog, &mut ear, &load, &|| {}).unwrap().is_empty());
            assert_eq!(loads.get(), n);
            assert!(piece.exists());
            assert_eq!(get(&db.conn(), id).unwrap().error.as_deref(), Some(STOPPED_ON_AN_ERROR));
        }
        assert_eq!(work_through(&db, &data, &mut backlog, &mut ear, &load, &|| {}).unwrap(), [id]);
        assert!(!piece.exists());
        std::fs::remove_dir_all(data).ok();
    }

    #[test]
    fn audio_whose_text_cant_be_kept_waits_as_long_as_it_takes() {
        let (db, data, id) = setup("rt-full");
        let piece = write_piece(&audio_dir(&data, id), 0, &two_languages());
        stopped(&db.conn(), id, 10_000).unwrap();
        db.conn().execute_batch("CREATE TRIGGER full BEFORE INSERT ON utterances BEGIN SELECT RAISE(ABORT, 'disk full'); END").unwrap();
        let (mut backlog, mut ear) = (Backlog::default(), None);
        let load = || Ok(FakeEar::default());
        for _ in 0..5 {
            assert!(work_through(&db, &data, &mut backlog, &mut ear, &load, &|| {}).unwrap().is_empty());
            assert!(piece.exists());
            assert_eq!(get(&db.conn(), id).unwrap().error.as_deref(), Some(CANT_SAVE));
        }
        db.conn().execute_batch("DROP TRIGGER full").unwrap();
        assert_eq!(work_through(&db, &data, &mut backlog, &mut ear, &load, &|| {}).unwrap(), [id]);
        assert!(!piece.exists());
        assert_eq!(utterances(&db.conn(), id).unwrap().len(), 2);
        std::fs::remove_dir_all(data).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_piece_left_half_written_is_completed_while_the_app_runs() {
        use recorder::Output;
        let (db, data, id) = setup("rt-half");
        let dir = audio_dir(&data, id);
        let mut p = Box::new(Pieces::create(dir.clone(), || {}).unwrap());
        p.write(&two_languages()).unwrap();
        // The rename at Stop fails, leaving the .rec behind.
        lock(&dir, true);
        assert!(p.finish().is_err());
        assert_eq!((files(&dir, "rec").len(), pieces(&dir).len()), (1, 0));
        stopped(&db.conn(), id, 10_000).unwrap();

        // Not closed without it; the page says why.
        let mut backlog = Backlog::default();
        assert!(pass(&db, &data, &mut backlog).is_empty());
        let c = get(&db.conn(), id).unwrap();
        assert_eq!((c.state.as_str(), c.error.as_deref()), ("processing", Some(CANT_SAVE)));
        assert!(detail(&db.conn(), &data, id).unwrap().audio_left);

        // Once the disk lets it, the next pass writes it down and closes the conversation.
        lock(&dir, false);
        assert_eq!(pass(&db, &data, &mut backlog), [id]);
        let d = detail(&db.conn(), &data, id).unwrap();
        assert_eq!((utterances(&db.conn(), id).unwrap().len(), d.audio_left, d.conversation.error), (2, false, None));
        std::fs::remove_dir_all(data).ok();
    }
}
