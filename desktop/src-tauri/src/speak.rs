//! Speak (DESIGN.md section 2, "Speak: retell what you heard"; designs D21–D25): the learner retells an episode out
//! loud, part by part, and the AI marks each recording.
//!
//! - **Parts by topic.** Once the whole transcript is ready, the AI is sent the numbered sentences with their times
//!   (ads marked in dictation left out) and answers with where each part starts and a short title. Kept, so a long
//!   episode spends the learner's ChatGPT limit on it once.
//! - **Expressions.** 8–10 for each part, asked for when the part is first opened and kept (per language, since
//!   their meanings are in the learner's language).
//! - **Tries.** Each recording is a WAV file in the data folder (recorder.rs). On Submit it is written down word for
//!   word by Whisper on this computer, with a prompt of uncorrected learner speech so mistakes stay in, and only the
//!   text goes to the AI. Every submitted try is kept with its feedback; the next feedback says what improved.
//! - Recordings go when the episode's audio is cleaned up (`remove_recordings`).

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    ai::{self, AiError},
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
                (SELECT json FROM speak_expressions e WHERE e.item_id = p.item_id AND e.part = p.part ORDER BY created DESC LIMIT 1)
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
    let instructions = "You split a podcast episode's transcript into parts by topic, for a learner of English who will \
         listen to one part and then retell it out loud in their own words. Below are its sentences, numbered, each \
         with the time it starts. Make parts of about 10 minutes or more (never under 5), each about one topic or a \
         few close ones, starting where a new topic starts. Never cut a sentence. An episode under 20 minutes is one \
         part. Give each part a short title in English, 3 to 8 words, naming its topic without giving away what is \
         said about it. Answer only with JSON: {\"parts\": [{\"start\": the number of the sentence the part starts \
         with, \"title\": \"...\"}]}, in order, the first starting with the first sentence.";
    let answer: SplitAnswer = ai::json_in(&ai::ask(db, instructions, &[ai::user(input)], &|_| {}).await?)?;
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
    let instructions = format!(
        "{} They listened to one part of an episode (below, its sentences numbered) and will now retell it out loud in \
         their own words. Suggest 8 to 10 expressions that would help them retell it naturally: about two thirds from \
         the part itself (phrases, phrasal verbs, idioms and collocations worth reusing; no names, no single easy \
         words), the rest ones a native speaker would also naturally use to talk about it but that aren't in it. \
         Expressions only: no summary of the content. Answer only with JSON: {{\"expressions\": [{{\"text\": \"the \
         expression in a form to reuse, in English\", \"meaning\": \"a short meaning\", \"fromEpisode\": true or false, \
         \"sentence\": for one from the part, the number of the sentence it's in, else 0, \"example\": \"for one not \
         from the part, a short example sentence in English about this part, else empty\"}}]}}.",
        ai::learner(lang)
    );
    let answer: ExpressionsAnswer = ai::json_in(&ai::ask(db, &instructions, &[ai::user(input)], &|_| {}).await?)?;
    let list = expressions_from(answer, &sentences);
    if list.is_empty() {
        return Err(AiError::Failed("The AI's answer wasn't in the expected form. Try again.".into()));
    }
    save_expressions(&db.conn(), item_id, part, lang, &list)?;
    Ok(list)
}

// ---------------------------------------------------------------- tries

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
}

/// Where recordings of an item are kept.
pub fn recordings_dir(data_dir: &Path, item_id: i64) -> PathBuf {
    data_dir.join("speaking").join(item_id.to_string())
}

pub fn add_try(conn: &Connection, item_id: i64, part: i64, file: &str, ms: i64) -> Result<i64> {
    conn.execute(
        "INSERT INTO speak_tries (item_id, part, recorded_at, ms, file, state) VALUES (?1, ?2, ?3, ?4, ?5, 'recorded')",
        params![item_id, part, now(), ms, file],
    )?;
    Ok(conn.last_insert_rowid())
}

const TRY_COLUMNS: &str = "id, item_id, part, recorded_at, ms, file, state, text, feedback, submitted_at,
    (SELECT COUNT(*) FROM speak_tries o WHERE o.item_id = t.item_id AND o.part = t.part AND o.id <= t.id)";

