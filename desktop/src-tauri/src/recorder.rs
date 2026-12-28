//! Recording the learner's voice from the microphone, for Speak and Real Talk (DESIGN.md section 2). One recording at
//! a time per recorder; pausing keeps it one recording. The microphone's audio is made mono, resampled to
//! Whisper's 16 kHz a few seconds at a time and written straight to a WAV file, so a long recording never sits in
//! memory and a crash loses at most the last few seconds.
//!
//! 16 kHz mono 16-bit PCM is about 1.9 MB a minute: small enough to keep, and what Whisper and the player read
//! without any further step.

use std::{
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

use anyhow::{anyhow, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SampleFormat, SizedSample,
};
use serde::Serialize;

use crate::audio::{self, WHISPER_RATE};

/// The audio is resampled and written in blocks this long.
const BLOCK_S: usize = 2;
/// Silence for this long from the start, with not one sample above zero, means the system gives Eksigo no sound:
/// usually the microphone permission was refused.
const SILENT_AFTER_MS: i64 = 2_500;

/// What the recording page shows, about ten times a second.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Recorded so far, pauses left out.
    pub ms: i64,
    /// How loud the last tenth of a second was, 0 to 1, for the moving bars.
    pub level: f32,
    pub paused: bool,
    /// Nothing at all has come from the microphone: it is probably not allowed (or muted).
    pub silent: bool,
    /// What was heard can't be saved (a full disk).
    pub failed: bool,
}

/// Where the sound goes as it comes: one WAV file (Speak), or a piece after another (Real Talk).
pub trait Output {
    /// 16 kHz mono samples.
    fn write(&mut self, samples: &[f32]) -> Result<()>;
    /// Keeps what was recorded and returns its length in ms.
    fn finish(self: Box<Self>) -> Result<i64>;
    /// Throws away what isn't finished.
    fn discard(self: Box<Self>);
    /// Keeps what was saved before writing failed, and returns its length in ms; an error when nothing can be kept.
    fn salvage(self: Box<Self>) -> Result<i64>;
    /// Whether it hears what is `Private`: only the output that holds it does.
    fn private(&self) -> bool {
        false
    }
    /// The microphone went off by itself, and `finish` is still to come: nothing private is being said any more.
    fn microphone_off(&mut self) {}
}

/// One WAV file.
struct OneFile {
    writer: WavWriter,
    path: PathBuf,
}

impl Output for OneFile {
    fn write(&mut self, samples: &[f32]) -> Result<()> {
        self.writer.write(samples)
    }

    fn finish(self: Box<Self>) -> Result<i64> {
        // When the last of it can't be saved, what was saved before it is kept.
        self.writer.finish().or_else(|e| match repair(&self.path) {
            Ok(ms) if ms > 0 => Ok(ms),
            Ok(_) => {
                let _ = std::fs::remove_file(&self.path);
                Err(e)
            }
            // It may still hold the recording: looked at again on the next start.
            Err(_) => Err(e),
        })
    }

    fn discard(self: Box<Self>) {
        drop(self.writer);
        let _ = std::fs::remove_file(&self.path);
    }

    fn salvage(self: Box<Self>) -> Result<i64> {
        let path = self.path.clone();
        drop(self.writer);
        // Only the sizes at the start of the file are written again, which needs no more room.
        repair(&path)
    }
}

/// How many things are being said that no recording may hear.
static PRIVATE: AtomicUsize = AtomicUsize::new(0);
/// When the last of them was over.
static PRIVATE_ENDED: Mutex<Option<Instant>> = Mutex::new(None);
/// Another microphone stream hands over its sound a moment later: its last words are left out too.
const PRIVATE_TAIL: Duration = Duration::from_millis(300);

/// While one exists, what is said is for the recorder whose output holds it: any other recording (Real Talk
/// listening in the background) leaves it out. It ends once the microphone is off.
pub struct Private(());

impl Private {
    pub fn begin() -> Self {
        PRIVATE.fetch_add(1, Ordering::SeqCst);
        Private(())
    }

