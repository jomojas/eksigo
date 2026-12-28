//! Eksigo AI (DESIGN.md section 6, API.md "Eksigo AI"): AI for learners without ChatGPT Plus or Pro. The app says
//! which feature it is for and sends the learner's text to our server with the account's session; the server writes
//! the instructions, asks the AI company and passes the answer on as it is written. How much of the allowance is used
//! comes with every answer, and is kept so it shows at once, even offline.

use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    account::{self, API},
    ai::{AiError, Ask, OnText, Turn},
    db::Db,
};

const SETTING: &str = "ai.eksigo";
/// The server takes at most this many turns, and ends an answer after four minutes.
const MOST_TURNS: usize = 24;

/// And this much text in a conversation (FEATURES in backend/app/ai.py). The other features take one turn.
fn most_text(feature: &str) -> usize {
    match feature {
        "explain" | "look-up" => 12_000,
        "sentence" => 24_000,
        _ => usize::MAX,
    }
}
const LONGEST: Duration = Duration::from_secs(270);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Allowance {
    /// "plan" or "trial".
    pub source: String,
    /// "ready", "used_up", "paused", or "sign_in" when nobody is signed in and it could be tried.
    pub state: String,
    pub used_percent: i64,
    /// When the plan's next month starts; a trial doesn't come back.
    pub resets_at: Option<String>,
    /// What was bought, also while its last payment is missing.
    #[serde(default)]
    pub plan: Option<Plan>,
    /// None: it can't be bought.
    #[serde(default)]
    pub prices: Option<Prices>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Plan {
    /// "month" or "year".
    pub interval: String,
    /// Paid until then.
    pub until: String,
    /// False: cancelled, it ends on that day.
    pub renews: bool,
    /// False: the last payment didn't go through, so there is no AI from it for now.
    pub paid: bool,
}

/// In cents (or the currency's own smallest unit).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Prices {
    pub currency: String,
    pub month: i64,
    pub year: i64,
}

impl Allowance {
    /// It can't answer for now; ChatGPT may fill in.
    pub fn stopped(&self) -> bool {
        self.state == "used_up" || self.state == "paused"
    }
}

#[derive(Serialize, Deserialize)]
struct Known {
    account: Option<i64>,
    allowance: Allowance,
}

/// What the server last said for this account. A month that has ended meanwhile starts again.
pub fn known(db: &Db, account: Option<i64>, now: DateTime<Utc>) -> Option<Allowance> {
    let k: Known = serde_json::from_str(&db.get_setting(SETTING).ok()??).ok()?;
    if k.account != account || (k.allowance.state == "sign_in") != account.is_none() {
        return None;
    }
    let mut a = k.allowance;
    if a.resets_at.as_deref().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).is_some_and(|t| t <= now) {
        a.used_percent = 0;
        a.resets_at = None;
        if a.state == "used_up" {
            a.state = "ready".into();
        }
    }
    Some(a)
}

/// Keeps the server's answer: `{"available": false}` or the allowance.
fn keep(db: &Db, account: Option<i64>, v: &Value) -> Result<()> {
    let allowance = if v["available"] == true { serde_json::from_value(v.clone()).ok() } else { None };
    let text = match allowance {
        Some(allowance) => serde_json::to_string(&Known { account, allowance })?,
        None => String::new(),
    };
    db.set_setting(SETTING, &text)
}

/// Asks the server whether this account can use Eksigo AI, and how much is used. Offline, what was known stays.
pub async fn refresh(db: &Db) -> Result<()> {
    let token = account::token();
    let account = if token.is_some() { account::stored(db).map(|a| a.id) } else { None };
    let mut r = crate::podcasts::HTTP.get(format!("{}/v1/ai", *API)).timeout(Duration::from_secs(15));
    if let Some(t) = &token {
        r = r.bearer_auth(t);
    }
    let Ok(r) = r.send().await else { return Ok(()) };
    let answer = match r.status().as_u16() {
        200 => r.json().await?,
        // Signed out elsewhere: the account check at start-up signs this computer out.
        401 => Value::Null,
        _ => return Ok(()),
    };
    if account::token() != token {
        return Ok(()); // about an account that isn't signed in any more
    }
    keep(db, account, &answer)
}

