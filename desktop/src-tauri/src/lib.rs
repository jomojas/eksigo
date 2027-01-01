mod account;
mod ai;
pub mod activity;
pub mod audio;
pub mod compare;
pub mod db;
pub mod dictation;
mod dictionary;
mod eksigo_ai;
mod words;
pub mod library;
mod listening;
mod lookups;
pub mod models;
pub mod player;
pub mod podcasts;
mod practice;
mod prompts;
mod mishear;
mod progress;
mod realtalk;
mod realtalk_feedback;
mod recorder;
pub mod sentences;
mod speak;
mod storage;
mod subtitles;
mod sync;
pub mod transcribe;
mod translate;
mod tray;
mod video_files;
mod voice;
mod voice_question;
pub mod whisper;

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Listener, Manager, State};

use db::Db;
use library::{Downloads, Episode, Item, Show};
use player::Player;
use podcasts::Listing;
use transcribe::Transcriber;

/// An entry in the macOS Keychain or the Windows Credential Manager. Tests get a pretend one: the real one may hold
/// the developer's own sign-ins, and macOS would stop a new test build to ask for permission to read them.
pub(crate) fn keychain_entry(service: &str, user: &str) -> keyring::Result<keyring::Entry> {
    #[cfg(test)]
    {
        static MOCK: std::sync::Once = std::sync::Once::new();
        MOCK.call_once(|| keyring::set_default_credential_builder(keyring::mock::default_credential_builder()));
    }
    keyring::Entry::new(service, user)
}

/// Errors cross to the interface as plain sentences.
type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    os: &'static str,
    data_dir: String,
    schema_version: i64,
    whisper_backend: &'static str,
}

#[tauri::command]
fn app_info(app: tauri::AppHandle, db: State<Db>) -> CmdResult<AppInfo> {
    let data_dir = app.path().app_data_dir().map_err(err)?;
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        os: std::env::consts::OS,
        data_dir: data_dir.display().to_string(),
        schema_version: db.schema_version().map_err(err)?,
        whisper_backend: whisper::backend(),
    })
}

#[tauri::command]
fn get_setting(db: State<Db>, key: String) -> CmdResult<Option<String>> {
    db.get_setting(&key).map_err(err)
}

#[tauri::command]
fn set_setting(db: State<Db>, key: String, value: String) -> CmdResult<()> {
    db.set_setting(&key, &value).map_err(err)
}

// ---------- the account (account.rs) ----------

/// The account as last seen on this computer: shown at once, before the server answers.
#[tauri::command]
fn account_get(db: State<Db>) -> Option<account::Account> {
    account::stored(&db)
}

/// The account as the server has it now; `None` when the session ended elsewhere.
#[tauri::command]
async fn account_refresh(app: AppHandle, db: State<'_, Db>) -> CmdResult<Option<account::Account>> {
    let before = account::stored(&db);
    let now = account::refresh(&db).await.map_err(err)?;
    if now != before {
        let _ = app.emit("account", &now);
    }
    Ok(now)
}

/// Opens the browser and waits for it to come back. `None`: cancelled, in the app or in the browser.
#[tauri::command]
async fn account_sign_in(app: AppHandle, db: State<'_, Db>, sign_in: State<'_, account::SignIn>, provider: String) -> CmdResult<Option<account::Account>> {
    use tauri_plugin_opener::OpenerExt;
    let open = |url: &str| app.opener().open_url(url, None::<&str>).map_err(|e| anyhow::anyhow!("Couldn't open the browser: {e}"));
    match account::sign_in(&db, &sign_in, &provider, open).await {
        Ok(a) => {
            let _ = app.emit("account", Some(&a));
            app.state::<sync::Syncer>().soon();
            Ok(Some(a))
        }
        Err(account::NotSignedIn::Cancelled) => Ok(None),
        Err(account::NotSignedIn::Failed(e)) => Err(e),
    }
}

#[tauri::command]
fn account_cancel(sign_in: State<account::SignIn>) {
    sign_in.cancel();
}

/// Opens the waiting sign-in's page again, for a closed tab.
#[tauri::command]
fn account_open_again(app: AppHandle, sign_in: State<account::SignIn>) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    match sign_in.url() {
        Some(url) => app.opener().open_url(url, None::<&str>).map_err(err),
        None => Ok(()),
    }
}

#[tauri::command]
async fn account_sign_out(app: AppHandle, db: State<'_, Db>) -> CmdResult<()> {
    account::sign_out(&db).await.map_err(err)?;
    let _ = app.emit("account", None::<account::Account>);
    let _ = app.emit("sync", app.state::<sync::Syncer>().status(&db));
    Ok(())
}

#[tauri::command]
async fn account_delete(app: AppHandle, db: State<'_, Db>) -> CmdResult<()> {
    account::delete(&db).await.map_err(err)?;
    let _ = app.emit("account", None::<account::Account>);
    let _ = app.emit("sync", app.state::<sync::Syncer>().status(&db));
    Ok(())
}

// ---------- sync (sync.rs) ----------

#[tauri::command]
fn sync_status(db: State<Db>, syncer: State<sync::Syncer>) -> sync::Status {
    syncer.status(&db)
}

/// Sync now (Settings › Account and sync). Returns the status it ended in.
#[tauri::command]
async fn sync_now(app: AppHandle, db: State<'_, Db>, syncer: State<'_, sync::Syncer>) -> CmdResult<sync::Status> {
    let a = app.clone();
    if syncer.now(&db, &move |s| drop(a.emit("sync", s))).await.is_some_and(|n| n > 0) {
        received(&app);
    }
    Ok(syncer.status(&db))
}

/// Other devices' changes arrived: the pages showing words, practice and listening read again.
fn received(app: &AppHandle) {
    for e in ["words", "activity", "heard"] {
        let _ = app.emit(e, ());
    }
}

/// Today's "Heard on your iPhone": the last three days.
#[tauri::command]
fn sync_heard(db: State<Db>) -> CmdResult<Vec<sync::Heard>> {
    sync::heard(&db.conn(), (now() - 3 * 86_400) * 1000).map_err(err)
}

/// The Library's episode for something heard on the phone, reading its show's feed if it isn't here yet.
#[tauri::command]
async fn sync_episode(db: State<'_, Db>, audio_url: String, feed_url: Option<String>, guid: Option<String>) -> CmdResult<i64> {
    if let Some(id) = sync::episode_for(&db.conn(), &audio_url, guid.as_deref()).map_err(err)? {
        return Ok(id);
    }
    let feed_url = feed_url.ok_or_else(|| err(sync::not_found()))?;
    let feed = podcasts::fetch_feed(&feed_url).await.map_err(err)?;
    let listing = Listing {
        apple_id: None,
        title: feed.title.clone(),
        author: feed.author.clone(),
        feed_url: Some(feed_url),
        artwork_url: feed.artwork_url.clone(),
        note: None,
    };
    {
        let mut conn = db.conn();
        let id = library::save_listing(&conn, &listing).map_err(err)?;
        library::save_feed(&mut conn, id, &feed).map_err(err)?;
    }
    sync::episode_for(&db.conn(), &audio_url, guid.as_deref()).map_err(err)?.ok_or_else(|| err(sync::not_found()))
}

// ---------- AI (ai.rs) ----------

#[tauri::command]
fn ai_status(db: State<Db>) -> ai::Status {
    ai::status(&db)
}

fn ai_changed(app: &AppHandle, db: &Db) {
    let _ = app.emit("ai", ai::status(db));
}

/// Opens OpenAI's page in the browser and waits for it to come back. `None`: cancelled.
#[tauri::command]
async fn ai_connect(app: AppHandle, db: State<'_, Db>, connect: State<'_, ai::Connect>) -> CmdResult<Option<ai::Status>> {
    use tauri_plugin_opener::OpenerExt;
    let open = |url: &str| app.opener().open_url(url, None::<&str>).map_err(|e| anyhow::anyhow!("Couldn't open the browser: {e}"));
    match ai::connect(&db, &connect, open).await {
        Ok(s) => {
            ai_changed(&app, &db);
            let a = app.clone();
            tauri::async_runtime::spawn(async move { listening::send_waiting(&a, false).await });
            Ok(Some(s))
        }
        Err(account::NotSignedIn::Cancelled) => Ok(None),
        Err(account::NotSignedIn::Failed(e)) => Err(e),
    }
}

#[tauri::command]
fn ai_cancel(connect: State<ai::Connect>) {
    connect.0.cancel();
}

#[tauri::command]
fn ai_open_again(app: AppHandle, connect: State<ai::Connect>) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    match connect.0.url() {
        Some(url) => app.opener().open_url(url, None::<&str>).map_err(err),
        None => Ok(()),
    }
}