    pub fn now() -> bool {
        PRIVATE.load(Ordering::SeqCst) > 0 || PRIVATE_ENDED.lock().is_ok_and(|e| e.is_some_and(|e| e.elapsed() < PRIVATE_TAIL))
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        if let Ok(mut ended) = PRIVATE_ENDED.lock() {
            *ended = Some(Instant::now());
        }
        PRIVATE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Nowhere: for finding out whether the microphone gives sound, without any of it reaching the disk.
struct Nowhere;

impl Output for Nowhere {
    fn write(&mut self, _: &[f32]) -> Result<()> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<i64> {
        Ok(0)
    }

    fn discard(self: Box<Self>) {}

    fn salvage(self: Box<Self>) -> Result<i64> {
        Ok(0)
    }
}

/// A finished recording.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Recorded {
    pub path: PathBuf,
    pub ms: i64,
}

enum Cmd {
    Pause(bool),
    /// Finish and keep the file.
    Stop(mpsc::Sender<Result<Recorded>>),
    /// Finish and delete the file.
    Cancel,
}

enum State {
    Starting { cancelled: bool },
    Recording(mpsc::Sender<Cmd>),
}

/// Clears `State::Starting` if `Recorder::start` exits before reaching `State::Recording`.
struct StartingGuard<'a>(&'a Mutex<Option<State>>);

impl Drop for StartingGuard<'_> {
    fn drop(&mut self) {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*slot, Some(State::Starting { .. })) {
            *slot = None;
        }
    }
}

/// The recording under way, if any.
#[derive(Default)]
pub struct Recorder(Mutex<Option<State>>);

impl Recorder {
    /// Starts recording into `path` (a new WAV file). `on_status` is told how it goes, about ten times a second.
    /// Fails at once when a recording is already under way, or when there is no microphone or it can't be opened.
    pub fn start(&self, path: PathBuf, on_status: impl Fn(Status) + Send + 'static) -> Result<()> {
        let file = path.clone();
        let open = move || WavWriter::create(&file).map(|writer| Box::new(OneFile { writer, path: file }) as Box<dyn Output>);
        self.start_into(path, open, None, on_status)
    }

    /// Opens the microphone and tells how it goes, keeping nothing. `cancel` ends it.
    pub fn listen(&self, on_status: impl Fn(Status) + Send + 'static) -> Result<()> {
        self.start_into(PathBuf::new(), || Ok(Box::new(Nowhere) as Box<dyn Output>), None, on_status)
    }

