//! The speech models and the phrase translation models: which exist, which are on this computer, and downloading one. A download is checked
//! against the model's SHA-256 before it is used, and goes to a mirror when Hugging Face can't be reached.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::podcasts::HTTP;

pub struct Model {
    pub id: &'static str,
    /// What the learner sees: *Fast* or *Accurate*.
    pub name: &'static str,
    pub file: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    /// Not offered in v0.1.0 (ROADMAP.md: "Left out of v0.1.0").
    pub available: bool,
    /// Where the file is downloaded from, tried in turn: the file name is appended.
    pub sources: &'static [&'static str],
}

/// English-only models: learners practise English, and these are faster and more accurate at it.
pub const MODELS: &[Model] = &[
    Model {
        id: "base.en",
        name: "Fast",
        file: "ggml-base.en.bin",
        bytes: 147_964_211,
        sha256: "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002",
        available: true,
        sources: WHISPER,
    },
    Model {
        id: "small.en",
        name: "Accurate",
        file: "ggml-small.en.bin",
        bytes: 487_614_201,
        sha256: "",
        available: false,
        sources: WHISPER,
    },
];

pub const DEFAULT: &str = "base.en";

/// A small multilingual model, used only to tell which language each thing said in Real Talk is in (the English
/// models can't). Not one of the speech models offered: nothing is transcribed with it.
pub const LANGUAGE: &Model = &Model {
    id: "tiny",
    name: "Language detection",
    file: "ggml-tiny.bin",
    bytes: 77_691_713,
    sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
    available: true,
    sources: WHISPER,
};

/// Writes down what is said into a microphone button (voice_question.rs), in any language. Tested 2026-12-26 on spoken
/// questions in six languages: the *base* one of the same kind misheard too much of them.
pub const QUESTIONS: &Model = &Model {
    id: "small",
    name: "Spoken questions",
    file: "ggml-small-q5_1.bin",
    bytes: 190_085_487,
    sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    available: true,
    sources: WHISPER,
};

/// Takes over from `QUESTIONS` where it is fast enough (`voice_question::better`). Tested 2026-12-29 on Chinese
/// questions with English words in them: 33 of 36 right instead of 24. The *turbo* one was as good, but put odd
/// characters at the end.
pub const QUESTIONS_BETTER: &Model = &Model {
    id: "large-v3",
    name: "Spoken questions, more accurate",
    file: "ggml-large-v3-q5_0.bin",
    bytes: 1_081_140_203,
    sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1",
    available: true,
    sources: WHISPER,
};

const WHISPER: &[&str] = &[
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/",
    // A mirror that is reachable from mainland China, where huggingface.co is blocked.
    "https://hf-mirror.com/ggerganov/whisper.cpp/resolve/main/",
];

/// The phrase translation models (DESIGN.md, "Results"), run by the translator helper (translate.rs). Chosen
/// by testing on real episode phrases (2026-11-13); one is downloaded, by where the computer is set to.
pub const TRANSLATION: &[Model] = &[
    // Tencent's HY-MT 1.5, made for translation: the best of those tested at idioms and natural speech.
    // Its licence doesn't cover the EU, the UK or South Korea.
    Model {
        id: "hy-mt-1.5",
        name: "HY-MT 1.5",
        file: "HY-MT1.5-1.8B-Q4_K_M.gguf",
        bytes: 1_133_080_512,
        sha256: "4383ac0c3c8e476de98ff979c2a3f069f8c4fb385e7860cf2d28da896cc477c7",
        available: true,
        sources: &["https://huggingface.co/tencent/HY-MT1.5-1.8B-GGUF/resolve/main/", "https://hf-mirror.com/tencent/HY-MT1.5-1.8B-GGUF/resolve/main/"],
    },
    // Qwen 2.5 (Apache 2.0), for those places: a little weaker at idioms.
    Model {
        id: "qwen-2.5",
        name: "Qwen 2.5",
        file: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        bytes: 1_117_320_736,
        sha256: "6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e",
        available: true,
        sources: &["https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/", "https://hf-mirror.com/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/"],
    },
];

pub fn find(id: &str) -> Result<&'static Model> {
    MODELS.iter().chain(TRANSLATION).chain([LANGUAGE, QUESTIONS, QUESTIONS_BETTER]).find(|m| m.id == id).ok_or_else(|| anyhow!("unknown model {id}"))
}

