//! What was looked up, and every conversation with the AI about words: the explanation first, then the learner's
//! questions and their answers (DESIGN.md, "Look up"). A conversation belongs to the words, the sentence they were read in
//! (none when they were typed on Look up) and the language it is in. Kept on this computer only.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::dictionary;

/// The words a conversation is about.
#[derive(Clone, Copy)]
pub struct Words<'a> {
    pub lang: &'a str,
    pub text: &'a str,
    /// Empty for words typed on Look up.
    pub sentence: &'a str,
    /// Asked from Look up, also about words clicked there in an answer.
    pub look_up: bool,
}

/// A question and its answer. The question is empty for the first explanation, which wasn't one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Exchange {
    #[serde(default)]
    pub question: String,
    pub answer: String,
}

/// A conversation about a saved word, for My words.
#[derive(Debug, PartialEq, Serialize)]
pub struct Talk {
    pub lang: String,
    pub text: String,
    pub sentence: String,
    pub said: Vec<Exchange>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// The same for "Wear off." and "wear off".
fn plain(text: &str) -> String {
    dictionary::tokens(text).join(" ")
}

/// What was typed on Look up, the newest first.
pub fn list(conn: &Connection) -> Result<Vec<String>> {
    import(conn)?;
    let mut st = conn.prepare_cached("SELECT text FROM lookups ORDER BY id DESC")?;
    let texts = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(texts)
}

/// Looked up now: to the top of the list.
pub fn remember(conn: &Connection, text: &str) -> Result<()> {
    import(conn)?;
    to_the_top(conn, text)
}

fn to_the_top(conn: &Connection, text: &str) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO lookups (text, at) VALUES (?1, ?2)", params![text, now()])?;
    Ok(())
}

/// Empties the list. The conversations go with it, except those about words in My words, where they are shown.
pub fn clear(conn: &Connection) -> Result<()> {
    import(conn)?;
    let tx = conn.unchecked_transaction()?;
    let texts = |sql: &str| -> Result<Vec<String>> { Ok(tx.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?) };
    let saved: std::collections::HashSet<String> = texts("SELECT text FROM saved_words")?.iter().map(|t| plain(t)).collect();
    for words in texts("SELECT DISTINCT words FROM word_messages WHERE look_up")? {
        if !saved.contains(&words) {
            tx.execute("DELETE FROM word_messages WHERE look_up AND words = ?1", [words])?;
        }
    }
    tx.execute("DELETE FROM lookups", [])?;
    Ok(tx.commit()?)
}

/// The conversation about these words.
pub fn talk(conn: &Connection, w: &Words) -> Result<Vec<Exchange>> {
    import(conn)?;
    let mut st = conn.prepare_cached("SELECT question, answer FROM word_messages WHERE text = ?1 AND sentence = ?2 AND lang = ?3 ORDER BY id")?;
    let said = st.query_map(params![w.text, w.sentence, w.lang], |r| Ok(Exchange { question: r.get(0)?, answer: r.get(1)? }))?.collect::<rusqlite::Result<_>>()?;
    Ok(said)
}

/// Adds to the conversation; a second first explanation (asked twice at once) is left out.
pub fn keep(conn: &Connection, w: &Words, question: &str, answer: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO word_messages (text, words, sentence, lang, look_up, question, answer, created) SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8
         WHERE ?6 <> '' OR NOT EXISTS (SELECT 1 FROM word_messages WHERE text = ?1 AND sentence = ?3 AND lang = ?4)",
        params![w.text, plain(w.text), w.sentence, w.lang, w.look_up, question, answer, now()],
    )?;
    Ok(())
}

/// Every conversation about a saved word, in the order they began.
pub fn about(conn: &Connection, text: &str) -> Result<Vec<Talk>> {
    import(conn)?;
    let mut st = conn.prepare_cached("SELECT lang, text, sentence, question, answer FROM word_messages WHERE words = ?1 ORDER BY id")?;
    let mut rows = st.query([plain(text)])?;
    let mut talks: Vec<Talk> = Vec::new();
    while let Some(r) = rows.next()? {
        let (lang, text, sentence): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let e = Exchange { question: r.get(3)?, answer: r.get(4)? };
        match talks.iter_mut().find(|t| t.lang == lang && t.text == text && t.sentence == sentence) {
            Some(t) => t.said.push(e),
            None => talks.push(Talk { lang, text, sentence, said: vec![e] }),
        }
    }
    Ok(talks)
}