    /// As `start`, into whatever `open` makes (made on the recording thread, once the microphone is open). `path` is
    /// what `stop` hands back. After `longest` the microphone goes off by itself, whether or not any sound came or the
    /// page still answers; `stop` then hands back what there is.
    pub fn start_into(
        &self,
        path: PathBuf,
        open: impl FnOnce() -> Result<Box<dyn Output>> + Send + 'static,
        longest: Option<Duration>,
        on_status: impl Fn(Status) + Send + 'static,
    ) -> Result<()> {
        {
            let mut slot = self.0.lock().unwrap();
            if slot.is_some() {
                return Err(anyhow!("A recording is already under way."));
            }
            *slot = Some(State::Starting { cancelled: false });
        }
        let _guard = StartingGuard(&self.0);
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        std::thread::Builder::new()
            .name("eksigo-record".into())
            .spawn(move || {
                // The stream lives and dies on this thread: on some systems it can't be moved between threads.
                let opened = open_microphone();
                let (stream, input) = match opened {
                    Ok(x) => x,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let output = match open() {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                input.private.store(output.private(), Ordering::Relaxed);
                if let Err(e) = stream.play() {
                    let _ = ready_tx.send(Err(microphone_error(e)));
                    return;
                }
                let _ = ready_tx.send(Ok(()));
                run(stream, input, output, &path, rx, longest, on_status);
            })
            .context("starting the recording")?;
        ready_rx.recv().unwrap_or_else(|_| Err(anyhow!("The recording couldn't start.")))?;
        let mut slot = self.0.lock().unwrap();
        match *slot {
            Some(State::Starting { cancelled: false }) => {
                *slot = Some(State::Recording(tx));
                Ok(())
            }
            _ => {
                *slot = None;
                let _ = tx.send(Cmd::Cancel);
                Err(anyhow!("The recording was cancelled."))
            }
        }
    }

    pub fn pause(&self, paused: bool) {
        if let Some(State::Recording(tx)) = self.0.lock().unwrap().as_ref() {
            let _ = tx.send(Cmd::Pause(paused));
        }
    }

    /// Finishes the recording and returns it.
    pub fn stop(&self) -> Result<Recorded> {
        let tx = {
            let mut slot = self.0.lock().unwrap();
            match slot.as_ref() {
                Some(State::Recording(_)) => match slot.take() {
                    Some(State::Recording(tx)) => tx,
                    _ => unreachable!(),
                },
                _ => return Err(anyhow!("Nothing is being recorded.")),
            }
        };
        let (done_tx, done_rx) = mpsc::channel();
        tx.send(Cmd::Stop(done_tx)).map_err(|_| anyhow!("The recording stopped unexpectedly."))?;
        done_rx.recv().map_err(|_| anyhow!("The recording stopped unexpectedly."))?
    }

    /// Stops any recording and deletes it.
    pub fn cancel(&self) {
        let mut slot = self.0.lock().unwrap();
        match slot.as_mut() {
            Some(State::Starting { cancelled }) => *cancelled = true,
            Some(State::Recording(_)) => {
                if let Some(State::Recording(tx)) = slot.take() {
                    let _ = tx.send(Cmd::Cancel);
                }
            }
            None => {}
        }
    }
}

/// What the microphone callback hands over: mono samples at the device's rate.
struct Input {
    rate: u32,
    samples: Arc<Mutex<Vec<f32>>>,
    paused: Arc<AtomicBool>,
    /// This recording is the private one.
    private: Arc<AtomicBool>,
}

fn microphone_error(e: impl std::fmt::Display) -> anyhow::Error {
    let m = e.to_string();
    if m.to_lowercase().contains("permission") || m.to_lowercase().contains("denied") {
        anyhow!(if cfg!(windows) {
            "Eksigo isn't allowed to use the microphone. Allow it in Settings › Privacy & security › Microphone, then try again."
        } else {
            "Eksigo isn't allowed to use the microphone. Allow it in System Settings › Privacy & Security › Microphone, then try again."
        })
    } else {
        anyhow!("The microphone couldn't be opened ({m}).")
    }
}

fn open_microphone() -> Result<(cpal::Stream, Input)> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or_else(|| anyhow!("No microphone was found. Connect one and try again."))?;
    let config = device.default_input_config().map_err(microphone_error)?;
    let channels = config.channels().max(1) as usize;
    let rate = config.sample_rate();
    let samples = Arc::new(Mutex::new(Vec::<f32>::new()));
    let paused = Arc::new(AtomicBool::new(false));
    let private = Arc::new(AtomicBool::new(false));
    let format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.into();
    let (s, p, own) = (samples.clone(), paused.clone(), private.clone());
    let deaf = move || p.load(Ordering::Relaxed) || (Private::now() && !own.load(Ordering::Relaxed));
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, stream_config, channels, s, deaf),
        SampleFormat::I16 => build::<i16>(&device, stream_config, channels, s, deaf),
        SampleFormat::I32 => build::<i32>(&device, stream_config, channels, s, deaf),
        SampleFormat::U16 => build::<u16>(&device, stream_config, channels, s, deaf),
        SampleFormat::I8 => build::<i8>(&device, stream_config, channels, s, deaf),
        SampleFormat::U8 => build::<u8>(&device, stream_config, channels, s, deaf),
        other => return Err(anyhow!("The microphone gives sound in a form Eksigo can't read ({other}).")),
    }?;
    Ok((stream, Input { rate, samples, paused, private }))
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, channels: usize, out: Arc<Mutex<Vec<f32>>>, deaf: impl Fn() -> bool + Send + 'static) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                if deaf() {
                    return;
                }
                let mut buf = out.lock().unwrap();
                mix_down(data, channels, &mut buf);
            },
            |e| eprintln!("microphone: {e}"),
            None,
        )
        .map_err(microphone_error)
}

/// Interleaved frames of `channels` samples, averaged to one channel.
fn mix_down<T>(data: &[T], channels: usize, out: &mut Vec<f32>)
where
    T: SizedSample,
    f32: FromSample<T>,
{
    for frame in data.chunks(channels) {
        let sum: f32 = frame.iter().map(|s| s.to_sample::<f32>()).sum();
        out.push(sum / frame.len() as f32);
    }
}

