//! Real Talk while it runs (designs D26 and D27): listening to the microphone, never the other app's sound; the
//! global shortcut; the worker that writes down each piece (realtalk.rs); sending the text (realtalk_feedback.rs);
//! and what the learner is told by the tray (tray.rs), a quiet sound and a notification.
//!
//! Threads: the recorder's own thread only writes audio and notes how it goes. A watcher reads that note, keeps the
//! tray up to date and stops at three hours. One worker writes down pieces, apart from the episode transcriber, so
//! neither waits for the other.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::{
    ai::{self, AiError},
    db::Db,
    models,
    realtalk::{self, Backlog, Pieces, WhisperEar},
    realtalk_feedback::{self, Sending},
    recorder::{self, Private, Recorder},
    transcribe, tray,
};

/// The global shortcut, as the menu shows it.
pub const SHORTCUT: &str = "Alt+Shift+Space";

/// Set once the first screen has been through: the microphone allowed.
const SET_UP: &str = "realtalk_set_up";
/// Set once something was listened to: from then on closing the window keeps Eksigo in the menu bar or tray.
const USED: &str = "realtalk_used";
const LABELS: &str = "realtalk_labels";

/// What the menu and notifications say, in the app's language: the interface sends them (it holds the translations).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Labels {
    pub listening: String,
    pub paused: String,
    pub english_so_far: String,
    pub stops_at: String,
    pub start: String,
    pub stop: String,
    pub pause: String,
    pub resume: String,
    pub open: String,
    pub quit: String,
    pub saved: String,
    pub spoke: String,
    pub spoke_little: String,
    pub spoke_so_far: String,
    pub longest_title: String,
    pub longest_body: String,
    pub microphone_title: String,
    pub microphone_silent: String,
    pub could_not_save: String,
    /// "{h} h {m} min"
    pub hours: String,
    /// "{n} min"
    pub minutes: String,
}

impl Default for Labels {
    fn default() -> Self {
        let s = String::from;
        Labels {
            listening: s("Real Talk · listening"),
            paused: s("Real Talk · paused"),
            english_so_far: s("English so far: {n}"),
            stops_at: s("Stops by itself at 3 hours"),
            start: s("Start listening"),
            stop: s("Stop"),
            pause: s("Pause"),
            resume: s("Resume"),
            open: s("Open Eksigo"),
            quit: s("Quit Eksigo"),
            saved: s("Conversation saved: {length}"),
            spoke: s("You spoke English for {n}. The feedback is on its way."),
            spoke_little: s("You spoke very little English, so there is nothing to review."),
            spoke_so_far: s("You spoke English for {n} so far. The rest is still being written down."),
            longest_title: s("Real Talk stopped at 3 hours"),
            longest_body: s("Conversation saved: {length}. Press the shortcut to start a new one."),
            microphone_title: s("Real Talk can't hear you"),
            microphone_silent: s("Check that the microphone is allowed for Eksigo and not muted."),
            could_not_save: s("The recording couldn't be saved. Check the space on this computer."),
            hours: s("{h} h {m} min"),
            minutes: s("{n} min"),
        }
    }
}

impl Labels {
    /// "2 h 40 min", "48 min".
    pub fn length(&self, ms: i64) -> String {
        let m = (ms + 30_000) / 60_000;
        if m >= 60 {
            self.hours.replace("{h}", &(m / 60).to_string()).replace("{m}", &(m % 60).to_string())
        } else {
            self.minutes.replace("{n}", &m.to_string())
        }
    }
}

pub fn labels(db: &Db) -> Labels {
    db.get_setting(LABELS).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

pub fn set_labels(app: &AppHandle, labels: &Labels) {
    if let Ok(json) = serde_json::to_string(labels) {
        let _ = app.state::<Db>().set_setting(LABELS, &json);
    }
    tray::refresh(app);
}

/// The conversation being listened to.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    pub conversation_id: i64,
    pub ms: i64,
    /// English written down so far (it runs a piece behind).
    pub english_ms: i64,
    /// Sentences the AI has been through already.
    pub reviewed: usize,
    pub paused: bool,
    pub silent: bool,
}