#[tauri::command]
async fn ai_disconnect(app: AppHandle, db: State<'_, Db>) -> CmdResult<ai::Status> {
    ai::disconnect(&db).await.map_err(err)?;
    ai_changed(&app, &db);
    Ok(ai::status(&db))
}

/// After a request: a limit reached, a sign-in ended, or a little more of Eksigo AI used changes what is shown.
fn ai_result<T>(app: &AppHandle, db: &Db, r: Result<T, ai::AiError>) -> Result<T, ai::AiError> {
    if matches!(r, Err(ai::AiError::SignIn)) {
        let _ = app.emit("account", account::stored(db));
        let _ = app.emit("sync", app.state::<sync::Syncer>().status(db));
    }
    ai_changed(app, db);
    r
}

/// While ChatGPT's limit is used up, asks now and then whether it's over; then that is shown and what waited is sent.
async fn check_chatgpt_limit(app: &AppHandle, back: bool) {
    let db = app.state::<Db>();
    let Some(works) = ai::check_limit(&db, back).await else { return };
    ai_changed(app, &db);
    if works {
        listening::send_waiting(app, false).await;
    }
}

/// Asks the server about Eksigo AI: whether this account can use it, and how much is used. `back`: the learner came
/// back to Eksigo, so ChatGPT is asked too, in the background, when its limit was used up (not while waiting for a
/// payment, which asks every few seconds).
#[tauri::command]
async fn ai_refresh(app: AppHandle, db: State<'_, Db>, back: Option<bool>) -> CmdResult<ai::Status> {
    if back.unwrap_or(true) {
        let a = app.clone();
        tauri::async_runtime::spawn(async move { check_chatgpt_limit(&a, true).await });
    }
    eksigo_ai::refresh(&db).await.map_err(err)?;
    ai_changed(&app, &db);
    Ok(ai::status(&db))
}

/// Opens the payment page for the monthly or yearly plan in the browser.
#[tauri::command]
async fn ai_buy(app: AppHandle, db: State<'_, Db>, interval: String) -> CmdResult<()> {
    open_payment_page(&app, &db, Some(&interval)).await
}

/// Opens the page where the learner cancels, changes the card or switches plans.
#[tauri::command]
async fn ai_manage_plan(app: AppHandle, db: State<'_, Db>) -> CmdResult<()> {
    open_payment_page(&app, &db, None).await
}

async fn open_payment_page(app: &AppHandle, db: &Db, interval: Option<&str>) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    match eksigo_ai::payment_page(db, interval).await.map_err(err)? {
        Some(url) => app.opener().open_url(url, None::<&str>).map_err(|e| format!("Couldn't open the browser: {e}")),
        None => {
            ai_changed(app, db);
            Ok(())
        }
    }
}

/// The learner picked an AI (for Eksigo AI: and continued after being told who gets the text).
#[tauri::command]
fn ai_choose(app: AppHandle, db: State<Db>, provider: ai::Provider) -> CmdResult<ai::Status> {
    let s = ai::choose(&db, provider).map_err(err)?;
    ai_changed(&app, &db);
    let a = app.clone();
    tauri::async_runtime::spawn(async move { listening::send_waiting(&a, false).await });
    Ok(s)
}

/// The models the ChatGPT plan offers, for choosing one in Settings › AI.
#[tauri::command]
async fn ai_models(app: AppHandle, db: State<'_, Db>) -> Result<Vec<ai::ModelInfo>, ai::AiError> {
    let r = ai::models(&db).await;
    ai_result(&app, &db, r)
}

/// None: Eksigo picks a small model.
#[tauri::command]
fn ai_set_model(app: AppHandle, db: State<Db>, model: Option<String>) -> CmdResult<ai::Status> {
    let s = ai::set_model(&db, model).map_err(err)?;
    ai_changed(&app, &db);
    Ok(s)
}

/// What words mean in their `sentence` (empty: typed on Look up), or a question about them; the answer arrives in pieces
/// on `on_text`, and is kept.
#[tauri::command]
async fn ai_explain(
    app: AppHandle,
    db: State<'_, Db>,
    lang: String,
    text: String,
    sentence: String,
    look_up: bool,
    question: Option<String>,
    on_text: tauri::ipc::Channel<String>,
) -> Result<String, ai::AiError> {
    let send = move |t: &str| {
        let _ = on_text.send(t.to_string());
    };
    let words = lookups::Words { lang: &lang, text: &text, sentence: &sentence, look_up };
    let r = ai::explain(&db, &words, question.as_deref(), &send).await;
    ai_result(&app, &db, r)
}

/// The conversation so far about words in a sentence, or typed on Look up.
#[tauri::command]
fn words_talk(db: State<Db>, lang: String, text: String, sentence: String) -> CmdResult<Vec<lookups::Exchange>> {
    lookups::talk(&db.conn(), &lookups::Words { lang: &lang, text: &text, sentence: &sentence, look_up: false }).map_err(err)
}

/// Every conversation about a word in My words.
#[tauri::command]
fn word_talks(db: State<Db>, text: String) -> CmdResult<Vec<lookups::Talk>> {
    lookups::about(&db.conn(), &text).map_err(err)
}

/// What was typed on Look up, the newest first.
#[tauri::command]
fn lookups_list(db: State<Db>) -> CmdResult<Vec<String>> {
    lookups::list(&db.conn()).map_err(err)
}

#[tauri::command]
fn lookups_remember(db: State<Db>, text: String) -> CmdResult<()> {
    lookups::remember(&db.conn(), &text).map_err(err)
}

/// Not on the main thread: it reads every conversation as the learner types.
#[tauri::command(async)]
fn lookups_search(db: State<Db>, lang: String, query: String) -> CmdResult<Vec<lookups::Found>> {
    lookups::search(&db.conn(), &lang, &query).map_err(err)
}

#[tauri::command]
fn lookups_clear(db: State<Db>) -> CmdResult<()> {
    lookups::clear(&db.conn()).map_err(err)
}

/// The conversation about one sentence (`attempt_id` None: on Listen).
#[tauri::command]
fn ai_thread(db: State<Db>, item_id: i64, attempt_id: Option<i64>, idx: i64) -> CmdResult<Vec<ai::Message>> {
    ai::thread(&db.conn(), item_id, attempt_id, idx).map_err(err)
}

/// The sentences that have a conversation.
#[tauri::command]
fn ai_asked(db: State<Db>, item_id: i64, attempt_id: Option<i64>) -> CmdResult<Vec<i64>> {
    ai::asked(&db.conn(), item_id, attempt_id).map_err(err)
}

/// Asks about one sentence and keeps it; the answer arrives in pieces on `on_text` (not for `why`).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn ai_ask(
    app: AppHandle,
    db: State<'_, Db>,
    lang: String,
    item_id: i64,
    attempt_id: Option<i64>,
    idx: i64,
    question: String,
    why: bool,
    on_text: tauri::ipc::Channel<String>,
) -> Result<ai::Message, ai::AiError> {
    let send = move |t: &str| {
        let _ = on_text.send(t.to_string());
    };
    let r = ai::ask_sentence(&db, &lang, item_id, attempt_id, idx, &question, why, &send).await;
    ai_result(&app, &db, r)
}

#[tauri::command]
async fn ai_review(app: AppHandle, db: State<'_, Db>, lang: String, attempt_id: i64) -> Result<Option<ai::Review>, ai::AiError> {
    let r = ai::review(&db, &lang, attempt_id).await;
    ai_result(&app, &db, r)
}

// ---------- a question spoken to the AI (voice_question.rs) ----------

/// The number for a new question (voice_question.rs says what it is for), or None when the model that writes spoken
/// questions down isn't on this computer yet.
#[tauri::command]
fn voice_ready(app: AppHandle) -> CmdResult<Option<u64>> {
    let dir = transcribe::model_dir(&app).map_err(err)?;
    if !voice_question::ready(&dir) {
        return Ok(None);
    }
    better_voice_model(&app, dir);
    Ok(Some(app.state::<voice_question::VoiceQuestion>().number()))
}

/// Fetches the more accurate model in the background, for those who use the microphone: the one that is here writes
/// until then. If it doesn't come this time, the next question asks for it again.
fn better_voice_model(app: &AppHandle, dir: PathBuf) {
    static COMING: AtomicBool = AtomicBool::new(false);
    let Some(m) = voice_question::better().filter(|m| models::installed(&dir, m).is_none()) else { return };
    if COMING.swap(true, Ordering::Relaxed) {
        return;
    }
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = models::download(&dir, m, &AtomicBool::new(false), &|p| drop(a.emit("model-download", p))).await;
        COMING.store(false, Ordering::Relaxed);
        if let Err(e) = result {
            let _ = a.emit("model-download", models::ModelProgress { id: m.id, received: 0, total: m.bytes, state: "failed", error: Some(format!("{e:#}")) });
        }
    });
}

