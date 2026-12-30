//! What was looked up, and every conversation with the AI about words: the explanation first, then the learner's
//! questions and their answers (DESIGN.md, "Look up"). A conversation belongs to the words, the sentence they were read in
//! (none when they were typed on Look up) and the language it is in. Kept on this computer only.

use std::sync::atomic::{AtomicU64, Ordering};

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

/// A conversation found by the search on Look up.
#[derive(Debug, PartialEq, Serialize)]
pub struct Found {
    pub text: String,
    /// Empty when the words were typed; else the line or the answer they were clicked in.
    pub sentence: String,
    /// Which exchange of the conversation has the words searched for: 0 is the explanation.
    pub at: usize,
    pub title: Vec<Piece>,
    /// That part of the question or the answer; empty when the looked-up words have it all.
    pub excerpt: Vec<Piece>,
}

/// A piece of a text; `hit`: it was searched for.
#[derive(Debug, PartialEq, Serialize)]
pub struct Piece {
    pub text: String,
    pub hit: bool,
}

/// The newest message when the list was cleared: nothing up to there is found again.
const CLEARED: &str = "lookups_cleared";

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

/// How often the list was cleared since the app was opened, for an answer that is still coming then (`keep_late`).
static CLEARED_TIMES: AtomicU64 = AtomicU64::new(0);

pub fn cleared_times() -> u64 {
    CLEARED_TIMES.load(Ordering::SeqCst)
}

/// Empties the list. The conversations go with it, except those about words in My words, where they are shown, and
/// those that were also held in an episode, about the same words in the same sentence.
pub fn clear(conn: &Connection) -> Result<()> {
    import(conn)?;
    let tx = conn.unchecked_transaction()?;
    let texts = |sql: &str| -> Result<Vec<String>> { Ok(tx.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?) };
    let saved: std::collections::HashSet<String> = texts("SELECT text FROM saved_words")?.iter().map(|t| plain(t)).collect();
    for words in texts("SELECT DISTINCT words FROM word_messages WHERE look_up")? {
        if !saved.contains(&words) {
            tx.execute(
                "DELETE FROM word_messages AS m WHERE look_up AND words = ?1 AND NOT EXISTS (
                    SELECT 1 FROM word_messages WHERE text = m.text AND sentence = m.sentence AND lang = m.lang AND NOT look_up)",
                [words],
            )?;
        }
    }
    tx.execute("DELETE FROM lookups", [])?;
    tx.execute("INSERT OR REPLACE INTO settings (key, value) SELECT ?1, COALESCE(MAX(id), 0) FROM word_messages", [CLEARED])?;
    tx.commit()?;
    CLEARED_TIMES.fetch_add(1, Ordering::SeqCst);
    Ok(())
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

