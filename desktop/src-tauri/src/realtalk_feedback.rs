//! The AI's review of a Real Talk conversation (DESIGN.md section 2). The learner's English goes to the AI by itself
//! once it is written down, never the audio. **Every sentence is reviewed** (changed 2027-01-01; before, the AI picked
//! some): they go a few dozen at a time and are kept as they come, so the page fills while the rest is on its way and
//! nothing is asked twice. Then one more request looks at the whole: the title, how it went, the habits. When the AI
//! can't be asked (a limit, no connection), the rest waits and is sent later.

use std::{collections::HashMap, future::Future};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    ai::{self, AiError, Ask},
    db::Db,
    dictionary::tokens,
    realtalk::{self, Utterance, ENOUGH_ENGLISH_MS},
    sentences,
    speak::Submitting,
};

/// Conversations being sent: at most one send at a time for each.
#[derive(Default)]
pub struct Sending(pub Submitting);

/// At most so many sentences go in one request…
const AT_ONCE: usize = 30;
/// …and about so many words: a longer list and the AI starts to leave some out.
const WORDS_AT_ONCE: usize = 450;
/// So many of the sentences before go along, to understand the first ones.
const BEFORE: usize = 4;
/// After this many answers in a row that couldn't be read or never arrived whole, it is only asked again when the app
/// next starts.
const BAD_ANSWERS: i64 = 3;

/// The conversation as a whole.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Feedback {
    /// What was talked about, in a few words, in the learner's language.
    pub title: String,
    /// How it went.
    pub summary: String,
    /// The one thing to work on.
    pub focus: String,
    /// What changed since the last conversation; empty for the first.
    pub since_last: String,
    pub habits: Vec<Habit>,
}

/// One sentence the learner said, with its review.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Line {
    /// When it was said in the conversation.
    pub at_ms: i64,
    /// Their words, the wrong ones in ⟦ ⟧.
    pub said: String,
    /// The AI has been through it. Without mistakes and `better`, it was said well.
    pub reviewed: bool,
    pub mistakes: Vec<Mistake>,
    /// The whole sentence as a native speaker would say it, what changed in ⟦ ⟧. Empty when it was said well.
    pub better: String,
    /// Why `better` sounds more natural, where it isn't a mistake.
    pub note: String,
    /// The few words of `better` worth learning, for My words.
    pub phrase: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Mistake {
    pub wrong: String,
    pub right: String,
    pub why: String,
}

/// Something said again and again: a word, or a way of starting.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Habit {
    pub word: String,
    /// It is how they start sentences.
    pub opener: bool,
    pub count: i64,
    pub alternatives: Vec<String>,
    pub note: String,
}

/// What is kept of a finished review.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Kept {
    #[serde(flatten)]
    feedback: Feedback,
    lines: Vec<Line>,
}

/// The sentences reviewed so far of one whose review isn't finished.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SoFar {
    lang: String,
    lines: Vec<Line>,
}

fn plain(s: &str) -> String {
    s.replace(['⟦', '⟧'], "").trim().to_string()
}

fn unreadable() -> AiError {
    AiError::Failed("The AI's answer wasn't in the expected form. Try again.".into())
}

// ---------------------------------------------------------------- one sentence

impl Line {
    fn text(&self) -> String {
        plain(&self.said)
    }
}