pub fn path(dir: &Path, m: &Model) -> PathBuf {
    dir.join(m.file)
}

/// The model file, if it is on this computer and complete.
pub fn installed(dir: &Path, m: &Model) -> Option<PathBuf> {
    let p = path(dir, m);
    (std::fs::metadata(&p).ok()?.len() == m.bytes).then_some(p)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub bytes: u64,
    pub installed: bool,
    pub available: bool,
    pub path: String,
}

pub fn list(dir: &Path) -> Vec<ModelInfo> {
    MODELS
        .iter()
        .map(|m| ModelInfo {
            id: m.id,
            name: m.name,
            bytes: m.bytes,
            installed: installed(dir, m).is_some(),
            available: m.available,
            path: path(dir, m).display().to_string(),
        })
        .collect()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProgress {
    pub id: &'static str,
    pub received: u64,
    pub total: u64,
    /// "downloading", "done", "failed" or "cancelled".
    pub state: &'static str,
    pub error: Option<String>,
}

/// One download of each model at a time: the welcome, Settings and the transcriber can all ask for the speech model,
/// and two downloads into the same `.part` file damage each other.
static DOWNLOADING: LazyLock<Mutex<HashMap<&'static str, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);

/// Downloads a model into `dir`, carrying on where an earlier try stopped (the app was closed, the connection was
/// lost), trying each source in turn. `progress` hears about it five times a second. If the
/// model is already being downloaded, this waits for that download and uses its file (its progress goes out as
/// `model-download` events already).
pub async fn download(dir: &Path, m: &'static Model, cancel: &AtomicBool, progress: &(dyn Fn(ModelProgress) + Sync)) -> Result<PathBuf> {
    if let Some(p) = installed(dir, m) {
        return Ok(p);
    }
    let lock = DOWNLOADING.lock().unwrap().entry(m.id).or_default().clone();
    let _one = unless_cancelled(cancel, lock.lock()).await?;
    if let Some(p) = installed(dir, m) {
        return Ok(p);
    }
    std::fs::create_dir_all(dir)?;
    let part = part(dir, m);
    let mut last_err = anyhow!("no download source");
    for source in m.sources {
        loop {
            let resumed = part.exists();
            match fetch(dir, m, &format!("{source}{}", m.file), cancel, progress).await {
                Ok(p) => return Ok(p),
                Err(e) if cancel.load(Ordering::Relaxed) => return Err(e),
                Err(e) => last_err = e,
            }
            // What an earlier try had left didn't fit, and is gone now: the same source once more, from the start.
            if !resumed || part.exists() {
                break;
            }
        }
    }
    Err(last_err)
}

/// Waits for `what`, but not after `cancel` is set.
async fn unless_cancelled<T>(cancel: &AtomicBool, what: impl Future<Output = T>) -> Result<T> {
    let mut what = std::pin::pin!(what);
    loop {
        let done = tokio::time::timeout(Duration::from_millis(300), &mut what).await;
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        if let Ok(done) = done {
            return Ok(done);
        }
    }
}

fn part(dir: &Path, m: &Model) -> PathBuf {
    dir.join(format!("{}.part", m.file))
}

/// How much of the model an earlier try left in `part`, added to `hash`. 0 when there's nothing to carry on from.
async fn already_here(part: &Path, m: &Model, hash: &mut Sha256) -> u64 {
    let Ok(mut file) = tokio::fs::File::open(part).await else { return 0 };
    if !file.metadata().await.is_ok_and(|d| d.len() < m.bytes) {
        return 0;
    }
    let (mut read, mut piece) = (0, vec![0; 1 << 20]);
    loop {
        match file.read(&mut piece).await {
            Ok(0) => return read,
            Ok(n) => {
                hash.update(&piece[..n]);
                read += n as u64;
            }
            Err(_) => return 0,
        }
    }
}

/// Whether the server sends the rest from byte `from` on, not the whole file again.
fn carries_on(res: &reqwest::Response, from: u64) -> bool {
    let range = res.headers().get("content-range").and_then(|v| v.to_str().ok());
    res.status() == reqwest::StatusCode::PARTIAL_CONTENT && range.is_some_and(|r| r.starts_with(&format!("bytes {from}-")))
}

async fn fetch(dir: &Path, m: &'static Model, url: &str, cancel: &AtomicBool, progress: &(dyn Fn(ModelProgress) + Sync)) -> Result<PathBuf> {
    let part = part(dir, m);
    let mut hash = Sha256::new();
    let mut received = already_here(&part, m, &mut hash).await;
    let mut ask = HTTP.get(url);
    if received > 0 {
        ask = ask.header("Range", format!("bytes={received}-"));
    }
    let res = unless_cancelled(cancel, ask.send()).await?.context("The model's server can't be reached")?;
    if received > 0 && res.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        // The file there is shorter than what is here: another one.
        tokio::fs::remove_file(&part).await?;
    }
    let res = res.error_for_status()?;
    let mut file = if received > 0 && carries_on(&res, received) {
        tokio::fs::OpenOptions::new().append(true).open(&part).await?
    } else {
        // The whole file is coming, asked for or not.
        (hash, received) = (Sha256::new(), 0);
        tokio::fs::File::create(&part).await?
    };
    let mut stream = res.bytes_stream();
    let mut last = Instant::now() - Duration::from_secs(1);
    let report = |received, state, error: Option<String>| progress(ModelProgress { id: m.id, received, total: m.bytes, state, error });

    let mut keep = false;
    let result: Result<()> = async {
        while let Some(chunk) = unless_cancelled(cancel, stream.next()).await? {
            let chunk = match chunk {
                Ok(c) => c,
                Err(e) => {
                    file.flush().await?;
                    keep = true;
                    return Err(e).context("The download stopped partway");
                }
            };
            hash.update(&chunk);
            file.write_all(&chunk).await?;
            received += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(200) {
                last = Instant::now();
                report(received, "downloading", None);
            }
        }
        file.flush().await?;
        if received != m.bytes || hex::encode(hash.finalize()) != m.sha256 {
            bail!("The downloaded model is damaged; try again");
        }
        Ok(())
    }
    .await;
    drop(file);
    if let Err(e) = result {
        // What came before the connection was lost is good for the next try. Anything else (damaged, the disk is full,
        // cancelled) leaves nothing behind.
        if !keep {
            let _ = tokio::fs::remove_file(&part).await;
        }
        return Err(e);
    }
    let dest = path(dir, m);
    tokio::fs::rename(&part, &dest).await?;
    report(received, "done", None);
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_model_exists_and_is_offered() {
        let m = find(DEFAULT).unwrap();
        assert!(m.available && m.sha256.len() == 64);
        assert!(find("large").is_err());
    }

    #[test]
    fn the_language_model_is_multilingual_and_apart_from_the_speech_models() {
        assert_eq!(find("tiny").unwrap().file, "ggml-tiny.bin");
        assert_eq!(LANGUAGE.sha256.len(), 64);
        assert!(QUESTIONS.sha256.len() == 64 && QUESTIONS_BETTER.sha256.len() == 64);
        assert!(MODELS.iter().all(|m| [LANGUAGE, QUESTIONS, QUESTIONS_BETTER].iter().all(|o| o.id != m.id)), "never offered for transcribing");
    }

    #[test]
    fn a_partial_file_is_not_installed() {
        let dir = std::env::temp_dir().join(format!("eksigo-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let m = find(DEFAULT).unwrap();
        std::fs::write(path(&dir, m), b"half a model").unwrap();
        assert!(installed(&dir, m).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A second download of the same model waits for the first, then finds the file there instead of starting over
    /// into the same `.part` file.
    #[tokio::test]
    async fn a_second_download_waits_for_the_first() {
        let dir = std::env::temp_dir().join(format!("eksigo-models-wait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let m = find(DEFAULT).unwrap();
        let lock = DOWNLOADING.lock().unwrap().entry(m.id).or_default().clone();
        let held = lock.lock().await;
        let d = dir.clone();
        let second = tokio::spawn(async move { download(&d, m, &AtomicBool::new(false), &|_| {}).await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!second.is_finished(), "it waits");
        // The first one finishes (a file of the model's size, made without downloading anything).
        std::fs::File::create(path(&dir, m)).unwrap().set_len(m.bytes).unwrap();
        drop(held);
        assert_eq!(second.await.unwrap().unwrap(), path(&dir, m));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// From here on the server below has nothing.
    const TOO_FAR: usize = 2_999_999;

    /// A server that has `body` and can send the rest of it from a byte on; the first answer breaks off halfway.
    fn a_server_that_hangs_up_once(body: Vec<u8>) -> (String, Arc<Mutex<Vec<usize>>>) {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.bin", server.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let from = asked.clone();
        std::thread::spawn(move || {
            for (n, stream) in server.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap).take_while(|l| !l.is_empty());
                let start: usize = lines.filter_map(|l| l.to_lowercase().strip_prefix("range: bytes=")?.trim_end_matches('-').parse().ok()).last().unwrap_or(0);
                from.lock().unwrap().push(start);
                if start == TOO_FAR {
                    write!(stream, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                let (status, rest) = (if start > 0 { "206 Partial Content" } else { "200 OK" }, &body[start..]);
                let range = format!("Content-Range: bytes {start}-{}/{}", body.len() - 1, body.len());
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{range}\r\nConnection: close\r\n\r\n", rest.len()).unwrap();
                stream.write_all(if n == 0 { &rest[..rest.len() / 2] } else { rest }).unwrap();
            }
        });
        (url, asked)
    }

    #[tokio::test]
    async fn cancelling_ends_a_wait() {
        let cancel = AtomicBool::new(false);
        assert_eq!(unless_cancelled(&cancel, async { 1 }).await.unwrap(), 1);
        let stop = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            cancel.store(true, Ordering::Relaxed);
        };
        let (waited, ()) = tokio::join!(unless_cancelled(&cancel, std::future::pending::<()>()), stop);
        assert!(waited.is_err());
    }

    #[tokio::test]
    async fn a_download_that_broke_off_carries_on() {
        let dir = std::env::temp_dir().join(format!("eksigo-models-rest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let body: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let sha256: &'static str = hex::encode(Sha256::digest(&body)).leak();
        let m: &'static Model = Box::leak(Box::new(Model { id: "rest", name: "", file: "rest.bin", bytes: body.len() as u64, sha256, available: false, sources: &[] }));
        let (url, asked) = a_server_that_hangs_up_once(body.clone());
        let never = AtomicBool::new(false);
        let go = || fetch(&dir, m, &url, &never, &|_| {});
        let part = dir.join("rest.bin.part");

        assert!(go().await.is_err());
        let kept = std::fs::metadata(&part).unwrap().len() as usize;
        assert!(kept > 0 && kept <= body.len() / 2, "{kept}");
        assert_eq!(std::fs::read(go().await.unwrap()).unwrap(), body);
        assert_eq!(*asked.lock().unwrap(), [0, kept]);

        // What is left of something else: noticed at the end, and the same source is asked for all of it.
        std::fs::remove_file(path(&dir, m)).unwrap();
        std::fs::write(&part, vec![9; 1000]).unwrap();
        let source: &'static str = url.strip_suffix("model.bin").unwrap().to_string().leak();
        let m: &'static Model = Box::leak(Box::new(Model { sources: Box::leak(Box::new([source])), ..*m }));
        assert_eq!(std::fs::read(download(&dir, m, &never, &|_| {}).await.unwrap()).unwrap(), body);
        assert_eq!(asked.lock().unwrap()[2..], [1000, 0]);
        // The same when the server has less than that.
        std::fs::remove_file(path(&dir, m)).unwrap();
        std::fs::write(&part, vec![9; TOO_FAR]).unwrap();
        assert_eq!(std::fs::read(download(&dir, m, &never, &|_| {}).await.unwrap()).unwrap(), body);
        assert_eq!(asked.lock().unwrap()[4..], [TOO_FAR, 0]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Downloads the real model and checks it: `cargo test -- --ignored downloads_the_model`. Another one with
    /// EKSIGO_TEST_MODEL_ID; stopped halfway, it goes on the next time with the same EKSIGO_TEST_DIR.
    #[tokio::test]
    #[ignore = "downloads 148 MB"]
    async fn downloads_the_model() {
        let dir = std::env::var("EKSIGO_TEST_DIR").map_or_else(|_| std::env::temp_dir().join(format!("eksigo-model-dl-{}", std::process::id())), PathBuf::from);
        let m = find(&std::env::var("EKSIGO_TEST_MODEL_ID").unwrap_or(DEFAULT.into())).unwrap();
        let reports = std::sync::Mutex::new(0);
        let t = std::time::Instant::now();
        let p = download(&dir, m, &AtomicBool::new(false), &|_| *reports.lock().unwrap() += 1).await.unwrap();
        println!("downloaded and checked in {:?} with {} progress reports", t.elapsed(), reports.lock().unwrap());
        assert_eq!(installed(&dir, m), Some(p));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