struct Current {
    id: i64,
    /// As the recorder last told it.
    status: Arc<Mutex<recorder::Status>>,
}

pub struct Listening {
    recorder: Recorder,
    /// Starting and stopping, one at a time.
    control: Mutex<()>,
    current: Mutex<Option<Current>>,
    worker: mpsc::Sender<()>,
    /// Another app holds the shortcut.
    pub shortcut_failed: AtomicBool,
    /// The models are being downloaded, and why the last try failed.
    downloading: AtomicBool,
    download_error: Mutex<Option<String>>,
}

/// Why listening can't start: the Real Talk page says it, and the shortcut opens that page.
#[derive(Debug)]
pub enum Blocked {
    NotConnected,
    NotSetUp,
    NoModels,
    Failed(String),
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Blocked::NotConnected => f.write_str("Set up AI first, in Settings › AI."),
            Blocked::NotSetUp => f.write_str("Allow the microphone first."),
            Blocked::NoModels => f.write_str("The speech models are still downloading."),
            Blocked::Failed(m) => f.write_str(m),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Why {
    /// The learner stopped it.
    Asked,
    /// Three hours.
    Longest,
    /// No more sound comes from the microphone (unplugged).
    Microphone,
    /// The audio can't be written.
    Disk,
    /// Eksigo is quitting.
    Quit,
}

pub fn set_up(db: &Db) -> bool {
    db.get_setting(SET_UP).ok().flatten().is_some()
}

pub fn used(db: &Db) -> bool {
    db.get_setting(USED).ok().flatten().is_some()
}

pub fn models_ready(app: &AppHandle) -> bool {
    let Ok(dir) = transcribe::model_dir(app) else { return false };
    models::find(models::DEFAULT).is_ok_and(|m| models::installed(&dir, m).is_some()) && models::installed(&dir, models::LANGUAGE).is_some()
}

/// The language the feedback is written in: the one word meanings are in (Settings), else the computer's.
pub fn learner_language(db: &Db) -> String {
    let chosen = db.get_setting("meanings").ok().flatten().unwrap_or_default();
    let code = if chosen.is_empty() { sys_locale::get_locale().unwrap_or_default() } else { chosen };
    code.split(['-', '_']).next().unwrap_or("en").to_ascii_lowercase()
}

fn changed(app: &AppHandle) {
    let _ = app.emit("conversations", ());
}

fn announce(app: &AppHandle) {
    let _ = app.emit("realtalk", now(app));
    tray::refresh(app);
}

/// Starts everything Real Talk needs while Eksigo runs.
pub fn setup(app: &AppHandle) -> anyhow::Result<()> {
    // What a crash or quit left is written down first.
    if let Err(e) = realtalk::recover(&app.state::<Db>().conn(), &app.path().app_data_dir()?) {
        eprintln!("real talk: tidying up after last time: {e:#}");
    }
    let (worker, wake) = mpsc::channel();
    app.manage(Listening {
        recorder: Recorder::default(),
        control: Mutex::new(()),
        current: Mutex::new(None),
        worker,
        shortcut_failed: AtomicBool::new(false),
        downloading: AtomicBool::new(false),
        download_error: Mutex::new(None),
    });
    app.manage(Sending::default());
    app.manage(tray::Tray::default());
    let handle = app.clone();
    std::thread::Builder::new().name("eksigo-realtalk".into()).spawn(move || write_down(handle, wake))?;
    // Text still waiting for the AI is sent now, and tried again every ten minutes.
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut starting = true;
        loop {
            send_waiting(&handle, starting).await;
            starting = false;
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    });
    register_shortcut(app)?;
    let db = app.state::<Db>();
    if used(&db) {
        tray::refresh(app);
    }
    if set_up(&db) && !models_ready(app) {
        prepare(app);
    }
    Ok(())
}