/// What the learner said as an article: sentence by sentence, not reviewed yet.
fn article(utterances: &[Utterance]) -> Vec<Line> {
    let words: Vec<_> = utterances.iter().flat_map(|u| u.words.iter().cloned()).collect();
    sentences::said(&words)
        .into_iter()
        .map(|s| Line { at_ms: s[0].start_ms, said: s.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "), ..Line::default() })
        .collect()
}

/// `lines` with the reviews there already are of the same sentences.
fn with_reviews(mut lines: Vec<Line>, reviews: Vec<Line>) -> Vec<Line> {
    let mut by: HashMap<(i64, String), Line> = reviews.into_iter().map(|l| ((l.at_ms, l.text()), l)).collect();
    for l in &mut lines {
        if let Some(r) = by.remove(&(l.at_ms, l.text())) {
            *l = r;
        }
    }
    lines
}

/// Where the words of `quote` stand in `words`, from..to. Case and punctuation don't matter.
fn place(quote: &str, words: &[&str]) -> Option<(usize, usize)> {
    let want = tokens(quote);
    let have: Vec<(usize, String)> = words.iter().enumerate().flat_map(|(i, w)| tokens(w).into_iter().map(move |t| (i, t))).collect();
    if want.is_empty() {
        return None;
    }
    have.windows(want.len()).find(|w| w.iter().map(|x| &x.1).eq(want.iter())).map(|w| (w[0].0, w[want.len() - 1].0 + 1))
}

/// The AI's answer about one sentence.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer {
    n: usize,
    mistakes: Vec<Mistake>,
    better: String,
    note: String,
    phrase: String,
}

/// The review of `line` in `a`, made to fit what was really said: a mistake quoting words that aren't in the sentence
/// is dropped, and a better version that changes nothing is none.
fn review(line: &Line, a: Answer) -> Line {
    let text = line.text();
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut wrong = vec![false; words.len()];
    let mut ends = vec![false; words.len()];
    let mut mistakes = Vec::new();
    for m in a.mistakes {
        let m = Mistake { wrong: plain(&m.wrong), right: plain(&m.right), why: m.why.trim().into() };
        let Some((from, to)) = place(&m.wrong, &words).filter(|_| tokens(&m.wrong) != tokens(&m.right)) else { continue };
        wrong[from..to].fill(true);
        ends[to - 1] = true;
        mistakes.push(m);
    }
    let mut said = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            said.push(' ');
        }
        if wrong[i] && (i == 0 || !wrong[i - 1] || ends[i - 1]) {
            said.push('⟦');
        }
        said.push_str(w);
        if wrong[i] && (ends[i] || i + 1 == words.len() || !wrong[i + 1]) {
            said.push('⟧');
        }
    }
    let better = if tokens(&plain(&a.better)) == tokens(&text) { String::new() } else { a.better.trim().to_string() };
    let changed = !better.is_empty();
    let better_words = plain(&better);
    let phrase = Some(plain(&a.phrase))
        .filter(|p| place(p, &better_words.split_whitespace().collect::<Vec<_>>()).is_some())
        .or_else(|| better.split_once('⟦').and_then(|(_, r)| r.split_once('⟧')).map(|(p, _)| p.trim().to_string()))
        .unwrap_or_default();
    Line {
        at_ms: line.at_ms,
        said,
        reviewed: true,
        mistakes,
        better,
        note: if changed { a.note.trim().into() } else { String::new() },
        phrase,
    }
}

/// Puts an answer's reviews into `lines`, whose numbers were `asked`. How many it had.
fn take_in(lines: &mut [Line], asked: &[usize], answer: &str) -> Result<usize, AiError> {
    #[derive(Deserialize)]
    struct Answers {
        sentences: Vec<Answer>,
    }
    let answers: Answers = ai::json_in(answer)?;
    let mut taken = 0;
    for a in answers.sentences {
        // Numbered from 1. One it wasn't asked about, or answered twice, is left as it is.
        let Some(i) = a.n.checked_sub(1).filter(|i| asked.contains(i) && !lines[*i].reviewed) else { continue };
        lines[i] = review(&lines[i], a);
        taken += 1;
    }
    if taken == 0 { Err(unreadable()) } else { Ok(taken) }
}

/// The next sentences to ask about, in order: numbers in `lines`.
fn next(lines: &[Line], skip: &[usize]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut words = 0;
    for (i, l) in lines.iter().enumerate().filter(|(i, l)| !l.reviewed && !skip.contains(i)) {
        words += l.said.split_whitespace().count();
        if !out.is_empty() && (out.len() == AT_ONCE || words > WORDS_AT_ONCE) {
            break;
        }
        out.push(i);
    }
    out
}

fn numbered(lines: &[Line], which: impl IntoIterator<Item = usize>) -> String {
    which.into_iter().map(|i| format!("{}. {}", i + 1, lines[i].text())).collect::<Vec<_>>().join("\n")
}

fn question(lines: &[Line], asked: &[usize]) -> String {
    let first = asked[0];
    let before: Vec<String> = lines[first.saturating_sub(BEFORE)..first].iter().map(Line::text).collect();
    let before = if before.is_empty() { String::new() } else { format!("Said just before, not to be marked:\n{}\n\n", before.join("\n")) };
    format!("{before}The sentences to mark:\n{}", numbered(lines, asked.iter().copied()))
}

// ---------------------------------------------------------------- the whole

/// Parses and checks the AI's look at the whole: one without a summary is rejected.
fn parse(answer: &str, utterances: &[Utterance]) -> Result<Feedback, AiError> {
    let mut f: Feedback = ai::json_in(answer)?;
    if f.summary.trim().is_empty() {
        return Err(unreadable());
    }
    f.title = f.title.trim().chars().take(90).collect();
    f.habits.retain(|h| !h.word.trim().is_empty());
    for h in &mut f.habits {
        let counted = count_of(&h.word, h.opener, utterances);
        if counted > 0 {
            h.count = counted;
        }
        h.alternatives.retain(|a| !a.trim().is_empty());
        h.alternatives.truncate(4);
    }
    f.habits.retain(|h| h.count > 1);
    f.habits.truncate(4);
    Ok(f)
}

