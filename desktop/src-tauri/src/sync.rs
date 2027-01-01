//! Sync with the account (DESIGN.md section 7, API.md "Sync", design D20).
//!
//! What this computer has is turned into records (`build`): saved words, word reviews, missed sentences, practice
//! summaries and practice days. `sync_sent` remembers what each record looked like when it was last sent or
//! received, so a sync sends only the records that changed since, and a deletion for each one that is gone. The
//! answer brings the other devices' changes: words and reviews go into My words (`apply`), the rest (the phone's
//! listening, other computers' days) is kept in `synced`. The latest change wins, by when it was made.
//!
//! It runs by itself: when the app opens, a few seconds after words or practice change, and every ten minutes.

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::Mutex,
    time::Duration,
};

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::{account, db::Db, words as saved};

const CURSOR: &str = "sync.cursor";
const ACCOUNT: &str = "sync.account";
const DEVICE: &str = "sync.device";
const LAST: &str = "sync.last";
/// Changes per request; the server takes at most 500.
const CHUNK: usize = 400;
/// Kinds this computer makes. Anything else that arrives is kept in `synced`.
const MINE: [&str; 5] = ["word", "review", "missed", "practice", "day"];
/// Kinds only this computer changes: each change it sends is the newest there is, so it goes with the time of
/// sending. (A missed sentence put back on the phone would otherwise carry the time it was answered, older than
/// when it was taken off, and the server would keep it deleted.) Words and reviews keep their own times, since the
/// phone changes them too.
const ONLY_HERE: [&str; 3] = ["missed", "practice", "day"];

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub kind: &'static str,
    pub key: String,
    pub data: Value,
    /// When it last changed on this computer (unix ms), if that is known; otherwise the time of the sync.
    pub changed_at: Option<i64>,
}