/// Stops the download below: each question field that waits for it has its own number.
#[derive(Default)]
struct VoiceModelCancel(std::sync::Mutex<std::collections::HashMap<u32, std::sync::Arc<AtomicBool>>>);

/// Downloads that model, once; progress arrives as `model-download` events.
#[tauri::command]
async fn voice_prepare(app: AppHandle, id: u32) -> CmdResult<()> {
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    app.state::<VoiceModelCancel>().0.lock().unwrap().insert(id, cancel.clone());
    let dir = transcribe::model_dir(&app).map_err(err)?;
    let m = models::QUESTIONS;
    let a = app.clone();
    let result = models::download(&dir, m, &cancel, &move |p| drop(a.emit("model-download", p))).await;
    app.state::<VoiceModelCancel>().0.lock().unwrap().remove(&id);
    if let Err(e) = &result {
        let state = if cancel.load(Ordering::Relaxed) { "cancelled" } else { "failed" };
        let _ = app.emit("model-download", models::ModelProgress { id: m.id, received: 0, total: m.bytes, state, error: Some(format!("{e:#}")) });
    }
    result.map(|_| ()).map_err(err)
}

#[tauri::command]
fn voice_prepare_cancel(cancel: State<VoiceModelCancel>, id: u32) {
    if let Some(c) = cancel.0.lock().unwrap().get(&id) {
        c.store(true, Ordering::Relaxed);
    }
}

/// Turns the microphone on for question `id`; how it goes arrives as `voice-question` events.
#[tauri::command]
async fn voice_start(app: AppHandle, id: u64) -> CmdResult<()> {
    let dir = transcribe::model_dir(&app).map_err(err)?;
    if !voice_question::ready(&dir) {
        return Err(err("The speech model isn't on this computer yet."));
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Nothing plays into the microphone.
        app.state::<Player>().stop();
        let a = app.clone();
        app.state::<voice_question::VoiceQuestion>().start(id, dir, move |s| drop(a.emit("voice-question", s))).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Turns the microphone off and returns what was said, written down on this computer; empty when nothing was. `about`:
/// what the question is about; none for words to look up.
#[tauri::command]
async fn voice_stop(app: AppHandle, id: u64, lang: String, about: Option<String>) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let said = about.as_deref().map_or(voice_question::Said::Words, |about| voice_question::Said::Question { lang: &lang, about });
        app.state::<voice_question::VoiceQuestion>().stop(id, said).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
fn voice_cancel(app: AppHandle, id: u64) {
    app.state::<voice_question::VoiceQuestion>().cancel(id);
}

// ---------- Speak (speak.rs, recorder.rs) ----------

fn data_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    app.path().app_data_dir().map_err(err)
}

/// The parts of an episode, once split, with today's time speaking.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpeakParts {
    #[serde(flatten)]
    parts: speak::Parts,
    spoken_today: i64,
}

fn speak_page(conn: &rusqlite::Connection, parts: speak::Parts) -> CmdResult<SpeakParts> {
    let spoken_today = activity::seconds_on(conn, &activity::today(), "speaking").map_err(err)?;
    Ok(SpeakParts { parts, spoken_today })
}

#[tauri::command]
fn speak_parts(db: State<Db>, item_id: i64) -> CmdResult<SpeakParts> {
    let conn = db.conn();
    let parts = speak::parts(&conn, item_id).map_err(err)?;
    speak_page(&conn, parts)
}

/// Splits the episode into parts by topic (once; the kept parts after that).
#[tauri::command]
async fn speak_split(app: AppHandle, db: State<'_, Db>, item_id: i64) -> Result<SpeakParts, ai::AiError> {
    let r = speak::split(&db, item_id).await;
    let parts = ai_result(&app, &db, r)?;
    speak_page(&db.conn(), parts).map_err(ai::AiError::Failed)
}

/// A part's suggested expressions in `lang`: kept ones, or asked for now.
#[tauri::command]
async fn speak_expressions(app: AppHandle, db: State<'_, Db>, lang: String, item_id: i64, part: i64) -> Result<Vec<speak::Expression>, ai::AiError> {
    let r = speak::expressions(&db, &lang, item_id, part).await;
    ai_result(&app, &db, r)
}

/// What the recording under way is of: closing the window or quitting finishes it without the page.
#[derive(Default)]
struct Speaking(std::sync::Mutex<Option<(i64, i64, Option<Vec<speak::Expression>>)>>);

/// Starts recording a part; how it goes arrives as `recording` events.
#[tauri::command]
fn speak_record_start(
    app: AppHandle,
    recorder: State<recorder::Recorder>,
    speaking: State<Speaking>,
    item_id: i64,
    part: i64,
    expressions: Option<Vec<speak::Expression>>,
) -> CmdResult<()> {
    let file = speak::new_recording(&data_dir(&app)?, item_id, part);
    let a = app.clone();
    recorder.start(file, move |s| drop(a.emit("recording", s))).map_err(err)?;
    *speaking.0.lock().unwrap() = Some((item_id, part, expressions));
    Ok(())
}

#[tauri::command]
fn speak_record_pause(recorder: State<recorder::Recorder>, paused: bool) {
    recorder.pause(paused);
}

#[tauri::command]
fn speak_record_stop(app: AppHandle) -> CmdResult<speak::Try> {
    finish_speaking(&app).unwrap_or_else(|| Err(err("Nothing is being recorded.")))
}

/// Finishes the recording under way, if any, and keeps it as a try at the part, not yet submitted. Time recorded
/// counts as speaking. A file that can't be added (a full disk) is tried again on the next start
/// (`speak::tidy_recordings`).
fn finish_speaking(app: &AppHandle) -> Option<CmdResult<speak::Try>> {
    let (item_id, part, expressions) = app.try_state::<Speaking>()?.0.lock().unwrap().take()?;
    Some(keep_recording(app, item_id, part, expressions))
}

fn keep_recording(app: &AppHandle, item_id: i64, part: i64, expressions: Option<Vec<speak::Expression>>) -> CmdResult<speak::Try> {
    let db = app.state::<Db>();
    let r = app.state::<recorder::Recorder>().stop().map_err(err)?;
    if r.ms < 1_000 {
        let _ = std::fs::remove_file(&r.path);
        return Err(err("That recording was too short. Record again."));
    }
    let file = r.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let conn = db.conn();
    let id = speak::add_try(&conn, item_id, part, &file, r.ms, expressions.as_deref()).map_err(err)?;
    activity::add(&conn, &activity::today(), "speaking", (r.ms / 1000).min(4 * 3600)).map_err(err)?;
    let _ = app.emit("activity", ());
    speak::get_try(&conn, &data_dir(app)?, id).map_err(err)
}

/// A recording finished without the page asking (the window was closed).
#[derive(Clone, Serialize)]
struct Finished {
    kept: Option<speak::Try>,
    error: Option<String>,
}

impl From<CmdResult<speak::Try>> for Finished {
    fn from(r: CmdResult<speak::Try>) -> Self {
        match r {
            Ok(t) => Finished { kept: Some(t), error: None },
            Err(e) => Finished { kept: None, error: Some(e) },
        }
    }
}

/// Stops recording and throws it away.
#[tauri::command]
fn speak_record_cancel(recorder: State<recorder::Recorder>, speaking: State<Speaking>) {
    speaking.0.lock().unwrap().take();
    recorder.cancel();
}

/// The tries at a part, newest first.
#[tauri::command]
fn speak_tries(app: AppHandle, db: State<Db>, item_id: i64, part: i64) -> CmdResult<Vec<speak::Try>> {
    speak::tries(&db.conn(), &data_dir(&app)?, item_id, part).map_err(err)
}

#[tauri::command]
fn speak_try(app: AppHandle, db: State<Db>, id: i64) -> CmdResult<speak::Try> {
    speak::get_try(&db.conn(), &data_dir(&app)?, id).map_err(err)
}

/// Discards a recording that has no feedback.
#[tauri::command]
fn speak_discard(app: AppHandle, db: State<Db>, submitting: State<speak::Submitting>, id: i64) -> CmdResult<()> {
    let _claim = submitting.claim(id).map_err(err)?;
    speak::discard(&db.conn(), &data_dir(&app)?, id).map_err(err)
}