fn run(
    stream: cpal::Stream,
    input: Input,
    mut output: Box<dyn Output>,
    path: &Path,
    rx: mpsc::Receiver<Cmd>,
    longest: Option<Duration>,
    on_status: impl Fn(Status),
) {
    let mut pending: Vec<f32> = Vec::new();
    let block = input.rate as usize * BLOCK_S;
    let mut paused = false;
    let mut heard_any = false;
    let mut level = 0f32;
    let mut failed: Option<anyhow::Error> = None;
    let mut stream = Some(stream);
    // Time recorded comes from the samples received, so it is right even when the thread is late.
    let mut received: usize = 0;
    let started = Instant::now();
    let finish = |output: &mut Box<dyn Output>, pending: &mut Vec<f32>, failed: &mut Option<anyhow::Error>| {
        if !pending.is_empty() && failed.is_none() {
            if let Err(e) = audio::resample(std::mem::take(pending), input.rate, WHISPER_RATE).and_then(|s| output.write(&s)) {
                *failed = Some(e);
            }
        }
    };
    loop {
        let cmd = rx.recv_timeout(Duration::from_millis(100));
        let fresh = std::mem::take(&mut *input.samples.lock().unwrap());
        if !fresh.is_empty() {
            let peak = fresh.iter().fold(0f32, |m, s| m.max(s.abs()));
            heard_any |= peak > 0.0;
            level = peak.min(1.0);
            received += fresh.len();
            pending.extend(fresh);
        } else if paused {
            level = 0.0;
        }
        if pending.len() >= block && failed.is_none() {
            let piece: Vec<f32> = pending.drain(..block).collect();
            if let Err(e) = audio::resample(piece, input.rate, WHISPER_RATE).and_then(|s| output.write(&s)) {
                failed = Some(e);
                // Nothing more can be saved, so nothing more is heard.
                stream = None;
                pending = Vec::new();
            }
        }
        let mut ms = (received as i64 * 1000) / input.rate.max(1) as i64;
        if let Some(l) = longest.filter(|l| started.elapsed() >= *l) {
            if stream.take().is_some() {
                output.microphone_off();
            }
            ms = ms.max(l.as_millis() as i64);
        }
        match cmd {
            Ok(Cmd::Pause(p)) => {
                paused = p;
                input.paused.store(p, Ordering::Relaxed);
            }
            Ok(Cmd::Stop(done)) => {
                input.paused.store(true, Ordering::Relaxed);
                drop(stream.take());
                pending.extend(std::mem::take(&mut *input.samples.lock().unwrap()));
                finish(&mut output, &mut pending, &mut failed);
                let result = match failed {
                    Some(e) => match output.salvage() {
                        Ok(ms) if ms > 0 => Ok(Recorded { path: path.to_path_buf(), ms }),
                        Ok(_) => {
                            let _ = std::fs::remove_file(path);
                            Err(e.context("saving the recording"))
                        }
                        Err(_) => Err(e.context("saving the recording")),
                    },
                    None => output.finish().map(|ms| Recorded { path: path.to_path_buf(), ms }),
                };
                let _ = done.send(result);
                return;
            }
            Ok(Cmd::Cancel) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                drop(stream.take());
                output.discard();
                return;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let silent = failed.is_none() && !heard_any && (output.private() || !Private::now()) && (ms >= SILENT_AFTER_MS || (received == 0 && !paused && started.elapsed().as_millis() as i64 >= SILENT_AFTER_MS));
        on_status(Status { ms, level, paused, silent, failed: failed.is_some() });
    }
}

// ---------- the WAV file ----------

/// 16 kHz mono 16-bit PCM, written as it comes; the sizes in the header are filled in at the end.
pub struct WavWriter {
    out: BufWriter<File>,
    samples: u32,
}

impl WavWriter {
    pub fn create(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut out = BufWriter::new(File::create(path).with_context(|| format!("creating {}", path.display()))?);
        out.write_all(&header(0))?;
        Ok(WavWriter { out, samples: 0 })
    }

    /// Hands what was written to the system, so a crash doesn't lose it.
    pub fn flush(&mut self) -> Result<()> {
        Ok(self.out.flush()?)
    }

    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            bytes.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
        }
        self.out.write_all(&bytes)?;
        self.samples = self.samples.saturating_add(samples.len() as u32);
        Ok(())
    }

    /// Completes the header and returns the length in ms.
    pub fn finish(mut self) -> Result<i64> {
        self.out.seek(SeekFrom::Start(0))?;
        self.out.write_all(&header(self.samples))?;
        self.out.flush()?;
        Ok(self.samples as i64 * 1000 / WHISPER_RATE as i64)
    }
}