fn hash(data: &Value) -> String {
    hex::encode(Sha256::digest(data.to_string().as_bytes()))
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// ---------------------------------------------------------------- what this computer has

/// Everything this computer has made, as records.
pub fn build(conn: &Connection, device: &str) -> Result<Vec<Record>> {
    let mut out = words(conn)?;
    out.extend(reviews(conn)?);
    out.extend(missed(conn)?);
    out.extend(practice(conn)?);
    out.extend(days(conn, device)?);
    Ok(out)
}

pub fn word_key(text: &str) -> String {
    text.trim().to_lowercase()
}

fn words(conn: &Connection) -> Result<Vec<Record>> {
    let mut st = conn.prepare(
        "SELECT w.id, w.text, w.headword, w.ipa, w.meaning, w.note, w.explanation, w.card, w.due_at, w.level, w.added_at,
                MAX(w.updated_at, COALESCE((SELECT MAX(at) FROM word_reviews WHERE word_id = w.id), 0),
                    COALESCE((SELECT MAX(practised_at) FROM word_contexts WHERE word_id = w.id), 0))
         FROM saved_words w ORDER BY w.id",
    )?;
    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                json!({
                    "text": r.get::<_, String>(1)?,
                    "headword": r.get::<_, String>(2)?,
                    "ipa": r.get::<_, String>(3)?,
                    "meaning": r.get::<_, String>(4)?,
                    "note": r.get::<_, String>(5)?,
                    "explanation": r.get::<_, String>(6)?,
                    "card": r.get::<_, Option<String>>(7)?,
                    "dueAt": r.get::<_, Option<i64>>(8)?,
                    "level": r.get::<_, String>(9)?,
                    "addedAt": r.get::<_, i64>(10)?,
                }),
                r.get::<_, i64>(11)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut ctx = conn.prepare(
        "SELECT CASE WHEN c.from_ai THEN NULL ELSE COALESCE(e.audio_url, c.audio_url) END, COALESCE(i.title, c.title),
                COALESCE(i.source, c.source), c.idx, c.sentence, c.typed, c.start_ms, c.end_ms, c.sentence_start_ms, c.sentence_end_ms,
                c.added_at, c.practised_at, CASE WHEN c.from_ai THEN NULL WHEN e.id IS NOT NULL THEN i.bytes ELSE c.bytes END, c.from_ai
         FROM word_contexts c LEFT JOIN items i ON i.id = c.item_id LEFT JOIN episodes e ON e.id = i.episode_id
         WHERE c.word_id = ?1 ORDER BY c.added_at, c.idx, c.sentence",
    )?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, mut data, changed) in rows {
        let contexts = ctx
            .query_map([id], |r| {
                let mut c = json!({
                    "audioUrl": r.get::<_, Option<String>>(0)?,
                    "title": r.get::<_, Option<String>>(1)?,
                    "source": r.get::<_, Option<String>>(2)?,
                    "idx": r.get::<_, i64>(3)?,
                    "sentence": r.get::<_, String>(4)?,
                    "typed": r.get::<_, String>(5)?,
                    "startMs": r.get::<_, i64>(6)?,
                    "endMs": r.get::<_, i64>(7)?,
                    "sentenceStartMs": r.get::<_, i64>(8)?,
                    "sentenceEndMs": r.get::<_, i64>(9)?,
                    "addedAt": r.get::<_, i64>(10)?,
                    "practisedAt": r.get::<_, Option<i64>>(11)?,
                });
                // From an AI answer: no audio has it, so the phone reads it aloud.
                if r.get::<_, bool>(13)? {
                    c["fromAi"] = json!(true);
                }
                // The size of the file this computer has: the phone plays the sentence only from the same file.
                // Left out when unknown, so a word from elsewhere comes back unchanged.
                if let Some(b) = r.get::<_, Option<i64>>(12)? {
                    c["bytes"] = json!(b);
                }
                Ok(c)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        data["contexts"] = Value::Array(contexts);
        fit(&mut data);
        let key = word_key(data["text"].as_str().unwrap_or(""));
        out.push(Record { kind: "word", key, data, changed_at: Some(changed * 1000) });
    }
    Ok(out)
}

/// The most a record may take on the server is 16 KB, and one larger record makes it refuse the whole sync.
const MAX_RECORD: usize = 15 * 1024;

/// Keeps a word's record under the server's limit: its oldest sentences go first (they stay on this computer), then
/// the AI's explanation and the note are shortened, and as a last resort the last sentence goes and the meaning is
/// shortened. A word saved from many sentences, or with a long note, would otherwise stop every sync. What is cut
/// stays here: `apply_word` doesn't take a shortened copy over the full text.
fn fit(data: &mut Value) {
    let size = |d: &Value| d.to_string().len();
    while size(data) > MAX_RECORD && data["contexts"].as_array().is_some_and(|c| c.len() > 1) {
        data["contexts"].as_array_mut().unwrap().remove(0);
    }
    for field in ["explanation", "note", "contexts", "meaning"] {
        let over = size(data).saturating_sub(MAX_RECORD);
        if over == 0 {
            return;
        }
        if field == "contexts" {
            data[field] = json!([]);
            continue;
        }
        let Some(text) = data[field].as_str() else { continue };
        let mut keep = text.len().saturating_sub(over);
        while !text.is_char_boundary(keep) {
            keep -= 1;
        }
        data[field] = json!(text[..keep].to_string());
    }
}

/// Whether a word that came is one `fit` may have cut down: then its shorter texts don't replace the full ones here.
fn may_be_cut(d: &Value) -> bool {
    d.to_string().len() + 512 >= MAX_RECORD
}

fn reviews(conn: &Connection) -> Result<Vec<Record>> {
    let mut st = conn.prepare(
        "SELECT w.text, r.at, r.mode, r.grade, r.correct, r.typed, r.seconds FROM word_reviews r JOIN saved_words w ON w.id = r.word_id
         ORDER BY r.at, w.id",
    )?;
    let rows = st.query_map([], |r| {
        let text: String = r.get(0)?;
        let at: i64 = r.get(1)?;
        let mode: String = r.get(2)?;
        Ok(Record {
            kind: "review",
            key: format!("{}|{at}|{mode}", word_key(&text)),
            data: json!({
                "word": text, "at": at, "mode": mode, "grade": r.get::<_, i64>(3)?,
                "correct": r.get::<_, Option<bool>>(4)?, "typed": r.get::<_, String>(5)?, "seconds": r.get::<_, i64>(6)?,
            }),
            changed_at: Some(at * 1000),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The episode a podcast item came from: what the phone needs to find and play it.
/// `bytes` is the size of the file this computer dictated (the feed's own figure is often rounded), so the phone can
/// tell whether its download is the same file.
const EPISODE: &str = "e.audio_url, s.feed_url, e.guid, e.title, s.title, COALESCE(e.artwork_url, s.artwork_url), COALESCE(i.bytes, e.audio_bytes)";

fn episode_json(r: &rusqlite::Row, from: usize) -> rusqlite::Result<Value> {
    Ok(json!({
        "audioUrl": r.get::<_, String>(from)?,
        "feedUrl": r.get::<_, String>(from + 1)?,
        "guid": r.get::<_, String>(from + 2)?,
        "episode": r.get::<_, String>(from + 3)?,
        "show": r.get::<_, String>(from + 4)?,
        "artworkUrl": r.get::<_, Option<String>>(from + 5)?,
        "bytes": r.get::<_, Option<i64>>(from + 6)?,
    }))
}

/// The sentences missed in the latest attempt at each podcast episode that go to the phone (`dictation::TO_PHONE`):
/// wrong words or flagged, as the learner chose. They become the phone's listening playlist. The learner's own files are left out: the phone can't play them.
fn missed(conn: &Connection) -> Result<Vec<Record>> {
    let mut st = conn.prepare(&format!(
        "SELECT {EPISODE}, n.idx, s2.start_ms, s2.end_ms, n.original, n.typed, n.answered_at,
                EXISTS (SELECT 1 FROM flagged f WHERE f.attempt_id = a.id AND f.idx = n.idx)
         FROM attempts a
         JOIN items i ON i.id = a.item_id JOIN episodes e ON e.id = i.episode_id JOIN shows s ON s.id = e.show_id
         JOIN answers n ON n.attempt_id = a.id
         JOIN sentences s2 ON s2.item_id = a.item_id AND s2.idx = n.idx
         WHERE a.id = (SELECT id FROM attempts WHERE item_id = a.item_id ORDER BY started_at DESC, id DESC LIMIT 1)
           AND {} AND {}
         ORDER BY a.id, n.idx",
        crate::dictation::PHONE_CANDIDATE,
        crate::dictation::TO_PHONE
    ))?;
    let rows = st.query_map([], |r| {
        let mut data = episode_json(r, 0)?;
        let idx: i64 = r.get(7)?;
        let at: i64 = r.get(12)?;
        for (k, v) in [
            ("idx", json!(idx)),
            ("startMs", json!(r.get::<_, i64>(8)?)),
            ("endMs", json!(r.get::<_, i64>(9)?)),
            ("text", json!(r.get::<_, String>(10)?)),
            ("typed", json!(r.get::<_, String>(11)?)),
            ("at", json!(at)),
            ("flagged", json!(r.get::<_, bool>(13)?)),
        ] {
            data[k] = v;
        }
        let key = format!("{}|{idx}", data["audioUrl"].as_str().unwrap_or(""));
        Ok(Record { kind: "missed", key, data, changed_at: Some(at * 1000) })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One record per dictation attempt at a podcast episode: when, how long, how much, how well.
fn practice(conn: &Connection) -> Result<Vec<Record>> {
    let mut st = conn.prepare(&format!(
        "SELECT {EPISODE}, a.started_at, a.updated_at, a.finished_at, a.seconds,
                (SELECT COUNT(*) FROM answers WHERE attempt_id = a.id AND kind != 'ad'),
                (SELECT COUNT(*) FROM sentences WHERE item_id = a.item_id),
                (SELECT COALESCE(SUM(credit), 0) FROM answers WHERE attempt_id = a.id AND kind != 'ad'),
                (SELECT COALESCE(SUM(total), 0) FROM answers WHERE attempt_id = a.id AND kind != 'ad')
         FROM attempts a
         JOIN items i ON i.id = a.item_id JOIN episodes e ON e.id = i.episode_id JOIN shows s ON s.id = e.show_id
         ORDER BY a.id"
    ))?;
    let rows = st.query_map([], |r| {
        let mut data = episode_json(r, 0)?;
        let started: i64 = r.get(7)?;
        let updated: i64 = r.get(8)?;
        let (credit, total): (f64, i64) = (r.get(13)?, r.get(14)?);
        for (k, v) in [
            ("startedAt", json!(started)),
            ("updatedAt", json!(updated)),
            ("finishedAt", json!(r.get::<_, Option<i64>>(9)?)),
            ("seconds", json!(r.get::<_, i64>(10)?)),
            ("answered", json!(r.get::<_, i64>(11)?)),
            ("sentences", json!(r.get::<_, i64>(12)?)),
            // Correct words out of all, in thousandths: whole numbers hash the same everywhere.
            ("accuracy", json!(if total > 0 { (credit * 1000.0 / total as f64).round() as i64 } else { 0 })),
        ] {
            data[k] = v;
        }
        let key = format!("{}|{started}", data["audioUrl"].as_str().unwrap_or(""));
        Ok(Record { kind: "practice", key, data, changed_at: Some(updated * 1000) })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// This computer's practice time per day and kind. Each device sends its own, and the totals add up.
fn days(conn: &Connection, device: &str) -> Result<Vec<Record>> {
    let mut st = conn.prepare("SELECT day, kind, seconds FROM practice_days ORDER BY day, kind")?;
    let rows = st.query_map([], |r| {
        let (day, kind): (String, String) = (r.get(0)?, r.get(1)?);
        Ok(Record {
            kind: "day",
            key: format!("{day}|{kind}|{device}"),
            data: json!({ "day": day, "kind": kind, "seconds": r.get::<_, i64>(2)?, "device": device }),
            changed_at: None,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- what to send

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub kind: String,
    pub key: String,
    pub changed_at: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// The records that changed since they were last sent or received, and deletions for the ones that are gone.
/// Also the hash of each, to remember once the server has them.
pub fn changes(conn: &Connection, records: &[Record]) -> Result<Vec<(Change, Option<String>)>> {
    let mut sent: HashMap<(String, String), String> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT kind, key, hash FROM sync_sent")?;
        for row in st.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))? {
            let (k, h) = row?;
            sent.insert(k, h);
        }
    }
    let now = now_ms();
    let mut out = Vec::new();
    let mut here = HashSet::new();
    for r in records {
        let id = (r.kind.to_string(), r.key.clone());
        // Too large for the server even after `fit`: the server would refuse the whole sync, so it waits here.
        if r.data.to_string().len() > MAX_RECORD {
            eprintln!("sync: {} {} is too large to send", r.kind, r.key);
            here.insert(id);
            continue;
        }
        let h = hash(&r.data);
        if sent.get(&id) != Some(&h) {
            out.push((
                Change {
                    kind: id.0.clone(),
                    key: id.1.clone(),
                    changed_at: if ONLY_HERE.contains(&r.kind) { now } else { r.changed_at.unwrap_or(now) },
                    deleted: false,
                    data: Some(r.data.clone()),
                },
                Some(h),
            ));
        }
        here.insert(id);
    }
    let mut gone: Vec<_> = sent.into_keys().filter(|id| !here.contains(id)).collect();
    // A word deleted here that the server never got from here: it can have the word from the phone.
    let mut st = conn.prepare("SELECT text FROM deleted_words")?;
    for text in st.query_map([], |r| r.get::<_, String>(0))? {
        let id = ("word".to_string(), word_key(&text?));
        if !here.contains(&id) && !gone.contains(&id) {
            gone.push(id);
        }
    }
    gone.sort();
    for (kind, key) in gone {
        // A word went when the learner deleted it, perhaps offline and long ago: a later change on the phone wins.
        let word = match kind.as_str() {
            "word" => Some(key.as_str()),
            "review" => key.rsplitn(3, '|').nth(2),
            _ => None,
        };
        let changed_at = word.map(|w| deleted_at(conn, w)).transpose()?.flatten().unwrap_or(now);
        out.push((Change { kind, key, changed_at, deleted: true, data: None }, None));
    }
    Ok(out)
}

/// When the learner deleted this word here (unix ms), until the server has heard.
fn deleted_at(conn: &Connection, word: &str) -> Result<Option<i64>> {
    Ok(conn.query_row("SELECT at * 1000 FROM deleted_words WHERE text = ?1", [word], |r| r.get(0)).optional()?)
}

/// The words changed here and not sent yet, with the time of the change. While a sync waits for the server's answer,
/// the learner can go on editing and practising. `lost`: the server lost data, so what was sent counts for nothing.
fn unsent_words(conn: &Connection, lost: bool) -> Result<HashMap<String, i64>> {
    let mut out = HashMap::new();
    for r in words(conn)? {
        let sent: Option<String> =
            conn.query_row("SELECT hash FROM sync_sent WHERE kind = 'word' AND key = ?1", [&r.key], |r| r.get(0)).optional()?;
        if lost || sent.as_deref() != Some(hash(&r.data).as_str()) {
            out.insert(r.key, r.changed_at.unwrap_or(0));
        }
    }
    Ok(out)
}

/// Remembers a record as the server has it: `None` once it's deleted there.
fn remember(conn: &Connection, kind: &str, key: &str, hash: Option<&str>) -> Result<()> {
    match hash {
        Some(h) => conn.execute(
            "INSERT INTO sync_sent (kind, key, hash) VALUES (?1, ?2, ?3) ON CONFLICT (kind, key) DO UPDATE SET hash = excluded.hash",
            params![kind, key, h],
        )?,
        None => {
            if kind == "word" {
                conn.execute("DELETE FROM deleted_words WHERE text = ?1", [key])?;
            }
            conn.execute("DELETE FROM sync_sent WHERE kind = ?1 AND key = ?2", params![kind, key])?
        }
    };
    Ok(())
}

// ---------------------------------------------------------------- what other devices sent

/// Applies the other devices' changes: words first, so their reviews find them. Returns the words it left alone,
/// because they were changed or deleted here later than the copy that came: they are still to be sent. `lost`: as in
/// `unsent_words`.
pub fn apply(conn: &Connection, device: &str, incoming: &[Change], lost: bool) -> Result<HashSet<String>> {
    let mut kept = HashSet::new();
    let unsent = if incoming.iter().any(|c| c.kind == "word") { unsent_words(conn, lost)? } else { HashMap::new() };
    let mine: HashSet<(String, String)> = {
        let mut st = conn.prepare("SELECT kind, key FROM sync_sent")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let order = |c: &Change| match c.kind.as_str() {
        "word" => 0,
        "review" => 1,
        _ => 2,
    };
    let mut sorted: Vec<&Change> = incoming.iter().collect();
    sorted.sort_by_key(|c| order(c));
    for c in sorted {
        let empty = Value::Null;
        let d = c.data.as_ref().unwrap_or(&empty);
        match c.kind.as_str() {
            "word" if unsent.get(&c.key).copied().or(deleted_at(conn, &c.key)?).is_some_and(|here| here > c.changed_at) => {
                // Its sentences are still added to the ones here (a deleted word stays deleted).
                merge_contexts(conn, d, c.changed_at)?;
                kept.insert(c.key.clone());
            }
            "word" if c.deleted => {
                if let Some(id) = saved::find(conn, &c.key)? {
                    conn.execute("DELETE FROM saved_words WHERE id = ?1", [id])?;
                }
                kept.remove(&c.key);
            }
            "word" => {
                apply_word(conn, d, c.changed_at)?;
                kept.remove(&c.key);
            }
            "review" => {
                let (Some(word), Some(at), Some(mode)) = (d["word"].as_str(), d["at"].as_i64(), d["mode"].as_str()) else {
                    if c.deleted {
                        delete_review(conn, &c.key)?;
                    }
                    continue;
                };
                let Some(id) = saved::find(conn, word)? else { continue };
                conn.execute(
                    "INSERT INTO word_reviews (word_id, at, mode, grade, correct, typed, seconds)
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7 WHERE NOT EXISTS (SELECT 1 FROM word_reviews WHERE word_id = ?1 AND at = ?2 AND mode = ?3)",
                    params![id, at, mode, d["grade"].as_i64().unwrap_or(3), d["correct"].as_bool(), d["typed"].as_str().unwrap_or(""), d["seconds"].as_i64().unwrap_or(0)],
                )?;
            }
            kind => {
                // This computer's own records come back only after the server lost its data: this copy wins.
                let own = d["device"].as_str() == Some(device) || (MINE.contains(&kind) && mine.contains(&(c.kind.clone(), c.key.clone())));
                if c.deleted {
                    conn.execute("DELETE FROM synced WHERE kind = ?1 AND key = ?2", params![kind, c.key])?;
                    // The server has one of this computer's own records as deleted while this computer still has it
                    // (it refused a later copy): send it again.
                    if ONLY_HERE.contains(&kind) && mine.contains(&(c.kind.clone(), c.key.clone())) {
                        conn.execute("UPDATE sync_sent SET hash = '' WHERE kind = ?1 AND key = ?2", params![kind, c.key])?;
                    }
                } else if !own {
                    conn.execute(
                        "INSERT INTO synced (kind, key, data, changed_at) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT (kind, key) DO UPDATE SET data = excluded.data, changed_at = excluded.changed_at",
                        params![kind, c.key, d.to_string(), c.changed_at],
                    )?;
                }
            }
        }
    }
    Ok(kept)
}

fn delete_review(conn: &Connection, key: &str) -> Result<()> {
    let mut parts = key.rsplitn(3, '|');
    let (Some(mode), Some(at), Some(word)) = (parts.next(), parts.next().and_then(|a| a.parse::<i64>().ok()), parts.next()) else {
        return Ok(());
    };
    if let Some(id) = saved::find(conn, word)? {
        conn.execute("DELETE FROM word_reviews WHERE word_id = ?1 AND at = ?2 AND mode = ?3", params![id, at, mode])?;
    }
    Ok(())
}

/// A word as another device has it: its fields replace this computer's, and its sentences are added to the ones
/// here. Sentences from an episode in the Library point at it, so they play.
fn apply_word(conn: &Connection, d: &Value, changed_at: i64) -> Result<()> {
    let s = |k: &str| d[k].as_str().unwrap_or("").to_string();
    let text = s("text").trim().to_string();
    if text.is_empty() {
        return Ok(());
    }
    let id = saved::find(conn, &text)?;
    if let Some(id) = id {
        conn.execute("UPDATE saved_words SET text = ?2 WHERE id = ?1", params![id, text])?;
    }
    let added = d["addedAt"].as_i64().unwrap_or(changed_at / 1000);
    // A text `fit` cut down for the server comes back as the start of the one here: the full one stays.
    let cut = may_be_cut(d);
    let here: Option<(String, String, String)> = conn
        .query_row("SELECT meaning, note, explanation FROM saved_words WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let keep = |k: &str, mine: Option<&String>| -> String {
        let came = s(k);
        match mine {
            Some(m) if cut && m.len() > came.len() && m.starts_with(&came) => m.clone(),
            _ => came,
        }
    };
    let (meaning, note, explanation) = match &here {
        Some((m, n, e)) => (keep("meaning", Some(m)), keep("note", Some(n)), keep("explanation", Some(e))),
        None => (s("meaning"), s("note"), s("explanation")),
    };
    conn.execute(
        "INSERT INTO saved_words (text, headword, ipa, meaning, note, explanation, card, due_at, level, added_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (text) DO UPDATE SET text = excluded.text, headword = excluded.headword, ipa = excluded.ipa,
           meaning = excluded.meaning, note = excluded.note, explanation = excluded.explanation, card = excluded.card,
           due_at = excluded.due_at, level = excluded.level, added_at = MIN(saved_words.added_at, excluded.added_at), updated_at = excluded.updated_at",
        params![
            text,
            s("headword"),
            s("ipa"),
            meaning,
            note,
            explanation,
            d["card"].as_str(),
            d["dueAt"].as_i64(),
            d["level"].as_str().unwrap_or("new"),
            added,
            // Rounded up: if this computer sends the word back (its sentences merged with the ones here), it must not
            // look older than the copy that came, or the server refuses it and sends that copy again, over and over.
            (changed_at + 999).div_euclid(1000),
        ],
    )?;
    conn.execute("DELETE FROM deleted_words WHERE text = ?1", [word_key(&text)])?;
    merge_contexts(conn, d, changed_at)
}

/// Adds another device's sentences of a word to the ones here, if the word is here.
fn merge_contexts(conn: &Connection, d: &Value, changed_at: i64) -> Result<()> {
    let text = d["text"].as_str().unwrap_or("");
    let added = d["addedAt"].as_i64().unwrap_or(changed_at / 1000);
    let Some(id) = saved::find(conn, text)? else { return Ok(()) };
    // Added on two devices: the day shown is the first.
    conn.execute("UPDATE saved_words SET added_at = ?2 WHERE id = ?1 AND added_at > ?2", params![id, added])?;
    for c in d["contexts"].as_array().into_iter().flatten() {
        let sentence = c["sentence"].as_str().unwrap_or("");
        let idx = c["idx"].as_i64().unwrap_or(0);
        let audio = c["audioUrl"].as_str();
        let practised = c["practisedAt"].as_i64();
        let item: Option<i64> = match audio {
            Some(url) => conn
                .query_row("SELECT i.id FROM items i JOIN episodes e ON e.id = i.episode_id WHERE e.audio_url = ?1", [url], |r| r.get(0))
                .optional()?,
            None => None,
        };
        let here: Option<(i64, Option<i64>)> = conn
            .query_row(
                "SELECT rowid, practised_at FROM word_contexts WHERE word_id = ?1 AND idx = ?2 AND sentence = ?3",
                params![id, idx, sentence],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match here {
            Some((rowid, was)) => {
                if practised.unwrap_or(0) > was.unwrap_or(0) {
                    conn.execute("UPDATE word_contexts SET practised_at = ?2 WHERE rowid = ?1", params![rowid, practised])?;
                }
                // A sentence that lost where it came from (its episode left the Library before that was kept) gets it
                // back from the other device's copy, so it isn't sent back without it.
                conn.execute(
                    "UPDATE word_contexts SET audio_url = COALESCE(audio_url, ?2), title = COALESCE(title, ?3),
                       source = COALESCE(source, ?4), bytes = COALESCE(bytes, ?5)
                     WHERE rowid = ?1 AND item_id IS NULL",
                    params![rowid, audio, c["title"].as_str(), c["source"].as_str(), c["bytes"].as_i64()],
                )?;
            }
            None => {
                conn.execute(
                    "INSERT OR IGNORE INTO word_contexts (word_id, item_id, idx, sentence, typed, start_ms, end_ms, sentence_start_ms,
                       sentence_end_ms, added_at, practised_at, audio_url, title, source, from_ai, bytes)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                    params![
                        id,
                        item,
                        idx,
                        sentence,
                        c["typed"].as_str().unwrap_or(""),
                        c["startMs"].as_i64().unwrap_or(0),
                        c["endMs"].as_i64().unwrap_or(0),
                        c["sentenceStartMs"].as_i64().unwrap_or(0),
                        c["sentenceEndMs"].as_i64().unwrap_or(0),
                        c["addedAt"].as_i64().unwrap_or(added),
                        practised,
                        audio,
                        c["title"].as_str(),
                        c["source"].as_str(),
                        c["fromAi"].as_bool().unwrap_or(false),
                        c["bytes"].as_i64(),
                    ],
                )?;
            }
        }
    }
    Ok(())
}

/// Starts over with another account (or after the server lost its data): everything is sent again.
fn forget(conn: &Connection, other_account: bool) -> Result<()> {
    conn.execute("DELETE FROM sync_sent", [])?;
    if other_account {
        conn.execute("DELETE FROM synced", [])?;
        conn.execute("DELETE FROM deleted_words", [])?;
    }
    conn.execute("DELETE FROM settings WHERE key IN (?1, ?2)", params![CURSOR, LAST])?;
    Ok(())
}

// ---------------------------------------------------------------- talking to the server

#[derive(Deserialize)]
struct Answer {
    cursor: i64,
    changes: Vec<Change>,
    more: bool,
    #[serde(default)]
    reset: bool,
}

async fn post(token: &str, since: i64, changes: &[Change]) -> Result<Answer, Problem> {
    let r = crate::podcasts::HTTP
        .post(format!("{}/v1/sync", *account::API))
        .bearer_auth(token)
        .json(&json!({ "since": since, "changes": changes }))
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|_| Problem::Offline)?;
    match r.status().as_u16() {
        200 => r.json().await.map_err(|_| Problem::Failed("The server's answer couldn't be read.".into())),
        401 => Err(Problem::SignedOut),
        413 => Err(Problem::Failed("This account has reached the sync limit.".into())),
        s => Err(Problem::Failed(format!("The server answered {s}."))),
    }
}

#[derive(Debug, PartialEq)]
enum Problem {
    Offline,
    SignedOut,
    /// Another account signed in (or nobody) while the server was answering: the answer isn't for this one.
    Switched,
    Failed(String),
}

fn device(db: &Db) -> Result<String> {
    if let Some(d) = db.get_setting(DEVICE)?.filter(|d| !d.is_empty()) {
        return Ok(d);
    }
    let d = format!("desktop-{}", &account::random(9));
    db.set_setting(DEVICE, &d)?;
    Ok(d)
}

/// The account that asked is still the one signed in.
fn still(conn: &Connection, account_id: i64) -> Result<(), Problem> {
    match account::stored_in(conn) {
        Some(a) if a.id == account_id => Ok(()),
        _ => Err(Problem::Switched),
    }
}

/// One sync: send what changed, take in what the other devices changed. Returns how many changes came in.
async fn run(db: &Db, token: &str, account_id: i64) -> Result<usize, Problem> {
    run_with(db, account_id, |since, send| async move { post(token, since, &send).await }).await
}

/// `run`, with `post` as the server.
async fn run_with<F: Future<Output = Result<Answer, Problem>>>(db: &Db, account_id: i64, post: impl Fn(i64, Vec<Change>) -> F) -> Result<usize, Problem> {
    let fail = |e: anyhow::Error| Problem::Failed(format!("{e:#}"));
    let device = device(db).map_err(fail)?;
    {
        let c = db.conn();
        let was: Option<String> = c.query_row("SELECT value FROM settings WHERE key = ?1", [ACCOUNT], |r| r.get(0)).optional().map_err(|e| fail(e.into()))?;
        if was.as_deref() != Some(&account_id.to_string()) {
            forget(&c, true).map_err(fail)?;
            drop(c);
            db.set_setting(ACCOUNT, &account_id.to_string()).map_err(fail)?;
        }
    }
    let mut received = 0;
    for _round in 0..2 {
        let (outgoing, mut since) = {
            let c = db.conn();
            let records = build(&c, &device).map_err(fail)?;
            let since: i64 = c
                .query_row("SELECT value FROM settings WHERE key = ?1", [CURSOR], |r| r.get::<_, String>(0))
                .optional()
                .map_err(|e| fail(e.into()))?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            (changes(&c, &records).map_err(fail)?, since)
        };
        let mut incoming: Vec<Change> = Vec::new();
        // Copies of words that came before the server took a later one from here: only their sentences count.
        let mut older: Vec<Change> = Vec::new();
        let mut reset = false;
        let mut chunks = outgoing.chunks(CHUNK).peekable();
        loop {
            let chunk = chunks.next().unwrap_or(&[]);
            let send: Vec<Change> = chunk.iter().map(|(c, _)| c.clone()).collect();
            let answer = post(since, send).await?;
            reset |= answer.reset;
            since = answer.cursor;
            let came: HashSet<(String, String)> = answer.changes.iter().map(|c| (c.kind.clone(), c.key.clone())).collect();
            {
                let c = db.conn();
                still(&c, account_id)?;
                // What the server took is remembered as sent; what it refused comes back newer, below.
                let mut taken = HashSet::new();
                for (change, h) in chunk {
                    if !came.contains(&(change.kind.clone(), change.key.clone())) {
                        remember(&c, &change.kind, &change.key, h.as_deref()).map_err(fail)?;
                        taken.insert((change.kind.as_str(), change.key.as_str()));
                    }
                }
                older.extend(incoming.extract_if(.., |c| taken.contains(&(c.kind.as_str(), c.key.as_str()))));
            }
            incoming.extend(answer.changes);
            if chunks.peek().is_none() && !answer.more {
                break;
            }
        }
        {
            let mut c = db.conn();
            let tx = c.transaction().map_err(|e| fail(e.into()))?;
            still(&tx, account_id)?;
            for w in older.iter().filter(|w| w.kind == "word" && !w.deleted) {
                merge_contexts(&tx, w.data.as_ref().unwrap_or(&Value::Null), w.changed_at).map_err(fail)?;
            }
            let kept = apply(&tx, &device, &incoming, reset).map_err(fail)?;
            // Words and reviews are now here as they came, so they aren't sent back. The rest is kept apart, not sent.
            for ch in &incoming {
                if ch.kind == "word" && kept.contains(&ch.key) {
                    continue;
                }
                if ch.kind == "word" || ch.kind == "review" {
                    let h = ch.data.as_ref().filter(|_| !ch.deleted).map(hash);
                    remember(&tx, &ch.kind, &ch.key, h.as_deref()).map_err(fail)?;
                }
            }
            if reset {
                forget(&tx, false).map_err(fail)?;
            }
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![CURSOR, since.to_string()],
            )
            .map_err(|e| fail(e.into()))?;
            tx.commit().map_err(|e| fail(e.into()))?;
        }
        received += incoming.len();
        if !reset {
            break;
        }
    }
    db.set_setting(LAST, &now_ms().to_string()).map_err(fail)?;
    Ok(received)
}

// ---------------------------------------------------------------- running by itself

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// "off" (not signed in), "syncing", "synced" or "failed".
    pub state: &'static str,
    /// The last sync that worked, unix ms.
    pub last: Option<i64>,
    pub error: Option<String>,
    /// Never synced with this account yet: everything here is being added to it.
    pub first: bool,
    pub words: i64,
    pub days: i64,
    pub episodes: i64,
}

pub struct Syncer {
    nudge: Notify,
    /// One sync at a time: the button can be pressed while one runs by itself.
    one: tokio::sync::Mutex<()>,
    status: Mutex<(&'static str, Option<String>)>,
}

impl Default for Syncer {
    fn default() -> Self {
        Syncer { nudge: Notify::new(), one: Default::default(), status: Mutex::new(("synced", None)) }
    }
}

impl Syncer {
    /// Sync soon: after a few quiet seconds, so a burst of changes goes in one request.
    pub fn soon(&self) {
        self.nudge.notify_one();
    }

    pub fn status(&self, db: &Db) -> Status {
        let (state, error) = self.status.lock().unwrap().clone();
        let signed_in = account::stored(db).is_some();
        let last = db.get_setting(LAST).ok().flatten().and_then(|v| v.parse().ok());
        let c = db.conn();
        let count = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
        Status {
            state: if signed_in { state } else { "off" },
            last,
            error: error.filter(|_| state == "failed"),
            first: signed_in && last.is_none(),
            words: count("SELECT COUNT(*) FROM saved_words"),
            days: count("SELECT COUNT(DISTINCT day) FROM practice_all WHERE seconds > 0"),
            episodes: count("SELECT COUNT(DISTINCT item_id) FROM attempts"),
        }
    }

    fn set(&self, state: &'static str, error: Option<String>) {
        *self.status.lock().unwrap() = (state, error);
    }

    /// Syncs now, if signed in. `on_status` is told each change of state.
    pub async fn now(&self, db: &Db, on_status: &(dyn Fn(Status) + Send + Sync)) -> Option<usize> {
        let _one = self.one.lock().await;
        let (Some(acc), Some(token)) = (account::stored(db), account::token()) else {
            on_status(self.status(db));
            return None;
        };
        self.set("syncing", None);
        on_status(self.status(db));
        let result = run(db, &token, acc.id).await;
        let received = match result {
            Ok(n) => {
                self.set("synced", None);
                Some(n)
            }
            Err(Problem::SignedOut) => {
                // The session ended elsewhere: the account check signs this computer out.
                let _ = account::refresh(db).await;
                self.set("synced", None);
                None
            }
            Err(Problem::Switched) => {
                self.set("synced", None);
                self.soon();
                None
            }
            Err(Problem::Offline) => {
                self.set("failed", Some("Couldn't reach Eksigo. Your changes are kept here and sync when the connection is back.".into()));
                None
            }
            Err(Problem::Failed(e)) => {
                self.set("failed", Some(e));
                None
            }
        };
        on_status(self.status(db));
        received
    }

    /// The loop that syncs by itself: at once, then a few seconds after each nudge, and every ten minutes. After a
    /// sync that failed (offline, or the server had a problem) it tries again sooner: 15 s, doubling to 5 minutes.
    pub async fn run_forever(&self, db: &Db, on_status: &(dyn Fn(Status) + Send + Sync), on_received: &(dyn Fn() + Send + Sync)) {
        let mut retry = 0;
        loop {
            if self.now(db, on_status).await.is_some_and(|n| n > 0) {
                on_received();
            }
            retry = if self.status.lock().unwrap().0 == "failed" { retry_after(retry) } else { 0 };
            let wait = if retry > 0 { retry } else { 600 };
            let _ = tokio::time::timeout(Duration::from_secs(wait), self.nudge.notified()).await;
            // Let a burst of changes settle.
            loop {
                if tokio::time::timeout(Duration::from_secs(4), self.nudge.notified()).await.is_err() {
                    break;
                }
            }
        }
    }
}

/// The wait before the next try after a failed sync, in seconds: 15, then double the last, at most 5 minutes.
fn retry_after(last: u64) -> u64 {
    (last * 2).clamp(15, 300)
}

/// The phone's listening, newest first, for Today (design D20): episodes heard in the last three days.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Heard {
    pub audio_url: String,
    pub feed_url: Option<String>,
    pub guid: Option<String>,
    pub title: String,
    pub show: String,
    pub artwork_url: Option<String>,
    pub duration_s: Option<f64>,
    pub position_s: Option<f64>,
    pub finished: bool,
    pub listened_at: i64,
    /// Dictated here since: shown as Practised.
    pub practised: bool,
}

pub fn heard(conn: &Connection, since: i64) -> Result<Vec<Heard>> {
    let mut st = conn.prepare(
        "SELECT data FROM synced WHERE kind = 'listen' ORDER BY json_extract(data, '$.listenedAt') DESC LIMIT 40",
    )?;
    let rows = st.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for raw in rows {
        let Ok(d) = serde_json::from_str::<Value>(&raw) else { continue };
        let (Some(audio), Some(at)) = (d["audioUrl"].as_str(), d["listenedAt"].as_i64()) else { continue };
        if at < since {
            continue;
        }
        let practised: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM attempts a JOIN items i ON i.id = a.item_id JOIN episodes e ON e.id = i.episode_id
             WHERE e.audio_url = ?1 AND a.updated_at * 1000 >= ?2)",
            params![audio, at],
            |r| r.get(0),
        )?;
        let s = |k: &str| d[k].as_str().map(str::to_string);
        out.push(Heard {
            audio_url: audio.into(),
            feed_url: s("feedUrl"),
            guid: s("guid"),
            title: s("episode").unwrap_or_default(),
            show: s("show").unwrap_or_default(),
            artwork_url: s("artworkUrl"),
            duration_s: d["durationS"].as_f64(),
            position_s: d["positionS"].as_f64(),
            finished: d["finished"].as_bool().unwrap_or(false),
            listened_at: at,
            practised,
        });
        if out.len() == 5 {
            break;
        }
    }
    Ok(out)
}

/// The Library's episode for something heard on the phone: found by its audio address, or read from its feed.
pub fn episode_for(conn: &Connection, audio_url: &str, guid: Option<&str>) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM episodes WHERE audio_url = ?1 OR (?2 IS NOT NULL AND guid = ?2) ORDER BY audio_url = ?1 DESC LIMIT 1",
            params![audio_url, guid],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn not_found() -> anyhow::Error {
    anyhow!("This episode isn't in its show's feed any more.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn seed(c: &Connection) {
        c.execute_batch(
            "INSERT INTO shows (id, feed_url, title, artwork_url) VALUES (1, 'https://f/feed', 'Slow Stories', 'https://f/art.jpg');
             INSERT INTO episodes (id, show_id, guid, title, audio_url, audio_bytes) VALUES (1, 1, 'g1', 'A market at dawn', 'https://f/1.mp3', 1000);
             INSERT INTO items (id, episode_id, title, source, state, added_at) VALUES (1, 1, 'A market at dawn', 'Slow Stories', 'ready', 0);
             INSERT INTO sentences (item_id, idx, start_ms, end_ms, text, words) VALUES (1, 0, 0, 2000, 'It opens at dawn.', '[]'),
                (1, 1, 2000, 5000, 'People follow through.', '[]');
             INSERT INTO attempts (id, item_id, started_at, updated_at, seconds) VALUES (1, 1, 100, 200, 60);
             INSERT INTO answers (attempt_id, idx, kind, original, typed, credit, total, answered_at)
                VALUES (1, 0, 'typed', 'It opens at dawn.', 'It opens at dawn.', 4, 4, 150),
                       (1, 1, 'typed', 'People follow through.', 'People fall through.', 2, 3, 200);
             INSERT INTO saved_words (id, text, meaning, added_at, updated_at) VALUES (1, 'follow through', '贯彻到底', 10, 20);
             INSERT INTO word_contexts (word_id, item_id, idx, sentence, start_ms, end_ms, added_at) VALUES (1, 1, 1, 'People follow through.', 2500, 4000, 20);
             INSERT INTO word_reviews (word_id, at, mode, grade) VALUES (1, 300, 'recall', 3);
             INSERT INTO practice_days (day, kind, seconds) VALUES ('2026-11-12', 'dictation', 60);",
        )
        .unwrap();
    }

    fn sent_all(c: &Connection, records: &[Record]) {
        for (ch, h) in changes(c, records).unwrap() {
            remember(c, &ch.kind, &ch.key, h.as_deref()).unwrap();
        }
    }

    #[test]
    fn builds_a_record_of_each_kind() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        let r = build(&c, "desktop-a").unwrap();
        let kinds: Vec<_> = r.iter().map(|r| (r.kind, r.key.as_str())).collect();
        assert_eq!(
            kinds,
            [
                ("word", "follow through"),
                ("review", "follow through|300|recall"),
                ("missed", "https://f/1.mp3|1"),
                ("practice", "https://f/1.mp3|100"),
                ("day", "2026-11-12|dictation|desktop-a"),
            ]
        );
        let word = &r[0];
        assert_eq!(word.changed_at, Some(300_000)); // the review is the latest change
        assert_eq!(word.data["contexts"][0]["audioUrl"], "https://f/1.mp3");
        assert_eq!(r[2].data["typed"], "People fall through.");
        assert_eq!(r[2].data["feedUrl"], "https://f/feed");
        assert_eq!(r[3].data["accuracy"], 857);
    }

    #[test]
    fn sends_only_what_changed_and_deletions() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        let r = build(&c, "d").unwrap();
        assert_eq!(changes(&c, &r).unwrap().len(), 5);
        sent_all(&c, &r);
        assert!(changes(&c, &build(&c, "d").unwrap()).unwrap().is_empty());

        c.execute("UPDATE saved_words SET note = 'mine', updated_at = 400 WHERE id = 1", []).unwrap();
        let ch = changes(&c, &build(&c, "d").unwrap()).unwrap();
        assert_eq!(ch.len(), 1);
        assert_eq!((ch[0].0.kind.as_str(), ch[0].0.changed_at), ("word", 400_000));

        c.execute("DELETE FROM saved_words", []).unwrap();
        let ch: Vec<_> = changes(&c, &build(&c, "d").unwrap()).unwrap().into_iter().map(|(c, _)| (c.kind, c.deleted)).collect();
        assert_eq!(ch, [("review".to_string(), true), ("word".to_string(), true)]);
    }

    /// Taken off the phone, then put back: the second send must be newer than the deletion, or the server keeps
    /// the deletion and the phone never gets the sentence again.
    #[test]
    fn a_missed_sentence_put_back_on_the_phone_goes_with_the_time_it_is_sent() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        sent_all(&c, &build(&c, "d").unwrap());
        crate::dictation::send_to_phone(&c, 1, 1, false).unwrap();
        let off = changes(&c, &build(&c, "d").unwrap()).unwrap();
        assert_eq!((off[0].0.kind.as_str(), off[0].0.deleted), ("missed", true));
        sent_all(&c, &build(&c, "d").unwrap());
        crate::dictation::send_to_phone(&c, 1, 1, true).unwrap();
        let back = changes(&c, &build(&c, "d").unwrap()).unwrap();
        assert_eq!(back[0].0.kind, "missed");
        assert!(back[0].0.changed_at >= off[0].0.changed_at, "answered at 200 s, but sent now");
        // Words keep their own time: the phone changes them too.
        c.execute("UPDATE saved_words SET note = 'x', updated_at = 400 WHERE id = 1", []).unwrap();
        let w = changes(&c, &build(&c, "d").unwrap()).unwrap();
        assert!(w.iter().any(|(ch, _)| ch.kind == "word" && ch.changed_at == 400_000));
    }

    /// The server says one of this computer's missed sentences is deleted while it's still here: it goes again.
    #[test]
    fn a_missed_sentence_the_server_has_deleted_is_sent_again() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        sent_all(&c, &build(&c, "d").unwrap());
        let gone = Change { kind: "missed".into(), key: "https://f/1.mp3|1".into(), changed_at: 9_999, deleted: true, data: None };
        apply(&c, "d", &[gone], false).unwrap();
        let again = changes(&c, &build(&c, "d").unwrap()).unwrap();
        assert_eq!(again.iter().map(|(ch, _)| (ch.kind.as_str(), ch.deleted)).collect::<Vec<_>>(), [("missed", false)]);
    }

    #[test]
    fn a_word_from_the_phone_lands_in_my_words_and_isnt_sent_back() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        sent_all(&c, &build(&c, "d").unwrap());
        let word = json!({
            "text": "Gist", "headword": "gist", "ipa": "dʒɪst", "meaning": "要点", "note": "", "explanation": "", "card": null,
            "dueAt": null, "level": "new", "addedAt": 500,
            "contexts": [{"audioUrl": "https://f/1.mp3", "title": "A market at dawn", "source": "Slow Stories", "idx": 0,
                          "sentence": "It opens at dawn.", "typed": "", "startMs": 0, "endMs": 900, "sentenceStartMs": 0,
                          "sentenceEndMs": 2000, "addedAt": 500, "practisedAt": null}],
        });
        let review = json!({"word": "Gist", "at": 600, "mode": "type", "grade": 4, "correct": true, "typed": "gist", "seconds": 3});
        let incoming = vec![
            Change { kind: "review".into(), key: "gist|600|type".into(), changed_at: 600_000, deleted: false, data: Some(review.clone()) },
            Change { kind: "word".into(), key: "gist".into(), changed_at: 600_000, deleted: false, data: Some(word.clone()) },
        ];
        apply(&c, "d", &incoming, false).unwrap();
        for ch in &incoming {
            remember(&c, &ch.kind, &ch.key, Some(&hash(ch.data.as_ref().unwrap()))).unwrap();
        }
        // The episode is in the Library: the sentence points at it, so it plays.
        let item: Option<i64> = c.query_row("SELECT c.item_id FROM word_contexts c JOIN saved_words w ON w.id = c.word_id WHERE w.text = 'Gist'", [], |r| r.get(0)).unwrap();
        assert_eq!(item, Some(1));
        assert_eq!(c.query_row("SELECT COUNT(*) FROM word_reviews", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
        // Built again, it's the same as what came: nothing to send back.
        assert!(changes(&c, &build(&c, "d").unwrap()).unwrap().is_empty());
        // And applying it twice changes nothing.
        apply(&c, "d", &incoming, false).unwrap();
        assert_eq!(c.query_row("SELECT COUNT(*) FROM word_contexts", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    }

    #[test]
    fn a_word_added_on_two_devices_keeps_the_first_day() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        let word = |added: i64| json!({ "text": "follow through", "meaning": "m", "level": "new", "addedAt": added, "contexts": [] });
        let added = || c.query_row("SELECT added_at FROM saved_words WHERE id = 1", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(added(), 10);
        let come = |w: &Value| {
            apply(&c, "d", &[Change { kind: "word".into(), key: "follow through".into(), changed_at: 600_000, deleted: false, data: Some(w.clone()) }], false).unwrap();
            remember(&c, "word", "follow through", Some(&hash(w))).unwrap();
        };
        come(&word(500));
        assert_eq!(added(), 10);
        // The other device hears of it.
        assert!(changes(&c, &build(&c, "d").unwrap()).unwrap().iter().any(|(ch, _)| ch.kind == "word" && ch.data.as_ref().unwrap()["addedAt"] == 10));
        come(&word(5));
        assert_eq!(added(), 5);
    }

    /// The episode leaves the Library, then the show goes too: the word's sentence still says where it came from, so
    /// its record doesn't change (it would no longer match the phone's, and the phone couldn't play it).
    #[test]
    fn a_words_sentence_keeps_its_episode_when_the_item_and_the_show_go() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        c.execute("UPDATE items SET bytes = 1234 WHERE id = 1", []).unwrap();
        let before = build(&c, "d").unwrap().remove(0);
        assert_eq!(before.data["contexts"][0]["bytes"], 1234);
        crate::library::remove_item(&c, 1).unwrap();
        assert_eq!(build(&c, "d").unwrap().remove(0).data, before.data);
        c.execute("DELETE FROM shows", []).unwrap();
        assert_eq!(build(&c, "d").unwrap().remove(0).data, before.data);
    }

    /// The show goes while the episode is still in the Library: the item stays, the sentence keeps its address.
    #[test]
    fn a_words_sentence_keeps_its_address_when_only_the_show_goes() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        c.execute("UPDATE items SET bytes = 1234 WHERE id = 1", []).unwrap();
        let before = build(&c, "d").unwrap().remove(0);
        c.execute("DELETE FROM shows", []).unwrap();
        assert_eq!(build(&c, "d").unwrap().remove(0).data, before.data);
    }

    /// A word whose copy here differs from the one that came (a sentence only this computer has) goes back with a
    /// time no older than that copy's, so the server takes it instead of sending its own again and again.
    #[test]
    fn a_word_sent_back_after_merging_is_not_older_than_the_copy_that_came() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        sent_all(&c, &build(&c, "d").unwrap());
        let mut word = build(&c, "d").unwrap().remove(0).data;
        word["contexts"] = json!([]);
        word["note"] = json!("from the phone");
        let came = Change { kind: "word".into(), key: "follow through".into(), changed_at: 900_123, deleted: false, data: Some(word.clone()) };
        apply(&c, "d", std::slice::from_ref(&came), false).unwrap();
        remember(&c, "word", "follow through", Some(&hash(&word))).unwrap();
        let back = changes(&c, &build(&c, "d").unwrap()).unwrap();
        let w = back.iter().find(|(ch, _)| ch.kind == "word").expect("the merged word goes back");
        assert!(w.0.changed_at >= came.changed_at, "{} < {}", w.0.changed_at, came.changed_at);
        assert_eq!(w.0.data.as_ref().unwrap()["note"], "from the phone");
    }

    /// A word too large for the server loses its oldest sentences, then some of its explanation and note, in what is
    /// sent; everything stays here.
    #[test]
    fn a_word_too_large_for_the_server_is_cut_down_to_fit() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        let long = "x".repeat(600);
        for i in 0..40 {
            c.execute(
                "INSERT INTO word_contexts (word_id, item_id, idx, sentence, start_ms, end_ms, added_at) VALUES (1, NULL, ?1, ?2, 0, 0, ?1)",
                params![100 + i, format!("{i} {long}")],
            )
            .unwrap();
        }
        let w = build(&c, "d").unwrap().remove(0);
        assert!(w.data.to_string().len() <= MAX_RECORD);
        let ctx = w.data["contexts"].as_array().unwrap();
        assert!(ctx.len() > 1 && ctx.len() < 41);
        assert!(ctx.last().unwrap()["sentence"].as_str().unwrap().starts_with("39 "), "the newest sentences stay");
        assert_eq!(c.query_row("SELECT COUNT(*) FROM word_contexts", [], |r| r.get::<_, i64>(0)).unwrap(), 41);

        c.execute("DELETE FROM word_contexts WHERE idx >= 100", []).unwrap();
        c.execute("UPDATE saved_words SET note = ?1, explanation = ?2", params!["é".repeat(9000), "y".repeat(9000)]).unwrap();
        let w = build(&c, "d").unwrap().remove(0);
        assert!(w.data.to_string().len() <= MAX_RECORD);
        assert_eq!(w.data["explanation"], "");
        assert!(w.data["note"].as_str().unwrap().len() > 1000);
    }

    /// The phone sends back the cut-down copy of a long word (after a review there): the full note and explanation
    /// stay here.
    #[test]
    fn a_word_cut_down_for_the_server_keeps_its_full_text_here() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        let (note, explanation) = ("n".repeat(20_000), "e".repeat(3_000));
        c.execute("UPDATE saved_words SET note = ?1, explanation = ?2", params![note, explanation]).unwrap();
        let sent = build(&c, "d").unwrap().remove(0).data;
        assert!(sent["note"].as_str().unwrap().len() < note.len());
        let came = Change { kind: "word".into(), key: "follow through".into(), changed_at: 900_000, deleted: false, data: Some(sent) };
        apply(&c, "d", &[came], false).unwrap();
        let (n, e): (String, String) = c.query_row("SELECT note, explanation FROM saved_words", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((n.len(), e.len()), (note.len(), explanation.len()));
        // A short note changed on the phone still replaces the one here.
        let mut w = build(&c, "d").unwrap().remove(0).data;
        c.execute("UPDATE saved_words SET note = 'long note here', explanation = ''", []).unwrap();
        w["note"] = json!("long");
        w["explanation"] = json!("");
        apply(&c, "d", &[Change { kind: "word".into(), key: "follow through".into(), changed_at: 950_000, deleted: false, data: Some(w) }], false).unwrap();
        assert_eq!(c.query_row("SELECT note FROM saved_words", [], |r| r.get::<_, String>(0)).unwrap(), "long");
    }

    /// A sentence that lost its episode before that was kept gets the address back from the phone's copy.
    #[test]
    fn a_sentence_that_lost_its_episode_gets_it_back_from_the_phone() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        c.execute("UPDATE items SET bytes = 1234 WHERE id = 1", []).unwrap();
        let full = build(&c, "d").unwrap().remove(0).data;
        // As it was before migration 19: the item goes, nothing is kept.
        c.execute("DROP TRIGGER word_contexts_keep_item", []).unwrap();
        crate::library::remove_item(&c, 1).unwrap();
        assert!(build(&c, "d").unwrap().remove(0).data["contexts"][0]["audioUrl"].is_null());
        apply(&c, "d", &[Change { kind: "word".into(), key: "follow through".into(), changed_at: 900_000, deleted: false, data: Some(full.clone()) }], false).unwrap();
        assert_eq!(build(&c, "d").unwrap().remove(0).data["contexts"], full["contexts"]);
    }

    /// A word that can't be made small enough isn't sent (the server would refuse the whole sync), and isn't taken for
    /// deleted either.
    #[test]
    fn a_word_too_large_even_after_cutting_waits_here() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        sent_all(&c, &build(&c, "d").unwrap());
        c.execute("UPDATE saved_words SET headword = ?1, updated_at = 999", [&"h".repeat(20_000)]).unwrap();
        let ch = changes(&c, &build(&c, "d").unwrap()).unwrap();
        assert!(ch.iter().all(|(c, _)| c.kind != "word"), "{ch:?}");
    }

    /// The learner edits or deletes a word while the server's answer, with an older copy from the phone, is on its way.
    #[test]
    fn a_later_change_here_is_kept_and_still_sent() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        let r = build(&c, "d").unwrap();
        sent_all(&c, &r);
        let mut data = r[0].data.clone();
        data["note"] = json!("from the phone");
        let phone = |at: i64| Change { kind: "word".into(), key: "follow through".into(), changed_at: at, deleted: false, data: Some(data.clone()) };
        let note = || c.query_row("SELECT note FROM saved_words", [], |r| r.get::<_, String>(0)).optional().unwrap();

        c.execute("UPDATE saved_words SET note = 'mine', updated_at = 500", []).unwrap();
        assert_eq!(apply(&c, "d", &[phone(400_000)], false).unwrap().len(), 1);
        assert_eq!(note().as_deref(), Some("mine"));
        assert!(changes(&c, &build(&c, "d").unwrap()).unwrap().iter().any(|(ch, _)| ch.kind == "word" && ch.changed_at == 500_000));
        assert!(apply(&c, "d", &[phone(600_000)], false).unwrap().is_empty(), "the phone's is the later one");
        assert_eq!(note().as_deref(), Some("from the phone"));

        // Deleted here: the deletion goes with the time it was made, and an older copy doesn't bring the word back.
        crate::words::remove(&c, 1).unwrap();
        c.execute("UPDATE deleted_words SET at = 700", []).unwrap();
        let gone = changes(&c, &build(&c, "d").unwrap()).unwrap();
        assert!(gone.iter().filter(|(ch, _)| ch.kind == "word" || ch.kind == "review").all(|(ch, _)| ch.deleted && ch.changed_at == 700_000));
        assert_eq!(apply(&c, "d", &[phone(650_000)], false).unwrap().len(), 1);
        assert_eq!(note(), None);
        // Changed on the phone after that: it comes back, and nothing is left to delete.
        assert!(apply(&c, "d", &[phone(800_000)], false).unwrap().is_empty());
        assert_eq!(note().as_deref(), Some("from the phone"));
        assert_eq!(deleted_at(&c, "follow through").unwrap(), None);
    }

    fn signed_in(db: &Db, id: i64) {
        let account = json!({ "id": id, "name": "A", "email": null, "provider": "google", "plan": "free" });
        db.set_setting("account", &account.to_string()).unwrap();
        assert_eq!(account::stored(db).expect("a whole account").id, id);
    }

    fn answer(cursor: i64, changes: Vec<Change>) -> Answer {
        Answer { cursor, changes, more: false, reset: false }
    }

    fn note_of(db: &Db, text: &str) -> Option<String> {
        db.conn().query_row("SELECT note FROM saved_words WHERE text = ?1", [text], |r| r.get(0)).optional().unwrap()
    }

    /// The phone's copy of 'follow through', with a sentence only the phone has.
    fn phones(db: &Db, at: i64) -> Change {
        let mut data = build(&db.conn(), "d").unwrap().into_iter().find(|r| r.key == "follow through").unwrap().data;
        data["note"] = json!("from the phone");
        data["contexts"][0]["sentence"] = json!("Only on the phone.");
        data["contexts"][0]["idx"] = json!(0);
        Change { kind: "word".into(), key: "follow through".into(), changed_at: at, deleted: false, data: Some(data) }
    }

    fn sentences_of(db: &Db) -> i64 {
        db.conn().query_row("SELECT COUNT(*) FROM word_contexts WHERE word_id = 1", [], |r| r.get(0)).unwrap()
    }

    /// The first sync goes in several requests. An older copy that comes with one of them doesn't replace the word
    /// that goes with a later one; its sentences are added.
    #[tokio::test]
    async fn an_older_copy_that_came_before_the_word_was_sent_doesnt_replace_it() {
        let db = Db::open_in_memory().unwrap();
        signed_in(&db, 1);
        {
            let c = db.conn();
            seed(&c);
            c.execute("UPDATE saved_words SET note = 'mine', updated_at = 500", []).unwrap();
            for i in 0..CHUNK {
                // Before the word in the table, so it goes in the second request.
                c.execute("INSERT INTO saved_words (id, text, added_at, updated_at) VALUES (?1, ?2, 0, 0)", params![-1 - i as i64, format!("w{i}")]).unwrap();
            }
        }
        let old = phones(&db, 400_000);
        let requests = std::cell::Cell::new(0);
        run_with(&db, 1, |_, send| {
            requests.set(requests.get() + 1);
            let first = requests.get() == 1;
            assert_eq!(send.iter().any(|c| c.key == "follow through"), !first);
            let a = answer(requests.get(), if first { vec![old.clone()] } else { vec![] });
            async move { Ok(a) }
        })
        .await
        .unwrap();
        assert_eq!(requests.get(), 2);
        assert_eq!(note_of(&db, "follow through").as_deref(), Some("mine"));
        assert_eq!(sentences_of(&db), 2);
        let c = db.conn();
        let next = changes(&c, &build(&c, "d").unwrap()).unwrap();
        assert_eq!(next.iter().filter(|(ch, _)| ch.kind == "word").map(|(ch, _)| ch.key.as_str()).collect::<Vec<_>>(), ["follow through"], "goes back with both sentences");
    }

    /// The server came back from a backup, with an older copy of a word: the one here stays and is sent again.
    #[tokio::test]
    async fn a_server_back_from_a_backup_doesnt_undo_newer_words() {
        let db = Db::open_in_memory().unwrap();
        signed_in(&db, 1);
        {
            let c = db.conn();
            seed(&c);
            c.execute("UPDATE saved_words SET note = 'mine', updated_at = 500", []).unwrap();
        }
        run_with(&db, 1, |_, _| async { Ok(answer(9, vec![])) }).await.unwrap();
        let old = phones(&db, 400_000);
        let sent = std::cell::RefCell::new(Vec::new());
        run_with(&db, 1, |_, send| {
            let first = sent.borrow().is_empty();
            sent.borrow_mut().push(send);
            let a = Answer { reset: first, ..answer(1, if first { vec![old.clone()] } else { vec![] }) };
            async move { Ok(a) }
        })
        .await
        .unwrap();
        assert_eq!(note_of(&db, "follow through").as_deref(), Some("mine"));
        let sent = sent.borrow();
        assert!(sent[0].is_empty());
        let word = sent[1].iter().find(|c| c.kind == "word").expect("sent again");
        assert_eq!((word.changed_at, word.data.as_ref().unwrap()["note"].as_str()), (500_000, Some("mine")));
    }

    /// Another account signs in while the answer for the last one is on its way: nothing of it is kept.
    #[tokio::test]
    async fn an_answer_for_another_account_is_dropped() {
        let db = Db::open_in_memory().unwrap();
        signed_in(&db, 1);
        seed(&db.conn());
        let old = phones(&db, 900_000);
        let r = run_with(&db, 1, |_, _| {
            signed_in(&db, 2);
            let a = answer(7, vec![old.clone()]);
            async move { Ok(a) }
        })
        .await;
        assert_eq!(r, Err(Problem::Switched));
        assert_eq!(note_of(&db, "follow through").as_deref(), Some(""));
        assert_eq!(db.get_setting(CURSOR).unwrap(), None);
        assert_eq!(db.conn().query_row("SELECT COUNT(*) FROM sync_sent", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    /// Deleted here while the server's newer copy of a word it never took from here is on its way: the deletion goes.
    #[tokio::test]
    async fn a_deletion_of_a_word_the_server_has_from_elsewhere_is_sent() {
        let db = Db::open_in_memory().unwrap();
        signed_in(&db, 1);
        seed(&db.conn());
        let came = phones(&db, 900_000);
        run_with(&db, 1, |_, _| {
            crate::words::remove(&db.conn(), 1).unwrap(); // now, much later than the phone's
            let a = answer(1, vec![came.clone()]);
            async move { Ok(a) }
        })
        .await
        .unwrap();
        assert_eq!(note_of(&db, "follow through"), None);
        let sent = std::cell::RefCell::new(Vec::new());
        run_with(&db, 1, |_, send| {
            sent.borrow_mut().extend(send);
            async { Ok(answer(2, vec![])) }
        })
        .await
        .unwrap();
        assert!(sent.borrow().iter().any(|c| c.kind == "word" && c.deleted && c.key == "follow through"));
        let device = device(&db).unwrap();
        let c = db.conn();
        let left = changes(&c, &build(&c, &device).unwrap()).unwrap();
        assert!(left.is_empty(), "once: {left:?}");
    }

    /// SQLite doesn't know that É and é are one letter.
    #[test]
    fn a_word_with_an_accent_is_one_word_in_capitals_or_not() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        c.execute("UPDATE saved_words SET text = 'Éclair' WHERE id = 1", []).unwrap();
        let word = |text: &str, at: i64| Change {
            kind: "word".into(),
            key: word_key(text),
            changed_at: at,
            deleted: false,
            data: Some(json!({ "text": text, "addedAt": 1, "contexts": [] })),
        };
        let texts = || -> Vec<String> {
            let mut st = c.prepare("SELECT text FROM saved_words ORDER BY id").unwrap();
            let rows = st.query_map([], |r| r.get(0)).unwrap();
            rows.collect::<rusqlite::Result<_>>().unwrap()
        };
        let far = now_ms() + 3_600_000;
        apply(&c, "d", &[word("éclair", far)], false).unwrap();
        assert_eq!(texts(), ["éclair"]);
        c.execute("UPDATE saved_words SET text = 'Éclair'", []).unwrap();

        let id = crate::words::find(&c, " ÉCLAIR ").unwrap().unwrap();
        crate::words::remove(&c, id).unwrap();
        c.execute("UPDATE deleted_words SET at = 700", []).unwrap();
        let gone = |c: &Connection| changes(c, &[]).unwrap().into_iter().find(|(x, _)| x.kind == "word" && x.key == "éclair");
        assert_eq!(gone(&c).unwrap().0.changed_at, 700_000, "with the time it was deleted");
        remember(&c, "word", "éclair", None).unwrap();
        assert!(gone(&c).is_none(), "sent once");

        apply(&c, "d", &[word("Éclair", far)], false).unwrap();
        apply(&c, "d", &[Change { deleted: true, data: None, ..word("éclair", far + 5_000) }], false).unwrap();
        assert!(texts().is_empty());
    }

    #[test]
    fn a_word_deleted_elsewhere_goes_here_too() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        apply(&c, "d", &[Change { kind: "word".into(), key: "follow through".into(), changed_at: 400_000, deleted: true, data: None }], false).unwrap();
        assert_eq!(c.query_row("SELECT COUNT(*) FROM saved_words", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn phone_listening_and_other_devices_days() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        seed(&c);
        let listen = json!({"audioUrl": "https://f/1.mp3", "feedUrl": "https://f/feed", "guid": "g1", "episode": "A market at dawn",
                            "show": "Slow Stories", "positionS": 600.0, "durationS": 1080.0, "finished": false, "listenedAt": 1_000_000});
        let day = |device: &str| json!({"day": "2026-11-12", "kind": "listening", "seconds": 900, "device": device});
        apply(
            &c,
            "d",
            &[
                Change { kind: "listen".into(), key: "https://f/1.mp3".into(), changed_at: 1, deleted: false, data: Some(listen) },
                Change { kind: "day".into(), key: "2026-11-12|listening|iphone-1".into(), changed_at: 1, deleted: false, data: Some(day("iphone-1")) },
                // Its own day, back from a server that lost its data: not counted twice.
                Change { kind: "day".into(), key: "2026-11-12|listening|d".into(), changed_at: 1, deleted: false, data: Some(day("d")) },
            ],
            false,
        )
        .unwrap();
        let h = heard(&c, 0).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].title.as_str(), h[0].position_s, h[0].practised), ("A market at dawn", Some(600.0), false));
        assert_eq!(heard(&c, 2_000_000).unwrap().len(), 0);
        let total: i64 = c.query_row("SELECT SUM(seconds) FROM practice_all WHERE day = '2026-11-12'", [], |r| r.get(0)).unwrap();
        assert_eq!(total, 960);
        // The phone's days aren't this computer's to send.
        assert!(build(&c, "d").unwrap().iter().all(|r| r.kind != "day" || r.key.ends_with("|d")));
    }

    #[test]
    fn a_failed_sync_is_tried_again_after_a_growing_wait() {
        let mut waits = vec![];
        let mut r = 0;
        for _ in 0..7 {
            r = retry_after(r);
            waits.push(r);
        }
        assert_eq!(waits, [15, 30, 60, 120, 240, 300, 300]);
    }

    /// The desktop's side of an end-to-end sync test against a server (normally a local one). Skipped in normal
    /// runs. Keeps its database at E2E_DB between runs, runs the SQL in E2E_SQL first (if set), syncs once with
    /// E2E_TOKEN and E2E_ACCOUNT, then prints what this "computer" holds.
    ///   EKSIGO_API=http://localhost:8000 E2E_DB=… E2E_TOKEN=… E2E_ACCOUNT=1 cargo test e2e_sync -- --ignored --nocapture
    #[test]
    #[ignore]
    fn e2e_sync() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
        let db = Db::open(std::path::Path::new(&env("E2E_DB"))).unwrap();
        if let Ok(sql) = std::env::var("E2E_SQL") {
            db.conn().execute_batch(&sql).unwrap();
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let got = rt.block_on(run(&db, &env("E2E_TOKEN"), env("E2E_ACCOUNT").parse().unwrap()));
        match got {
            Ok(n) => println!("SYNC ok, received {n}"),
            Err(Problem::Offline) => println!("SYNC offline"),
            Err(Problem::SignedOut | Problem::Switched) => println!("SYNC signed out"),
            Err(Problem::Failed(e)) => println!("SYNC failed: {e}"),
        }
        let c = db.conn();
        let mut st = c.prepare("SELECT text, level, due_at, note, (SELECT COUNT(*) FROM word_reviews r WHERE r.word_id = w.id) FROM saved_words w ORDER BY text").unwrap();
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))).unwrap() {
            let (t, l, d, n, rv) = row.unwrap();
            println!("WORD {t} | level {l} | due {d:?} | note {n:?} | reviews {rv}");
        }
        let mut st = c.prepare("SELECT kind, key FROM synced ORDER BY kind, key").unwrap();
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).unwrap() {
            let (k, key) = row.unwrap();
            println!("KEPT {k} {key}");
        }
        let mut st = c.prepare("SELECT day, kind, SUM(seconds) FROM practice_all GROUP BY day, kind ORDER BY day").unwrap();
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))).unwrap() {
            let (d, k, s) = row.unwrap();
            println!("DAY {d} {k} {s}s");
        }
    }
}
