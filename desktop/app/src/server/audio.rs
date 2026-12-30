//! Recording with silence detection, playback, the two short sounds, and sentence splitting.

use super::tools::{command, Tools};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const RATE: usize = 16_000;
/// 30 ms of audio.
const FRAME: usize = RATE * 30 / 1000;
const MAX: usize = RATE * 30;
/// Silence that ends a command, once something has been said.
const QUIET_AFTER_SPEECH: usize = RATE * 5 / 2;
/// Give up when nobody says anything.
const NOBODY: usize = RATE * 8;
/// The start sound may reach the microphone; it is not speech.
const DEAF: usize = RATE / 4;

/// Decides when the speaker has finished, from the loudness of each frame.
pub(crate) struct Silence {
    floor: f32,
    heard: usize,
    loud: usize,
    quiet: usize,
    spoke: bool,
    loudest: f32,
}

impl Default for Silence {
    fn default() -> Self {
        Silence { floor: f32::MAX, heard: 0, loud: 0, quiet: 0, spoke: false, loudest: 0.0 }
    }
}

impl Silence {
    /// Takes the next frame and says whether to stop recording.
    pub(crate) fn done(&mut self, frame: &[i16]) -> bool {
        self.heard += frame.len();
        if self.heard <= DEAF {
            return false;
        }
        let power: f32 = frame.iter().map(|&s| f32::from(s) * f32::from(s)).sum::<f32>() / frame.len().max(1) as f32;
        let level = power.sqrt();
        self.floor = self.floor.min(level);
        self.loudest = self.loudest.max(level);
        let threshold = self.threshold();
        if level > threshold {
            self.loud += frame.len();
            self.quiet = 0;
            // A click is not a word.
            self.spoke |= self.loud >= FRAME * 3;
        } else {
            self.loud = 0;
            self.quiet += frame.len();
        }
        (self.spoke && self.quiet >= QUIET_AFTER_SPEECH) || (!self.spoke && self.heard >= NOBODY) || self.heard >= MAX
    }

    /// Well above the room's own noise. The lower limit is low because a headset microphone in a
    /// quiet room gives a soft voice; the upper limit covers someone who starts speaking at once.
    fn threshold(&self) -> f32 {
        (self.floor * 3.0).clamp(120.0, 1500.0)
    }

    pub(crate) fn spoke(&self) -> bool {
        self.spoke
    }

    /// Loudness only, never the sound: enough to tell why a recording was kept or dropped.
    pub(crate) fn report(&self) -> String {
        let floor = if self.floor == f32::MAX { 0.0 } else { self.floor };
        format!(
            "{:.1} s, loudest {:.0}, room {:.0}, needed {:.0}, speech {}",
            self.heard as f32 / RATE as f32,
            self.loudest,
            floor,
            self.threshold(),
            if self.spoke { "yes" } else { "no" }
        )
    }
}

pub(crate) struct Recorder {
    child: Child,
    pieces: mpsc::Receiver<Vec<u8>>,
}

