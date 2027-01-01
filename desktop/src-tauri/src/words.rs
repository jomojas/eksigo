//! My words: words and phrases the learner saved from a review, each with its meaning, their own note,
//! and every sentence it was saved from (the sentence, what was typed, and where the words are in the
//! audio, so the card can play them as said).

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::sync::word_key;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// The audio times of each word of a sentence, `[start_ms, end_ms]`, in the order of its text's words.
pub fn word_times(conn: &Connection, item_id: i64, idx: i64) -> Result<Vec<[i64; 2]>> {
    let json: String = conn
        .query_row("SELECT words FROM sentences WHERE item_id = ?1 AND idx = ?2", params![item_id, idx], |r| r.get(0))
        .optional()?
        .ok_or_else(|| anyhow!("That sentence is no longer transcribed."))?;
    let words: Vec<(i64, i64, String)> = serde_json::from_str(&json)?;
    // A word written with a space inside it ("e. g.") still counts as one per written word.
    let mut out = Vec::new();
    for (s, e, text) in words {
        for _ in 0..text.split_whitespace().count().max(1) {
            out.push([s, e]);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewWord {
    /// As selected and tidied: "follow through".
    pub text: String,
    pub headword: String,
    pub ipa: String,
    pub meaning: String,
    pub note: String,
    /// What it means in this sentence, from the AI (ai.rs); empty without.
    #[serde(default)]
    pub explanation: String,
    pub item_id: i64,
    pub idx: i64,
    /// The selected written words of the sentence, `from..=to`.
    pub from: usize,
    pub to: usize,
    pub typed: String,
    /// The sentence of an AI answer about sentence `idx` the word was picked from: kept as its example instead.
    #[serde(default)]
    pub ai_sentence: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    pub item_id: Option<i64>,
    pub item_title: Option<String>,
    pub path: Option<String>,
    pub idx: i64,
    pub sentence: String,
    pub typed: String,
    /// The saved words in the audio.
    pub start_ms: i64,
    pub end_ms: i64,
    /// The whole sentence in the audio.
    pub sentence_start_ms: i64,
    pub sentence_end_ms: i64,
    pub added_at: i64,
    /// The sentence is from an AI answer about the episode's sentence: there's no audio of it (`path` is None).
    pub from_ai: bool,
    /// From the feedback on one of the learner's own conversations (Real Talk).
    pub real_talk: bool,
    /// Typed on Look up: the learner's own line, an example from the AI, or just the word itself.
    pub looked_up: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWord {
    pub id: i64,
    pub text: String,
    pub headword: String,
    pub ipa: String,
    pub meaning: String,
    pub note: String,
    pub explanation: String,
    pub added_at: i64,
    /// "new", "learning", "familiar" or "known" (practice.rs).
    pub level: String,
    /// When it next comes up for practice; None while new.
    pub due_at: Option<i64>,
    /// Times practised.
    pub reviews: i64,
    pub contexts: Vec<Context>,
}

/// The word saved with this text, in capitals or not. SQLite only knows A–Z from a–z, so a word with other letters
/// ("Éclair") is compared here.
pub fn find(conn: &Connection, text: &str) -> Result<Option<i64>> {
    let text = text.trim();
    let id = conn.query_row("SELECT id FROM saved_words WHERE text = ?1", [text], |r| r.get(0)).optional()?;
    if id.is_some() {
        return Ok(id);
    }
    let key = word_key(text);
    let mut st = conn.prepare("SELECT id, text FROM saved_words ORDER BY id")?;
    for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, text) = row?;
        if word_key(&text) == key {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// The text a word is saved with: as it is here already, or else as given.
fn text_here(conn: &Connection, text: &str) -> Result<String> {
    Ok(match find(conn, text)? {
        Some(id) => conn.query_row("SELECT text FROM saved_words WHERE id = ?1", [id], |r| r.get(0))?,
        None => text.trim().to_string(),
    })
}

/// Saves a word, or adds this sentence to it when it is already saved (a new note replaces an empty one).
pub fn add(conn: &Connection, w: &NewWord) -> Result<SavedWord> {
    let times = word_times(conn, w.item_id, w.idx)?;
    let (start_ms, end_ms) = match (times.get(w.from), times.get(w.to.min(times.len().saturating_sub(1)))) {
        (Some(a), Some(b)) => (a[0], b[1].max(a[0])),
        _ => {
            let (s, e): (i64, i64) =
                conn.query_row("SELECT start_ms, end_ms FROM sentences WHERE item_id = ?1 AND idx = ?2", params![w.item_id, w.idx], |r| Ok((r.get(0)?, r.get(1)?)))?;
            (s, e)
        }
    };
    let (mut sentence, s_start, s_end): (String, i64, i64) =
        conn.query_row("SELECT text, start_ms, end_ms FROM sentences WHERE item_id = ?1 AND idx = ?2", params![w.item_id, w.idx], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let from_ai = !w.ai_sentence.trim().is_empty();
    if from_ai {
        sentence = w.ai_sentence.trim().to_string();
    }
    let t = now();
    let text = text_here(conn, &w.text)?;
    conn.execute(
        "INSERT INTO saved_words (text, headword, ipa, meaning, note, explanation, added_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?7, ?6, ?6)
         ON CONFLICT (text) DO UPDATE SET updated_at = excluded.updated_at,
           note = CASE WHEN saved_words.note = '' THEN excluded.note ELSE saved_words.note END,
           explanation = CASE WHEN saved_words.explanation = '' THEN excluded.explanation ELSE saved_words.explanation END",
        params![text, w.headword, w.ipa, w.meaning, w.note.trim(), t, w.explanation.trim()],
    )?;
    conn.execute("DELETE FROM deleted_words WHERE text = ?1", [word_key(&text)])?;
    let id: i64 = conn.query_row("SELECT id FROM saved_words WHERE text = ?1", [&text], |r| r.get(0))?;
    conn.execute(
        "INSERT OR IGNORE INTO word_contexts (word_id, item_id, idx, sentence, typed, start_ms, end_ms, sentence_start_ms, sentence_end_ms, added_at, from_ai)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![id, w.item_id, w.idx, sentence, w.typed, start_ms, end_ms, s_start, s_end, t, from_ai],
    )?;
    get(conn, id)
}

/// The `source` of a sentence from Real Talk, kept (and synced) with it.
pub const REAL_TALK: &str = "Real Talk";

/// A word or phrase from the feedback on a conversation.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaidWord {
    pub text: String,
    pub headword: String,
    pub ipa: String,
    pub meaning: String,
    pub explanation: String,
    pub conversation_id: i64,
    /// The learner's sentence as a native speaker would say it, with the words in it.
    pub sentence: String,
}

/// Saves a word from Real Talk: its sentence has no episode and no audio, so it is read aloud like one from an AI
/// answer. It stays when the conversation is deleted.
pub fn add_said(conn: &Connection, w: &SaidWord) -> Result<SavedWord> {
    let (text, sentence) = (w.text.trim(), w.sentence.trim());
    if text.is_empty() || sentence.is_empty() {
        return Err(anyhow!("There are no words to add."));
    }
    let text = text_here(conn, text)?;
    let t = now();
    conn.execute(
        "INSERT INTO saved_words (text, headword, ipa, meaning, note, explanation, added_at, updated_at) VALUES (?1, ?2, ?3, ?4, '', ?5, ?6, ?6)
         ON CONFLICT (text) DO UPDATE SET updated_at = excluded.updated_at,
           meaning = CASE WHEN saved_words.meaning = '' THEN excluded.meaning ELSE saved_words.meaning END,
           explanation = CASE WHEN saved_words.explanation = '' THEN excluded.explanation ELSE saved_words.explanation END",
        params![text, w.headword, w.ipa, w.meaning, w.explanation.trim(), t],
    )?;
    conn.execute("DELETE FROM deleted_words WHERE text = ?1", [word_key(&text)])?;
    let id: i64 = conn.query_row("SELECT id FROM saved_words WHERE text = ?1", [&text], |r| r.get(0))?;
    // The unique key doesn't hold for a sentence with no episode, so it is checked here.
    conn.execute(
        "INSERT INTO word_contexts (word_id, item_id, idx, sentence, typed, start_ms, end_ms, added_at, from_ai, source)
         SELECT ?1, NULL, ?2, ?3, '', 0, 0, ?4, 1, ?5
         WHERE NOT EXISTS (SELECT 1 FROM word_contexts WHERE word_id = ?1 AND sentence = ?3)",
        params![id, w.conversation_id, sentence, t, REAL_TALK],
    )?;
    get(conn, id)
}

/// The `source` of a sentence from Look up, kept (and synced) with it.
pub const LOOK_UP: &str = "Look up";

/// A word or phrase typed on Look up, heard or read somewhere outside Eksigo.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LookedUpWord {
    pub text: String,
    pub headword: String,
    pub ipa: String,
    pub meaning: String,
    pub note: String,
    pub explanation: String,
    /// A sentence with the word in it: the line it was picked from, or an example from the AI. Empty without.
    pub sentence: String,
}

/// Saves a word from Look up. Practice needs something to read aloud, so without a sentence the word itself is kept as
/// one; a real sentence takes its place when the word is added again (the AI's answer came after *Add*).
pub fn add_looked_up(conn: &Connection, w: &LookedUpWord) -> Result<SavedWord> {
    if w.text.trim().is_empty() {
        return Err(anyhow!("There are no words to add."));
    }
    let text = text_here(conn, &w.text)?;
    let t = now();
    conn.execute(
        "INSERT INTO saved_words (text, headword, ipa, meaning, note, explanation, added_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
         ON CONFLICT (text) DO UPDATE SET updated_at = excluded.updated_at,
           note = CASE WHEN saved_words.note = '' THEN excluded.note ELSE saved_words.note END,
           explanation = CASE WHEN saved_words.explanation = '' THEN excluded.explanation ELSE saved_words.explanation END",
        params![text, w.headword, w.ipa, w.meaning, w.note.trim(), w.explanation.trim(), t],
    )?;
    conn.execute("DELETE FROM deleted_words WHERE text = ?1", [word_key(&text)])?;
    let id: i64 = conn.query_row("SELECT id FROM saved_words WHERE text = ?1", [&text], |r| r.get(0))?;
    let sentence = match w.sentence.trim() {
        "" => text.as_str(),
        s => s,
    };
    let have: i64 = conn.query_row("SELECT COUNT(*) FROM word_contexts WHERE word_id = ?1 AND (sentence = ?2 OR ?2 = ?3)", params![id, sentence, text], |r| r.get(0))?;
    if have == 0 {
        // Each has a number of its own, by which practice tells a word's sentences apart (practice.rs): the time, so
        // another computer hasn't given the same one to another sentence.
        conn.execute(
            "INSERT INTO word_contexts (word_id, item_id, idx, sentence, typed, start_ms, end_ms, added_at, from_ai, source)
             VALUES (?1, NULL, (SELECT MAX(?3, COALESCE(MAX(idx), -1) + 1) FROM word_contexts WHERE word_id = ?1 AND item_id IS NULL), ?2, '', 0, 0, ?3, 1, ?4)",
            params![id, sentence, t, LOOK_UP],
        )?;
        conn.execute("DELETE FROM word_contexts WHERE word_id = ?1 AND source = ?2 AND sentence = ?3 AND sentence != ?4", params![id, LOOK_UP, text, sentence])?;
    }
    get(conn, id)
}

/// Which sentences of a word (`c`) are shown and practised: the word itself, which stood in for one, no longer when there
/// is a real one. It can come back from another device. It then stays in the table: taken out, an older Eksigo on
/// another computer would send it again, and the two would never be done syncing.
pub const SHOWN: &str = "NOT (c.item_id IS NULL AND COALESCE(c.source, '') = 'Look up' AND c.sentence = (SELECT text FROM saved_words WHERE id = c.word_id)
    AND EXISTS (SELECT 1 FROM word_contexts o WHERE o.word_id = c.word_id AND o.item_id IS NULL AND o.source = 'Look up' AND o.sentence != c.sentence))";

pub fn set_note(conn: &Connection, id: i64, note: &str) -> Result<()> {
    conn.execute("UPDATE saved_words SET note = ?2, updated_at = ?3 WHERE id = ?1", params![id, note.trim(), now()])?;
    Ok(())
}

pub fn remove(conn: &Connection, id: i64) -> Result<()> {
    let text: Option<String> = conn.query_row("SELECT text FROM saved_words WHERE id = ?1", [id], |r| r.get(0)).optional()?;
    let Some(text) = text else { return Ok(()) };
    conn.execute("INSERT OR REPLACE INTO deleted_words (text, at) VALUES (?1, ?2)", params![word_key(&text), now()])?;
    conn.execute("DELETE FROM saved_words WHERE id = ?1", [id])?;
    Ok(())
}

fn contexts(conn: &Connection, id: i64) -> Result<Vec<Context>> {
    let mut st = conn.prepare(&format!(
        "SELECT c.item_id, i.title, i.path, c.idx, c.sentence, c.typed, c.start_ms, c.end_ms, c.sentence_start_ms, c.sentence_end_ms, c.added_at, c.from_ai,
                COALESCE(c.item_id IS NULL AND c.source = 'Real Talk', 0), COALESCE(c.item_id IS NULL AND c.source = 'Look up', 0)
         FROM word_contexts c LEFT JOIN items i ON i.id = c.item_id WHERE c.word_id = ?1 AND {SHOWN} ORDER BY c.added_at DESC",
    ))?;
    let rows = st
        .query_map([id], |r| {
            let from_ai: bool = r.get(11)?;
            Ok(Context {
                item_id: r.get(0)?,
                item_title: r.get(1)?,
                path: if from_ai { None } else { r.get(2)? },
                idx: r.get(3)?,
                sentence: r.get(4)?,
                typed: r.get(5)?,
                start_ms: r.get(6)?,
                end_ms: r.get(7)?,
                sentence_start_ms: r.get(8)?,
                sentence_end_ms: r.get(9)?,
                added_at: r.get(10)?,
                from_ai,
                real_talk: r.get(12)?,
                looked_up: r.get(13)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn get(conn: &Connection, id: i64) -> Result<SavedWord> {
    let mut w = conn.query_row(
        "SELECT id, text, headword, ipa, meaning, note, added_at, level, due_at,
           (SELECT COUNT(*) FROM word_reviews WHERE word_id = saved_words.id AND mode != 'known'), explanation
         FROM saved_words WHERE id = ?1",
        [id],
        |r| {
            Ok(SavedWord {
                id: r.get(0)?,
                text: r.get(1)?,
                headword: r.get(2)?,
                ipa: r.get(3)?,
                meaning: r.get(4)?,
                note: r.get(5)?,
                added_at: r.get(6)?,
                level: r.get(7)?,
                due_at: r.get(8)?,
                reviews: r.get(9)?,
                explanation: r.get(10)?,
                contexts: vec![],
            })
        },
    )?;
    w.contexts = contexts(conn, id)?;
    Ok(w)
}

/// Every saved word, the last added first, as on the phone.
pub fn list(conn: &Connection) -> Result<Vec<SavedWord>> {
    let ids: Vec<i64> = conn.prepare("SELECT id FROM saved_words ORDER BY added_at DESC, id DESC")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    ids.into_iter().map(|id| get(conn, id)).collect()
}

/// The saved words among `texts` (to show "Saved" on the card).
pub fn saved(conn: &Connection, text: &str) -> Result<Option<i64>> {
    find(conn, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn setup() -> Db {
        let db = Db::open_in_memory().unwrap();
        {
            let c = db.conn();
            c.execute("INSERT INTO items (id, title, source, own_file, path, state, added_at) VALUES (1, 'Talk', 'My files', 1, '/x.mp3', 'ready', 0)", [])
                .unwrap();
            c.execute(
                "INSERT INTO sentences (item_id, idx, start_ms, end_ms, text, words) VALUES (1, 0, 900, 4100, 'You have to follow through.', ?1)",
                [r#"[[1000,1200,"You"],[1200,1400,"have"],[1400,1500,"to"],[1500,1900,"follow"],[1900,2400,"through."]]"#],
            )
            .unwrap();
        }
        db
    }

    fn new(text: &str, from: usize, to: usize, note: &str) -> NewWord {
        NewWord {
            text: text.into(),
            headword: text.into(),
            ipa: String::new(),
            meaning: "坚持到底".into(),
            note: note.into(),
            explanation: String::new(),
            item_id: 1,
            idx: 0,
            from,
            to,
            typed: "You have to follow true.".into(),
            ai_sentence: String::new(),
        }
    }

    #[test]
    fn a_saved_word_keeps_its_sentence_and_where_it_is_in_the_audio() {
        let db = setup();
        let c = db.conn();
        let w = add(&c, &new("follow through", 3, 4, "")).unwrap();
        assert_eq!(w.contexts.len(), 1);
        let ctx = &w.contexts[0];
        assert_eq!((ctx.start_ms, ctx.end_ms, ctx.path.as_deref()), (1500, 2400, Some("/x.mp3")));
        assert_eq!((ctx.sentence_start_ms, ctx.sentence_end_ms), (900, 4100));
        assert_eq!(ctx.sentence, "You have to follow through.");
        // Saving it again from the same sentence changes nothing; a note fills an empty one.
        let again = add(&c, &new("Follow Through", 3, 4, "keep going")).unwrap();
        assert_eq!((again.id, again.contexts.len(), again.note.as_str()), (w.id, 1, "keep going"));
        assert_eq!(saved(&c, "follow through").unwrap(), Some(w.id));
        set_note(&c, w.id, "finish it").unwrap();
        assert_eq!(list(&c).unwrap()[0].note, "finish it");
        remove(&c, w.id).unwrap();
        assert!(list(&c).unwrap().is_empty());
    }

    #[test]
    fn a_word_from_real_talk_keeps_the_corrected_sentence() {
        let db = setup();
        let c = db.conn();
        let said = SaidWord {
            text: " in the afternoon ".into(),
            headword: String::new(),
            ipa: String::new(),
            meaning: String::new(),
            explanation: "a part of the day takes in".into(),
            conversation_id: 7,
            sentence: "I usually have it in the afternoon.".into(),
        };
        let w = add_said(&c, &said).unwrap();
        // Added again (Add all after +): still one sentence.
        let again = add_said(&c, &said).unwrap();
        assert_eq!((again.id, again.contexts.len()), (w.id, 1));
        let ctx = &again.contexts[0];
        assert_eq!((ctx.item_id, ctx.idx, ctx.from_ai, ctx.real_talk, ctx.path.as_deref()), (None, 7, true, true, None));
        assert_eq!(w.text, "in the afternoon");
        // One saved without a meaning gets it when it is added again, and then keeps it.
        for (meaning, kept) in [("下午", "下午"), ("在下午", "下午")] {
            assert_eq!(add_said(&c, &SaidWord { meaning: meaning.into(), ..said.clone() }).unwrap().meaning, kept);
        }
        // The list goes by the day they were added, not by the last change.
        let later = add_said(&c, &SaidWord { text: "hear back".into(), ..said.clone() }).unwrap();
        c.execute("UPDATE saved_words SET added_at = added_at - 86400, updated_at = updated_at + 60 WHERE id = ?1", [w.id]).unwrap();
        assert_eq!(list(&c).unwrap().iter().map(|x| x.id).collect::<Vec<_>>(), [later.id, w.id]);
        assert!(add_said(&c, &SaidWord { text: " ".into(), ..said }).is_err());
    }

    #[test]
    fn a_looked_up_word_can_be_practised_with_or_without_a_sentence() {
        let db = setup();
        let c = db.conn();
        let looked = |text: &str, explanation: &str, sentence: &str| LookedUpWord {
            text: text.into(),
            headword: String::new(),
            ipa: String::new(),
            meaning: "耽搁".into(),
            note: String::new(),
            explanation: explanation.into(),
            sentence: sentence.into(),
        };
        // Added before the AI has answered: the word itself is what practice reads aloud.
        let w = add_looked_up(&c, &looked(" held up ", "", "")).unwrap();
        let seen: Vec<_> = w.contexts.iter().map(|x| (x.sentence.as_str(), x.looked_up, x.from_ai, x.path.is_none())).collect();
        assert_eq!((w.text.as_str(), seen), ("held up", vec![("held up", true, true, true)]));
        assert_eq!(crate::practice::queue(&c, now(), 0, 1).unwrap().len(), 1);
        // The answer came: its example takes the word's place, and the explanation is filled in.
        let w = add_looked_up(&c, &looked("Held up", "delayed", "Sorry, I got held up at work.")).unwrap();
        assert_eq!((w.explanation.as_str(), w.contexts.len(), w.contexts[0].sentence.as_str()), ("delayed", 1, "Sorry, I got held up at work."));
        // Another line is one more sentence with its own number; the same again, or none, changes nothing.
        add_looked_up(&c, &looked("held up", "", "We were held up by traffic.")).unwrap();
        add_looked_up(&c, &looked("held up", "", "We were held up by traffic.")).unwrap();
        let w = add_looked_up(&c, &looked("held up", "", "")).unwrap();
        assert_eq!((w.explanation.as_str(), w.contexts.len()), ("delayed", 2));
        assert_ne!(w.contexts[0].idx, w.contexts[1].idx);
        assert!(add_looked_up(&c, &looked("  ", "", "")).is_err());
        // The word itself comes back from another device that had it before the example: it isn't shown or practised.
        c.execute("INSERT INTO word_contexts (word_id, item_id, idx, sentence, typed, start_ms, end_ms, added_at, from_ai, source) VALUES (?1, NULL, 0, 'held up', '', 0, 0, 0, 1, ?2)", params![w.id, LOOK_UP]).unwrap();
        assert_eq!(get(&c, w.id).unwrap().contexts.len(), 2);
        assert_ne!(crate::practice::queue(&c, now(), 0, 1).unwrap()[0].context.sentence, "held up");
        assert_eq!(c.query_row("SELECT COUNT(*) FROM word_contexts WHERE word_id = ?1", [w.id], |r| r.get::<_, i64>(0)).unwrap(), 3, "but it stays for syncing");
        c.execute("UPDATE word_contexts SET practised_at = 9 WHERE word_id = ?1 AND idx != 0", [w.id]).unwrap();
        assert_ne!(crate::practice::queue(&c, now(), 0, 1).unwrap()[0].context.sentence, "held up");
        // Slang no dictionary knows: practice shows how the AI's explanation begins, but never among choices.
        remove(&c, w.id).unwrap();
        add_looked_up(&c, &LookedUpWord { meaning: String::new(), ..looked("delulu", "“delulu” 是“妄想”的意思。\n\n年轻人常用。", "") }).unwrap();
        let q = crate::practice::queue(&c, now(), 0, 1).unwrap();
        assert_eq!((q[0].answer.as_str(), q[0].choices.len()), ("“delulu” 是“妄想”的意思。", 0));
    }

    #[test]
    fn a_word_from_an_ai_answer_keeps_the_ais_sentence_without_audio() {
        let db = setup();
        let c = db.conn();
        let w = NewWord { ai_sentence: " It means you keep going until it's done, with real perseverance. ".into(), ..new("perseverance", 0, 0, "") };
        let w = add(&c, &w).unwrap();
        let ctx = &w.contexts[0];
        assert_eq!(ctx.sentence, "It means you keep going until it's done, with real perseverance.");
        // Still about the episode's sentence, but nothing to play: the word isn't in its audio.
        assert_eq!((ctx.item_id, ctx.idx, ctx.from_ai, ctx.path.as_deref()), (Some(1), 0, true, None));
        assert_eq!((ctx.sentence_start_ms, ctx.sentence_end_ms), (900, 4100));
    }
}