/// A page of Stripe's, to open in the browser: paying ("month" or "year"), or managing the plan. `None`: there is a plan
/// already, bought somewhere else meanwhile.
pub async fn payment_page(db: &Db, interval: Option<&str>) -> Result<Option<String>> {
    let token = account::token().context("Sign in to use Eksigo AI.")?;
    let request = match interval {
        Some(interval) => crate::podcasts::HTTP.post(format!("{}/v1/billing/checkout", *API)).json(&json!({ "interval": interval })),
        None => crate::podcasts::HTTP.post(format!("{}/v1/billing/portal", *API)),
    };
    let r = request
        .bearer_auth(&token)
        .timeout(Duration::from_secs(40))
        .send()
        .await
        .map_err(|_| anyhow!("Couldn't reach the Eksigo server. Check the connection and try again."))?;
    let status = r.status();
    let body: Value = r.json().await.unwrap_or(Value::Null);
    if account::token().as_deref() != Some(token.as_str()) {
        bail!("The payment page couldn't be opened. Try again in a moment."); // it would be the other account's
    }
    if status.is_success() {
        return page_url(&body).map(Some);
    }
    match body["error"]["code"].as_str().unwrap_or("") {
        "already_subscribed" => {
            refresh(db).await?;
            Ok(None)
        }
        "payment_pending" => bail!("Your payment is still on its way. Eksigo AI switches on by itself when it arrives."),
        "sign_in_required" => bail!("Sign in again to use Eksigo AI."),
        _ => bail!("The payment page couldn't be opened. Try again in a moment."),
    }
}

/// Only a web address is handed to the computer to open.
fn page_url(body: &Value) -> Result<String> {
    let url = body["url"].as_str().unwrap_or("");
    if url::Url::parse(url).is_ok_and(|u| u.scheme() == "https") {
        Ok(url.to_string())
    } else {
        bail!("The payment page couldn't be opened. Try again in a moment.")
    }
}

/// The server's error code as the learner should see it.
fn problem(code: &str) -> AiError {
    match code {
        "month_used_up" => AiError::MonthUsedUp,
        "trial_used_up" => AiError::TrialUsedUp,
        "ai_paused" => AiError::Paused,
        "sign_in_required" => AiError::SignIn,
        "ai_off" => AiError::NotSetUp,
        "busy" => AiError::Failed("Too many requests at once. Wait a moment and try again.".into()),
        "too_long" => AiError::Failed("That's too much text for one request.".into()),
        _ => AiError::Failed("The AI couldn't answer. Try again in a moment.".into()),
    }
}

/// At most `MOST_TURNS`: the first turn says what it's about, so the oldest ones after it are left out.
fn recent(turns: &[Turn], most_text: usize) -> Vec<&Turn> {
    let mut extra = turns.len().saturating_sub(MOST_TURNS).div_ceil(2) * 2;
    let long = |t: &Turn| t.text.chars().count();
    let mut text: usize = turns.iter().take(1).chain(turns.iter().skip(1 + extra)).map(long).sum();
    while text > most_text && 1 + extra + 2 < turns.len() {
        text -= turns[1 + extra..3 + extra].iter().map(long).sum::<usize>();
        extra += 2;
    }
    turns.iter().take(1).chain(turns.iter().skip(1 + extra)).collect()
}

/// Reads the server's event stream: the text as it comes, then how it ended.
#[derive(Default)]
struct Answer {
    text: String,
    end: Option<Result<(), AiError>>,
    /// The allowance after this request.
    ai: Option<Value>,
}