impl Recorder {
    /// Records until silence, until `finish` says so, or for 30 seconds.
    /// Nothing but silence gives an empty recording.
    pub(crate) fn take(mut self, finish: impl Fn() -> bool) -> Result<Vec<i16>, String> {
        let mut samples: Vec<i16> = Vec::new();
        let mut rest: Vec<u8> = Vec::new();
        let mut silence = Silence::default();
        let mut seen = 0;
        let mut asked = false;
        let deadline = Instant::now() + Duration::from_secs(31);
        'recording: while Instant::now() < deadline {
            if finish() {
                asked = true;
                break;
            }
            let piece = match self.pieces.recv_timeout(Duration::from_millis(30)) {
                Ok(piece) => piece,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            rest.extend(piece);
            let whole = rest.len() / 2 * 2;
            samples.extend(rest.drain(..whole).collect::<Vec<u8>>().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
            while samples.len() >= seen + FRAME {
                seen += FRAME;
                if silence.done(&samples[seen - FRAME..seen]) {
                    break 'recording;
                }
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        samples.truncate(MAX);
        eprintln!("the-gate: recorded {}{}", silence.report(), if asked { ", stopped by you" } else { "" });
        if samples.is_empty() && !asked {
            return Err("I could not open the microphone.".into());
        }
        // When asked to finish, trust the person over the loudness meter.
        if !silence.spoke() && !asked {
            samples.clear();
        }
        Ok(samples)
    }
}

fn wav(pcm: &[i16], rate: u32) -> Vec<u8> {
    let size = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    pcm.iter().for_each(|s| out.extend(s.to_le_bytes()));
    out
}

/// Two soft notes: rising to say "go on", falling to say "got it".
fn chime(start: bool) -> Vec<i16> {
    const RATE: f32 = 24_000.0;
    let notes = if start { [587.0, 880.0] } else { [880.0, 587.0] };
    notes
        .iter()
        .flat_map(|&pitch: &f32| {
            let length = (RATE * 0.07) as usize;
            (0..length).map(move |i| {
                let envelope = (std::f32::consts::PI * i as f32 / length as f32).sin();
                ((std::f32::consts::TAU * pitch * i as f32 / RATE).sin() * envelope * 3500.0) as i16
            })
        })
        .collect()
}

impl Tools {
    pub(crate) fn record(&self) -> Result<Recorder, String> {
        if self.record.is_empty() {
            return Err("no recorder found (pw-record or arecord)".into());
        }
        let mut child = command(&self.record)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot record: {e}"))?;
        let mut out = child.stdout.take().ok_or("cannot read the recorder")?;
        let (send, pieces) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n @ 1..) = out.read(&mut buffer) {
                if send.send(buffer[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        Ok(Recorder { child, pieces })
    }

    /// Writes audio to a new file for the player.
    pub(crate) fn clip(&self, pcm: &[i16], rate: u32) -> Result<PathBuf, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.clips).map_err(|e| e.to_string())?;
        let path = self.clips.join(format!("{}-{}.wav", std::process::id(), NEXT.fetch_add(1, SeqCst)));
        let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut file, &wav(pcm, rate)).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Plays a file to the end, or until `hush` says to stop.
    pub(crate) fn play(&self, clip: &Path, hush: impl Fn() -> bool) -> Result<(), String> {
        if self.play.is_empty() {
            return Err("no player found (pw-play or aplay)".into());
        }
        let mut child = command(&self.play)
            .arg(clip)
            // Marks the stream as The Gate's own, so it is never turned down with the others.
            // Its own role, and not remembered: otherwise the sound system would keep the volume
            // of every "Music" stream, this one included, wherever the last one was left.
            .env("PIPEWIRE_PROPS", r#"{ "the-gate.voice": "true", "media.role": "Assistant", "state.restore-props": "false" }"#)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot play: {e}"))?;
        loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return if status.success() { Ok(()) } else { Err(format!("the player failed: {status}")) };
            }
            if hush() {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// Plays the start or stop sound without waiting for it.
    pub(crate) fn earcon(&self, start: bool) {
        let tools = self.clone();
        std::thread::spawn(move || {
            if let Ok(clip) = tools.clip(&chime(start), 24_000) {
                let _ = tools.play(&clip, || false);
                let _ = std::fs::remove_file(clip);
            }
        });
    }
}

/// Splits an answer into sentences, so the first can play while the rest is made.
pub(crate) fn sentences(text: &str) -> Vec<String> {
    let plain: String = text.chars().filter(|c| !matches!(c, '*' | '`' | '#')).collect();
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in plain.split_whitespace() {
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
        // A very short opening ("Sir.") is not worth a clip of its own.
        let last = word.trim_end_matches(['"', '\'', ')']);
        let ends = last.ends_with(['.', '!', '?']);
        // Cut a long opening at its first pause too: the wait before the first sound is what is felt.
        let pause = out.is_empty() && current.len() >= 25 && last.ends_with([',', ';', ':']);
        // After the first clip, sentences are joined into longer ones: each clip starts its tune
        // afresh, so fewer cuts sound less like a list being read. But a clip is made while the
        // one before it plays, about three times faster than it is said, so it may be at most
        // about twice as long as that one, or there is a silence in the middle of the reading.
        let before = out.last().map_or(0, String::len);
        let long_enough = if out.is_empty() { 12 } else { (before * 2).clamp(40, 160) };
        let too_long = !out.is_empty() && current.len() >= (before * 3).max(60) && last.ends_with([',', ';', ':']);
        if (ends && current.len() >= long_enough) || pause || too_long {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}