fn register_shortcut(app: &AppHandle) -> anyhow::Result<()> {
    use tauri_plugin_global_shortcut::{Builder, Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
    app.plugin(
        Builder::new()
            .with_handler(|app, _, event| {
                if event.state == ShortcutState::Pressed {
                    toggle(app);
                }
            })
            .build(),
    )?;
    if let Err(e) = app.global_shortcut().register(Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::Space)) {
        eprintln!("real talk: the shortcut is taken: {e}");
        app.state::<Listening>().shortcut_failed.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// The shortcut or the menu: starts or stops, off the main thread (opening a microphone takes a moment).
pub fn toggle(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if app.state::<Listening>().current.lock().unwrap().is_some() {
            stop(&app, Why::Asked);
        } else {
            start_or_show(&app);
        }
    });
}

/// Starts; what stands in the way is shown on the Real Talk page.
pub fn start_or_show(app: &AppHandle) {
    if let Err(blocked) = start(app) {
        open(app, Some("/real-talk"));
        if let Blocked::Failed(m) = blocked {
            let _ = app.emit("realtalk-error", m);
        }
    }
}

/// Shows the window, on `page` when one is given.
pub fn open(app: &AppHandle, page: Option<&str>) {
    let a = app.clone();
    let page = page.map(String::from);
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = a.get_webview_window("main") {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        if let Some(page) = page {
            let _ = a.emit("open-page", page);
        }
    });
}

pub fn start(app: &AppHandle) -> Result<(), Blocked> {
    let state = app.state::<Listening>();
    let _one = state.control.lock().unwrap();
    if state.current.lock().unwrap().is_some() {
        return Ok(());
    }
    let db = app.state::<Db>();
    if ai::status(&db).using.is_none() {
        return Err(Blocked::NotConnected);
    }
    if !set_up(&db) {
        return Err(Blocked::NotSetUp);
    }
    if !models_ready(app) {
        prepare(app);
        return Err(Blocked::NoModels);
    }
    let failed = |e: anyhow::Error| Blocked::Failed(format!("{e:#}"));
    let data = app.path().app_data_dir().map_err(|e| failed(e.into()))?;
    let id = realtalk::create(&db.conn(), realtalk::started_now()).map_err(failed)?;
    let dir = realtalk::audio_dir(&data, id);
    chime(true);
    let status = Arc::new(Mutex::new(recorder::Status { ms: 0, level: 0.0, paused: false, silent: false, failed: false }));
    let (pieces, wake) = (dir.clone(), state.worker.clone());
    let note = status.clone();
    let started = state.recorder.start_into(
        dir,
        move || {
            let p = Pieces::create(pieces, move || {
                let _ = wake.send(());
            })?;
            Ok(Box::new(p) as Box<dyn recorder::Output>)
        },
        None,
        move |s| *note.lock().unwrap() = s,
    );
    if let Err(e) = started {
        let _ = realtalk::delete(&db.conn(), &data, id);
        return Err(failed(e));
    }
    *state.current.lock().unwrap() = Some(Current { id, status: status.clone() });
    let _ = db.set_setting(USED, "1");
    let handle = app.clone();
    std::thread::spawn(move || watch(handle, id, status));
    announce(app);
    Ok(())
}

/// While listening: keeps the length, the tray and the page up to date, and stops when it must.
fn watch(app: AppHandle, id: i64, status: Arc<Mutex<recorder::Status>>) {
    let (mut last_ms, mut stalled, mut warned, mut tick) = (0, 0u32, false, 0u32);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let state = app.state::<Listening>();
        if state.current.lock().unwrap().as_ref().map(|c| c.id) != Some(id) {
            return;
        }
        let s = status.lock().unwrap().clone();
        // A question spoken to the AI is left out: the length stands still meanwhile.
        stalled = if !s.paused && !Private::now() && s.ms == last_ms { stalled + 1 } else { 0 };
        last_ms = s.ms;
        let why = if s.ms >= realtalk::LONGEST_MS {
            Some(Why::Longest)
        } else if s.failed {
            Some(Why::Disk)
        } else if stalled >= 60 {
            // Half a minute with nothing at all from the microphone.
            Some(Why::Microphone)
        } else {
            None
        };
        if let Some(why) = why {
            stop(&app, why);
            return;
        }
        if s.silent && !warned {
            warned = true;
            let l = labels(&app.state::<Db>());
            notify(&app, &l.microphone_title, &l.microphone_silent);
        }
        tick += 1;
        if tick % 2 == 0 {
            let _ = realtalk::set_length(&app.state::<Db>().conn(), id, s.ms);
            announce(&app);
        }
    }
}

