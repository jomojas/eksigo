//! Speak (DESIGN.md section 2, "Speak: retell what you heard"; designs D21–D25): the learner retells an episode out
//! loud, part by part, and the AI marks each recording.
//!
//! - **Parts by topic.** Once the whole transcript is ready, the AI is sent the numbered sentences with their times
//!   (ads marked in dictation left out) and answers with where each part starts and a short title. Kept, so a long
//!   episode spends the learner's AI on it once.
//! - **Expressions.** 8–10 for each part, asked for when the part is first opened and kept (per language, since
//!   their meanings are in the learner's language).
//! - **Tries.** Each recording is a WAV file in the data folder (recorder.rs). On Submit it is written down word for
//!   word by Whisper on this computer, with a prompt of uncorrected learner speech so mistakes stay in, and only the
//!   text goes to the AI. Every submitted try is kept with its feedback; the next feedback says what improved.
//! - Recordings go when the episode's audio is cleaned up (`remove_recordings`).

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    ai::{self, AiError, Ask},
    audio,
    db::Db,
    sentences::Word,
    transcribe::{self, Engine, ShouldStop, StoredSentence},
};

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A part shorter than this is joined to the one before (the AI is asked for about 10 minutes or more).
const MIN_PART_MS: i64 = 5 * 60_000;
/// Listen left this far into a part counts as having heard it.
const HEARD_IN_LISTEN_MS: i64 = 60_000;
/// Fewer words than this isn't a retelling to mark.
const MIN_WORDS: usize = 5;
/// What Whisper is shown before the recording: uncorrected learner speech, so it writes down what was said rather
/// than tidying it (tested: it keeps "he go", "he don't", "two book").
pub const LEARNER_PROMPT: &str = "Um, uh, so I, I goed there and he don't like it, you know, he buyed two book.";

// ---------------------------------------------------------------- parts

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// From 0; shown from 1.
    pub part: i64,
    pub first: i64,
    pub last: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub title: String,
    /// "dictation" or "listen", when some of it was heard; None: *Not heard yet*.
    pub heard: Option<&'static str>,
    /// When it was last dictated.
    pub heard_at: Option<i64>,
    /// Recordings submitted or waiting.
    pub tries: i64,
    pub last_try_at: Option<i64>,
    /// The last recording hasn't been submitted.
    pub unsent: bool,
    /// Suggested expressions, once asked for (in any language).
    pub expressions: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Parts {
    pub parts: Vec<Part>,
    /// Where each ad stretch marked in dictation starts, left out of the split.
    pub ads_ms: Vec<i64>,
    /// Recorded for this episode, in seconds.
    pub spoken_seconds: i64,
}

/// A part as the split makes it.
#[derive(Debug, Clone, PartialEq)]
pub struct NewPart {
    pub first: i64,
    pub last: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub title: String,
}