fn header(samples: u32) -> [u8; 44] {
    let data = samples.saturating_mul(2);
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&data.saturating_add(36).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    h[24..28].copy_from_slice(&WHISPER_RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(WHISPER_RATE * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

/// Fills in the sizes of a WAV file this app was still writing when it quit; returns its length in ms.
pub fn repair(path: &Path) -> Result<i64> {
    let mut file = File::options().write(true).open(path)?;
    let samples = (file.metadata()?.len().saturating_sub(44) / 2).min(u32::MAX as u64) as u32;
    file.write_all(&header(samples))?;
    Ok(samples as i64 * 1000 / WHISPER_RATE as i64)
}

/// The loudness of a recording over its length, `bars` values from 0 to 1, for the picture of it on the page.
pub fn waveform(path: &Path, bars: usize) -> Result<Vec<f32>> {
    let (samples, _) = audio::decode_mono(path)?;
    Ok(peaks(&samples, bars))
}

fn peaks(samples: &[f32], bars: usize) -> Vec<f32> {
    if samples.is_empty() || bars == 0 {
        return Vec::new();
    }
    let per = samples.len().div_ceil(bars);
    let raw: Vec<f32> = samples.chunks(per).map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let top = raw.iter().cloned().fold(0f32, f32::max);
    if top <= 0.0 {
        return vec![0.0; raw.len()];
    }
    raw.iter().map(|v| v / top).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_a_wav_file_whisper_can_read() {
        let dir = audio::tests::temp_dir("recorder");
        let path = dir.join("sub/one.wav");
        let mut w = WavWriter::create(&path).unwrap();
        // Two blocks of a 440 Hz tone, 1.5 s in all.
        let tone: Vec<f32> = (0..24_000).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 0.5).collect();
        w.write(&tone[..8_000]).unwrap();
        w.write(&tone[8_000..]).unwrap();
        assert_eq!(w.finish().unwrap(), 1_500);
        let back = audio::load_for_whisper(&path).unwrap();
        assert_eq!(back.len(), 24_000);
        assert!((back[4] - tone[4]).abs() < 0.001);
        assert!((audio::duration(&path).unwrap() - 1.5).abs() < 0.01);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_file_left_unfinished_is_repaired() {
        let dir = audio::tests::temp_dir("recorder-repair");
        let path = dir.join("left.wav");
        let mut w = WavWriter::create(&path).unwrap();
        w.write(&vec![0.25; 16_000]).unwrap();
        w.flush().unwrap();
        drop(w); // the app quit: the header still says nothing was recorded
        assert_eq!(repair(&path).unwrap(), 1_000);
        assert_eq!(audio::load_for_whisper(&path).unwrap().len(), 16_000);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn what_was_saved_before_the_disk_was_full_is_kept() {
        let dir = audio::tests::temp_dir("recorder-full");
        let path = dir.join("full.wav");
        let mut writer = WavWriter::create(&path).unwrap();
        writer.write(&vec![0.25; 32_000]).unwrap();
        let output: Box<dyn Output> = Box::new(OneFile { writer, path: path.clone() });
        assert_eq!(output.salvage().unwrap(), 2_000);
        assert_eq!(audio::load_for_whisper(&path).unwrap().len(), 32_000);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn stereo_is_mixed_to_mono() {
        let mut out = Vec::new();
        mix_down(&[0.5f32, -0.5, 1.0, 0.0], 2, &mut out);
        assert_eq!(out, [0.0, 0.5]);
        let mut out = Vec::new();
        mix_down(&[i16::MAX, i16::MAX], 1, &mut out);
        assert!(out.iter().all(|v| (*v - 1.0).abs() < 0.001));
    }

    #[test]
    fn the_waveform_is_scaled_to_the_loudest_part() {
        let mut s = vec![0.1f32; 100];
        s.extend(vec![0.4f32; 100]);
        let p = peaks(&s, 2);
        assert_eq!(p.len(), 2);
        assert!((p[0] - 0.25).abs() < 0.001 && (p[1] - 1.0).abs() < 0.001);
        assert_eq!(peaks(&[0.0; 10], 5), vec![0.0; 5]);
        assert!(peaks(&[], 5).is_empty());
    }

    #[test]
    fn start_refuses_while_already_recording_or_starting() {
        let rec = Recorder::default();
        let (tx, rx) = mpsc::channel();
        *rec.0.lock().unwrap() = Some(State::Recording(tx));
        let err = rec.start(PathBuf::from("unused.wav"), |_| {}).unwrap_err();
        assert_eq!(err.to_string(), "A recording is already under way.");
        rec.cancel();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Cancel)));
        assert!(rec.0.lock().unwrap().is_none());

        *rec.0.lock().unwrap() = Some(State::Starting { cancelled: false });
        let err = rec.start(PathBuf::from("unused.wav"), |_| {}).unwrap_err();
        assert_eq!(err.to_string(), "A recording is already under way.");
        rec.cancel();
        assert!(matches!(*rec.0.lock().unwrap(), Some(State::Starting { cancelled: true })));
    }
}