pub fn pause(app: &AppHandle, paused: bool) {
    let state = app.state::<Listening>();
    if let Some(c) = state.current.lock().unwrap().as_ref() {
        state.recorder.pause(paused);
        c.status.lock().unwrap().paused = paused;
    }
    announce(app);
}

pub fn stop(app: &AppHandle, why: Why) {
    let state = app.state::<Listening>();
    let _one = state.control.lock().unwrap();
    let Some(current) = state.current.lock().unwrap().take() else { return };
    let last = current.status.lock().unwrap().ms;
    let ms = match state.recorder.stop() {
        Ok(r) => r.ms,
        Err(e) => {
            eprintln!("real talk: stopping: {e:#}");
            last
        }
    };
    let db = app.state::<Db>();
    let kept = ms >= realtalk::SLIP_MS;
    let done = match app.path().app_data_dir() {
        Ok(data) if !kept => realtalk::delete(&db.conn(), &data, current.id),
        _ => realtalk::stopped(&db.conn(), current.id, ms),
    };
    if let Err(e) = done {
        eprintln!("real talk: saving the conversation: {e:#}");
    }
    let _ = state.worker.send(());
    if why != Why::Quit {
        chime(false);
        announce(app);
        changed(app);
        if kept {
            let app = app.clone();
            std::thread::spawn(move || say_saved(&app, current.id, why));
        }
    }
}