/// Submit, first step: writes the recording down word for word with Whisper, on this computer.
#[tauri::command]
async fn speak_write_down(app: AppHandle, submitting: State<'_, speak::Submitting>, id: i64) -> CmdResult<speak::Try> {
    let _claim = submitting.claim(id).map_err(err)?;
    let dir = data_dir(&app)?;
    let t = speak::get_try(&app.state::<Db>().conn(), &dir, id).map_err(err)?;
    if t.state != "recorded" {
        return Ok(t);
    }
    let wav = PathBuf::from(t.path.ok_or_else(|| err("The recording isn't on this computer any more."))?);
    let model_dir = transcribe::model_dir(&app).map_err(err)?;
    let m = models::find(models::DEFAULT).map_err(err)?;
    let a = app.clone();
    let model = models::download(&model_dir, m, &AtomicBool::new(false), &move |p| drop(a.emit("model-download", p))).await.map_err(err)?;
    let words = tauri::async_runtime::spawn_blocking(move || speak::write_down(&model, &wav)).await.map_err(err)?.map_err(err)?;
    let db = app.state::<Db>();
    let conn = db.conn();
    speak::save_written(&conn, id, &words).map_err(err)?;
    speak::get_try(&conn, &dir, id).map_err(err)
}

/// Submit, second step: the text goes to the AI for feedback, kept with the try.
#[tauri::command]
async fn speak_feedback(
    app: AppHandle,
    db: State<'_, Db>,
    submitting: State<'_, speak::Submitting>,
    lang: String,
    id: i64,
) -> Result<speak::Try, ai::AiError> {
    let dir = data_dir(&app).map_err(ai::AiError::Failed)?;
    let r = speak::feedback(&db, &submitting, &dir, &lang, id).await;
    ai_result(&app, &db, r)
}

/// The loudness of a recording over its length, `bars` values from 0 to 1.
#[tauri::command]
async fn speak_waveform(app: AppHandle, id: i64, bars: usize) -> CmdResult<Vec<f32>> {
    let t = speak::get_try(&app.state::<Db>().conn(), &data_dir(&app)?, id).map_err(err)?;
    let Some(path) = t.path else { return Ok(Vec::new()) };
    tauri::async_runtime::spawn_blocking(move || recorder::waveform(Path::new(&path), bars.clamp(1, 400))).await.map_err(err)?.map_err(err)
}

// ---------- Real Talk (listening.rs, realtalk.rs) ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RealTalkPage {
    /// Newest first.
    conversations: Vec<realtalk::Conversation>,
    listening: Option<listening::Now>,
    /// The first screen has been through: the microphone is allowed.
    set_up: bool,
    models_ready: bool,
    downloading: bool,
    download_error: Option<String>,
    /// Another app holds the shortcut.
    shortcut_taken: bool,
    week_conversations: i64,
    week_english_ms: i64,
    /// Audio that should be gone couldn't be deleted yet.
    audio_stuck: bool,
}

#[tauri::command]
fn realtalk_page(app: AppHandle, db: State<Db>, state: State<listening::Listening>) -> CmdResult<RealTalkPage> {
    let now_listening = listening::now(&app);
    let (downloading, download_error) = listening::download_state(&app);
    let conn = db.conn();
    let (week_conversations, week_english_ms) = realtalk::since(&conn, practice::today_start() - 6 * 86_400).map_err(err)?;
    let conversations = realtalk::list(&conn).map_err(err)?;
    let audio_stuck = realtalk::audio_stuck(&conn, &data_dir(&app)?).map_err(err)?;
    drop(conn);
    Ok(RealTalkPage {
        conversations,
        listening: now_listening,
        set_up: listening::set_up(&db),
        models_ready: listening::models_ready(&app),
        downloading,
        download_error,
        shortcut_taken: state.shortcut_failed.load(Ordering::Relaxed),
        week_conversations,
        week_english_ms,
        audio_stuck,
    })
}

/// Start listening (the button; the shortcut and the tray go to listening.rs themselves).
#[tauri::command]
async fn realtalk_start(app: AppHandle) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || listening::start(&app).map_err(err)).await.map_err(err)?
}

#[tauri::command]
async fn realtalk_stop(app: AppHandle) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || listening::stop(&app, listening::Why::Asked)).await.map_err(err)
}

#[tauri::command]
fn realtalk_pause(app: AppHandle, paused: bool) {
    listening::pause(&app, paused);
}

/// The first screen's button: asks for the microphone, then fetches the speech models.
#[tauri::command]
async fn realtalk_allow_microphone(app: AppHandle) -> CmdResult<()> {
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || listening::allow_microphone(&a)).await.map_err(err)?.map_err(err)?;
    listening::prepare(&app);
    Ok(())
}

/// Downloads the speech models Real Talk needs, unless they're here or coming.
#[tauri::command]
fn realtalk_prepare(app: AppHandle) {
    listening::prepare(&app);
}

#[tauri::command]
fn realtalk_conversation(app: AppHandle, db: State<Db>, id: i64) -> CmdResult<realtalk::Detail> {
    realtalk::detail(&db.conn(), &data_dir(&app)?, id).map_err(err)
}

#[tauri::command]
fn realtalk_retry(app: AppHandle) {
    listening::retry(&app);
}

/// Every sentence of a conversation from before all of them were reviewed, or those the AI left out.
#[tauri::command]
fn realtalk_review(app: AppHandle, db: State<Db>, id: i64) -> CmdResult<()> {
    if realtalk_feedback::review_rest(&db.conn(), &listening::learner_language(&db), id).map_err(err)? {
        let _ = app.emit("conversations", ());
        tauri::async_runtime::spawn(async move { listening::send_waiting(&app, false).await });
    }
    Ok(())
}

#[tauri::command]
fn realtalk_delete(app: AppHandle, db: State<Db>, id: i64) -> CmdResult<()> {
    if listening::now(&app).is_some_and(|n| n.conversation_id == id) {
        return Err(err("Stop listening first."));
    }
    realtalk::delete(&db.conn(), &data_dir(&app)?, id).map_err(err)?;
    let _ = app.emit("conversations", ());
    Ok(())
}

/// The tray's and notifications' texts in the app's language.
#[tauri::command]
fn realtalk_labels(app: AppHandle, labels: listening::Labels) {
    listening::set_labels(&app, &labels);
}

// ---------- speech models and transcripts ----------

#[tauri::command]
fn models_list(app: AppHandle) -> CmdResult<Vec<models::ModelInfo>> {
    Ok(models::list(&transcribe::model_dir(&app).map_err(err)?))
}

/// Set to stop a model download from Settings.
#[derive(Default)]
struct ModelCancel(AtomicBool);

/// Downloads the speech model from Settings; progress arrives as `model-download` events.
#[tauri::command]
async fn model_download(app: AppHandle, cancel: State<'_, ModelCancel>) -> CmdResult<()> {
    cancel.0.store(false, Ordering::Relaxed);
    let dir = transcribe::model_dir(&app).map_err(err)?;
    let m = models::find(models::DEFAULT).map_err(err)?;
    let a = app.clone();
    let result = models::download(&dir, m, &cancel.0, &move |p| {
        let _ = a.emit("model-download", p);
    })
    .await;
    if let Err(e) = &result {
        let state = if cancel.0.load(Ordering::Relaxed) { "cancelled" } else { "failed" };
        let _ = app.emit("model-download", models::ModelProgress { id: m.id, received: 0, total: m.bytes, state, error: Some(format!("{e:#}")) });
    }
    result.map(|_| ()).map_err(err)
}

#[tauri::command]
fn model_cancel(cancel: State<ModelCancel>) {
    cancel.0.store(true, Ordering::Relaxed);
}

#[tauri::command]
fn model_delete(app: AppHandle, id: String) -> CmdResult<()> {
    let m = models::find(&id).map_err(err)?;
    let path = models::path(&transcribe::model_dir(&app).map_err(err)?, m);
    if path.exists() {
        std::fs::remove_file(path).map_err(err)?;
    }
    Ok(())
}

// ---------- phrase translation ----------