/// Sentences marked as ads in any dictation of the item.
pub fn ad_sentences(conn: &Connection, item_id: i64) -> Result<HashSet<i64>> {
    let mut st = conn.prepare("SELECT DISTINCT a.idx FROM answers a JOIN attempts t ON t.id = a.attempt_id WHERE t.item_id = ?1 AND a.kind = 'ad'")?;
    let rows = st.query_map([item_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Where each run of ad sentences starts.
fn ad_starts(sentences: &[StoredSentence], ads: &HashSet<i64>) -> Vec<i64> {
    let mut out = Vec::new();
    let mut prev = false;
    for s in sentences {
        let ad = ads.contains(&s.idx);
        if ad && !prev {
            out.push(s.start_ms);
        }
        prev = ad;
    }
    out
}

pub fn parts(conn: &Connection, item_id: i64) -> Result<Parts> {
    let listen_ms: i64 = conn.query_row("SELECT listen_ms FROM items WHERE id = ?1", [item_id], |r| r.get(0)).optional()?.unwrap_or(0);
    let mut st = conn.prepare(
        "SELECT p.part, p.first, p.last, p.start_ms, p.end_ms, p.title,
                (SELECT MAX(a.answered_at) FROM answers a JOIN attempts t ON t.id = a.attempt_id
                  WHERE t.item_id = p.item_id AND a.idx BETWEEN p.first AND p.last AND a.kind IN ('typed', 'known')),
                (SELECT COUNT(*) FROM speak_tries s WHERE s.item_id = p.item_id AND s.part = p.part AND s.state != 'recorded'),
                (SELECT MAX(recorded_at) FROM speak_tries s WHERE s.item_id = p.item_id AND s.part = p.part AND s.state != 'recorded'),
                (SELECT json FROM speak_expressions e WHERE e.item_id = p.item_id AND e.part = p.part ORDER BY created DESC LIMIT 1),
                COALESCE((SELECT s.state = 'recorded' FROM speak_tries s WHERE s.item_id = p.item_id AND s.part = p.part ORDER BY s.id DESC LIMIT 1), 0)
         FROM speak_parts p WHERE p.item_id = ?1 ORDER BY p.part",
    )?;
    let parts = st
        .query_map([item_id], |r| {
            let start_ms: i64 = r.get(3)?;
            let heard_at: Option<i64> = r.get(6)?;
            let expressions: Option<String> = r.get(9)?;
            let heard = if heard_at.is_some() {
                Some("dictation")
            } else if listen_ms >= start_ms + HEARD_IN_LISTEN_MS {
                Some("listen")
            } else {
                None
            };
            Ok(Part {
                part: r.get(0)?,
                first: r.get(1)?,
                last: r.get(2)?,
                start_ms,
                end_ms: r.get(4)?,
                title: r.get(5)?,
                heard,
                heard_at,
                tries: r.get(7)?,
                last_try_at: r.get(8)?,
                unsent: r.get(10)?,
                expressions: expressions.and_then(|j| serde_json::from_str::<Vec<Expression>>(&j).ok()).map_or(0, |e| e.len() as i64),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let sentences = transcribe::sentences(conn, item_id)?;
    let ads_ms = ad_starts(&sentences, &ad_sentences(conn, item_id)?);
    let spoken_ms: i64 = conn.query_row("SELECT COALESCE(SUM(ms), 0) FROM speak_tries WHERE item_id = ?1", [item_id], |r| r.get(0))?;
    Ok(Parts { parts, ads_ms, spoken_seconds: spoken_ms / 1000 })
}

pub fn part(conn: &Connection, item_id: i64, part: i64) -> Result<Part> {
    parts(conn, item_id)?.parts.into_iter().find(|p| p.part == part).ok_or_else(|| anyhow!("That part isn't there any more."))
}

pub fn save_parts(conn: &Connection, item_id: i64, parts: &[NewPart]) -> Result<()> {
    conn.execute("DELETE FROM speak_parts WHERE item_id = ?1", [item_id])?;
    let t = now();
    for (i, p) in parts.iter().enumerate() {
        conn.execute(
            "INSERT INTO speak_parts (item_id, part, first, last, start_ms, end_ms, title, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![item_id, i as i64, p.first, p.last, p.start_ms, p.end_ms, p.title, t],
        )?;
    }
    Ok(())
}

fn clock(ms: i64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The transcript as the split sees it: "12 [3:05] text", numbered from 1, ads left out.
fn split_input(title: &str, sentences: &[StoredSentence], ads: &HashSet<i64>) -> String {
    let mut out = format!("Episode: {title}\nLength: {}\n\n", clock(sentences.last().map_or(0, |s| s.end_ms)));
    for s in sentences.iter().filter(|s| !ads.contains(&s.idx)) {
        out.push_str(&format!("{} [{}] {}\n", s.idx + 1, clock(s.start_ms), s.text));
    }
    out
}

#[derive(Debug, Clone, Deserialize)]
struct SplitAnswer {
    parts: Vec<SplitPart>,
}

#[derive(Debug, Clone, Deserialize)]
struct SplitPart {
    /// The number of the sentence it starts with, from 1.
    start: i64,
    #[serde(default)]
    title: String,
}

/// The parts from the AI's answer, checked: they start at sentences that exist, in order, cover the whole episode
/// from its first sentence, never cut a sentence, and are joined to the one before when too short.
fn parts_from(answer: &SplitAnswer, sentences: &[StoredSentence], ads: &HashSet<i64>) -> Vec<NewPart> {
    let kept: Vec<&StoredSentence> = sentences.iter().filter(|s| !ads.contains(&s.idx)).collect();
    let (Some(first), Some(last)) = (kept.first(), kept.last()) else { return Vec::new() };
    let mut starts: Vec<(i64, String)> = answer
        .parts
        .iter()
        .filter_map(|p| {
            let idx = p.start - 1;
            // A start in an ad moves to the next sentence that isn't one.
            let s = sentences.iter().find(|s| s.idx >= idx && !ads.contains(&s.idx))?;
            Some((s.idx, p.title.trim().to_string()))
        })
        .collect();
    starts.sort_by_key(|s| s.0);
    starts.dedup_by_key(|s| s.0);
    if starts.first().is_none_or(|s| s.0 != first.idx) {
        let title = if starts.first().is_some_and(|s| s.0 > first.idx) { String::new() } else { starts.first().map(|s| s.1.clone()).unwrap_or_default() };
        starts.retain(|s| s.0 > first.idx);
        starts.insert(0, (first.idx, title));
    }
    let time = |idx: i64| sentences.iter().find(|s| s.idx == idx).map(|s| (s.start_ms, s.end_ms)).unwrap_or((0, 0));
    let mut parts: Vec<NewPart> = starts
        .iter()
        .enumerate()
        .map(|(i, (from, title))| {
            let to = starts.get(i + 1).map_or(last.idx, |n| kept.iter().rev().find(|s| s.idx < n.0).map_or(*from, |s| s.idx));
            NewPart { first: *from, last: to, start_ms: time(*from).0, end_ms: time(to).1, title: title.clone() }
        })
        .collect();
    // Too short: joined to the part before (the first, to the next).
    let mut i = 0;
    while parts.len() > 1 && i < parts.len() {
        if parts[i].end_ms - parts[i].start_ms >= MIN_PART_MS {
            i += 1;
            continue;
        }
        if i == 0 {
            let p = parts.remove(0);
            parts[0].first = p.first;
            parts[0].start_ms = p.start_ms;
            if parts[0].title.is_empty() {
                parts[0].title = p.title;
            }
        } else {
            let p = parts.remove(i);
            parts[i - 1].last = p.last;
            parts[i - 1].end_ms = p.end_ms;
        }
    }
    for (i, p) in parts.iter_mut().enumerate() {
        if p.title.is_empty() {
            p.title = format!("Part {}", i + 1);
        }
        p.title = p.title.chars().take(120).collect();
    }
    parts
}

/// One split at a time: a second request waits and then finds the parts made by the first.
static SPLITTING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

/// Splits the episode into parts by topic, once: the parts that are kept, or the AI is asked.
pub async fn split(db: &Db, item_id: i64) -> Result<Parts, AiError> {
    let _one = SPLITTING.lock().await;
    let (input, sentences, ads) = {
        let conn = db.conn();
        let existing = parts(&conn, item_id)?;
        if !existing.parts.is_empty() {
            return Ok(existing);
        }
        if transcribe::status(&conn, item_id)?.state != "done" {
            return Err(AiError::Failed("The episode is still being written out. Speak opens when it's done.".into()));
        }
        let sentences = transcribe::sentences(&conn, item_id)?;
        let ads = ad_sentences(&conn, item_id)?;
        if sentences.iter().all(|s| ads.contains(&s.idx)) {
            return Err(AiError::Failed("This episode has no sentences to retell.".into()));
        }
        let title: String = conn.query_row("SELECT title FROM items WHERE id = ?1", [item_id], |r| r.get(0)).unwrap_or_default();
        (split_input(&title, &sentences, &ads), sentences, ads)
    };
    let answer: SplitAnswer = ai::json_in(&ai::ask(db, &Ask::new("speak-parts", "en", input), &|_| {}).await?)?;
    let new = parts_from(&answer, &sentences, &ads);
    if new.is_empty() {
        return Err(AiError::Failed("The AI's answer wasn't in the expected form. Try again.".into()));
    }
    let conn = db.conn();
    save_parts(&conn, item_id, &new)?;
    Ok(parts(&conn, item_id)?)
}

// ---------------------------------------------------------------- expressions

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Expression {
    pub text: String,
    /// In the learner's language.
    pub meaning: String,
    /// Said in the episode (▶ as said); otherwise *also natural*, the AI's own.
    pub from_episode: bool,
    /// The sentence it's in, for one from the episode.
    pub idx: Option<i64>,
    /// The sentence it's in, or the AI's example.
    pub sentence: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct ExpressionsAnswer {
    expressions: Vec<RawExpression>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawExpression {
    text: String,
    #[serde(default)]
    meaning: String,
    #[serde(default)]
    from_episode: bool,
    #[serde(default)]
    sentence: i64,
    #[serde(default)]
    example: String,
}

fn plain(text: &str) -> String {
    format!(" {} ", crate::dictionary::tokens(text).join(" "))
}

/// Whether `expression` is in `sentence`, loosely: its words in order, leaving out "(that)", "…", "someone" and
/// the like, and allowing other forms of a verb ("wears off" for "wear off").
fn appears_in(expression: &str, sentence: &str) -> bool {
    let words: Vec<String> = crate::dictionary::tokens(&expression.replace(['(', ')', '…'], " "))
        .into_iter()
        .filter(|w| !["someone", "somebody", "something", "sb", "sth", "one's", "you", "your"].contains(&w.as_str()))
        .collect();
    if words.is_empty() {
        return false;
    }
    let hay: Vec<String> = crate::dictionary::tokens(sentence);
    let stem = |w: &str| w.chars().take(w.chars().count().saturating_sub(2).max(3)).collect::<String>();
    let mut at = 0;
    for w in &words {
        match hay[at..].iter().position(|h| h == w || (w.chars().count() > 3 && h.starts_with(&stem(w)))) {
            Some(p) => at += p + 1,
            None => return false,
        }
    }
    true
}

/// The AI's expressions, checked against the part: one *from the episode* points at a sentence of the part that
/// has it (found again when the number is wrong), else it becomes *also natural*. At most ten, no repeats.
fn expressions_from(answer: ExpressionsAnswer, part: &[StoredSentence]) -> Vec<Expression> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for e in answer.expressions {
        let text = e.text.trim().to_string();
        if text.is_empty() || !seen.insert(plain(&text)) {
            continue;
        }
        let found = if e.from_episode {
            part.iter().find(|s| s.idx == e.sentence - 1 && appears_in(&text, &s.text)).or_else(|| part.iter().find(|s| appears_in(&text, &s.text)))
        } else {
            None
        };
        out.push(match found {
            Some(s) => Expression { text, meaning: e.meaning.trim().into(), from_episode: true, idx: Some(s.idx), sentence: s.text.clone(), start_ms: s.start_ms, end_ms: s.end_ms },
            None => Expression { text, meaning: e.meaning.trim().into(), from_episode: false, idx: None, sentence: e.example.trim().into(), start_ms: 0, end_ms: 0 },
        });
        if out.len() == 10 {
            break;
        }
    }
    // From the episode first, as on the page.
    out.sort_by_key(|e| !e.from_episode);
    out
}

pub fn stored_expressions(conn: &Connection, item_id: i64, part: i64, lang: &str) -> Result<Option<Vec<Expression>>> {
    let json: Option<String> =
        conn.query_row("SELECT json FROM speak_expressions WHERE item_id = ?1 AND part = ?2 AND lang = ?3", params![item_id, part, lang], |r| r.get(0)).optional()?;
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
}

fn save_expressions(conn: &Connection, item_id: i64, part: i64, lang: &str, list: &[Expression]) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO speak_expressions (item_id, part, lang, json, created) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![item_id, part, lang, serde_json::to_string(list)?, now()],
    )?;
    Ok(())
}

/// The sentences of a part, ads left out.
fn part_sentences(conn: &Connection, item_id: i64, p: &Part) -> Result<Vec<StoredSentence>> {
    let ads = ad_sentences(conn, item_id)?;
    Ok(transcribe::sentences(conn, item_id)?.into_iter().filter(|s| s.idx >= p.first && s.idx <= p.last && !ads.contains(&s.idx)).collect())
}

fn numbered(sentences: &[StoredSentence]) -> String {
    sentences.iter().map(|s| format!("{} {}", s.idx + 1, s.text)).collect::<Vec<_>>().join("\n")
}

static SUGGESTING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

/// The part's suggested expressions: kept ones, or asked for now and kept.
pub async fn expressions(db: &Db, lang: &str, item_id: i64, part: i64) -> Result<Vec<Expression>, AiError> {
    let _one = SUGGESTING.lock().await;
    let (input, sentences) = {
        let conn = db.conn();
        if let Some(list) = stored_expressions(&conn, item_id, part, lang)? {
            return Ok(list);
        }
        let p = self::part(&conn, item_id, part)?;
        let sentences = part_sentences(&conn, item_id, &p)?;
        (format!("Part: {}\n\n{}", p.title, numbered(&sentences)), sentences)
    };
    let answer: ExpressionsAnswer = ai::json_in(&ai::ask(db, &Ask::new("speak-expressions", lang, input), &|_| {}).await?)?;
    let list = expressions_from(answer, &sentences);
    if list.is_empty() {
        return Err(AiError::Failed("The AI's answer wasn't in the expected form. Try again.".into()));
    }
    save_expressions(&db.conn(), item_id, part, lang, &list)?;
    Ok(list)
}

// ---------------------------------------------------------------- tries

/// Try ids currently being submitted (written down or marked): at most one at a time per try.
#[derive(Default)]
pub struct Submitting(Mutex<HashSet<i64>>);

pub struct SubmitGuard<'a> {
    set: &'a Mutex<HashSet<i64>>,
    id: i64,
}

impl Drop for SubmitGuard<'_> {
    fn drop(&mut self) {
        self.set.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.id);
    }
}

impl Submitting {
    /// Claims `id` for submission until the guard is dropped; refuses a second concurrent submit of the same try.
    pub fn claim(&self, id: i64) -> Result<SubmitGuard<'_>> {
        let mut set = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !set.insert(id) {
            return Err(anyhow!("This recording is already being submitted."));
        }
        Ok(SubmitGuard { set: &self.0, id })
    }
}

/// One recording of a part.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Try {
    pub id: i64,
    pub item_id: i64,
    pub part: i64,
    /// Its number among the tries at this part, from 1.
    pub n: i64,
    pub recorded_at: i64,
    pub ms: i64,
    /// The recording; None once it has been removed.
    pub path: Option<String>,
    /// "recorded" (not submitted), "written" (written down; feedback still to ask: *Submit later*) or "done".
    pub state: String,
    pub text: Option<String>,
    pub feedback: Option<Feedback>,
    pub submitted_at: Option<i64>,
    /// The suggested expressions shown when this try was recorded; None for older tries.
    pub expressions: Option<Vec<Expression>>,
}

/// Where recordings of an item are kept.
/// A new file for a recording of a part. Its name says which part it's of, for a recording found after a crash.
pub fn new_recording(data_dir: &Path, item_id: i64, part: i64) -> PathBuf {
    recordings_dir(data_dir, item_id).join(format!("{}-p{part}.wav", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")))
}

/// The part in a recording's name.
fn part_of(file: &Path) -> Option<i64> {
    file.file_stem()?.to_str()?.rsplit_once("-p")?.1.parse().ok()
}

pub fn recordings_dir(data_dir: &Path, item_id: i64) -> PathBuf {
    data_dir.join("speaking").join(item_id.to_string())
}

pub fn add_try(conn: &Connection, item_id: i64, part: i64, file: &str, ms: i64, expressions: Option<&[Expression]>) -> Result<i64> {
    let expressions = expressions.map(serde_json::to_string).transpose()?;
    conn.execute(
        "INSERT INTO speak_tries (item_id, part, recorded_at, ms, file, state, expressions) VALUES (?1, ?2, ?3, ?4, ?5, 'recorded', ?6)",
        params![item_id, part, now(), ms, file, expressions],
    )?;
    Ok(conn.last_insert_rowid())
}

const TRY_COLUMNS: &str = "id, item_id, part, recorded_at, ms, file, state, text, feedback, submitted_at, expressions,
    (SELECT COUNT(*) FROM speak_tries o WHERE o.item_id = t.item_id AND o.part = t.part AND o.id <= t.id)";

fn try_from(r: &rusqlite::Row, data_dir: &Path) -> rusqlite::Result<Try> {
    let item_id: i64 = r.get(1)?;
    let file: Option<String> = r.get(5)?;
    let feedback: Option<String> = r.get(8)?;
    let expressions: Option<String> = r.get(10)?;
    Ok(Try {
        id: r.get(0)?,
        item_id,
        part: r.get(2)?,
        recorded_at: r.get(3)?,
        ms: r.get(4)?,
        path: file.map(|f| recordings_dir(data_dir, item_id).join(f).display().to_string()),
        state: r.get(6)?,
        text: r.get(7)?,
        feedback: feedback.and_then(|f| serde_json::from_str(&f).ok()),
        submitted_at: r.get(9)?,
        expressions: expressions.and_then(|e| serde_json::from_str(&e).ok()),
        n: r.get(11)?,
    })
}

pub fn get_try(conn: &Connection, data_dir: &Path, id: i64) -> Result<Try> {
    conn.query_row(&format!("SELECT {TRY_COLUMNS} FROM speak_tries t WHERE id = ?1"), [id], |r| try_from(r, data_dir))
        .optional()?
        .ok_or_else(|| anyhow!("That recording isn't there any more."))
}

/// The tries at a part, newest first.
pub fn tries(conn: &Connection, data_dir: &Path, item_id: i64, part: i64) -> Result<Vec<Try>> {
    let mut st = conn.prepare(&format!("SELECT {TRY_COLUMNS} FROM speak_tries t WHERE item_id = ?1 AND part = ?2 ORDER BY id DESC"))?;
    let rows = st.query_map(params![item_id, part], |r| try_from(r, data_dir))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

const NOT_DELETED: &str = "The recording couldn't be deleted. Try again in a moment.";

/// Deletes with `delete`, trying for half a second: Windows keeps a file that is open, and the player may have only just
/// been told to stop.
fn delete_soon(delete: impl Fn() -> std::io::Result<()>) -> Result<()> {
    for tries_left in (0..5).rev() {
        match delete() {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                if tries_left == 0 {
                    eprintln!("deleting a recording: {e}");
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(125));
            }
            _ => return Ok(()),
        }
    }
    Err(anyhow!(NOT_DELETED))
}

/// Discards a try that wasn't submitted. Its file goes first: one left behind (Windows keeps a file that is open)
/// would be found on the next start and become a try again.
pub fn discard(conn: &Connection, data_dir: &Path, id: i64) -> Result<()> {
    let t = get_try(conn, data_dir, id)?;
    if t.state == "done" {
        return Err(anyhow!("A recording with feedback is kept."));
    }
    if let Some(path) = t.path {
        delete_soon(|| std::fs::remove_file(&path))?;
    }
    conn.execute("DELETE FROM speak_tries WHERE id = ?1", [id])?;
    Ok(())
}

fn set_written(conn: &Connection, id: i64, words: &[Word]) -> Result<bool> {
    let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    let json: Vec<(i64, i64, &str)> = words.iter().map(|w| (w.start_ms, w.end_ms, w.text.as_str())).collect();
    let changed = conn.execute(
        "UPDATE speak_tries SET state = 'written', text = ?2, words = ?3, submitted_at = ?4 WHERE id = ?1 AND state = 'recorded'",
        params![id, text, serde_json::to_string(&json)?, now()],
    )?;
    Ok(changed > 0)
}

fn words_of(conn: &Connection, id: i64) -> Result<Vec<Word>> {
    let json: Option<String> = conn.query_row("SELECT words FROM speak_tries WHERE id = ?1", [id], |r| r.get(0))?;
    let raw: Vec<(i64, i64, String)> = json.map(|j| serde_json::from_str(&j)).transpose()?.unwrap_or_default();
    Ok(raw.into_iter().map(|(start_ms, end_ms, text)| Word { start_ms, end_ms, text }).collect())
}

/// Writes a recording down word for word with Whisper, the mistakes kept. Slow: run it off the main thread.
pub fn write_down(model: &Path, wav: &Path) -> Result<Vec<Word>> {
    let engine = Engine::load(model, "speak")?;
    let mut state = engine.state()?;
    let samples = audio::load_for_whisper(wav)?;
    let never: ShouldStop = Arc::new(|| false);
    engine.words(&mut state, &samples, 0, LEARNER_PROMPT, &never)
}

/// Keeps what Whisper wrote down for a try, only while it is still `recorded`.
pub fn save_written(conn: &Connection, id: i64, words: &[Word]) -> Result<bool> {
    set_written(conn, id, words)
}

/// Removes the recordings of an item (its audio was cleaned up or it left the Library). The tries' rows go with
/// the item, or stay without their files.
pub fn remove_recordings(conn: &Connection, data_dir: &Path, item_id: i64) -> Result<()> {
    let dir = recordings_dir(data_dir, item_id);
    delete_soon(|| std::fs::remove_dir_all(&dir))?;
    conn.execute("UPDATE speak_tries SET file = NULL WHERE item_id = ?1", [item_id])?;
    Ok(())
}

/// On start: recordings left behind by items no longer in the Library are removed. A recording that isn't a try yet
/// (Eksigo crashed while recording, or the disk was too full to add it) becomes one now. Returns how many files or
/// folders were removed.
pub fn tidy_recordings(conn: &Connection, data_dir: &Path) -> Result<usize> {
    let root = data_dir.join("speaking");
    let Ok(dirs) = std::fs::read_dir(&root) else { return Ok(0) };
    let mut removed = 0;
    for d in dirs.flatten() {
        let Some(item_id) = d.file_name().to_str().and_then(|n| n.parse::<i64>().ok()) else { continue };
        let exists: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM items WHERE id = ?1)", [item_id], |r| r.get(0))?;
        // One file that can't be removed must not keep the recordings after it from being found.
        if !exists {
            match std::fs::remove_dir_all(d.path()) {
                Ok(()) => removed += 1,
                Err(e) => eprintln!("removing {}: {e}", d.path().display()),
            }
            continue;
        }
        let mut st = conn.prepare("SELECT file FROM speak_tries WHERE item_id = ?1 AND file IS NOT NULL")?;
        let kept: HashSet<String> = st.query_map([item_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if kept.contains(&name) {
                continue;
            }
            match recover(conn, item_id, &f.path(), &name) {
                Ok(true) => {}
                Ok(false) => match std::fs::remove_file(f.path()) {
                    Ok(()) => removed += 1,
                    Err(e) => eprintln!("removing the recording {name}: {e}"),
                },
                // Still no room: it waits for the next start.
                Err(e) => eprintln!("keeping the recording {name}: {e:#}"),
            }
        }
    }
    Ok(removed)
}

/// Makes a try of a recording that isn't one yet; false when there's nothing in it.
fn recover(conn: &Connection, item_id: i64, path: &Path, name: &str) -> Result<bool> {
    let Some(part) = part_of(path) else { return Ok(false) };
    let at: chrono::DateTime<chrono::Local> = std::fs::metadata(path)?.modified()?.into();
    let ms = crate::recorder::repair(path)?;
    if ms < 1_000 {
        return Ok(false);
    }
    let id = add_try(conn, item_id, part, name, ms, None)?;
    conn.execute("UPDATE speak_tries SET recorded_at = ?2 WHERE id = ?1", params![id, at.timestamp()])?;
    crate::activity::add(conn, &at.format("%Y-%m-%d").to_string(), "speaking", (ms / 1000).min(4 * 3600))?;
    Ok(true)
}

// ---------------------------------------------------------------- feedback

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Feedback {
    #[serde(default)]
    pub summary: String,
    /// What improved since the last try, and what is still the same; empty for a first try.
    #[serde(default)]
    pub improved: String,
    #[serde(default)]
    pub grammar: Vec<Fix>,
    #[serde(default)]
    pub natural: Vec<Fix>,
    #[serde(default)]
    pub expressions: Vec<Used>,
    #[serde(default)]
    pub left_out: Vec<Point>,
    /// Their retelling as a native speaker would say it, the suggested expressions in ⟦ ⟧.
    #[serde(default)]
    pub revised: String,
}

/// A mistake or an unnatural expression: what they said (the wrong words in ⟦ ⟧), the better version (the changed
/// words in ⟦ ⟧), and why.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Fix {
    #[serde(default)]
    pub said: String,
    #[serde(default)]
    pub fix: String,
    #[serde(default)]
    pub why: String,
    /// Where it is in the recording, for ▶.
    #[serde(default)]
    pub at_ms: Option<i64>,
    #[serde(default)]
    pub end_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Used {
    pub text: String,
    /// "well", "notQuite" or "notUsed".
    #[serde(default, rename = "use")]
    pub usage: String,
    #[serde(default)]
    pub quote: String,
    #[serde(default)]
    pub at_ms: Option<i64>,
    #[serde(default)]
    pub end_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub point: String,
    /// The sentence number the AI gave (from 1); kept to show where in the episode.
    #[serde(default)]
    pub sentence: i64,
    /// Where it is said in the episode.
    #[serde(default)]
    pub ms: Option<i64>,
}

fn unmarked(s: &str) -> String {
    s.replace(['⟦', '⟧'], "")
}

/// Where words are in the recording: the stretch of the written-down words that matches them best, when at least
/// half of them (and two, for longer ones) are there in order.
pub fn locate(said: &str, words: &[Word]) -> Option<(i64, i64)> {
    let want = crate::dictionary::tokens(&unmarked(said).replace('…', " "));
    if want.is_empty() || words.is_empty() {
        return None;
    }
    let have: Vec<String> = words.iter().map(|w| crate::dictionary::tokens(&w.text).join(" ")).collect();
    let mut best: Option<(usize, usize)> = None; // (score, start)
    for start in 0..have.len() {
        let score = want.iter().zip(&have[start..]).filter(|(a, b)| a == b).count();
        if score > 0 && best.is_none_or(|(s, _)| score > s) {
            best = Some((score, start));
        }
    }
    let (score, start) = best?;
    let needed = want.len().div_ceil(2).max(want.len().min(2));
    if score < needed {
        return None;
    }
    let end = (start + want.len()).min(words.len()) - 1;
    Some((words[start].start_ms, words[end].end_ms))
}

/// The AI's feedback, made to fit: the reasons in place, every suggested expression marked (those it left out as
/// not used), used ones first, and each mistake and expression located in the recording.
fn finish_feedback(mut f: Feedback, expressions: &[Expression], words: &[Word], part: &[StoredSentence]) -> Feedback {
    f.grammar.retain(|g| !g.said.trim().is_empty() && !g.fix.trim().is_empty());
    f.natural.retain(|g| !g.said.trim().is_empty() && !g.fix.trim().is_empty());
    for g in f.grammar.iter_mut().chain(f.natural.iter_mut()) {
        if let Some((a, b)) = locate(&g.said, words) {
            g.at_ms = Some(a);
            g.end_ms = Some(b);
        }
    }
    let mut used = Vec::new();
    for e in expressions {
        let got = f.expressions.iter().find(|u| plain(&u.text) == plain(&e.text));
        let mut u = got.cloned().unwrap_or_default();
        u.text = e.text.clone();
        u.usage = match u.usage.as_str() {
            "well" | "notQuite" => u.usage.clone(),
            _ => "notUsed".into(),
        };
        if u.usage == "notUsed" {
            u.quote.clear();
        } else if let Some((a, b)) = locate(&u.quote, words) {
            u.at_ms = Some(a);
            u.end_ms = Some(b);
        }
        used.push(u);
    }
    used.sort_by_key(|u| match u.usage.as_str() {
        "well" => 0,
        "notQuite" => 1,
        _ => 2,
    });
    f.expressions = used;
    f.left_out.retain(|p| !p.point.trim().is_empty());
    for p in &mut f.left_out {
        p.ms = part.iter().find(|s| s.idx == p.sentence - 1).map(|s| s.start_ms);
    }
    f
}

fn fixes_as_text(f: &Feedback) -> String {
    f.grammar.iter().chain(&f.natural).map(|g| format!("  {} → {}", unmarked(&g.said), unmarked(&g.fix))).collect::<Vec<_>>().join("\n")
}

/// Parses and checks the AI's feedback: an empty or unrelated answer (with no summary or revised version) is rejected
/// so it isn't stored as perfect feedback.
fn parse_feedback(answer: &str) -> Result<Feedback, AiError> {
    let raw: Feedback = ai::json_in(answer)?;
    if raw.summary.trim().is_empty() || raw.revised.trim().is_empty() {
        return Err(AiError::Failed("The AI's answer wasn't in the expected form. Try again.".into()));
    }
    Ok(raw)
}

fn save_feedback(conn: &Connection, id: i64, feedback: &Feedback, lang: &str) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE speak_tries SET state = 'done', feedback = ?2, lang = ?3 WHERE id = ?1 AND state != 'done'",
        params![id, serde_json::to_string(feedback)?, lang],
    )?;
    Ok(changed > 0)
}

/// The expressions to check a try against: the ones saved with it, falling back to the part's stored list only when
/// the try has none.
fn expressions_for_try(conn: &Connection, t: &Try, lang: &str) -> Result<Vec<Expression>> {
    match &t.expressions {
        Some(list) => Ok(list.clone()),
        None => Ok(stored_expressions(conn, t.item_id, t.part, lang)?.unwrap_or_default()),
    }
}

/// Earlier tries that go to the AI with a new one: the last two with feedback, oldest first.
const EARLIER: usize = 2;

/// Asks for the feedback on a try that has been written down, and keeps it.
pub async fn feedback(db: &Db, submitting: &Submitting, data_dir: &Path, lang: &str, id: i64) -> Result<Try, AiError> {
    let _claim = submitting.claim(id).map_err(|e| AiError::Failed(format!("{e:#}")))?;
    let (input, expressions, words, sentences) = {
        let conn = db.conn();
        let t = get_try(&conn, data_dir, id)?;
        if t.state == "done" {
            return Ok(t);
        }
        let text = t.text.clone().filter(|_| t.state != "recorded").ok_or_else(|| AiError::Failed("The recording isn't written down yet.".into()))?;
        if crate::dictionary::tokens(&text).len() < MIN_WORDS {
            return Err(AiError::Failed("The recording has almost no words in it. Discard it and record again, a little closer to the microphone.".into()));
        }
        let p = part(&conn, t.item_id, t.part)?;
        let sentences = part_sentences(&conn, t.item_id, &p)?;
        let expressions = expressions_for_try(&conn, &t, lang)?;
        let title: String = conn.query_row("SELECT title FROM items WHERE id = ?1", [t.item_id], |r| r.get(0)).unwrap_or_default();
        let mut input = format!("Episode: {title}\nPart: {}\n\nThe part's transcript:\n{}\n\n", p.title, numbered(&sentences));
        if !expressions.is_empty() {
            input.push_str("Suggested expressions:\n");
            for e in &expressions {
                input.push_str(&format!("- {}\n", e.text));
            }
            input.push('\n');
        }
        let earlier: Vec<Try> = tries(&conn, data_dir, t.item_id, t.part)?.into_iter().filter(|o| o.id < id && o.state == "done").collect();
        let earlier = &earlier[..earlier.len().min(EARLIER)];
        if !earlier.is_empty() {
            input.push_str("Their earlier tries at this part, oldest first:\n");
            for o in earlier.iter().rev() {
                input.push_str(&format!("Try {}: {}\n", o.n, o.text.clone().unwrap_or_default()));
                if let Some(f) = &o.feedback {
                    let fixes = fixes_as_text(f);
                    if !fixes.is_empty() {
                        input.push_str(&format!("Corrected then:\n{fixes}\n"));
                    }
                }
            }
            input.push('\n');
        }
        input.push_str(&format!("This retelling (try {}), word for word:\n{text}", t.n));
        (input, expressions, words_of(&conn, id)?, sentences)
    };
    let raw = parse_feedback(&ai::ask(db, &Ask::new("speak-feedback", lang, input), &|_| {}).await?)?;
    let f = finish_feedback(raw, &expressions, &words, &sentences);
    let conn = db.conn();
    save_feedback(&conn, id, &f, lang)?;
    Ok(get_try(&conn, data_dir, id)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(idx: i64, start_ms: i64, text: &str) -> StoredSentence {
        StoredSentence { idx, start_ms, end_ms: start_ms + 5_000, text: text.into() }
    }

    /// One sentence a minute for an hour.
    fn hour() -> Vec<StoredSentence> {
        (0..60).map(|i| s(i, i * 60_000, &format!("Sentence {i}."))).collect()
    }

    fn answer(parts: &[(i64, &str)]) -> SplitAnswer {
        SplitAnswer { parts: parts.iter().map(|(start, title)| SplitPart { start: *start, title: title.to_string() }).collect() }
    }

    #[test]
    fn the_split_covers_the_episode_in_order() {
        let p = parts_from(&answer(&[(31, "Second"), (1, "First"), (46, "Third")]), &hour(), &HashSet::new());
        let got: Vec<_> = p.iter().map(|p| (p.first, p.last, p.title.as_str())).collect();
        assert_eq!(got, [(0, 29, "First"), (30, 44, "Second"), (45, 59, "Third")]);
        assert_eq!((p[1].start_ms, p[1].end_ms), (30 * 60_000, 44 * 60_000 + 5_000));
    }

    #[test]
    fn a_split_not_starting_at_the_start_or_out_of_range_is_mended() {
        // The first part starts late; one start is past the end; another repeats.
        let p = parts_from(&answer(&[(11, "A"), (31, "B"), (31, "B again"), (500, "Nowhere")]), &hour(), &HashSet::new());
        let got: Vec<_> = p.iter().map(|p| (p.first, p.last, p.title.as_str())).collect();
        assert_eq!(got, [(0, 9, "Part 1"), (10, 29, "A"), (30, 59, "B")]);
    }

    #[test]
    fn short_parts_are_joined_and_ads_left_out() {
        // Part 2 is three minutes long: joined to part 1. The ad (sentences 40..=44) can't start a part.
        let ads: HashSet<i64> = (40..45).collect();
        let p = parts_from(&answer(&[(1, "A"), (21, "Short"), (24, "C"), (41, "In the ad")]), &hour(), &ads);
        let got: Vec<_> = p.iter().map(|p| (p.first, p.last, p.title.as_str())).collect();
        assert_eq!(got, [(0, 22, "A"), (23, 39, "C"), (45, 59, "In the ad")]);
        let input = split_input("Sleep", &hour(), &ads);
        assert!(input.contains("40 [39:00] Sentence 39.") && !input.contains("Sentence 40.") && input.contains("46 [45:00]"));
        assert!(input.starts_with("Episode: Sleep\nLength: 59:05"));
        // A short episode is one part whatever the AI says.
        let short: Vec<_> = (0..8).map(|i| s(i, i * 60_000, "x")).collect();
        assert_eq!(parts_from(&answer(&[(1, "A"), (5, "B")]), &short, &HashSet::new()).len(), 1);
        assert!(parts_from(&answer(&[]), &[], &HashSet::new()).is_empty());
    }

    #[test]
    fn ads_are_found_in_dictation_and_their_starts_listed() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute_batch(
            "INSERT INTO items (id, title, source, state, added_at) VALUES (1, 'x', 's', 'ready', 0);
             INSERT INTO attempts (id, item_id, started_at, updated_at) VALUES (1, 1, 0, 0), (2, 1, 0, 0);
             INSERT INTO answers (attempt_id, idx, kind, original, answered_at) VALUES (1, 3, 'ad', '', 0), (1, 4, 'ad', '', 0), (2, 9, 'ad', '', 0), (2, 5, 'typed', '', 0);",
        )
        .unwrap();
        let ads = ad_sentences(&c, 1).unwrap();
        assert_eq!(ads, HashSet::from([3, 4, 9]));
        let sentences: Vec<_> = (0..12).map(|i| s(i, i * 1000, "x")).collect();
        assert_eq!(ad_starts(&sentences, &ads), [3000, 9000]);
    }

    fn setup() -> Db {
        let db = Db::open_in_memory().unwrap();
        {
            let c = db.conn();
            c.execute("INSERT INTO items (id, title, source, state, added_at, listen_ms) VALUES (1, 'Sleep', 's', 'ready', 0, 0)", []).unwrap();
            for st in hour() {
                c.execute("INSERT INTO sentences (item_id, idx, start_ms, end_ms, text, words) VALUES (1, ?1, ?2, ?3, ?4, '[]')", params![st.idx, st.start_ms, st.end_ms, st.text])
                    .unwrap();
            }
        }
        db
    }

    #[test]
    fn parts_are_kept_with_what_was_heard_and_tried() {
        let db = setup();
        let c = db.conn();
        let made = parts_from(&answer(&[(1, "A"), (21, "B"), (41, "C")]), &hour(), &HashSet::new());
        save_parts(&c, 1, &made).unwrap();
        // Part 1 dictated; Listen left in part 2; part 3 not heard.
        c.execute_batch(
            "INSERT INTO attempts (id, item_id, started_at, updated_at) VALUES (1, 1, 0, 0);
             INSERT INTO answers (attempt_id, idx, kind, original, answered_at) VALUES (1, 5, 'typed', '', 1000), (1, 6, 'known', '', 2000);
             UPDATE items SET listen_ms = 1500000 WHERE id = 1;",
        )
        .unwrap();
        let dir = std::env::temp_dir();
        let t1 = add_try(&c, 1, 0, "a.wav", 61_000, None).unwrap();
        add_try(&c, 1, 0, "b.wav", 30_000, None).unwrap();
        c.execute("UPDATE speak_tries SET state = 'done' WHERE id = ?1", [t1]).unwrap();
        let p = parts(&c, 1).unwrap();
        assert_eq!(p.parts.iter().map(|p| (p.title.as_str(), p.heard, p.tries)).collect::<Vec<_>>(), [("A", Some("dictation"), 1), ("B", Some("listen"), 0), ("C", None, 0)]);
        assert_eq!(p.parts[0].heard_at, Some(2000));
        assert_eq!(p.parts.iter().map(|p| p.unsent).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(p.spoken_seconds, 91);
        let list = tries(&c, &dir, 1, 0).unwrap();
        assert_eq!(list.iter().map(|t| (t.n, t.state.as_str())).collect::<Vec<_>>(), [(2, "recorded"), (1, "done")]);
        assert!(list[0].path.as_deref().unwrap().ends_with("b.wav"));
        // Splitting again replaces the parts.
        save_parts(&c, 1, &made[..1]).unwrap();
        assert_eq!(parts(&c, 1).unwrap().parts.len(), 1);
        // Removing the item removes everything.
        c.execute("DELETE FROM items WHERE id = 1", []).unwrap();
        assert!(parts(&c, 1).unwrap().parts.is_empty());
        assert!(tries(&c, &dir, 1, 0).unwrap().is_empty());
    }

    #[test]
    fn expressions_are_checked_against_the_part() {
        let part = vec![
            s(10, 600_000, "Most of us hit the afternoon dip somewhere around two or three."),
            s(11, 605_000, "By the time the coffee wears off, you've already lost an hour of deep sleep."),
        ];
        let raw = |text: &str, from: bool, sentence: i64| RawExpression { text: text.into(), meaning: " m ".into(), from_episode: from, sentence, example: "An example.".into() };
        let answer = ExpressionsAnswer {
            expressions: vec![
                raw("it turns out (that)", false, 0),
                raw("the afternoon dip", true, 11),         // the number is one off: found in sentence 11 (idx 10)
                raw("wear off", true, 12),                  // another form of the verb
                raw("The afternoon dip", true, 11),         // a repeat
                raw("a double-edged sword", true, 12),      // not in the part: also natural
                raw("  ", true, 1),
            ],
        };
        let got = expressions_from(answer, &part);
        let summary: Vec<_> = got.iter().map(|e| (e.text.as_str(), e.from_episode, e.idx)).collect();
        assert_eq!(summary, [("the afternoon dip", true, Some(10)), ("wear off", true, Some(11)), ("it turns out (that)", false, None), ("a double-edged sword", false, None)]);
        assert_eq!((got[0].start_ms, got[0].meaning.as_str()), (600_000, "m"));
        assert_eq!(got[2].sentence, "An example.");
        assert!(appears_in("knock you out", "A glass of wine might knock you out, but"));
        assert!(!appears_in("knock you out", "Out, he knocked."));

        let db = setup();
        let c = db.conn();
        save_expressions(&c, 1, 0, "zh", &got).unwrap();
        assert_eq!(stored_expressions(&c, 1, 0, "zh").unwrap().unwrap(), got);
        assert_eq!(stored_expressions(&c, 1, 0, "ja").unwrap(), None);
    }

    fn words(text: &str) -> Vec<Word> {
        text.split_whitespace().enumerate().map(|(i, w)| Word { start_ms: i as i64 * 500, end_ms: i as i64 * 500 + 400, text: w.into() }).collect()
    }

    #[test]
    fn mistakes_are_found_in_the_recording() {
        let w = words("Um, so the caffeine stay in your body for, for six hours and alcohol make you sleep fast.");
        assert_eq!(locate("the caffeine ⟦stay⟧ in your body", &w), Some((1000, 3900)));
        // Not word for word (the AI tidied a repeat): still found, by most of its words.
        assert_eq!(locate("alcohol ⟦makes you sleep fast⟧", &w), Some((6500, 8900)));
        assert_eq!(locate("nothing like this at all", &w), None);
        assert_eq!(locate("", &w), None);
    }

    #[test]
    fn feedback_is_made_to_fit() {
        let expressions: Vec<Expression> = ["wear off", "half-life", "the catch is…"]
            .iter()
            .map(|t| Expression { text: t.to_string(), meaning: String::new(), from_episode: false, idx: None, sentence: String::new(), start_ms: 0, end_ms: 0 })
            .collect();
        let answer = r#"Here you go:
        {"summary": "Good.", "grammar": [{"said": "caffeine ⟦stay⟧", "fix": "caffeine ⟦stays⟧", "why": "third person"}, {"said": "", "fix": "x", "why": ""}],
         "natural": [{"said": "the sleep quality is not good", "fix": "you ⟦don't sleep as deeply⟧", "why": "..."}],
         "expressions": [{"text": "Half-life", "use": "notQuite", "quote": "half-life is six hours long"}, {"text": "wear off", "use": "well", "quote": "it wears off"}, {"text": "the catch is…", "use": "maybe", "quote": "x"}],
         "leftOut": [{"point": "The dip comes from the body clock.", "sentence": 11}, {"point": " ", "sentence": 2}],
         "revised": "First, ⟦it turns out⟧ ..."}"#;
        let raw: Feedback = ai::json_in(answer).unwrap();
        let w = words("so caffeine stay in you and the sleep quality is not good and half-life is six hours long and it wears off");
        let part = vec![s(10, 1_720_000, "The dip comes from the body clock.")];
        let f = finish_feedback(raw, &expressions, &w, &part);
        assert_eq!(f.grammar.len(), 1);
        assert_eq!(f.grammar[0].at_ms, Some(500));
        assert_eq!(f.natural[0].at_ms, Some(3000));
        assert_eq!(f.expressions.iter().map(|u| (u.text.as_str(), u.usage.as_str())).collect::<Vec<_>>(), [("wear off", "well"), ("half-life", "notQuite"), ("the catch is…", "notUsed")]);
        assert!(f.expressions[2].quote.is_empty() && f.expressions[2].at_ms.is_none());
        assert!(f.expressions[0].at_ms.is_some());
        assert_eq!(f.left_out.len(), 1);
        assert_eq!(f.left_out[0].ms, Some(1_720_000));
        assert_eq!(f.improved, "");
        // Kept and read back as stored.
        let back: Feedback = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(back, f);
    }

    #[test]
    fn tries_are_written_down_discarded_and_kept() {
        let db = setup();
        let c = db.conn();
        let dir = std::env::temp_dir();
        let id = add_try(&c, 1, 2, "x.wav", 4_000, None).unwrap();
        assert!(save_written(&c, id, &words("he go to the shop")).unwrap());
        let t = get_try(&c, &dir, id).unwrap();
        assert_eq!((t.state.as_str(), t.text.as_deref(), t.n), ("written", Some("he go to the shop"), 1));
        assert!(t.submitted_at.is_some());
        assert_eq!(words_of(&c, id).unwrap()[1], Word { start_ms: 500, end_ms: 900, text: "go".into() });
        // Not submitted yet (or waiting for feedback): can be discarded, also when its file is gone already.
        discard(&c, &dir, id).unwrap();
        assert!(get_try(&c, &dir, id).is_err());
        // A file that can't be deleted (here: a folder in its place) keeps its try.
        let data = audio::tests::temp_dir("speak-discard");
        let stuck = add_try(&c, 1, 2, "z.wav", 4_000, None).unwrap();
        let file = recordings_dir(&data, 1).join("z.wav");
        std::fs::create_dir_all(&file).unwrap();
        assert!(discard(&c, &data, stuck).is_err() && get_try(&c, &data, stuck).is_ok());
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, b"x").unwrap();
        discard(&c, &data, stuck).unwrap();
        assert!(!file.exists() && get_try(&c, &data, stuck).is_err());
        std::fs::remove_dir_all(data).ok();
        let done = add_try(&c, 1, 2, "y.wav", 4_000, None).unwrap();
        c.execute("UPDATE speak_tries SET state = 'done' WHERE id = ?1", [done]).unwrap();
        assert!(discard(&c, &dir, done).is_err(), "a try with feedback is kept");
    }

    #[test]
    fn empty_or_unrelated_feedback_is_rejected() {
        for bad in [
            "{}",
            r#"{"unrelated": true}"#,
            r#"{"summary": "   ", "revised": "Better version."}"#,
            r#"{"summary": "Good try.", "revised": " \n\t "}"#,
        ] {
            assert!(matches!(parse_feedback(bad), Err(AiError::Failed(_))), "expected rejection for {bad}");
        }
        let ok = parse_feedback(r#"{"summary": "Good try.", "revised": "A cleaner retelling."}"#).unwrap();
        assert_eq!(ok.summary, "Good try.");
        assert_eq!(ok.revised, "A cleaner retelling.");
    }

    #[test]
    fn submitting_claim_prevents_concurrent_submit_and_releases_on_drop() {
        let submitting = Submitting::default();
        let g1 = submitting.claim(7).unwrap();
        assert!(submitting.claim(7).is_err());
        // Different try ids can run at the same time.
        let g2 = submitting.claim(8).unwrap();
        drop(g1);
        assert!(submitting.claim(7).is_ok());
        drop(g2);

        // Dropping on an error path releases the id.
        let err_path = || -> Result<()> {
            let _g = submitting.claim(9)?;
            assert!(submitting.claim(9).is_err());
            Err(anyhow!("boom"))
        };
        assert!(err_path().is_err());
        assert!(submitting.claim(9).is_ok());
    }

    #[tokio::test]
    async fn feedback_refuses_concurrent_submit_and_rechecks_done_after_claim() {
        let db = setup();
        let dir = std::env::temp_dir();
        let id = {
            let c = db.conn();
            let id = add_try(&c, 1, 0, "a.wav", 5_000, None).unwrap();
            save_written(&c, id, &words("too short")).unwrap();
            id
        };
        let submitting = Submitting::default();

        // While already claimed, feedback refuses without touching the try or calling AI.
        let held = submitting.claim(id).unwrap();
        let err = feedback(&db, &submitting, &dir, "zh", id).await.unwrap_err();
        assert!(matches!(err, AiError::Failed(ref m) if m == "This recording is already being submitted."));
        drop(held);

        // An error inside feedback (too few words) still releases the claim.
        assert!(matches!(feedback(&db, &submitting, &dir, "zh", id).await, Err(AiError::Failed(_))));
        assert!(submitting.claim(id).is_ok());

        // Once done, feedback re-checks after taking the claim and returns the stored try without calling AI.
        let f = Feedback { summary: "Done.".into(), revised: "Done revised.".into(), ..Default::default() };
        save_feedback(&db.conn(), id, &f, "zh").unwrap();
        let got = feedback(&db, &submitting, &dir, "zh", id).await.unwrap();
        assert_eq!(got.state, "done");
        assert_eq!(got.feedback, Some(f));
        assert!(submitting.claim(id).is_ok());
    }

    #[test]
    fn state_transitions_are_guarded() {
        let db = setup();
        let c = db.conn();
        let dir = std::env::temp_dir();
        let id = add_try(&c, 1, 0, "a.wav", 5_000, None).unwrap();

        // recorded -> written succeeds once; a second set_written is a no-op.
        assert!(save_written(&c, id, &words("first transcript here with enough words")).unwrap());
        assert!(!save_written(&c, id, &words("second transcript should not overwrite")).unwrap());
        assert_eq!(get_try(&c, &dir, id).unwrap().text.as_deref(), Some("first transcript here with enough words"));

        // written -> done succeeds once; saving feedback again does not overwrite.
        let f1 = Feedback { summary: "First.".into(), revised: "First revised.".into(), ..Default::default() };
        let f2 = Feedback { summary: "Second.".into(), revised: "Second revised.".into(), ..Default::default() };
        assert!(save_feedback(&c, id, &f1, "zh").unwrap());
        assert!(!save_feedback(&c, id, &f2, "ja").unwrap());

        // A late set_written cannot move a done try back to written.
        assert!(!save_written(&c, id, &words("late transcript")).unwrap());
        let t = get_try(&c, &dir, id).unwrap();
        assert_eq!(t.state, "done");
        assert_eq!(t.text.as_deref(), Some("first transcript here with enough words"));
        assert_eq!(t.feedback.as_ref().map(|f| f.summary.as_str()), Some("First."));
        let saved_lang: String = c.query_row("SELECT lang FROM speak_tries WHERE id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(saved_lang, "zh");
    }

    #[test]
    fn try_keeps_its_own_expressions_across_language_changes() {
        let db = setup();
        let c = db.conn();
        let dir = std::env::temp_dir();
        let exp = |text: &str, meaning: &str| Expression {
            text: text.into(),
            meaning: meaning.into(),
            from_episode: false,
            idx: None,
            sentence: "Example.".into(),
            start_ms: 0,
            end_ms: 0,
        };
        let zh_list = vec![exp("wear off", "逐渐消退"), exp("knock you out", "让你很快睡着")];
        let ja_list = vec![exp("as a rule of thumb", "経験則として")];
        save_expressions(&c, 1, 0, "zh", &zh_list).unwrap();
        save_expressions(&c, 1, 0, "ja", &ja_list).unwrap();

        // A try saved with the expressions shown uses that exact list even if the language changes before Submit.
        let id = add_try(&c, 1, 0, "a.wav", 5_000, Some(&zh_list)).unwrap();
        let t = get_try(&c, &dir, id).unwrap();
        assert_eq!(t.expressions.as_deref(), Some(zh_list.as_slice()));
        assert_eq!(expressions_for_try(&c, &t, "ja").unwrap(), zh_list);

        // A try recorded with no expressions shown (e.g. loading failed) stays empty instead of checking another list.
        let empty_id = add_try(&c, 1, 0, "b.wav", 5_000, Some(&[])).unwrap();
        let t_empty = get_try(&c, &dir, empty_id).unwrap();
        assert_eq!(expressions_for_try(&c, &t_empty, "ja").unwrap(), Vec::<Expression>::new());

        // An older try with NULL expressions falls back to the stored list for the current language.
        let old_id = add_try(&c, 1, 0, "c.wav", 5_000, None).unwrap();
        let t_old = get_try(&c, &dir, old_id).unwrap();
        assert_eq!(t_old.expressions, None);
        assert_eq!(expressions_for_try(&c, &t_old, "ja").unwrap(), ja_list);
    }

    #[test]
    fn recordings_are_removed_with_the_audio_and_leftovers_on_start() {
        let db = setup();
        let c = db.conn();
        let data = audio::tests::temp_dir("speak-clean");
        let mine = recordings_dir(&data, 1);
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join("kept.wav"), b"x").unwrap();
        std::fs::write(mine.join("stray.wav"), b"x").unwrap();
        let gone = recordings_dir(&data, 99);
        std::fs::create_dir_all(&gone).unwrap();
        std::fs::write(gone.join("a.wav"), b"x").unwrap();
        let id = add_try(&c, 1, 0, "kept.wav", 1_000, None).unwrap();

        // Cut short by a crash: the header still says it's empty. And one too short to be anything.
        let cut = new_recording(&data, 1, 2);
        let mut w = crate::recorder::WavWriter::create(&cut).unwrap();
        w.write(&vec![0.25; 32_000]).unwrap();
        w.flush().unwrap();
        drop(w);
        std::fs::write(mine.join("20261216-100000-000-p1.wav"), b"x").unwrap();

        assert_eq!(tidy_recordings(&c, &data).unwrap(), 3);
        assert!(mine.join("kept.wav").exists() && !mine.join("stray.wav").exists() && !gone.exists());
        let found = tries(&c, &data, 1, 2).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].ms, found[0].state.as_str()), (2_000, "recorded"));
        assert_eq!(found[0].path.as_deref(), cut.to_str());
        assert_eq!(tidy_recordings(&c, &data).unwrap(), 0, "once");
        assert_eq!(tries(&c, &data, 1, 2).unwrap().len(), 1);

        remove_recordings(&c, &data, 1).unwrap();
        assert!(!mine.exists());
        let t = get_try(&c, &data, id).unwrap();
        assert_eq!(t.path, None, "the try stays, without its recording");
        // Nothing there: fine.
        remove_recordings(&c, &data, 1).unwrap();
        std::fs::remove_dir_all(data).ok();
    }
}