/// Until 0.3.7 the last fifty were kept in a setting, each with the AI's first answer.
fn import(conn: &Connection) -> Result<()> {
    #[derive(Deserialize)]
    struct Old {
        text: String,
        lang: String,
        answer: String,
    }
    const KEY: &str = "lookups";
    let Some(json) = conn.query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |r| r.get::<_, String>(0)).optional()? else { return Ok(()) };
    let tx = conn.unchecked_transaction()?;
    let old: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap_or_default();
    // The newest came first.
    for l in old.into_iter().rev().filter_map(|l| serde_json::from_value::<Old>(l).ok()) {
        to_the_top(&tx, &l.text)?;
        if !l.answer.is_empty() {
            keep(&tx, &Words { lang: &l.lang, text: &l.text, sentence: "", look_up: true }, "", &l.answer)?;
        }
    }
    tx.execute("DELETE FROM settings WHERE key = ?1", [KEY])?;
    Ok(tx.commit()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn typed(text: &str) -> Words<'_> {
        Words { lang: "zh", text, sentence: "", look_up: true }
    }

    fn said(question: &str, answer: &str) -> Exchange {
        Exchange { question: question.into(), answer: answer.into() }
    }

    #[test]
    fn every_question_is_kept_with_its_words_sentence_and_language() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn();
        let w = typed("Wear off.");
        let heard = Words { sentence: "It will wear off.", look_up: false, text: "wear off", ..w };
        keep(&conn, &w, "", "fades").unwrap();
        keep(&conn, &heard, "", "stops working").unwrap();
        keep(&conn, &w, "Is it casual?", "Yes.").unwrap();
        keep(&conn, &Words { lang: "ja", ..w }, "", "消える").unwrap();
        assert_eq!(talk(&conn, &w).unwrap(), [said("", "fades"), said("Is it casual?", "Yes.")]);
        keep(&conn, &heard, "", "asked twice at once").unwrap();
        assert_eq!(talk(&conn, &heard).unwrap(), [said("", "stops working")]);
        assert!(talk(&conn, &typed("wear")).unwrap().is_empty());
        // My words has the word once, however it was typed or heard.
        let all = about(&conn, "wear off").unwrap();
        assert_eq!(all.iter().map(|t| (t.lang.as_str(), t.sentence.as_str(), t.said.len())).collect::<Vec<_>>(), [("zh", "", 2), ("zh", "It will wear off.", 1), ("ja", "", 1)]);
    }

    #[test]
    fn the_list_has_each_text_once_the_newest_first() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn();
        for t in ["bail", "hold up", "lay low", "bail"] {
            remember(&conn, t).unwrap();
        }
        assert_eq!(list(&conn).unwrap(), ["bail", "lay low", "hold up"]);
    }

    #[test]
    fn clearing_leaves_what_my_words_and_the_episodes_show() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn();
        let heard = Words { sentence: "He bailed.", look_up: false, ..typed("bail") };
        for w in [typed("bail"), typed("Hold up."), heard] {
            remember(&conn, w.text).unwrap();
            keep(&conn, &w, "", "a").unwrap();
        }
        conn.execute("INSERT INTO saved_words (text, added_at, updated_at) VALUES ('hold up', 0, 0)", []).unwrap();
        clear(&conn).unwrap();
        assert!(list(&conn).unwrap().is_empty());
        assert!(talk(&conn, &typed("bail")).unwrap().is_empty());
        assert_eq!(talk(&conn, &heard).unwrap().len(), 1);
        assert_eq!(about(&conn, "hold up").unwrap().len(), 1);
    }

    #[test]
    fn the_old_list_moves_in_once() {
        let db = Db::open_in_memory().unwrap();
        db.set_setting("lookups", r#"[{"text":"bail","lang":"zh","answer":"跑路"},{"text":"beat","lang":"zh","answer":""},{"oops":1}]"#).unwrap();
        let conn = db.conn();
        for _ in 0..2 {
            assert_eq!(list(&conn).unwrap(), ["bail", "beat"]);
            assert_eq!(talk(&conn, &typed("bail")).unwrap(), [said("", "跑路")]);
            assert!(talk(&conn, &typed("beat")).unwrap().is_empty());
        }
    }
}