fn try_from(r: &rusqlite::Row, data_dir: &Path) -> rusqlite::Result<Try> {
    let item_id: i64 = r.get(1)?;
    let file: Option<String> = r.get(5)?;
    let feedback: Option<String> = r.get(8)?;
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
        n: r.get(10)?,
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

/// Discards a try that wasn't submitted; returns its file to delete.
pub fn discard(conn: &Connection, data_dir: &Path, id: i64) -> Result<Option<PathBuf>> {
    let t = get_try(conn, data_dir, id)?;
    if t.state == "done" {
        return Err(anyhow!("A recording with feedback is kept."));
    }
    conn.execute("DELETE FROM speak_tries WHERE id = ?1", [id])?;
    Ok(t.path.map(PathBuf::from))
}

fn set_written(conn: &Connection, id: i64, words: &[Word]) -> Result<()> {
    let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    let json: Vec<(i64, i64, &str)> = words.iter().map(|w| (w.start_ms, w.end_ms, w.text.as_str())).collect();
    conn.execute(
        "UPDATE speak_tries SET state = 'written', text = ?2, words = ?3, submitted_at = ?4 WHERE id = ?1",
        params![id, text, serde_json::to_string(&json)?, now()],
    )?;
    Ok(())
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

/// Keeps what Whisper wrote down for a try.
pub fn save_written(conn: &Connection, id: i64, words: &[Word]) -> Result<()> {
    set_written(conn, id, words)
}

/// Removes the recordings of an item (its audio was cleaned up or it left the Library). The tries' rows go with
/// the item, or stay without their files.
pub fn remove_recordings(conn: &Connection, data_dir: &Path, item_id: i64) -> Result<()> {
    conn.execute("UPDATE speak_tries SET file = NULL WHERE item_id = ?1", [item_id])?;
    let dir = recordings_dir(data_dir, item_id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    Ok(())
}

/// Recordings left behind by items no longer in the Library, and recordings never kept as a try (the app closed
/// while recording), are removed on start.
pub fn remove_leftovers(conn: &Connection, data_dir: &Path) -> Result<usize> {
    let root = data_dir.join("speaking");
    let Ok(dirs) = std::fs::read_dir(&root) else { return Ok(0) };
    let mut removed = 0;
    for d in dirs.flatten() {
        let Some(item_id) = d.file_name().to_str().and_then(|n| n.parse::<i64>().ok()) else { continue };
        let exists: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM items WHERE id = ?1)", [item_id], |r| r.get(0))?;
        if !exists {
            std::fs::remove_dir_all(d.path())?;
            removed += 1;
            continue;
        }
        let mut st = conn.prepare("SELECT file FROM speak_tries WHERE item_id = ?1 AND file IS NOT NULL")?;
        let kept: HashSet<String> = st.query_map([item_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for f in std::fs::read_dir(d.path())?.flatten() {
            if !kept.contains(f.file_name().to_string_lossy().as_ref()) {
                std::fs::remove_file(f.path())?;
                removed += 1;
            }
        }
    }
    Ok(removed)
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

/// Earlier tries that go to the AI with a new one: the last two with feedback, oldest first.
const EARLIER: usize = 2;

/// Asks for the feedback on a try that has been written down, and keeps it.
pub async fn feedback(db: &Db, data_dir: &Path, lang: &str, id: i64) -> Result<Try, AiError> {
    let (input, expressions, words, sentences) = {
        let conn = db.conn();
        let t = get_try(&conn, data_dir, id)?;
        let text = t.text.clone().filter(|_| t.state != "recorded").ok_or_else(|| AiError::Failed("The recording isn't written down yet.".into()))?;
        if t.state == "done" {
            return Ok(t);
        }
        if crate::dictionary::tokens(&text).len() < MIN_WORDS {
            return Err(AiError::Failed("The recording has almost no words in it. Discard it and record again, a little closer to the microphone.".into()));
        }
        let p = part(&conn, t.item_id, t.part)?;
        let sentences = part_sentences(&conn, t.item_id, &p)?;
        let expressions = stored_expressions(&conn, t.item_id, t.part, lang)?.unwrap_or_default();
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
    let instructions = format!(
        "{} They listened to one part of an episode and retold it out loud in their own words. Their recording was \
         written down word for word on their computer by speech recognition: fillers, repeats and false starts are \
         theirs and aren't mistakes. Speech recognition can get verb and plural endings (-s, -ed) wrong either way, \
         so don't mark or praise those with certainty: when a mistake is only such an ending, say it may be the \
         transcription and that they can listen to themselves. Mark the retelling. Answer only with JSON: \
         {{\"summary\": \"two short sentences: how it went, and the main thing to work on\", \"improved\": \"only when \
         earlier tries are given: one sentence on what improved since the last try and what is still the same, \
         quoting briefly (last time 'he go', this time right); else empty\", \"grammar\": [{{\"said\": \"their words, \
         copied exactly, with the wrong words in ⟦ ⟧\", \"fix\": \"the same words corrected, the changed words in ⟦ ⟧\", \
         \"why\": \"one short line\"}}], \"natural\": [{{\"said\": \"their words, copied exactly, that sound unnatural\", \
         \"fix\": \"what a native speaker would say, the new expression in ⟦ ⟧\", \"why\": \"one short line\"}}], \
         \"expressions\": [{{\"text\": \"each suggested expression, as listed\", \"use\": \"well, notQuite or notUsed\", \
         \"quote\": \"their words where they used it, copied exactly; empty when not used\"}}], \"leftOut\": \
         [{{\"point\": \"a main point of the part their retelling missed, in one short sentence\", \"sentence\": the \
         number of the sentence where it's said}}], \"revised\": \"their retelling rewritten as a native speaker would \
         say it, in English: following their order and ideas, completed from the original where they left out \
         something important; the suggested expressions it uses in ⟦ ⟧\"}}. At most 8 grammar mistakes and 6 \
         unnatural expressions, the most useful first; at most 4 points left out, main points only.",
        ai::learner(lang)
    );
    let raw: Feedback = ai::json_in(&ai::ask(db, &instructions, &[ai::user(input)], &|_| {}).await?)?;
    let f = finish_feedback(raw, &expressions, &words, &sentences);
    let conn = db.conn();
    conn.execute(
        "UPDATE speak_tries SET state = 'done', feedback = ?2, lang = ?3 WHERE id = ?1",
        params![id, serde_json::to_string(&f).map_err(anyhow::Error::from)?, lang],
    )
    .map_err(anyhow::Error::from)?;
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
        let t1 = add_try(&c, 1, 0, "a.wav", 61_000).unwrap();
        add_try(&c, 1, 0, "b.wav", 30_000).unwrap();
        c.execute("UPDATE speak_tries SET state = 'done' WHERE id = ?1", [t1]).unwrap();
        let p = parts(&c, 1).unwrap();
        assert_eq!(p.parts.iter().map(|p| (p.title.as_str(), p.heard, p.tries)).collect::<Vec<_>>(), [("A", Some("dictation"), 1), ("B", Some("listen"), 0), ("C", None, 0)]);
        assert_eq!(p.parts[0].heard_at, Some(2000));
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
        let id = add_try(&c, 1, 2, "x.wav", 4_000).unwrap();
        save_written(&c, id, &words("he go to the shop")).unwrap();
        let t = get_try(&c, &dir, id).unwrap();
        assert_eq!((t.state.as_str(), t.text.as_deref(), t.n), ("written", Some("he go to the shop"), 1));
        assert!(t.submitted_at.is_some());
        assert_eq!(words_of(&c, id).unwrap()[1], Word { start_ms: 500, end_ms: 900, text: "go".into() });
        // Not submitted yet (or waiting for feedback): can be discarded, and its file is named to delete.
        assert!(discard(&c, &dir, id).unwrap().unwrap().ends_with("x.wav"));
        assert!(get_try(&c, &dir, id).is_err());
        let done = add_try(&c, 1, 2, "y.wav", 4_000).unwrap();
        c.execute("UPDATE speak_tries SET state = 'done' WHERE id = ?1", [done]).unwrap();
        assert!(discard(&c, &dir, done).is_err(), "a try with feedback is kept");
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
        let id = add_try(&c, 1, 0, "kept.wav", 1_000).unwrap();

        assert_eq!(remove_leftovers(&c, &data).unwrap(), 2);
        assert!(mine.join("kept.wav").exists() && !mine.join("stray.wav").exists() && !gone.exists());

        remove_recordings(&c, &data, 1).unwrap();
        assert!(!mine.exists());
        let t = get_try(&c, &data, id).unwrap();
        assert_eq!(t.path, None, "the try stays, without its recording");
        // Nothing there: fine.
        remove_recordings(&c, &data, 1).unwrap();
        std::fs::remove_dir_all(data).ok();
    }
}