impl Answer {
    /// One line; gives the piece of text in it, if any.
    fn line(&mut self, line: &str) -> Option<String> {
        let v: Value = serde_json::from_str(line.trim_end().strip_prefix("data:")?.trim()).ok()?;
        if v["ai"].is_object() {
            self.ai = Some(v["ai"].clone());
        }
        if v["done"] == true {
            self.end = Some(Ok(()));
        } else if let Some(code) = v["error"]["code"].as_str() {
            // The AI had started, so this counts in the allowance, even when it was only thinking until then.
            self.end = Some(Err(match problem(code) {
                AiError::Failed(_) => AiError::Failed(AiError::BROKE.into()),
                e => e,
            }));
        }
        let piece = v["text"].as_str()?;
        self.text.push_str(piece);
        Some(piece.to_string())
    }
}

pub(crate) async fn ask(db: &Db, a: &Ask<'_>, on_text: OnText<'_>) -> Result<String, AiError> {
    let (Some(token), Some(account)) = (account::token(), account::stored(db).map(|a| a.id)) else {
        return Err(AiError::SignIn);
    };
    ask_as(db, &token, account, a, on_text).await
}

async fn ask_as(db: &Db, token: &str, account: i64, a: &Ask<'_>, on_text: OnText<'_>) -> Result<String, AiError> {
    let turns: Vec<Value> = recent(&a.turns, most_text(a.feature)).iter().map(|t| json!({ "role": t.role, "text": t.text })).collect();
    let mut body = json!({ "lang": a.lang, "turns": turns });
    if let Some((part, parts)) = a.part {
        body["part"] = json!(part);
        body["parts"] = json!(parts);
    }
    let r = crate::podcasts::HTTP
        .post(format!("{}/v1/ai/{}", *API, a.feature))
        .bearer_auth(token)
        .json(&body)
        .timeout(LONGEST)
        .send()
        .await
        .map_err(|_| AiError::Failed("Couldn't reach the AI. Check the connection and try again.".into()))?;
    if !r.status().is_success() {
        let body: Value = r.json().await.unwrap_or(Value::Null);
        let e = problem(body["error"]["code"].as_str().unwrap_or(""));
        if e == AiError::SignIn {
            // Signed out elsewhere: this computer signs out too.
            let _ = account::refresh(db).await;
        }
        if e.stops() {
            let _ = refresh(db).await;
        }
        return Err(e);
    }
    let mut answer = Answer::default();
    let mut stream = r.bytes_stream();
    // Whole lines only: a chunk can end in the middle of a character (Chinese, Japanese …).
    let mut raw: Vec<u8> = Vec::new();
    while answer.end.is_none() {
        let Some(Ok(chunk)) = stream.next().await else { break };
        raw.extend_from_slice(&chunk);
        while let Some(end) = raw.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = raw.drain(..=end).collect();
            if let Some(piece) = answer.line(&String::from_utf8_lossy(&line)) {
                on_text(&piece);
            }
        }
    }
    if let Some(ai) = answer.ai.as_ref().filter(|_| account::token().as_deref() == Some(token)) {
        keep(db, Some(account), ai)?;
    }
    match answer.end {
        Some(Ok(())) => Ok(answer.text),
        Some(Err(e)) => Err(e),
        None => Err(AiError::Failed(AiError::BROKE.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::user;

    fn at(t: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(t).unwrap().to_utc()
    }

    #[test]
    fn only_a_web_address_is_opened() {
        assert_eq!(page_url(&json!({ "url": "https://checkout.stripe.com/c/pay/cs_1" })).unwrap(), "https://checkout.stripe.com/c/pay/cs_1");
        for bad in ["file:///Applications", "http://checkout.stripe.com", "", "javascript:1"] {
            assert!(page_url(&json!({ "url": bad })).is_err(), "{bad}");
        }
        assert!(page_url(&Value::Null).is_err());
    }

    #[test]
    fn the_allowance_belongs_to_one_account_and_starts_again() {
        let db = Db::open_in_memory().unwrap();
        let used_up = json!({ "available": true, "source": "plan", "state": "used_up", "usedPercent": 100, "resetsAt": "2027-01-15T10:00:00Z" });
        keep(&db, Some(2), &used_up).unwrap();
        let a = known(&db, Some(2), at("2027-01-15T09:59:59Z")).unwrap();
        assert_eq!((a.state.as_str(), a.used_percent, a.resets_at.is_some()), ("used_up", 100, true));
        let a = known(&db, Some(2), at("2027-01-15T10:00:00Z")).unwrap();
        assert_eq!((a.state.as_str(), a.used_percent, a.resets_at), ("ready", 0, None));
        assert_eq!(known(&db, Some(3), at("2027-01-01T00:00:00Z")), None);
        assert_eq!(known(&db, None, at("2027-01-01T00:00:00Z")), None);

        let bought = json!({ "available": true, "source": "plan", "state": "ready", "usedPercent": 0, "resetsAt": null,
            "plan": { "interval": "year", "until": "2027-12-15T10:00:00Z", "renews": true, "paid": true }, "prices": { "currency": "usd", "month": 400, "year": 3000 } });
        keep(&db, Some(2), &bought).unwrap();
        let a = known(&db, Some(2), at("2027-01-01T00:00:00Z")).unwrap();
        assert_eq!((a.plan.unwrap().interval.as_str(), a.prices.unwrap().year), ("year", 3000));

        keep(&db, Some(2), &json!({ "available": false })).unwrap();
        assert_eq!(known(&db, Some(2), at("2027-01-01T00:00:00Z")), None);
        // Signed out, it can be offered; that says nothing about an account.
        keep(&db, None, &json!({ "available": true, "source": "trial", "state": "sign_in", "usedPercent": 0, "resetsAt": null })).unwrap();
        assert_eq!(known(&db, None, at("2027-01-01T00:00:00Z")).unwrap().state, "sign_in");
        assert_eq!(known(&db, Some(2), at("2027-01-01T00:00:00Z")), None);
    }

    #[test]
    fn the_answer_is_read_line_by_line() {
        let mut a = Answer::default();
        assert_eq!(a.line(": thinking\n"), None);
        assert_eq!(a.line("data: {\"text\": \"坚持\"}\n").as_deref(), Some("坚持"));
        assert_eq!(a.line("data: {\"text\": \"做完\"}\r\n").as_deref(), Some("做完"));
        assert!(a.end.is_none());
        a.line("data: {\"done\": true, \"ai\": {\"available\": true, \"usedPercent\": 12}}\n");
        assert_eq!((a.text.as_str(), a.end), ("坚持做完", Some(Ok(()))));
        assert_eq!(a.ai.unwrap()["usedPercent"], 12);

        let mut b = Answer::default();
        b.line("data: {\"error\": {\"code\": \"ai_paused\", \"message\": \"…\"}}\n");
        assert_eq!(b.end, Some(Err(AiError::Paused)));

        // It had only been thinking: that is paid for too.
        let mut c = Answer::default();
        c.line("data: {\"error\": {\"code\": \"ai_failed\", \"message\": \"…\"}}\n");
        assert!(c.end.unwrap().unwrap_err().partly());
    }

    #[test]
    fn a_long_conversation_keeps_its_start_and_its_end() {
        let turns: Vec<Turn> = (0..31).map(|i| Turn { role: if i % 2 == 0 { "user" } else { "assistant" }, text: i.to_string() }).collect();
        let r = recent(&turns, 12_000);
        assert!(r.len() <= MOST_TURNS);
        assert_eq!((r[0].text.as_str(), r[1].text.as_str(), r.last().unwrap().text.as_str()), ("0", "9", "30"));
        assert!(r.windows(2).all(|w| w[0].role != w[1].role), "they still take turns");
        assert_eq!(recent(&turns[..5], 12_000).len(), 5);
        // Too much text: the oldest questions go, never the first turn or the last.
        let long: Vec<Turn> = (0..7).map(|i| Turn { role: if i % 2 == 0 { "user" } else { "assistant" }, text: "é".repeat(10) }).collect();
        assert_eq!(recent(&long, 70).len(), 7);
        assert_eq!(recent(&long, 69).len(), 5);
        assert_eq!(recent(&long, 5).len(), 3);
        assert_eq!(recent(&[user("only")], 12_000).len(), 1);
    }

    /// Every feature against a server with the real AI (normally a local one, with made-up text). Skipped in normal
    /// runs; the account must be a tester.
    ///   EKSIGO_API=http://localhost:8000 E2E_TOKEN=… cargo test e2e_eksigo_ai -- --ignored --nocapture
    #[test]
    #[ignore]
    fn e2e_eksigo_ai() {
        let token = std::env::var("E2E_TOKEN").expect("E2E_TOKEN not set");
        let db = Db::open_in_memory().unwrap();
        let marked = |title: &str, n: i64| {
            json!({ "title": title, "summary": "Went well.", "focus": "Past tense.", "sinceLast": "",
                    "grammar": [{ "said": "yesterday I ⟦go⟧ to the office", "fix": "yesterday I ⟦went⟧ to the office", "why": "past", "phrase": "went to the office" }],
                    "natural": [], "habits": [{ "word": "very", "opener": false, "count": n, "alternatives": ["really"], "note": "" }], "better": [] })
        };
        let lines = "[0:03] Yesterday I go to the office and I was very tired.\n[0:20] My boss say me the project is very important.\n[0:41] We was talking two hour about it.";
        let asks = [
            Ask::new("explain", "zh", "Sentence: I got held up at work.\nSelected: held up"),
            Ask::new("look-up", "zh", "Typed: held up"),
            Ask::new("look-up", "zh", "Typed: You can't keep putting it off, man."),
            Ask::new("sentence", "ja", "Episode: Work\nSentence 1: I got held up at work.\n\nExplain the grammar"),
            Ask::new("why", "ko", "Episode: Work\nSentence 1: I ⟦got held up⟧ at work.\nWhat they typed: I ⟦go hell dub⟧ at work."),
            Ask::new("review", "es", "Episode: Work\nWords right: 80%\nSentences with mistakes: 1\n\n1. Original: I ⟦got held up⟧ at work.\n   Typed: I ⟦go hell dub⟧ at work."),
            Ask::new("speak-parts", "en", "Episode: Work\n1 [0:00] Today we talk about being late.\n2 [0:10] I got held up at work."),
            Ask::new("speak-expressions", "fr", "Part: Being late\n\n1 Today we talk about being late.\n2 I got held up at work."),
            Ask::new("speak-feedback", "zh", "Episode: Work\nPart: Being late\n\nThe part's transcript:\n1 I got held up at work.\n\nThis retelling (try 1), word for word:\nUm he was late because he have many work in the office yesterday"),
            Ask { part: Some((1, 2)), ..Ask::new("real-talk", "zh", lines) },
            Ask::new("real-talk-merge", "zh", format!("The parts:\n{}", json!([marked("工作", 4), marked("周末", 5)]))),
        ];
        let rt = tokio::runtime::Runtime::new().unwrap();
        for a in &asks {
            let pieces = std::sync::atomic::AtomicUsize::new(0);
            let from = std::time::Instant::now();
            let count = |_: &str| {
                pieces.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            };
            let answer = rt.block_on(ask_as(&db, &token, 1, a, &count)).unwrap_or_else(|e| panic!("{}: {e}", a.feature));
            println!("{} in {:.1} s, {} pieces: {answer}\n", a.feature, from.elapsed().as_secs_f32(), pieces.into_inner());
            if !matches!(a.feature, "explain" | "look-up" | "sentence") {
                crate::ai::json_in::<Value>(&answer).unwrap();
            }
        }
        println!("{:?}", known(&db, Some(1), Utc::now()));
        assert_eq!(rt.block_on(ask_as(&db, "not a session", 1, &asks[0], &|_| {})), Err(AiError::SignIn));
    }
}