/// The mistakes in `lines`, for the AI to look at the whole with.
fn mistakes_in(lines: &[Line], at_most: usize) -> String {
    lines
        .iter()
        .enumerate()
        .flat_map(|(i, l)| l.mistakes.iter().map(move |m| format!("- {}: {} → {}\n", i + 1, m.wrong, m.right)))
        .take(at_most)
        .collect()
}

/// The last conversation's feedback, for "since last time".
fn last_time(conn: &Connection, id: i64) -> anyhow::Result<Option<String>> {
    let last: Option<i64> = conn
        .query_row(
            "SELECT id FROM conversations WHERE state = 'done' AND feedback IS NOT NULL AND id != ?1
               AND started_at <= (SELECT started_at FROM conversations WHERE id = ?1)
             ORDER BY started_at DESC, id DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(last) = last else { return Ok(None) };
    let (Some(f), lines) = reviewed(conn, last)? else { return Ok(None) };
    let mut out = format!("The feedback on their last conversation:\nSummary: {}\nTo work on: {}\n{}", f.summary, f.focus, mistakes_in(&lines, 12));
    for h in &f.habits {
        out.push_str(&format!("- \"{}\" {} times\n", h.word, h.count));
    }
    Ok(Some(out))
}

/// How often a habit really comes up: the AI counts badly. `starts` counts only sentences beginning with it.
fn count_of(habit: &str, starts: bool, utterances: &[Utterance]) -> i64 {
    let want = tokens(habit);
    if want.is_empty() {
        return 0;
    }
    let mut n = 0;
    for u in utterances {
        if starts {
            for sentence in u.text.split_inclusive(['.', '?', '!']) {
                let mut words = tokens(sentence);
                let fillers = words.iter().take_while(|w| ["um", "uh", "so", "yeah", "and", "but", "well"].contains(&w.as_str()) && !want.contains(w)).count();
                words.drain(..fillers);
                n += i64::from(words.starts_with(&want));
            }
        } else {
            n += tokens(&u.text).windows(want.len()).filter(|w| *w == want.as_slice()).count() as i64;
        }
    }
    n
}

// ---------------------------------------------------------------- kept

/// Feedback from before every sentence was reviewed (Eksigo up to 0.3.8): what the AI picked out, shown under the
/// sentences it was said in. Those don't count as reviewed, so the page offers to have the rest reviewed.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Picked {
    grammar: Vec<PickedFix>,
    natural: Vec<PickedFix>,
    better: Vec<PickedBetter>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PickedFix {
    said: String,
    fix: String,
    why: String,
    phrase: String,
    at_ms: Option<i64>,
    sentence: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PickedBetter {
    said: String,
    better: String,
}

fn from_picked(lines: &mut [Line], p: Picked) {
    for (fix, mistake) in p.grammar.into_iter().map(|f| (f, true)).chain(p.natural.into_iter().map(|f| (f, false))) {
        let Some(l) = fix.at_ms.and_then(|ms| lines.iter_mut().rev().find(|l| l.at_ms <= ms)) else { continue };
        if mistake {
            l.mistakes.push(Mistake { wrong: plain(&fix.said), right: plain(&fix.fix), why: fix.why });
        } else if l.note.is_empty() {
            l.note = format!("{} → {}: {}", plain(&fix.said), plain(&fix.fix), fix.why);
        }
        if l.better.is_empty() {
            l.better = plain(&fix.sentence);
            l.phrase = fix.phrase;
        }
    }
    for b in p.better {
        let said = tokens(&b.said);
        if let Some(l) = lines.iter_mut().find(|l| l.better.is_empty() && tokens(&l.said) == said) {
            l.better = plain(&b.better);
        }
    }
}

/// A conversation as its page shows it: the feedback on the whole once it is finished, and every sentence with the
/// review there is of it so far.
pub fn reviewed(conn: &Connection, id: i64) -> anyhow::Result<(Option<Feedback>, Vec<Line>)> {
    let (json, so_far): (Option<String>, Option<String>) =
        conn.query_row("SELECT feedback, parts FROM conversations WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut lines = article(&realtalk::utterances(conn, id)?);
    let mut feedback = None;
    if let Some(json) = json {
        if let Ok(kept) = serde_json::from_str::<Kept>(&json) {
            lines = with_reviews(lines, kept.lines);
            feedback = Some(kept.feedback);
        }
        from_picked(&mut lines, serde_json::from_str(&json).unwrap_or_default());
    }
    if let Some(so_far) = so_far.and_then(|j| serde_json::from_str::<SoFar>(&j).ok()) {
        lines = with_reviews(lines, so_far.lines);
    }
    Ok((feedback, lines))
}

/// Asks for the sentences of a finished conversation that haven't been reviewed: one from before every sentence was,
/// or where the AI left some out. False when there is nothing to ask.
pub fn review_rest(conn: &Connection, lang: &str, id: i64) -> anyhow::Result<bool> {
    let (_, lines) = reviewed(conn, id)?;
    let done: Vec<Line> = lines.iter().filter(|l| l.reviewed).cloned().collect();
    if done.len() == lines.len() {
        return Ok(false);
    }
    let so_far = serde_json::to_string(&SoFar { lang: lang.into(), lines: done })?;
    let n = conn.execute(
        "UPDATE conversations SET state = 'asking', parts = ?2, error = NULL, bad_answers = 0 WHERE id = ?1 AND state = 'done'",
        params![id, so_far],
    )?;
    Ok(n > 0)
}

// ---------------------------------------------------------------- asking

async fn mark<'a, A, F>(db: &Db, lang: &'a str, id: i64, ask: &A, changed: &(dyn Fn() + Sync)) -> Result<(), AiError>
where
    A: Fn(Ask<'a>) -> F,
    F: Future<Output = Result<String, AiError>>,
{
    let (utterances, last, mut lines) = {
        let conn = db.conn();
        let c = realtalk::get(&conn, id)?;
        if !matches!(c.state.as_str(), "asking" | "waiting") || c.english_ms < ENOUGH_ENGLISH_MS {
            return Ok(());
        }
        let utterances = realtalk::utterances(&conn, id)?;
        let so_far: Option<String> = conn.query_row("SELECT parts FROM conversations WHERE id = ?1", [id], |r| r.get(0)).map_err(anyhow::Error::from)?;
        // Reviews in another language aren't carried on with.
        let so_far = so_far.and_then(|j| serde_json::from_str::<SoFar>(&j).ok()).filter(|s| s.lang == lang).unwrap_or_default();
        let lines = with_reviews(article(&utterances), so_far.lines);
        (utterances, last_time(&conn, id)?, lines)
    };
    // What the AI left out of an answer is asked once more at the end, then left.
    for _ in 0..2 {
        let mut left_out = Vec::new();
        loop {
            let asked = next(&lines, &left_out);
            if asked.is_empty() {
                break;
            }
            let answer = ask(Ask::new("real-talk-lines", lang, question(&lines, &asked))).await?;
            take_in(&mut lines, &asked, &answer)?;
            left_out.extend(asked.into_iter().filter(|i| !lines[*i].reviewed));
            let so_far = SoFar { lang: lang.into(), lines: lines.iter().filter(|l| l.reviewed).cloned().collect() };
            let json = serde_json::to_string(&so_far).map_err(anyhow::Error::from)?;
            let there = db
                .conn()
                .execute("UPDATE conversations SET parts = ?2, bad_answers = 0 WHERE id = ?1 AND state IN ('asking', 'waiting')", params![id, json])
                .map_err(anyhow::Error::from)?;
            if there == 0 {
                return Ok(()); // deleted meanwhile
            }
            changed();
        }
        if left_out.is_empty() {
            break;
        }
    }
    let found = mistakes_in(&lines, 200);
    let found = if found.is_empty() { "none\n".into() } else { found };
    let last = last.map(|l| format!("{l}\n")).unwrap_or_default();
    let text = format!("{last}This conversation:\n{}\n\nThe mistakes found:\n{found}", numbered(&lines, 0..lines.len()));
    let feedback = parse(&ask(Ask::new("real-talk-summary", lang, text)).await?, &utterances)?;
    let title = feedback.title.clone();
    let json = serde_json::to_string(&Kept { feedback, lines }).map_err(anyhow::Error::from)?;
    db.conn()
        .execute(
            "UPDATE conversations SET state = 'done', title = ?2, feedback = ?3, parts = NULL, error = NULL, bad_answers = 0
             WHERE id = ?1 AND state IN ('asking', 'waiting')",
            params![id, title, json],
        )
        .map_err(anyhow::Error::from)?;
    Ok(())
}

/// Sends one conversation that is ready to be marked, with `ask` as the AI. Does nothing for one that isn't, or
/// that is being sent already. When the AI can't answer, it waits, with the reason. `changed` is told each time more
/// of it is reviewed.
pub(crate) async fn send_with<'a, A, F>(db: &Db, sending: &Sending, lang: &'a str, id: i64, ask: A, changed: &(dyn Fn() + Sync)) -> Result<(), AiError>
where
    A: Fn(Ask<'a>) -> F,
    F: Future<Output = Result<String, AiError>>,
{
    let Ok(_claim) = sending.0.claim(id) else { return Ok(()) };
    mark(db, lang, id, &ask, changed).await.inspect_err(|e| {
        // Each of these may have been paid for, so they aren't asked for endlessly.
        let bad = matches!(e, AiError::Failed(m) if m.starts_with("The AI's answer")) || e.partly();
        let noted = db.conn().execute(
            "UPDATE conversations SET state = 'waiting', error = ?2, bad_answers = bad_answers + ?3 WHERE id = ?1 AND state IN ('asking', 'waiting')",
            params![id, e.to_string(), bad],
        );
        if let Err(e) = noted {
            eprintln!("real talk: noting why it waits: {e}");
        }
    })
}

pub async fn send(db: &Db, sending: &Sending, lang: &str, id: i64, changed: &(dyn Fn() + Sync)) -> Result<(), AiError> {
    send_with(db, sending, lang, id, |a| async move { ai::ask(db, &a, &|_| {}).await }, changed).await
}

/// The conversations whose text is waiting to be sent, oldest first, so each "since last time" has its last time.
/// `starting`: also those given up on until the next start.
pub fn to_send(conn: &Connection, starting: bool) -> anyhow::Result<Vec<i64>> {
    let mut st = conn.prepare("SELECT id FROM conversations WHERE state IN ('asking', 'waiting') AND (?1 OR bad_answers < ?2) ORDER BY started_at, id")?;
    let ids = st.query_map(params![starting, BAD_ANSWERS], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sentences::Word;
    use std::sync::Mutex;

    fn u(start_ms: i64, long_ms: i64, text: &str) -> Utterance {
        let words: Vec<&str> = text.split_whitespace().collect();
        let step = long_ms / words.len().max(1) as i64;
        let words = words.iter().enumerate().map(|(i, w)| Word { start_ms: start_ms + i as i64 * step, end_ms: start_ms + (i as i64 + 1) * step, text: w.to_string() }).collect();
        Utterance { start_ms, end_ms: start_ms + long_ms, text: text.into(), words }
    }

    fn line(text: &str) -> Line {
        Line { said: text.into(), ..Line::default() }
    }

    fn mistake(wrong: &str, right: &str) -> Mistake {
        Mistake { wrong: wrong.into(), right: right.into(), why: "why".into() }
    }

    #[test]
    fn a_review_fits_what_was_said() {
        let said = line("Yesterday I go to the interview, and he don't ask much question.");
        let a = Answer {
            n: 1,
            mistakes: vec![mistake("go", "went"), mistake("he DON’T", "he didn't"), mistake("much question", "many questions"), mistake("never said", "x"), mistake("the interview", "The interview.")],
            better: "Yesterday I ⟦went⟧ to the interview, and he ⟦didn't ask many questions⟧.".into(),
            note: " n ".into(),
            phrase: "ask many questions".into(),
        };
        let l = review(&said, a);
        assert_eq!(l.said, "Yesterday I ⟦go⟧ to the interview, and ⟦he don't⟧ ask ⟦much question.⟧");
        assert_eq!(l.text(), said.said);
        assert_eq!(l.mistakes.len(), 3, "one never said and one that changes nothing are dropped");
        assert_eq!((l.note.as_str(), l.phrase.as_str(), l.reviewed), ("n", "ask many questions", true));

        // Mistakes next to each other stay apart.
        let l = review(&line("I very like it"), Answer { mistakes: vec![mistake("I", "We"), mistake("very like", "really like")], ..Answer::default() });
        assert_eq!(l.said, "⟦I⟧ ⟦very like⟧ it");

        // Nothing changed but a comma: it was said well.
        let l = review(&line("Yeah, totally."), Answer { better: "Yeah totally!".into(), note: "x".into(), phrase: "totally".into(), ..Answer::default() });
        assert_eq!((l.better.as_str(), l.note.as_str(), l.phrase.as_str(), l.reviewed), ("", "", "", true));
        // A phrase that isn't in it gives way to what changed.
        let l = review(&line("It was very very long."), Answer { better: "It ⟦went on forever⟧.".into(), phrase: "take ages".into(), ..Answer::default() });
        assert_eq!(l.phrase, "went on forever");
    }

    #[test]
    fn answers_go_to_their_sentences_and_empty_ones_are_rejected() {
        let mut lines = vec![line("One here."), line("He go."), line("Three here.")];
        for bad in ["", "no json", "{}", r#"{"sentences": []}"#, r#"{"sentences": [{"n": 9}]}"#, r#"{"sentences": [{"n": 1}]}"#] {
            assert!(take_in(&mut lines, &[1, 2], bad).is_err(), "{bad}");
        }
        let answer = r#"{"sentences": [{"n": 2, "mistakes": [{"wrong": "go", "right": "goes", "why": "w"}], "better": "He ⟦goes⟧."}, {"n": 2}, {"n": 0}, {"n": 1}]}"#;
        assert_eq!(take_in(&mut lines, &[1, 2], answer).unwrap(), 1);
        assert_eq!(lines.iter().map(|l| l.reviewed).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(lines[1].mistakes.len(), 1);
        assert_eq!(next(&lines, &[2]), [0]);
    }

    #[test]
    fn a_few_dozen_sentences_go_at_once() {
        let lines: Vec<Line> = (0..70).map(|_| line("so we talk")).collect();
        assert_eq!(next(&lines, &[]).len(), AT_ONCE);
        let long = vec!["word"; 200].join(" ");
        assert_eq!(next(&[line(&long), line(&long), line(&long)], &[]), [0, 1]);
        assert_eq!(next(&[line(&vec!["word"; 900].join(" ")), line("x")], &[]), [0], "never none");
        let q = question(&lines, &[30, 31]);
        assert!(q.starts_with("Said just before, not to be marked:\nso we talk\n") && q.ends_with("The sentences to mark:\n31. so we talk\n32. so we talk"), "{q}");
        assert!(question(&lines, &[0]).starts_with("The sentences to mark:\n1. "));
    }

    #[test]
    fn habits_are_counted_here() {
        let said = [u(60_000, 4_000, "So I think it is very nice. I think we go at afternoon."), u(754_000, 4_000, "Um, I think it was very, very good, you know.")];
        for bad in ["", "{}", r#"{"summary": "  "}"#, r#"{"title": "A chat", "focus": "x"}"#] {
            assert!(parse(bad, &said).is_err(), "{bad}");
        }
        let f = parse(
            r#"{"summary": "Fine.", "habits": [{"word": "very", "count": 14, "alternatives": ["really", " "]}, {"word": "I think", "opener": true, "count": 1},
                {"word": " "}, {"word": "trailing off", "count": 5}, {"word": "never said", "count": 1}]}"#,
            &said,
        )
        .unwrap();
        let habits: Vec<_> = f.habits.iter().map(|h| (h.word.as_str(), h.count)).collect();
        assert_eq!(habits, [("very", 3), ("I think", 3), ("trailing off", 5)], "counted here; a pattern keeps the AI's count");
        assert_eq!(f.habits[0].alternatives, ["really"]);
    }

    fn conversation(db: &Db, started_at: i64, utterances: &[Utterance]) -> i64 {
        let c = db.conn();
        let id = realtalk::create(&c, started_at).unwrap();
        for x in utterances {
            let words: Vec<(i64, i64, &str)> = x.words.iter().map(|w| (w.start_ms, w.end_ms, w.text.as_str())).collect();
            c.execute(
                "INSERT INTO utterances (conversation_id, piece_ms, start_ms, end_ms, text, words) VALUES (?1, 0, ?2, ?3, ?4, ?5)",
                params![id, x.start_ms, x.end_ms, x.text, serde_json::to_string(&words).unwrap()],
            )
            .unwrap();
        }
        let english: i64 = utterances.iter().map(|u| u.end_ms - u.start_ms).sum();
        c.execute("UPDATE conversations SET state = 'asking', english_ms = ?2 WHERE id = ?1", params![id, english]).unwrap();
        id
    }

    /// Answers like the AI: every sentence that says "go" is wrong; the whole is titled `title`. `leaves_out` a number.
    fn answer(a: &Ask, title: &str, leaves_out: Option<usize>) -> String {
        if a.feature == "real-talk-summary" {
            return format!(r#"{{"title": "{title}", "summary": "Good.", "focus": "Articles.", "habits": [{{"word": "very", "count": 3}}]}}"#);
        }
        let marked = a.turns[0].text.split("to mark:\n").last().unwrap();
        let each: Vec<String> = marked
            .lines()
            .filter_map(|l| l.split_once(". "))
            .filter(|(n, _)| leaves_out != n.parse().ok())
            .map(|(n, text)| if text.contains("go") { format!(r#"{{"n": {n}, "mistakes": [{{"wrong": "go", "right": "went", "why": "w"}}], "better": "{}"}}"#, text.replace("go", "⟦went⟧")) } else { format!(r#"{{"n": {n}}}"#) })
            .collect();
        format!(r#"{{"sentences": [{}]}}"#, each.join(", "))
    }

    const NO: &(dyn Fn() + Sync) = &|| {};

    #[tokio::test]
    async fn every_sentence_is_reviewed_and_the_next_conversation_hears_about_it() {
        let db = Db::open_in_memory().unwrap();
        let sending = Sending::default();
        let first = conversation(&db, 100, &[u(0, 30_000, "It was very very very nice. We go there yesterday. Yes I did.")]);
        let asked = Mutex::new(Vec::new());
        let ask = |a: Ask<'static>| {
            let r = answer(&a, "Weekend plans", None);
            asked.lock().unwrap().push(a);
            async { Ok(r) }
        };
        // Before the review, the page has the sentences.
        let (f, lines) = reviewed(&db.conn(), first).unwrap();
        assert!(f.is_none() && lines.len() == 3 && lines.iter().all(|l| !l.reviewed));

        // While it is being sent, a second send does nothing.
        let held = sending.0.claim(first).unwrap();
        send_with(&db, &sending, "zh", first, &ask, NO).await.unwrap();
        assert!(asked.lock().unwrap().is_empty());
        drop(held);

        send_with(&db, &sending, "zh", first, &ask, NO).await.unwrap();
        let c = realtalk::get(&db.conn(), first).unwrap();
        assert_eq!((c.state.as_str(), c.title.as_str()), ("done", "Weekend plans"));
        let (f, lines) = reviewed(&db.conn(), first).unwrap();
        assert!(f.is_some() && lines.iter().all(|l| l.reviewed));
        assert_eq!((lines[1].said.as_str(), lines[1].better.as_str()), ("We ⟦go⟧ there yesterday.", "We ⟦went⟧ there yesterday."));
        assert!(lines[0].better.is_empty() && lines[2].mistakes.is_empty());
        {
            let a = asked.lock().unwrap();
            assert_eq!(a.iter().map(|a| (a.feature, a.lang)).collect::<Vec<_>>(), [("real-talk-lines", "zh"), ("real-talk-summary", "zh")]);
            assert!(a[1].turns[0].text.contains("2. We go there yesterday.") && a[1].turns[0].text.contains("- 2: go → went") && !a[1].turns[0].text.contains("last conversation"));
        }
        // It is asked once.
        send_with(&db, &sending, "zh", first, &ask, NO).await.unwrap();
        assert!(!review_rest(&db.conn(), "zh", first).unwrap());
        assert_eq!(asked.lock().unwrap().len(), 2);

        let next = conversation(&db, 200, &[u(0, 40_000, "it was fine")]);
        send_with(&db, &sending, "zh", next, &ask, NO).await.unwrap();
        let second = asked.lock().unwrap()[3].turns[0].text.clone();
        assert!(second.contains("To work on: Articles.") && second.contains("go → went") && second.contains("\"very\" 3 times"), "{second}");
        assert!(sending.0.claim(next).is_ok(), "released");
    }

    #[tokio::test]
    async fn a_limit_leaves_the_rest_waiting_and_it_carries_on_from_there() {
        let db = Db::open_in_memory().unwrap();
        let sending = Sending::default();
        let long: Vec<_> = (0..70).map(|i| u(i * 20_000, 3_000, "So we talk.")).collect();
        let id = conversation(&db, 100, &long);
        let asked = Mutex::new(Vec::new());
        let times = std::sync::atomic::AtomicUsize::new(0);
        let changed = || {
            times.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        };
        let limit_after = |n: usize| {
            let asked = &asked;
            move |one: Ask<'static>| {
                let mut a = asked.lock().unwrap();
                let r = if a.len() >= n { Err(AiError::Limit) } else { Ok(answer(&one, "Long session", None)) };
                a.push(one);
                async move { r }
            }
        };
        assert_eq!(send_with(&db, &sending, "en", id, limit_after(1), &changed).await, Err(AiError::Limit));
        let c = realtalk::get(&db.conn(), id).unwrap();
        assert_eq!((c.state.as_str(), c.error.as_deref()), ("waiting", Some("ChatGPT's limit is used up for now.")));
        assert_eq!(to_send(&db.conn(), false).unwrap(), [id]);
        // What is there already is on the page.
        let (f, lines) = reviewed(&db.conn(), id).unwrap();
        assert!(f.is_none());
        assert_eq!((lines.len(), lines.iter().filter(|l| l.reviewed).count()), (70, 30));
        assert_eq!(times.load(std::sync::atomic::Ordering::Relaxed), 1);

        asked.lock().unwrap().clear();
        send_with(&db, &sending, "en", id, limit_after(99), &changed).await.unwrap();
        let a = asked.lock().unwrap();
        assert_eq!(a.len(), 3, "31 to 60, 61 to 70, the whole; the first 30 were kept");
        assert!(a[0].turns[0].text.contains("mark:\n31. ") && a[1].turns[0].text.contains("mark:\n61. "));
        assert!(to_send(&db.conn(), true).unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_sentence_left_out_is_asked_once_more() {
        let db = Db::open_in_memory().unwrap();
        let sending = Sending::default();
        let id = conversation(&db, 100, &[u(0, 40_000, "We go there. It was nice. We go back.")]);
        let asked = Mutex::new(0);
        let ask = |always: bool| {
            let asked = &asked;
            move |a: Ask<'static>| {
                let mut n = asked.lock().unwrap();
                *n += 1;
                let r = answer(&a, "T", (*n == 1 || always).then_some(2));
                async move { if r == r#"{"sentences": []}"# { Ok(r#"{"sentences": [{"n": 1}]}"#.into()) } else { Ok(r) } }
            }
        };
        send_with(&db, &sending, "en", id, ask(false), NO).await.unwrap();
        assert_eq!(*asked.lock().unwrap(), 3);
        assert!(reviewed(&db.conn(), id).unwrap().1.iter().all(|l| l.reviewed));
    }

    #[tokio::test]
    async fn feedback_from_before_is_shown_under_its_sentences_and_the_rest_can_be_asked() {
        let db = Db::open_in_memory().unwrap();
        let id = conversation(&db, 100, &[u(0, 40_000, "Yesterday I go there. It was very very long. I want to make a travel.")]);
        let old = r#"{"title": "Old", "summary": "Fine.", "focus": "Past.", "sinceLast": "", "habits": [],
            "grammar": [{"said": "Yesterday I ⟦go⟧ there", "fix": "Yesterday I ⟦went⟧ there", "why": "Past.", "phrase": "went there", "atMs": 0, "sentence": "Yesterday I went there."}],
            "natural": [{"said": "⟦make a travel⟧", "fix": "⟦take a trip⟧", "why": "A trip.", "phrase": "take a trip", "atMs": 34000, "sentence": "I want to take a trip."}],
            "better": [{"said": "It was very very long.", "better": "It went on forever."}]}"#;
        db.conn().execute("UPDATE conversations SET state = 'done', title = 'Old', feedback = ?2 WHERE id = ?1", params![id, old]).unwrap();
        let (f, lines) = reviewed(&db.conn(), id).unwrap();
        assert_eq!(f.unwrap().focus, "Past.");
        assert_eq!(lines.iter().map(|l| l.better.as_str()).collect::<Vec<_>>(), ["Yesterday I went there.", "It went on forever.", "I want to take a trip."]);
        assert_eq!((lines[0].mistakes.len(), lines[2].note.as_str(), lines[2].phrase.as_str()), (1, "make a travel → take a trip: A trip.", "take a trip"));
        assert!(lines.iter().all(|l| !l.reviewed));

        assert!(review_rest(&db.conn(), "en", id).unwrap());
        assert!(reviewed(&db.conn(), id).unwrap().0.is_some(), "the old feedback stays until the new one is there");
        send_with(&db, &Sending::default(), "en", id, |a| { let r = answer(&a, "New", None); async { Ok(r) } }, NO).await.unwrap();
        let (_, lines) = reviewed(&db.conn(), id).unwrap();
        assert!(lines.iter().all(|l| l.reviewed) && lines[2].better.is_empty());
        assert_eq!(realtalk::get(&db.conn(), id).unwrap().title, "New");
    }

    #[tokio::test]
    async fn an_empty_answer_is_never_shown_as_perfect() {
        let db = Db::open_in_memory().unwrap();
        let sending = Sending::default();
        let id = conversation(&db, 100, &[u(0, 40_000, "hello there")]);
        for _ in 0..BAD_ANSWERS {
            assert!(send_with(&db, &sending, "en", id, |_| async { Ok("{}".to_string()) }, NO).await.is_err());
        }
        let c = db.conn();
        assert_eq!(realtalk::get(&c, id).unwrap().state, "waiting");
        let (f, lines) = reviewed(&c, id).unwrap();
        assert!(f.is_none() && !lines[0].reviewed);
        // Not asked again and again; the next start tries once more.
        assert!(to_send(&c, false).unwrap().is_empty());
        assert_eq!(to_send(&c, true).unwrap(), [id]);
    }

    #[tokio::test]
    async fn too_little_english_is_never_sent() {
        let db = Db::open_in_memory().unwrap();
        let id = conversation(&db, 100, &[u(0, 5_000, "hi")]);
        send_with(&db, &Sending::default(), "en", id, |_| async { panic!("asked") as Result<String, AiError> }, NO).await.unwrap();
        assert_eq!(realtalk::get(&db.conn(), id).unwrap().state, "asking");
    }
}