/// One translation model download at a time, from the welcome, the app opening or a lookup.
#[derive(Default)]
struct TranslationDownload {
    busy: AtomicBool,
    cancel: AtomicBool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TranslationModel {
    id: &'static str,
    name: &'static str,
    bytes: u64,
    installed: bool,
    downloading: bool,
}

/// The translation model for this computer, and whether it's here yet.
#[tauri::command]
fn translation_model(app: AppHandle, dl: State<TranslationDownload>) -> CmdResult<TranslationModel> {
    let m = translate::model();
    let installed = models::installed(&transcribe::model_dir(&app).map_err(err)?, m).is_some();
    Ok(TranslationModel { id: m.id, name: m.name, bytes: m.bytes, installed, downloading: dl.busy.load(Ordering::Relaxed) })
}

/// Downloads the translation model, unless it's here or already coming; progress arrives as
/// `model-download` events with the model's id.
#[tauri::command]
async fn translation_download(app: AppHandle, dl: State<'_, TranslationDownload>) -> CmdResult<()> {
    if dl.busy.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    dl.cancel.store(false, Ordering::Relaxed);
    let m = translate::model();
    let result = async {
        let dir = transcribe::model_dir(&app)?;
        let a = app.clone();
        models::download(&dir, m, &dl.cancel, &move |p| {
            let _ = a.emit("model-download", p);
        })
        .await
    }
    .await;
    dl.busy.store(false, Ordering::Relaxed);
    if let Err(e) = &result {
        let _ = app.emit("model-download", models::ModelProgress { id: m.id, received: 0, total: m.bytes, state: "failed", error: Some(format!("{e:#}")) });
    }
    result.map(|_| ()).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Translation {
    /// None when there's nothing to translate into (meanings in English).
    text: Option<String>,
    /// The model isn't on this computer yet.
    missing: bool,
}

/// Translates a selection into the learner's language `lang`, reading the sentence `idx` of `item_id`
/// around it.
#[tauri::command]
async fn phrase_translate(app: AppHandle, lang: String, item_id: i64, idx: i64, text: String, sentence: Option<String>) -> CmdResult<Translation> {
    let phrase = text.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_string();
    if lang == "en" || phrase.is_empty() {
        return Ok(Translation { text: None, missing: false });
    }
    let Some(model) = models::installed(&transcribe::model_dir(&app).map_err(err)?, translate::model()) else {
        return Ok(Translation { text: None, missing: true });
    };
    // The sentence the words are read in: given for words from an AI answer, otherwise the episode's.
    let sentence: String = if let Some(s) = sentence.filter(|s| !s.trim().is_empty()) {
        s
    } else {
        use rusqlite::OptionalExtension;
        let db = app.state::<Db>();
        let c = db.conn();
        c.query_row("SELECT text FROM sentences WHERE item_id = ?1 AND idx = ?2", (item_id, idx), |r| r.get(0)).optional().map_err(err)?.unwrap_or_default()
    };
    let exe = translate::helper_path().map_err(err)?;
    let a = app.clone();
    let text = tauri::async_runtime::spawn_blocking(move || a.state::<translate::Translator>().translate(&exe, &model, &phrase, &sentence, &lang))
        .await
        .map_err(err)?
        .map_err(err)?;
    Ok(Translation { text: Some(text), missing: false })
}

/// Transcribes a Library item in the background, ahead of anything else waiting.
#[tauri::command]
fn transcribe(transcriber: State<Transcriber>, item_id: i64) {
    transcriber.request(item_id, true);
}

#[tauri::command]
fn transcribe_cancel(transcriber: State<Transcriber>, item_id: i64) {
    transcriber.cancel(item_id);
}

#[tauri::command]
fn transcript_status(db: State<Db>, item_id: i64) -> CmdResult<transcribe::Status> {
    transcribe::status(&db.conn(), item_id).map_err(err)
}

#[tauri::command]
fn transcript_sentences(db: State<Db>, item_id: i64) -> CmdResult<Vec<transcribe::StoredSentence>> {
    transcribe::sentences(&db.conn(), item_id).map_err(err)
}

// ---------- podcasts ----------

#[tauri::command]
fn podcasts_for_learners() -> Vec<Listing> {
    podcasts::for_learners()
}

#[tauri::command]
async fn podcasts_search(term: String, country: String) -> CmdResult<Vec<Listing>> {
    podcasts::search(&term, &country).await.map_err(err)
}

#[tauri::command]
async fn podcasts_chart(country: String, genre: Option<u32>) -> CmdResult<Vec<Listing>> {
    podcasts::chart(&country, genre).await.map_err(err)
}

/// Saves a show from search, charts or recommendations and returns its id, finding its feed first if needed.
#[tauri::command]
async fn show_open(db: State<'_, Db>, listing: Listing) -> CmdResult<i64> {
    let listing = match (&listing.feed_url, &listing.apple_id) {
        (Some(_), _) => listing,
        (None, Some(id)) => {
            let found = podcasts::lookup(id).await.map_err(err)?;
            Listing { feed_url: found.feed_url, artwork_url: listing.artwork_url.or(found.artwork_url), ..listing }
        }
        (None, None) => return Err("This show has no feed.".into()),
    };
    library::save_listing(&db.conn(), &listing).map_err(err)
}

/// Adds a show from a pasted RSS link; the feed is read first, so a wrong link is caught here.
#[tauri::command]
async fn show_add_feed(db: State<'_, Db>, url: String) -> CmdResult<i64> {
    let feed = podcasts::fetch_feed(&url).await.map_err(err)?;
    let listing = Listing {
        apple_id: None,
        title: feed.title.clone(),
        author: feed.author.clone(),
        feed_url: Some(url.trim().to_string()),
        artwork_url: feed.artwork_url.clone(),
        note: None,
    };
    let mut conn = db.conn();
    let id = library::save_listing(&conn, &listing).map_err(err)?;
    library::save_feed(&mut conn, id, &feed).map_err(err)?;
    Ok(id)
}

#[derive(Serialize)]
struct ShowPage {
    show: Show,
    episodes: Vec<Episode>,
}

fn show_page(db: &Db, id: i64) -> CmdResult<ShowPage> {
    let conn = db.conn();
    Ok(ShowPage { show: library::show(&conn, id).map_err(err)?, episodes: library::episodes(&conn, id).map_err(err)? })
}

/// The show as saved on this computer; instant, possibly out of date.
#[tauri::command]
fn show_get(db: State<Db>, id: i64) -> CmdResult<ShowPage> {
    show_page(&db, id)
}

/// Reads the show's feed again for new episodes.
#[tauri::command]
async fn show_refresh(db: State<'_, Db>, id: i64) -> CmdResult<ShowPage> {
    let url = library::show(&db.conn(), id).map_err(err)?.feed_url;
    let feed = podcasts::fetch_feed(&url).await.map_err(err)?;
    library::save_feed(&mut db.conn(), id, &feed).map_err(err)?;
    show_page(&db, id)
}

#[tauri::command]
fn show_subscribe(db: State<Db>, id: i64, on: bool) -> CmdResult<()> {
    library::set_subscribed(&db.conn(), id, on).map_err(err)
}

/// Today's "New from your shows". With `refresh`, first reads the feeds of subscribed shows not read in six hours.
#[tauri::command]
async fn shows_new_episodes(db: State<'_, Db>, refresh: bool) -> CmdResult<Vec<library::NewEpisode>> {
    if refresh {
        let stale = library::stale_subscriptions(&db.conn(), now() - 6 * 3600).map_err(err)?;
        let feeds = futures_util::future::join_all(stale.iter().map(|(_, url)| podcasts::fetch_feed(url))).await;
        for ((id, _), feed) in stale.iter().zip(feeds) {
            if let Ok(feed) = feed {
                let _ = library::save_feed(&mut db.conn(), *id, &feed);
            }
        }
    }
    library::new_from_shows(&db.conn(), 3).map_err(err)
}

#[tauri::command]
fn shows_subscribed(db: State<Db>) -> CmdResult<Vec<Show>> {
    library::subscribed(&db.conn()).map_err(err)
}

#[derive(Serialize)]
struct EpisodePage {
    episode: Episode,
    show: Show,
    item: Option<Item>,
}

#[tauri::command]
fn episode_get(db: State<Db>, id: i64) -> CmdResult<EpisodePage> {
    let conn = db.conn();
    let episode = library::episode(&conn, id).map_err(err)?;
    let show = library::show(&conn, episode.show_id).map_err(err)?;
    let item = episode.item_id.map(|i| library::item(&conn, i)).transpose().map_err(err)?;
    Ok(EpisodePage { episode, show, item })
}

/// Starts downloading an episode into the Library and returns its Library item.
#[tauri::command]
fn episode_download(app: AppHandle, db: State<Db>, downloads: State<Downloads>, id: i64) -> CmdResult<i64> {
    let (item_id, url, cancel) = {
        let conn = db.conn();
        let url = library::episode(&conn, id).map_err(err)?.audio_url;
        let (item_id, started) = library::begin_download(&conn, id).map_err(err)?;
        (item_id, url, started.then(|| downloads.begin(item_id)))
    };
    if let Some(cancel) = cancel {
        let _ = app.emit("library", ());
        tauri::async_runtime::spawn(library::download(app.clone(), item_id, url, cancel));
    }
    Ok(item_id)
}

#[tauri::command]
fn download_cancel(app: AppHandle, db: State<Db>, downloads: State<Downloads>, item_id: i64) -> CmdResult<bool> {
    {
        let conn = db.conn();
        if !downloads.running(item_id) {
            return Ok(false);
        }
        library::remove_item(&conn, item_id).map_err(err)?;
        downloads.cancel(item_id);
    }
    let _ = app.emit("library", ());
    Ok(true)
}

// ---------- the Library ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryPage {
    items: Vec<Item>,
    downloads_bytes: i64,
}

#[tauri::command]
fn library_items(db: State<Db>) -> CmdResult<LibraryPage> {
    let conn = db.conn();
    Ok(LibraryPage { items: library::items(&conn).map_err(err)?, downloads_bytes: library::downloads_bytes(&conn).map_err(err)? })
}

#[tauri::command]
fn library_item(db: State<Db>, id: i64) -> CmdResult<Item> {
    library::item(&db.conn(), id).map_err(err)
}

/// Lets the window play one of the learner's own videos. Nothing else on the computer can be read this way: each
/// file is allowed when its page opens, and only if it is a video in the Library.
#[tauri::command]
fn video_open(db: State<Db>, id: i64) -> CmdResult<String> {
    let item = library::item(&db.conn(), id).map_err(err)?;
    let path = item.path.filter(|p| item.own_file && audio::is_video(Path::new(p))).ok_or_else(|| err("That item isn't a video."))?;
    video_files::allow(Path::new(&path));
    Ok(path)
}

/// The cover picture stored in one of the learner's videos, as a data URL, when it has one. The window makes
/// the thumbnail from it, or from a frame of the video when there's none.
#[tauri::command]
async fn video_cover(app: AppHandle, id: i64) -> CmdResult<Option<String>> {
    let path = {
        let db = app.state::<Db>();
        let item = library::item(&db.conn(), id).map_err(err)?;
        item.path.filter(|p| item.own_file && audio::is_video(Path::new(p)))
    };
    let Some(path) = path else { return Ok(None) };
    let art = tauri::async_runtime::spawn_blocking(move || audio::cover_art(Path::new(&path))).await.map_err(err)?;
    Ok(art.map(|(kind, bytes)| format!("data:{kind};base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes))))
}

#[tauri::command]
fn video_thumbnail_save(app: AppHandle, db: State<Db>, id: i64, data_url: String) -> CmdResult<()> {
    library::set_thumbnail(&db.conn(), id, &data_url).map_err(err)?;
    let _ = app.emit("library", ());
    Ok(())
}

/// Where Listen or Watch was left, saved as playback stops and every few seconds while it plays.
#[tauri::command]
fn listen_position_save(db: State<Db>, id: i64, ms: i64) -> CmdResult<()> {
    library::set_listen_ms(&db.conn(), id, ms).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Added {
    ids: Vec<i64>,
    /// Files that couldn't be added, with the reason.
    skipped: Vec<(String, String)>,
}

/// Adds the learner's own audio or video files. Each is opened first, so unplayable files are caught here.
#[tauri::command]
async fn library_add_files(app: AppHandle, paths: Vec<String>) -> CmdResult<Added> {
    let checked = tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|p| {
                let path = PathBuf::from(&p);
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                let result = if audio::UNSUPPORTED_VIDEO.contains(&ext.as_str()) {
                    Err("Eksigo plays MP4, MOV and M4V videos. Convert it to MP4 and add it again".to_string())
                } else if !audio::EXTENSIONS.contains(&ext.as_str()) {
                    Err("not an audio or video file Eksigo can read".to_string())
                } else {
                    audio::duration(&path).map_err(|e| format!("{e:#}"))
                };
                (path, result)
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(err)?;

    let db = app.state::<Db>();
    let mut added = Added { ids: Vec::new(), skipped: Vec::new() };
    {
        let conn = db.conn();
        for (path, result) in checked {
            match result {
                Ok(d) => added.ids.push(library::add_file(&conn, &path, d).map_err(err)?),
                Err(reason) => added.skipped.push((path.display().to_string(), reason)),
            }
        }
    }
    let _ = app.emit("library", ());
    Ok(added)
}

/// One search at a time for moved files.
static FINDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Looks for own files that were moved (same name and size, in the folder they were in or the usual folders) and
/// points their items at them. Returns how many were found again.
#[tauri::command]
async fn library_find_moved(app: AppHandle) -> CmdResult<usize> {
    use std::sync::atomic::Ordering;
    if FINDING.swap(true, Ordering::SeqCst) {
        return Ok(0);
    }
    let r = find_moved(&app).await;
    FINDING.store(false, Ordering::SeqCst);
    r
}

async fn find_moved(app: &AppHandle) -> CmdResult<usize> {
    let missing = library::missing_files(&app.state::<Db>().conn()).map_err(err)?;
    if missing.is_empty() {
        return Ok(0);
    }
    let moved = tauri::async_runtime::spawn_blocking(move || library::find_moved(&missing)).await.map_err(err)?;
    let n = library::set_paths(&app.state::<Db>().conn(), &moved).map_err(err)?;
    if n > 0 {
        let _ = app.emit("library", ());
    }
    Ok(n)
}

/// The learner points to where a moved own file is now. It must be the same recording (the same length).
#[tauri::command]
async fn library_relink(app: AppHandle, id: i64, path: String) -> CmdResult<Item> {
    let file = PathBuf::from(&path);
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !audio::EXTENSIONS.contains(&ext.as_str()) {
        return Err(err("That isn't an audio or video file Eksigo can read."));
    }
    let d = {
        let file = file.clone();
        tauri::async_runtime::spawn_blocking(move || audio::duration(&file)).await.map_err(err)?.map_err(err)?
    };
    let db = app.state::<Db>();
    library::relink(&db.conn(), id, &file, d).map_err(err)?;
    let _ = app.emit("library", ());
    library::item(&db.conn(), id).map_err(err)
}

/// Takes an item out of the Library; a downloaded episode's file is deleted, the learner's own files never are.
#[tauri::command]
fn library_remove(app: AppHandle, db: State<Db>, downloads: State<Downloads>, transcriber: State<Transcriber>, id: i64) -> CmdResult<()> {
    let dir = data_dir(&app)?;
    transcriber.cancel(id);
    let file = {
        let conn = db.conn();
        // What can't be deleted now goes on the next start (`speak::tidy_recordings`).
        if let Err(e) = speak::remove_recordings(&conn, &dir, id) {
            eprintln!("removing the recordings of {id}: {e:#}");
        }
        let file = library::remove_item(&conn, id).map_err(err)?;
        downloads.cancel(id);
        file
    };
    if let Some(f) = file {
        let _ = std::fs::remove_file(f);
    }
    let _ = app.emit("library", ());
    Ok(())
}

// ---------- dictation ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    attempt: dictation::Attempt,
    answers: Vec<dictation::Answer>,
    /// Sentences flagged for the review.
    flagged: Vec<i64>,
    /// Sentences that go to the phone; None when this attempt's can't (an older attempt, or the learner's own file).
    to_phone: Option<Vec<i64>>,
}

fn session(conn: &rusqlite::Connection, attempt: dictation::Attempt) -> anyhow::Result<Session> {
    let answers = dictation::answers(conn, attempt.id)?;
    let flagged = dictation::flagged(conn, attempt.id)?;
    let to_phone = dictation::to_phone(conn, attempt.id)?;
    Ok(Session { attempt, answers, flagged, to_phone })
}

/// Opens dictation of an item: the unfinished attempt, or a new one (`again` starts a new one regardless).
#[tauri::command]
fn dictation_start(app: AppHandle, db: State<Db>, item_id: i64, again: bool) -> CmdResult<Session> {
    let s = {
        let conn = db.conn();
        let attempt = dictation::start(&conn, item_id, again).map_err(err)?;
        session(&conn, attempt).map_err(err)?
    };
    let _ = app.emit("practice", ());
    Ok(s)
}

/// Saves the answer to sentence `idx`: "typed" (compared with the original), "known" or "ad".
#[tauri::command]
fn dictation_answer(
    app: AppHandle,
    db: State<Db>,
    attempt_id: i64,
    idx: i64,
    kind: String,
    typed: String,
    plays: i64,
    seconds: i64,
) -> CmdResult<dictation::Answer> {
    let kind = dictation::Kind::parse(&kind).map_err(err)?;
    let a = dictation::answer(&db.conn(), attempt_id, idx, kind, &typed, plays, seconds).map_err(err)?;
    let _ = app.emit("practice", ());
    Ok(a)
}

/// Leaves sentences `from..to` out of the score as an ad.
#[tauri::command]
fn dictation_mark_ads(app: AppHandle, db: State<Db>, attempt_id: i64, from: i64, to: i64, seconds: i64) -> CmdResult<()> {
    dictation::mark_ads(&db.conn(), attempt_id, from, to, seconds).map_err(err)?;
    let _ = app.emit("practice", ());
    Ok(())
}

#[tauri::command]
fn dictation_position(app: AppHandle, db: State<Db>, attempt_id: i64, position: i64, seconds: i64) -> CmdResult<()> {
    dictation::save_position(&db.conn(), attempt_id, position, seconds).map_err(err)?;
    let _ = app.emit("practice", ());
    Ok(())
}

#[tauri::command]
fn dictation_finish(app: AppHandle, db: State<Db>, attempt_id: i64) -> CmdResult<dictation::Summary> {
    let conn = db.conn();
    dictation::finish(&conn, attempt_id).map_err(err)?;
    let _ = app.emit("practice", ());
    dictation::summary(&conn, attempt_id).map_err(err)
}

/// One attempt with its answers, for its review (from the Episode page).
#[tauri::command]
fn dictation_session(db: State<Db>, attempt_id: i64) -> CmdResult<Session> {
    let conn = db.conn();
    let attempt = dictation::attempt(&conn, attempt_id).map_err(err)?;
    session(&conn, attempt).map_err(err)
}

/// The sentences with mistakes to hear again, from the latest attempt at each episode.
#[tauri::command]
fn missed_sentences(db: State<Db>) -> CmdResult<Vec<dictation::MissedSentence>> {
    dictation::missed(&db.conn()).map_err(err)
}

/// Sends sentence `idx` to the phone's missed sentences, or keeps it here; returns what goes now.
#[tauri::command]
fn dictation_to_phone(app: AppHandle, db: State<Db>, attempt_id: i64, idx: i64, send: bool) -> CmdResult<Option<Vec<i64>>> {
    let conn = db.conn();
    dictation::send_to_phone(&conn, attempt_id, idx, send).map_err(err)?;
    let _ = app.emit("practice", ());
    dictation::to_phone(&conn, attempt_id).map_err(err)
}

/// Flags sentence `idx` for the review, or takes the flag off.
#[tauri::command]
fn dictation_flag(app: AppHandle, db: State<Db>, attempt_id: i64, idx: i64, on: bool) -> CmdResult<()> {
    dictation::flag(&db.conn(), attempt_id, idx, on).map_err(err)?;
    let _ = app.emit("practice", ());
    Ok(())
}

#[tauri::command]
fn dictation_summary(db: State<Db>, attempt_id: i64) -> CmdResult<dictation::Summary> {
    dictation::summary(&db.conn(), attempt_id).map_err(err)
}

/// Every attempt at an item, newest first, for the Episode page.
#[tauri::command]
fn dictation_attempts(db: State<Db>, item_id: i64) -> CmdResult<Vec<dictation::Summary>> {
    dictation::summaries(&db.conn(), item_id).map_err(err)
}

/// Unfinished episodes, for the sidebar and Today.
#[tauri::command]
fn dictation_in_progress(db: State<Db>) -> CmdResult<Vec<dictation::InProgress>> {
    dictation::in_progress(&db.conn()).map_err(err)
}

// ---------- dictionary and My words ----------

/// Looks up a selection in the dictionary for `lang`, downloading the dictionary the first time.
#[tauri::command]
async fn dictionary_lookup(app: AppHandle, dicts: State<'_, dictionary::Dictionaries>, lang: String, text: String) -> CmdResult<dictionary::Lookup> {
    let dir = app.path().app_data_dir().map_err(err)?.join("dictionaries");
    dicts.ensure(&dir, &lang).await.map_err(err)?;
    if dicts.needs_english(&lang) {
        // Not fatal: the meanings still show without the English definitions.
        let _ = dicts.ensure(&dir, "en").await;
    }
    dicts.lookup(&lang, &text).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DictionaryList {
    dictionaries: Vec<dictionary::DictInfo>,
    /// The server couldn't be asked; only what's installed is listed.
    offline: bool,
}

/// The dictionaries offered and installed (Settings › Dictionaries).
#[tauri::command]
async fn dictionary_list(app: AppHandle) -> CmdResult<DictionaryList> {
    let dir = app.path().app_data_dir().map_err(err)?.join("dictionaries");
    let (dictionaries, offline) = dictionary::list(&dir).await;
    Ok(DictionaryList { dictionaries, offline })
}

/// Downloads `lang`'s dictionary, or its newer version.
#[tauri::command]
async fn dictionary_update(app: AppHandle, dicts: State<'_, dictionary::Dictionaries>, lang: String) -> CmdResult<()> {
    let dir = app.path().app_data_dir().map_err(err)?.join("dictionaries");
    dicts.update(&dir, &lang).await.map_err(err)
}

#[tauri::command]
fn dictionary_remove(app: AppHandle, dicts: State<dictionary::Dictionaries>, lang: String) -> CmdResult<()> {
    let dir = app.path().app_data_dir().map_err(err)?.join("dictionaries");
    dicts.remove(&dir, &lang).map_err(err)
}

/// How much space each part of Eksigo's data takes (Settings › Storage).
#[tauri::command]
fn storage_usage(app: AppHandle, db: State<Db>) -> CmdResult<storage::Usage> {
    let dir = app.path().app_data_dir().map_err(err)?;
    storage::usage(&db.conn(), &dir).map_err(err)
}

/// Where each word of a sentence is in the audio, for playing a selection as said.
#[tauri::command]
fn sentence_word_times(db: State<Db>, item_id: i64, idx: i64) -> CmdResult<Vec<[i64; 2]>> {
    words::word_times(&db.conn(), item_id, idx).map_err(err)
}

#[tauri::command]
fn words_add(app: AppHandle, db: State<Db>, word: words::NewWord) -> CmdResult<words::SavedWord> {
    let w = words::add(&db.conn(), &word).map_err(err)?;
    let _ = app.emit("words", ());
    Ok(w)
}

/// A word or phrase from the feedback on a conversation.
#[tauri::command]
fn words_add_said(app: AppHandle, db: State<Db>, word: words::SaidWord) -> CmdResult<words::SavedWord> {
    let w = words::add_said(&db.conn(), &word).map_err(err)?;
    let _ = app.emit("words", ());
    Ok(w)
}

/// A word or phrase typed on Look up.
#[tauri::command]
fn words_add_looked_up(app: AppHandle, db: State<Db>, word: words::LookedUpWord) -> CmdResult<words::SavedWord> {
    let w = words::add_looked_up(&db.conn(), &word).map_err(err)?;
    let _ = app.emit("words", ());
    Ok(w)
}

#[tauri::command]
fn words_list(db: State<Db>) -> CmdResult<Vec<words::SavedWord>> {
    words::list(&db.conn()).map_err(err)
}

#[tauri::command]
fn words_saved(db: State<Db>, text: String) -> CmdResult<Option<i64>> {
    words::saved(&db.conn(), &text).map_err(err)
}

#[tauri::command]
fn words_note(app: AppHandle, db: State<Db>, id: i64, note: String) -> CmdResult<()> {
    words::set_note(&db.conn(), id, &note).map_err(err)?;
    let _ = app.emit("words", ());
    Ok(())
}

#[tauri::command]
fn words_remove(app: AppHandle, db: State<Db>, id: i64) -> CmdResult<()> {
    words::remove(&db.conn(), id).map_err(err)?;
    let _ = app.emit("words", ());
    Ok(())
}

// ---------- word practice ----------

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// How many words are due and how many new ones may start today.
#[tauri::command]
fn practice_counts(db: State<Db>) -> CmdResult<practice::Counts> {
    practice::counts(&db.conn(), now(), practice::today_start()).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WeekSummary {
    #[serde(flatten)]
    week: activity::Week,
    /// New words practised for the first time in the last seven days.
    words_started: i64,
}

/// The week panel on Today: time practised each day, the streak and words started.
#[tauri::command]
fn activity_week(db: State<Db>) -> CmdResult<WeekSummary> {
    let c = db.conn();
    let week = activity::week(&c, chrono::Local::now().date_naive()).map_err(err)?;
    let words_started = practice::started_since(&c, practice::today_start() - 6 * 86_400).map_err(err)?;
    Ok(WeekSummary { week, words_started })
}

/// Listening (the Listen page): adds `seconds` heard to today and returns today's listening so far. Counts
/// towards the streak and the time practised, like dictation.
#[tauri::command]
fn activity_listened(app: AppHandle, db: State<Db>, seconds: i64) -> CmdResult<i64> {
    let c = db.conn();
    let today = activity::today();
    activity::add(&c, &today, "listening", seconds.clamp(0, 3600)).map_err(err)?;
    if seconds > 0 {
        let _ = app.emit("activity", ());
    }
    activity::seconds_on(&c, &today, "listening").map_err(err)
}

/// Everything on the Progress page.
#[tauri::command]
fn progress_get(db: State<Db>) -> CmdResult<progress::Progress> {
    progress::progress(&db.conn(), chrono::Local::now().date_naive()).map_err(err)
}

/// Today's session, at most twenty words.
#[tauri::command]
fn practice_queue(db: State<Db>) -> CmdResult<Vec<practice::Item>> {
    let seed = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(1) as u64;
    practice::queue(&db.conn(), now(), practice::today_start(), seed).map_err(err)
}

/// Whether a typed answer is the word.
#[tauri::command]
fn practice_check(expected: String, typed: String) -> bool {
    practice::check(&expected, &typed)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GradeArgs {
    word_id: i64,
    item_id: Option<i64>,
    idx: i64,
    mode: String,
    grade: u8,
    correct: Option<bool>,
    typed: String,
    seconds: i64,
}

#[tauri::command]
fn practice_grade(app: AppHandle, db: State<Db>, args: GradeArgs) -> CmdResult<practice::Graded> {
    let g = practice::grade(&db.conn(), args.word_id, args.item_id, args.idx, &args.mode, args.grade, args.correct, &args.typed, args.seconds, now())
        .map_err(err)?;
    let _ = app.emit("words", ());
    Ok(g)
}

/// "I know this": the word is Known and comes back in a year.
#[tauri::command]
fn practice_know(app: AppHandle, db: State<Db>, id: i64) -> CmdResult<practice::Graded> {
    let g = practice::know(&db.conn(), id, now()).map_err(err)?;
    let _ = app.emit("words", ());
    Ok(g)
}

// ---------- playback ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayArgs {
    id: u64,
    path: String,
    start_ms: u64,
    end_ms: Option<u64>,
    speed: f32,
}

/// Plays `startMs..endMs` (or to the end) at `speed`. Progress arrives as `playback` events carrying `id`.
#[tauri::command]
fn play(player: State<Player>, args: PlayArgs) {
    player.play(player::Request { id: args.id, path: args.path.into(), start_ms: args.start_ms, end_ms: args.end_ms, speed: args.speed });
}

#[tauri::command]
fn stop_playback(player: State<Player>) {
    player.stop();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    whisper::IN_APP.store(true, std::sync::atomic::Ordering::Relaxed);
    let builder = tauri::Builder::default();
    // Before the other plugins, as it asks: a second start shows the window of the one already running.
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| listening::open(app, None)));
    builder
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol(video_files::SCHEME, |_, request, responder| {
            tauri::async_runtime::spawn_blocking(move || responder.respond(video_files::respond(&request)));
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db = Db::open(&dir.join("eksigo.db"))?;
            library::fail_interrupted(&db.conn())?;
            library::remove_partial(&dir.join("media"));
            if let Err(e) = ai::forget_old_key(&db) {
                eprintln!("removing the old AI key: {e:#}");
            }
            // Recordings of items no longer in the Library go; one cut short (a crash, a full disk) is kept.
            if let Err(e) = speak::tidy_recordings(&db.conn(), &dir) {
                eprintln!("going through the recordings: {e:#}");
            }
            app.manage(db);
            app.manage(Downloads::default());
            let handle = app.handle().clone();
            app.manage(Player::new(move |e| {
                let _ = handle.emit("playback", e);
            }));
            app.manage(ModelCancel::default());
            app.manage(VoiceModelCancel::default());
            app.manage(account::SignIn::default());
            app.manage(ai::Connect::default());
            app.manage(recorder::Recorder::default());
            app.manage(Speaking::default());
            app.manage(voice_question::VoiceQuestion::default());
            app.manage(speak::Submitting::default());
            app.manage(dictionary::Dictionaries::default());
            app.manage(TranslationDownload::default());
            app.manage(translate::Translator::default());
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(30));
                handle.state::<translate::Translator>().close_if_idle();
            });
            let transcriber = Transcriber::start(app.handle().clone());
            // Transcripts interrupted by quitting carry on where they stopped.
            for item_id in transcribe::unfinished(&app.state::<Db>().conn())? {
                transcriber.request(item_id, false);
            }
            app.manage(transcriber);
            // Own files moved since last time are found again in the background.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let _ = library_find_moved(handle).await;
            });
            // Sync by itself (sync.rs): now, a few seconds after words or practice change, and every ten minutes.
            app.manage(sync::Syncer::default());
            for e in ["words", "practice", "activity"] {
                let handle = app.handle().clone();
                app.listen_any(e, move |_| handle.state::<sync::Syncer>().soon());
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let (h1, h2) = (handle.clone(), handle.clone());
                handle
                    .state::<sync::Syncer>()
                    .run_forever(&handle.state::<Db>(), &move |s| drop(h1.emit("sync", s)), &move || received(&h2))
                    .await;
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    check_chatgpt_limit(&handle, false).await;
                }
            });
            listening::setup(app.handle())?;
            Ok(())
        })
        // Once Real Talk has been used, closing the window keeps Eksigo in the menu bar or tray (its menu quits),
        // since the shortcut only works while Eksigo runs.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // A Speak recording is finished and kept: nobody would see that the microphone is still on.
                if let Some(done) = finish_speaking(window.app_handle()) {
                    let _ = window.emit("recording-finished", Finished::from(done));
                }
                // A question being spoken isn't asked.
                window.state::<voice_question::VoiceQuestion>().cancel_all();
                let _ = window.emit("voice-question-cancelled", ());
                if tray::shown(window.app_handle()) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            get_setting,
            set_setting,
            account_get,
            account_refresh,
            account_sign_in,
            account_cancel,
            account_open_again,
            account_sign_out,
            account_delete,
            sync_status,
            sync_now,
            sync_heard,
            sync_episode,
            ai_status,
            ai_connect,
            ai_cancel,
            ai_open_again,
            ai_disconnect,
            ai_refresh,
            ai_buy,
            ai_manage_plan,
            ai_choose,
            ai_models,
            ai_set_model,
            ai_explain,
            words_talk,
            word_talks,
            lookups_list,
            lookups_remember,
            lookups_search,
            lookups_clear,
            ai_thread,
            ai_asked,
            ai_ask,
            ai_review,
            speak_parts,
            speak_split,
            speak_expressions,
            voice_ready,
            voice_prepare,
            voice_prepare_cancel,
            voice_start,
            voice_stop,
            voice_cancel,
            speak_record_start,
            speak_record_pause,
            speak_record_stop,
            speak_record_cancel,
            speak_tries,
            speak_try,
            speak_discard,
            speak_write_down,
            speak_feedback,
            speak_waveform,
            realtalk_page,
            realtalk_start,
            realtalk_stop,
            realtalk_pause,
            realtalk_allow_microphone,
            realtalk_prepare,
            realtalk_conversation,
            realtalk_retry,
            realtalk_review,
            realtalk_delete,
            realtalk_labels,
            models_list,
            model_download,
            model_cancel,
            model_delete,
            translation_model,
            translation_download,
            phrase_translate,
            transcribe,
            transcribe_cancel,
            transcript_status,
            transcript_sentences,
            podcasts_for_learners,
            podcasts_search,
            podcasts_chart,
            show_open,
            show_add_feed,
            show_get,
            show_refresh,
            show_subscribe,
            shows_subscribed,
            episode_get,
            episode_download,
            download_cancel,
            library_items,
            library_item,
            library_add_files,
            library_find_moved,
            library_relink,
            video_open,
            video_cover,
            video_thumbnail_save,
            listen_position_save,
            library_remove,
            dictation_start,
            dictation_answer,
            dictation_mark_ads,
            dictation_position,
            dictation_finish,
            dictation_summary,
            dictation_session,
            dictation_flag,
            dictation_to_phone,
            missed_sentences,
            dictation_attempts,
            dictation_in_progress,
            dictionary_lookup,
            dictionary_list,
            dictionary_update,
            dictionary_remove,
            storage_usage,
            sentence_word_times,
            words_add,
            words_add_said,
            words_add_looked_up,
            words_list,
            words_saved,
            words_note,
            words_remove,
            practice_counts,
            shows_new_episodes,
            activity_week,
            activity_listened,
            progress_get,
            practice_queue,
            practice_check,
            practice_grade,
            practice_know,
            play,
            stop_playback,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Eksigo")
        .run(|app, event| match event {
            // What has been heard is saved before quitting.
            tauri::RunEvent::Exit => {
                finish_speaking(app);
                listening::quit(app);
            }
            // The Dock icon brings the closed window back.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { has_visible_windows: false, .. } => listening::open(app, None),
            _ => {}
        });
}