/// Keeps an answer that came after the list was cleared only if its conversation is still there, or it is the first
/// one about words that were saved or looked up again.
pub fn keep_late(conn: &Connection, w: &Words, question: &str, answer: &str) -> Result<()> {
    let wanted = !w.look_up || !talk(conn, w)?.is_empty() || {
        let saved = || -> Result<bool> { Ok(conn.prepare("SELECT text FROM saved_words")?.query_map([], |r| r.get::<_, String>(0))?.flatten().any(|t| plain(&t) == plain(w.text))) };
        question.is_empty() && ((w.sentence.is_empty() && list(conn)?.iter().any(|t| t == w.text)) || saved()?)
    };
    if wanted { keep(conn, w, question, answer) } else { Ok(()) }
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

/// A text on one line, and the same number of characters to compare with: in lower case, with straight apostrophes.
struct Line {
    shown: Vec<char>,
    plain: Vec<char>,
}

impl Line {
    fn new(text: &str) -> Self {
        let shown: Vec<char> = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
        let plain = shown.iter().map(|&c| if matches!(c, '’' | '‘' | '`') { '\'' } else { c.to_lowercase().next().unwrap_or(c) }).collect();
        Line { shown, plain }
    }

    fn find(&self, word: &[char], from: usize) -> Option<usize> {
        self.plain.get(from..)?.windows(word.len()).position(|w| w == word).map(|i| from + i)
    }

    fn has(&self, word: &[char]) -> bool {
        self.find(word, 0).is_some()
    }

    /// `from..to` with these words marked, wherever they are.
    fn marked(&self, words: &[Vec<char>], from: usize, to: usize) -> Vec<Piece> {
        let mut hit = vec![false; self.shown.len()];
        for w in words {
            let mut next = 0;
            while let Some(i) = self.find(w, next) {
                hit[i..i + w.len()].fill(true);
                next = i + w.len();
            }
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for i in from..to {
            match pieces.last_mut() {
                Some(p) if p.hit == hit[i] => p.text.push(self.shown[i]),
                _ => pieces.push(Piece { text: self.shown[i].into(), hit: hit[i] }),
            }
        }
        pieces
    }

    /// A few words before and after what was searched for.
    fn excerpt(&self, words: &[Vec<char>], phrase: &[char]) -> Vec<Piece> {
        const BEFORE: usize = 20;
        const LENGTH: usize = 120;
        let first = self.find(phrase, 0).or_else(|| words.iter().filter_map(|w| self.find(w, 0)).min()).unwrap_or(0);
        let mut from = first.saturating_sub(BEFORE);
        if from > 0 {
            // Not from the middle of a word.
            from = (from..first).find(|&i| self.shown[i - 1] == ' ').unwrap_or(from);
        }
        let to = (from + LENGTH).min(self.shown.len());
        let mut pieces = self.marked(words, from, to);
        if from > 0 {
            pieces.insert(0, Piece { text: "…".into(), hit: false });
        }
        if to < self.shown.len() {
            pieces.push(Piece { text: "…".into(), hit: false });
        }
        pieces
    }
}

/// Searches what was looked up and what was said about it: the words themselves, the questions and the answers in
/// `lang`. Every word of the query must be there, in any order, some of them perhaps in the looked-up words ("bail
/// grammar"). First what has them in its words, then in a question, then in an answer; each the newest first.
pub fn search(conn: &Connection, lang: &str, query: &str) -> Result<Vec<Found>> {
    struct Said {
        text: String,
        sentence: String,
        at: i64,
        said: Vec<Exchange>,
    }
    import(conn)?;
    let words: Vec<Vec<char>> = dictionary::tokens(query).iter().map(|w| w.chars().collect()).collect();
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let phrase = words.join(&' ');

    let mut st = conn.prepare_cached("SELECT text, at FROM lookups ORDER BY id DESC")?;
    let mut all: Vec<Said> = st.query_map([], |r| Ok(Said { text: r.get(0)?, sentence: String::new(), at: r.get(1)?, said: Vec::new() }))?.collect::<rusqlite::Result<_>>()?;
    let mut place: std::collections::HashMap<(String, String), usize> = all.iter().enumerate().map(|(i, s)| ((s.text.clone(), String::new()), i)).collect();
    // Words clicked in a line or an answer on Look up aren't in the list, but what was asked about them is found too.
    let mut st = conn.prepare_cached(
        "SELECT text, sentence, question, answer, created FROM word_messages m WHERE lang = ?1 AND (sentence = '' OR EXISTS (
            SELECT 1 FROM word_messages WHERE text = m.text AND sentence = m.sentence AND lang = m.lang AND look_up
            AND id > COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?2), 0))) ORDER BY id",
    )?;
    let mut rows = st.query([lang, CLEARED])?;
    while let Some(r) = rows.next()? {
        let key: (String, String) = (r.get(0)?, r.get(1)?);
        let e = Exchange { question: r.get(2)?, answer: r.get(3)? };
        match place.get(&key) {
            Some(&i) => {
                all[i].said.push(e);
                if !key.1.is_empty() {
                    all[i].at = r.get(4)?;
                }
            }
            // Typed, but cleared from the list: only My words shows it now.
            None if key.1.is_empty() => {}
            None => {
                place.insert(key.clone(), all.len());
                all.push(Said { text: key.0, sentence: key.1, at: r.get(4)?, said: vec![e] });
            }
        }
    }
    // The list is in order already; this puts the clicked words among it.
    all.sort_by_key(|s| std::cmp::Reverse(s.at));

    let mut found: Vec<(u8, Found)> = Vec::new();
    for s in all {
        let title = Line::new(&s.text);
        let rest: Vec<_> = words.iter().filter(|w| !title.has(w)).collect();
        let mut best: Option<(u8, usize, Vec<Piece>)> = rest.is_empty().then(|| (0, 0, Vec::new()));
        if best.is_none() {
            for (at, e) in s.said.iter().enumerate() {
                for (rank, part) in [(1, &e.question), (3, &e.answer)] {
                    let line = Line::new(part);
                    if !rest.iter().all(|w| line.has(w)) {
                        continue;
                    }
                    // Just as it was typed comes before the same words here and there.
                    let rank = if line.has(&phrase) { rank } else { rank + 1 };
                    if best.as_ref().is_none_or(|b| rank < b.0) {
                        best = Some((rank, at, line.excerpt(&words, &phrase)));
                    }
                }
            }
        }
        if let Some((rank, at, excerpt)) = best {
            let title = title.marked(&words, 0, title.shown.len());
            found.push((rank, Found { text: s.text, sentence: s.sentence, at, title, excerpt }));
        }
    }
    found.sort_by_key(|f| f.0);
    Ok(found.into_iter().map(|f| f.1).collect())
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

    /// What is found, as "words: …excerpt" with the marked pieces in brackets.
    fn searched(conn: &Connection, query: &str) -> Vec<String> {
        let show = |p: &[Piece]| p.iter().map(|p| if p.hit { format!("[{}]", p.text) } else { p.text.clone() }).collect::<String>();
        search(conn, "zh", query).unwrap().iter().map(|f| format!("{}: {} {}", show(&f.title), f.at, show(&f.excerpt))).collect()
    }

    #[test]
    fn the_search_finds_words_questions_and_answers() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn();
        for t in ["Grammar school", "bail", "hold up", "lay low"] {
            remember(&conn, t).unwrap();
        }
        keep(&conn, &typed("bail"), "", "跑路，\n临时退出。").unwrap();
        keep(&conn, &typed("bail"), "What’s the grammar of it?", "It is a verb.").unwrap();
        keep(&conn, &typed("hold up"), "", "Wait. The grammar: a phrasal verb.").unwrap();
        // The words first, then a question, then an answer.
        assert_eq!(searched(&conn, "gramm"), ["[Gramm]ar school: 0 ", "bail: 1 What’s the [gramm]ar of it?", "hold up: 0 Wait. The [gramm]ar: a phrasal verb."]);
        // As it was asked, with another apostrophe and without the question mark, and the other way round.
        assert_eq!(searched(&conn, "what's the grammar of it").len(), 1);
        assert_eq!(searched(&conn, "WHAT'S THE GRAMMAR OF IT??").len(), 1);
        // Some of it in the words, the rest in the question.
        assert_eq!(searched(&conn, "bail grammar"), ["[bail]: 1 What’s the [grammar] of it?"]);
        assert_eq!(searched(&conn, "临时退出"), ["bail: 0 跑路， [临时退出]。"]);
        assert!(searched(&conn, "nowhere").is_empty());
        assert!(searched(&conn, " ? ").is_empty());
        // What opening the words wouldn't show isn't found.
        keep(&conn, &Words { lang: "ja", ..typed("lay low") }, "", "身を隠す").unwrap();
        keep(&conn, &Words { sentence: "Lay low!", look_up: false, ..typed("lay") }, "", "in an episode").unwrap();
        assert!(searched(&conn, "身を隠す").is_empty() && searched(&conn, "episode").is_empty());
    }

    #[test]
    fn a_long_answer_shows_the_part_that_was_searched_for() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn();
        remember(&conn, "bail").unwrap();
        keep(&conn, &typed("bail"), "", &format!("{} the needle is here {}", "before ".repeat(50), "after ".repeat(50))).unwrap();
        let found = &searched(&conn, "needle")[0];
        assert!(found.starts_with("bail: 0 …before before the [needle] is here after") && found.ends_with('…'), "{found}");
        assert!(found.chars().count() < 150);
    }

    #[test]
    fn words_clicked_in_an_answer_are_found_until_the_list_is_cleared() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn();
        let clicked = Words { sentence: "Don't flake on me.", ..typed("flake") };
        remember(&conn, "bail").unwrap();
        keep(&conn, &clicked, "", "放鸽子").unwrap();
        let found = search(&conn, "zh", "鸽子").unwrap();
        assert_eq!((found[0].text.as_str(), found[0].sentence.as_str()), ("flake", "Don't flake on me."));
        // Kept for My words, but it isn't Look up's any more.
        conn.execute("INSERT INTO saved_words (text, added_at, updated_at) VALUES ('flake', 0, 0)", []).unwrap();
        clear(&conn).unwrap();
        remember(&conn, "hold up").unwrap();
        assert_eq!(talk(&conn, &clicked).unwrap().len(), 1);
        assert!(searched(&conn, "鸽子").is_empty());
        // Asked about again since.
        keep(&conn, &clicked, "Is it rude?", "A bit.").unwrap();
        assert_eq!(searched(&conn, "rude"), ["flake: 1 Is it [rude]?"]);
    }

    #[test]
    fn clearing_keeps_a_conversation_that_went_on_in_an_episode_whole() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn();
        let clicked = Words { sentence: "He bailed.", ..typed("bailed") };
        keep(&conn, &clicked, "", "left").unwrap();
        keep(&conn, &Words { look_up: false, ..clicked }, "Is it rude?", "No.").unwrap();
        clear(&conn).unwrap();
        assert_eq!(talk(&conn, &clicked).unwrap(), [said("", "left"), said("Is it rude?", "No.")]);
    }

    #[test]
    fn an_answer_that_comes_after_clearing_is_kept_only_if_it_is_still_wanted() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn();
        for t in ["bail", "hold up", "lay low"] {
            remember(&conn, t).unwrap();
        }
        conn.execute("INSERT INTO saved_words (text, added_at, updated_at) VALUES ('hold up', 0, 0)", []).unwrap();
        clear(&conn).unwrap();
        remember(&conn, "lay low").unwrap();
        let kept = |w: Words, question: &str| {
            keep_late(&conn, &w, question, "a").unwrap();
            talk(&conn, &w).unwrap().len()
        };
        assert_eq!(kept(typed("bail"), ""), 0);
        assert_eq!(kept(typed("lay low"), "Is it rude?"), 0, "its explanation is gone");
        assert_eq!(kept(typed("Hold up."), ""), 1);
        assert_eq!(kept(typed("Hold up."), "Is it rude?"), 2);
        assert_eq!(kept(typed("lay low"), ""), 1);
        assert_eq!(kept(Words { sentence: "He bailed.", look_up: false, ..typed("bailed") }, ""), 1);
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
