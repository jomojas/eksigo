//! Eksigo in the menu bar (macOS) or system tray (Windows), once Real Talk has been used (design D27). While it
//! listens the icon is a red dot with the minutes, and the menu has the time, Stop and Pause; otherwise Start
//! listening. Always: Open Eksigo and Quit Eksigo, since closing the window leaves Eksigo running here.
//!
//! Everything here happens on the main thread (`refresh` hops there), so nothing ever waits on it while holding the
//! recorder.

use std::sync::Mutex;

use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{TrayIcon, TrayIconBuilder},
    AppHandle, Manager, Wry,
};

use crate::{
    db::Db,
    listening::{self, Labels, Listening, Now},
};

const ID: &str = "eksigo";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Idle,
    Listening,
    Paused,
}

struct Shown {
    tray: TrayIcon,
    mode: Mode,
    labels: Labels,
    /// The lines that change while listening: the time and the English so far.
    lines: Option<(MenuItem<Wry>, MenuItem<Wry>)>,
    minutes: i64,
}

#[derive(Default)]
pub struct Tray(Mutex<Option<Shown>>);

/// Whether the icon is there, so closing the window can leave Eksigo running behind it.
pub fn shown(app: &AppHandle) -> bool {
    app.try_state::<Tray>().is_some_and(|t| t.0.lock().unwrap().is_some())
}

/// Brings the icon and its menu up to date, making it the first time.
pub fn refresh(app: &AppHandle) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(e) = update(&a) {
            eprintln!("the tray: {e}");
        }
    });
}

