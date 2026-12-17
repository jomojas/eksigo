//! Which whisper.cpp build runs here: Metal on Mac, the CPU elsewhere. The transcription itself is in transcribe.rs.

use std::sync::atomic::{AtomicBool, Ordering};

/// Setting `EKSIGO_WHISPER_CPU=1` turns the GPU off, to measure what a computer without one would get.
pub fn force_cpu() -> bool {
    std::env::var("EKSIGO_WHISPER_CPU").is_ok_and(|v| v == "1")
}

pub fn backend() -> &'static str {
    if cfg!(target_os = "macos") && !force_cpu() { "Metal" } else { "CPU" }
}

/// Set by the app. The speed test and the tests end with their own exit code instead.
pub static IN_APP: AtomicBool = AtomicBool::new(false);

/// On Mac, whisper.cpp aborts a program that ends while a speech model is loaded, and "Eksigo quit unexpectedly" comes
/// up after quitting, or after restarting for an update. So the app ends before whisper.cpp tidies up: what was
/// learned is saved by then. Called before the first model is loaded.
pub fn quit_quietly() {
    #[cfg(target_os = "macos")]
    if IN_APP.load(Ordering::Relaxed) {
        extern "C" fn end() {
            unsafe { libc::_exit(0) }
        }
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // This makes whisper.cpp find the GPU. What is registered last runs first, so `end` must come after it.
            whisper_rs::print_system_info();
            unsafe { libc::atexit(end) };
        });
    }
}

pub fn threads() -> i32 {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8) as i32
}