/// The notification after stopping. It waits a little for the last piece, so the English minutes are whole.
fn say_saved(app: &AppHandle, id: i64, why: Why) {
    let db = app.state::<Db>();
    let l = labels(&db);
    let get = || realtalk::get(&db.conn(), id).ok();
    if why == Why::Longest {
        if let Some(c) = get() {
            notify(app, &l.longest_title, &l.longest_body.replace("{length}", &l.length(c.ms)));
        }
        return;
    }
    for _ in 0..40 {
        if get().is_none_or(|c| c.state != "processing") {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let Some(c) = get() else { return };
    let spoke = l.length(c.english_ms.max(if c.english_ms >= realtalk::ENOUGH_ENGLISH_MS { 60_000 } else { 0 }));
    let body = if c.state == "processing" {
        l.spoke_so_far.replace("{n}", &spoke)
    } else if c.state == "short" {
        l.spoke_little.clone()
    } else {
        l.spoke.replace("{n}", &spoke)
    };
    let body = match why {
        Why::Microphone => format!("{} {body}", l.microphone_silent),
        Why::Disk => format!("{} {body}", l.could_not_save),
        _ => body,
    };
    notify(app, &l.saved.replace("{length}", &l.length(c.ms)), &body);
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("real talk: the notification: {e}");
    }
}

/// A short quiet sound: two notes rising on start, falling on stop.
fn chime(start: bool) {
    std::thread::spawn(move || {
        use rodio::Source;
        let Ok(mut sink) = rodio::DeviceSinkBuilder::open_default_sink() else { return };
        sink.log_on_drop(false);
        let player = rodio::Player::connect_new(sink.mixer());
        let notes = if start { [523.25, 783.99] } else { [783.99, 523.25] };
        for f in notes {
            player.append(rodio::source::SineWave::new(f).take_duration(Duration::from_millis(90)).fade_in(Duration::from_millis(15)).amplify(0.07));
        }
        player.sleep_until_end();
        // What the device still holds.
        std::thread::sleep(Duration::from_millis(100));
    });
}

pub fn now(app: &AppHandle) -> Option<Now> {
    let state = app.try_state::<Listening>()?;
    let (id, s) = {
        let current = state.current.lock().unwrap();
        let c = current.as_ref()?;
        let s = c.status.lock().unwrap().clone();
        (c.id, s)
    };
    let conn = app.state::<Db>();
    let conn = conn.conn();
    let english_ms = realtalk::get(&conn, id).map_or(0, |c| c.english_ms);
    Some(Now { conversation_id: id, ms: s.ms, english_ms, reviewed: realtalk_feedback::reviewed_so_far(&conn, id), paused: s.paused, silent: s.silent })
}

/// Eksigo is quitting: what has been heard is saved, to be written down next time.
pub fn quit(app: &AppHandle) {
    if app.try_state::<Listening>().is_some() {
        stop(app, Why::Quit);
    }
}

/// Asks for the microphone by opening it, and waits until sound comes: the system's question may be on screen.
pub fn allow_microphone(app: &AppHandle) -> anyhow::Result<()> {
    let recorder = Recorder::default();
    let (tx, rx) = mpsc::channel();
    // Nothing is written: a check the app quits in the middle of leaves no audio behind.
    recorder.listen(move |s| {
        let _ = tx.send(s.level > 0.0);
    })?;
    let began = std::time::Instant::now();
    let mut heard = false;
    while !heard && began.elapsed() < Duration::from_secs(30) {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(h) => heard = h,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    recorder.cancel();
    if !heard {
        return Err(anyhow::anyhow!(if cfg!(windows) {
            "Eksigo can't hear the microphone. Check that it's allowed in Settings › Privacy & security › Microphone and not muted, then try again."
        } else {
            "Eksigo can't hear the microphone. Check that it's allowed in System Settings › Privacy & Security › Microphone and not muted, then try again."
        }));
    }
    app.state::<Db>().set_setting(SET_UP, "1")?;
    Ok(())
}

/// (downloading, why it failed last).
pub fn download_state(app: &AppHandle) -> (bool, Option<String>) {
    let state = app.state::<Listening>();
    let error = state.download_error.lock().unwrap().clone();
    (state.downloading.load(Ordering::Relaxed), error)
}

/// Downloads the speech models Real Talk needs, in the background; progress arrives as `model-download` events.
pub fn prepare(app: &AppHandle) {
    if models_ready(app) || app.state::<Listening>().downloading.swap(true, Ordering::SeqCst) {
        return;
    }
    *app.state::<Listening>().download_error.lock().unwrap() = None;
    let app = app.clone();
    changed(&app);
    tauri::async_runtime::spawn(async move {
        let result = download_models(&app).await;
        let state = app.state::<Listening>();
        *state.download_error.lock().unwrap() = result.err().map(|e| format!("{e:#}"));
        state.downloading.store(false, Ordering::SeqCst);
        let _ = state.worker.send(());
        changed(&app);
    });
}

async fn download_models(app: &AppHandle) -> anyhow::Result<()> {
    let dir = transcribe::model_dir(app)?;
    for m in [models::find(models::DEFAULT)?, models::LANGUAGE] {
        let a = app.clone();
        let result = models::download(&dir, m, &AtomicBool::new(false), &move |p| drop(a.emit("model-download", p))).await;
        if let Err(e) = &result {
            let _ = app.emit("model-download", models::ModelProgress { id: m.id, received: 0, total: m.bytes, state: "failed", error: Some(format!("{e:#}")) });
        }
        result?;
    }
    Ok(())
}

fn load_ear(app: &AppHandle) -> anyhow::Result<WhisperEar> {
    let dir = transcribe::model_dir(app)?;
    let english = models::find(models::DEFAULT)?;
    tauri::async_runtime::block_on(download_models(app))?;
    let language = models::path(&dir, models::LANGUAGE);
    WhisperEar::load(&language, &models::path(&dir, english), english.id)
}

/// The worker: a pass whenever a piece is ready (or `retry` is asked), and once a minute besides.
fn write_down(app: AppHandle, wake: mpsc::Receiver<()>) {
    let mut ear: Option<WhisperEar> = None;
    let mut backlog = Backlog::default();
    loop {
        let db = app.state::<Db>();
        let Ok(data) = app.path().app_data_dir() else { return };
        match realtalk::work_through(&db, &data, &mut backlog, &mut ear, &|| load_ear(&app), &|| {
            changed(&app);
            let a = app.clone();
            tauri::async_runtime::spawn(async move { send_live(&a).await });
        }) {
            Ok(done) if !done.is_empty() => {
                // Time speaking counts towards the streak and Progress.
                let _ = app.emit("activity", ());
                changed(&app);
                let a = app.clone();
                tauri::async_runtime::spawn(async move { send_waiting(&a, false).await });
            }
            Ok(_) => {}
            Err(e) => eprintln!("real talk: writing down: {e:#}"),
        }
        // The models are let go between conversations.
        if app.state::<Listening>().current.lock().unwrap().is_none() {
            ear = None;
        }
        match wake.recv_timeout(Duration::from_secs(60)) {
            Ok(()) => while wake.try_recv().is_ok() {},
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Try again, on a conversation that couldn't be made ready: a pass now rather than within the minute.
pub fn retry(app: &AppHandle) {
    let _ = app.state::<Listening>().worker.send(());
}

/// Sends what has been written down of a conversation still going on. Whatever goes wrong is tried again later, and
/// said once listening has stopped.
async fn send_live(app: &AppHandle) {
    let db = app.state::<Db>();
    if ai::status(&db).using.is_none() {
        return;
    }
    let ids = realtalk_feedback::live(&db.conn(), &app.state::<Sending>()).unwrap_or_default();
    for id in ids {
        if realtalk_feedback::send(&db, &app.state::<Sending>(), &learner_language(&db), id, &|| changed(app)).await.is_err() {
            return;
        }
    }
}

/// Asks for the sentences of a finished conversation that weren't reviewed (realtalk_feedback.rs). The language comes
/// first: reading it takes the database too, and taking it twice at once would wait forever.
pub fn review_rest(db: &Db, id: i64) -> anyhow::Result<bool> {
    let lang = learner_language(db);
    realtalk_feedback::review_rest(&db.conn(), &lang, id)
}

/// Sends what is waiting for the AI. `starting`: also what was given up on until now.
pub async fn send_waiting(app: &AppHandle, starting: bool) {
    let db = app.state::<Db>();
    let ids = realtalk_feedback::to_send(&db.conn(), starting).unwrap_or_default();
    for id in ids {
        let lang = learner_language(&db);
        let result = realtalk_feedback::send(&db, &app.state::<Sending>(), &lang, id, &|| changed(app)).await;
        let _ = app.emit("ai", ai::status(&db));
        changed(app);
        // The rest would be refused the same way.
        if let Some(e) = result.err().filter(AiError::stops) {
            let rest = e.to_string();
            let _ = db.conn().execute("UPDATE conversations SET state = 'waiting', error = ?1 WHERE state = 'asking'", [rest]);
            changed(app);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the database itself, as the page's button does it: it once took it twice and hung the whole app.
    #[test]
    fn a_review_of_every_sentence_can_be_asked_for() {
        let db = Db::open_in_memory().unwrap();
        db.conn()
            .execute_batch(
                r#"INSERT INTO conversations (id, started_at, state, english_ms) VALUES (1, 100, 'done', 40000);
                   INSERT INTO utterances (conversation_id, piece_ms, start_ms, end_ms, text, words) VALUES (1, 0, 0, 900, 'We go home.', '[[0,300,"We"],[300,600,"go"],[600,900,"home."]]');"#,
            )
            .unwrap();
        assert!(review_rest(&db, 1).unwrap());
        assert!(!review_rest(&db, 1).unwrap(), "already waiting for the AI");
    }

    #[test]
    fn lengths_are_written_as_the_notification_says_them() {
        let l = Labels::default();
        assert_eq!(l.length(160 * 60_000), "2 h 40 min");
        assert_eq!(l.length(48 * 60_000 + 10_000), "48 min");
        assert_eq!(l.length(0), "0 min");
        // Labels saved by an older version, missing a text, still read.
        let some: Labels = serde_json::from_str(r#"{"stop": "停止"}"#).unwrap();
        assert_eq!((some.stop.as_str(), some.pause.as_str()), ("停止", "Pause"));
    }
}