fn clock(ms: i64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn menu(app: &AppHandle, mode: Mode, l: &Labels) -> tauri::Result<(Menu<Wry>, Option<(MenuItem<Wry>, MenuItem<Wry>)>)> {
    let taken = app.state::<Listening>().shortcut_failed.load(std::sync::atomic::Ordering::Relaxed);
    let key = (!taken).then_some(listening::SHORTCUT);
    let item = |id: &str, text: &str, key: Option<&str>| MenuItem::with_id(app, id, text, true, key);
    let line = |text: &str| MenuItem::new(app, text, false, None::<&str>);
    let menu = Menu::new(app)?;
    let mut lines = None;
    if mode == Mode::Idle {
        menu.append(&item("rt-start", &l.start, key)?)?;
    } else {
        let time = line("0:00:00")?;
        let english = line("")?;
        menu.append(&line(if mode == Mode::Paused { &l.paused } else { &l.listening })?)?;
        menu.append(&time)?;
        menu.append(&english)?;
        menu.append(&line(&l.stops_at)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        menu.append(&item("rt-stop", &l.stop, key)?)?;
        if mode == Mode::Paused {
            menu.append(&item("rt-resume", &l.resume, None)?)?;
        } else {
            menu.append(&item("rt-pause", &l.pause, None)?)?;
        }
        lines = Some((time, english));
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&item("rt-open", &l.open, None)?)?;
    menu.append(&item("rt-quit", &l.quit, None)?)?;
    Ok((menu, lines))
}

fn update(app: &AppHandle) -> tauri::Result<()> {
    let Some(state) = app.try_state::<Tray>() else { return Ok(()) };
    let now: Option<Now> = listening::now(app);
    let labels = listening::labels(&app.state::<Db>());
    let mode = match &now {
        None => Mode::Idle,
        Some(n) if n.paused => Mode::Paused,
        Some(_) => Mode::Listening,
    };
    let minutes = now.as_ref().map_or(-1, |n| n.ms / 60_000);
    let mut shown = state.0.lock().unwrap();
    if shown.is_none() {
        if mode == Mode::Idle && !listening::used(&app.state::<Db>()) {
            return Ok(());
        }
        let tray = TrayIconBuilder::with_id(ID)
            .tooltip("Eksigo")
            .on_menu_event(|app, event| chosen(app, event.id().as_ref()))
            .build(app)?;
        // `mode` and `minutes` unlike any real ones, so everything is drawn below.
        *shown = Some(Shown { tray, mode: Mode::Paused, labels: Labels { start: String::new(), ..Labels::default() }, lines: None, minutes: i64::MIN });
    }
    let s = shown.as_mut().expect("made above");
    let redraw = s.mode != mode || s.labels != labels;
    if redraw {
        let (menu, lines) = menu(app, mode, &labels)?;
        s.tray.set_menu(Some(menu))?;
        s.lines = lines;
    }
    if let (Some((time, english)), Some(n)) = (&s.lines, &now) {
        time.set_text(clock(n.ms))?;
        english.set_text(labels.english_so_far.replace("{n}", &labels.length(n.english_ms)))?;
    }
    if redraw || s.minutes != minutes {
        draw(app, &s.tray, mode, minutes, &labels)?;
        s.minutes = minutes;
    }
    s.mode = mode;
    s.labels = labels;
    Ok(())
}

fn chosen(app: &AppHandle, id: &str) {
    match id {
        "rt-start" | "rt-stop" => listening::toggle(app),
        "rt-pause" => listening::pause(app, true),
        "rt-resume" => listening::pause(app, false),
        "rt-open" => listening::open(app, None),
        "rt-quit" => app.exit(0),
        _ => {}
    }
}

/// The red dot and the minutes. The Mac writes the minutes beside the icon; a Windows tray icon has no room for
/// text beside it, so they are drawn in the dot.
fn draw(app: &AppHandle, tray: &TrayIcon, mode: Mode, minutes: i64, labels: &Labels) -> tauri::Result<()> {
    let tooltip = match mode {
        Mode::Idle => "Eksigo".to_string(),
        Mode::Listening => format!("{} · {}", labels.listening, labels.length(minutes * 60_000)),
        Mode::Paused => format!("{} · {}", labels.paused, labels.length(minutes * 60_000)),
    };
    tray.set_tooltip(Some(tooltip))?;
    let mac = cfg!(target_os = "macos");
    if mode == Mode::Idle {
        // Windows shows the app's own icon; the Mac's menu bar wants a plain shape it can colour itself.
        let icon = if mac { Some(bubble()) } else { app.default_window_icon().cloned() };
        tray.set_icon(icon)?;
    } else {
        let colour = if mode == Mode::Paused { [138, 143, 152] } else { [235, 69, 69] };
        let icon = if mac { dot(colour, 11.0, None) } else { dot(colour, 16.0, Some(minutes)) };
        tray.set_icon(Some(icon))?;
    }
    if mac {
        tray.set_icon_as_template(mode == Mode::Idle)?;
        let title = (mode != Mode::Idle).then(|| labels.length(minutes * 60_000));
        tray.set_title(Some(title.unwrap_or_default()))?;
    }
    Ok(())
}

const SIZE: usize = 32;

/// 3×5 digits, a row to three bits.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

fn dot(colour: [u8; 3], radius: f32, number: Option<i64>) -> Image<'static> {
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let centre = SIZE as f32 / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = ((x as f32 + 0.5 - centre).powi(2) + (y as f32 + 0.5 - centre).powi(2)).sqrt();
            let alpha = ((radius - d + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            rgba[(y * SIZE + x) * 4..][..4].copy_from_slice(&[colour[0], colour[1], colour[2], alpha]);
        }
    }
    if let Some(n) = number {
        let digits: Vec<usize> = n.clamp(0, 999).to_string().bytes().map(|b| (b - b'0') as usize).collect();
        // Twice the size, or smaller across for three digits.
        let (wide, tall, gap) = if digits.len() < 3 { (3, 3, 2) } else { (2, 3, 1) };
        let width = digits.len() * 3 * wide + (digits.len() - 1) * gap;
        let (left, top) = ((SIZE - width) / 2, (SIZE - 5 * tall) / 2);
        for (i, &digit) in digits.iter().enumerate() {
            for (row, bits) in DIGITS[digit].iter().enumerate() {
                for column in 0..3 {
                    if bits & (4 >> column) == 0 {
                        continue;
                    }
                    for dy in 0..tall {
                        for dx in 0..wide {
                            let x = left + i * (3 * wide + gap) + column * wide + dx;
                            let y = top + row * tall + dy;
                            rgba[(y * SIZE + x) * 4..][..4].copy_from_slice(&[255; 4]);
                        }
                    }
                }
            }
        }
    }
    Image::new_owned(rgba, SIZE as u32, SIZE as u32)
}

/// A speech bubble, black on clear, for the Mac's menu bar.
fn bubble() -> Image<'static> {
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let ring = (((px - 17.0).powi(2) + (py - 15.0).powi(2)).sqrt() - 11.0).abs();
            // The tail, down to the bottom left.
            let (ax, ay, bx, by) = (9.0, 23.0, 5.0, 28.0);
            let t = (((px - ax) * (bx - ax) + (py - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2))).clamp(0.0, 1.0);
            let tail = ((px - ax - t * (bx - ax)).powi(2) + (py - ay - t * (by - ay)).powi(2)).sqrt();
            let alpha = ((2.0 - ring.min(tail)).clamp(0.0, 1.0) * 255.0) as u8;
            rgba[(y * SIZE + x) * 4 + 3] = alpha;
        }
    }
    Image::new_owned(rgba, SIZE as u32, SIZE as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_minutes_fit_in_the_icon() {
        for n in [0, 7, 48, 180] {
            let icon = dot([235, 69, 69], 16.0, Some(n));
            assert_eq!(icon.rgba().len(), SIZE * SIZE * 4);
            assert!(icon.rgba().chunks(4).any(|p| p == [255; 4]), "digits drawn for {n}");
        }
        assert_eq!(bubble().width(), SIZE as u32);
    }
}
