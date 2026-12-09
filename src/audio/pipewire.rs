//! PipeWire source listing, level probing, and capture.
//!
//! cpal on Linux talks to ALSA, so PipeWire monitor sources (the only way to
//! capture what an app like Spotify plays) never appear in the cpal device
//! list. This module bridges that gap with small external tools:
//!
//! - `pactl` lists sources (including `.monitor` ones)
//! - `parec` / `arecord` probe or capture audio from a named source
//!
//! Everything degrades gracefully: if the tools are missing, the functions
//! return empty results and the rest of the app keeps working.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// How long one level probe records, in milliseconds.
pub const PROBE_WINDOW_MS: u64 = 500;

/// A peak below this (dBFS) counts as silence.
const SILENT_PEAK_DB: f32 = -60.0;
/// An RMS below this (dBFS) counts as static/noise, not program audio.
const NOISE_RMS_DB: f32 = -45.0;

/// Sample rate used for probing and PipeWire capture.
const PROBE_RATE: u32 = 48000;
/// Channels used for probing and PipeWire capture (mono sources are upmixed).
const PROBE_CHANNELS: usize = 2;

/// One source as reported by `pactl list sources short`.
pub struct PwSource {
    pub name: String,
    /// PipeWire state, e.g. "RUNNING" or "SUSPENDED".
    pub state: String,
}

/// List all PipeWire sources (microphones and `.monitor` loopbacks).
pub fn list_sources() -> Vec<PwSource> {
    let output = match Command::new("pactl")
        .args(["list", "sources", "short"])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let mut sources = Vec::new();
    for line in text.lines() {
        // Format: <index>\t<name>\t<driver>\t<spec>\t<state>
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() >= 5 {
            sources.push(PwSource {
                name: fields[1].to_string(),
                state: fields[4].to_string(),
            });
        }
    }
    sources
}

/// Measured level of one endpoint over a short window.
#[derive(Clone, Copy, Debug)]
pub struct ProbeResult {
    pub peak_db: f32,
    pub rms_db: f32,
}

impl ProbeResult {
    /// Classify the measurement: "silent", "noise" (static), or "LIVE".
    pub fn verdict(&self) -> &'static str {
        if self.peak_db < SILENT_PEAK_DB {
            "silent"
        } else if self.rms_db < NOISE_RMS_DB {
            "noise"
        } else {
            "LIVE"
        }
    }

    /// Short display form, e.g. "[-9dB LIVE]".
    pub fn display(&self) -> String {
        format!("[{:.0}dB {}]", self.peak_db, self.verdict())
    }
}

fn to_db(amplitude: f32) -> f32 {
    // Amplitude is relative to full scale (32767 for s16).
    if amplitude <= 0.0 {
        f32::NEG_INFINITY
    } else {
        20.0 * (amplitude / 32767.0).log10()
    }
}

fn measure(samples: &[i16]) -> Option<ProbeResult> {
    if samples.is_empty() {
        return None;
    }
    let mut peak = 0.0f32;
    let mut sum_sq = 0.0f64;
    for s in samples {
        let v = *s as f32;
        peak = peak.max(v.abs());
        sum_sq += (v as f64) * (v as f64);
    }
    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    Some(ProbeResult {
        peak_db: to_db(peak),
        rms_db: to_db(rms),
    })
}

/// Bytes to read for one probe window (s16, stereo, PROBE_WINDOW_MS).
fn probe_bytes() -> usize {
    // frames in the window * channels * 2 bytes per s16 sample
    let frames = (PROBE_RATE as usize * PROBE_WINDOW_MS as usize) / 1000;
    frames * PROBE_CHANNELS * 2
}

/// Spawn a recorder, read one window of samples, measure the level.
///
/// `tool_args` is the full argument list, e.g. `parec --device=<name> ...`.
fn probe_with(tool: &str, tool_args: &[&str]) -> Option<Option<ProbeResult>> {
    let mut child = Command::new(tool)
        .args(tool_args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;

    let mut stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = vec![0u8; probe_bytes()];
        let mut got = 0usize;
        // Read until the window is full or the recorder stops producing.
        while got < buf.len() {
            match stdout.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => break,
            }
        }
        let result = if got >= 2 {
            let usable = got - (got % 2);
            let samples: Vec<i16> = buf[..usable]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect();
            measure(&samples)
        } else {
            None
        };
        let _ = tx.send(result);
    });

    // Resuming a suspended source can take a couple of seconds, and
    // WirePlumber resumes several sources one after another, so give each
    // probe a generous deadline.
    let result = rx
        .recv_timeout(Duration::from_millis(PROBE_WINDOW_MS + 3500))
        .ok()
        .flatten();

    // Stop the recorder whether it finished or hung.
    let _ = child.kill();
    let _ = child.wait();

    Some(result)
}

/// Probe one PipeWire source by name (via `parec`).
pub fn probe(name: &str) -> Option<ProbeResult> {
    probe_with(
        "parec",
        &[
            "--raw",
            "--format=s16le",
            &format!("--rate={}", PROBE_RATE),
            &format!("--channels={}", PROBE_CHANNELS),
            &format!("--device={}", name),
        ],
    )
    .flatten()
}

/// Probe many PipeWire sources in parallel.
///
/// Only PipeWire sources should be probed. Raw ALSA devices must not be
/// probed with `arecord`: opening them directly takes them away from
/// PipeWire, which then puts the matching sources into an error state and
/// every other stream on that card hangs.
///
/// Returns one `Option<ProbeResult>` per name, in the same order. `None`
/// means the source could not be probed (tool missing, device busy, or
/// timeout).
pub fn probe_all(names: &[String]) -> Vec<Option<ProbeResult>> {
    let (tx, rx) = mpsc::channel();
    for (i, name) in names.iter().enumerate() {
        let tx = tx.clone();
        let name = name.clone();
        std::thread::spawn(move || {
            let result = probe(&name);
            let _ = tx.send((i, result));
        });
    }
    drop(tx);

    let mut results: Vec<Option<ProbeResult>> = (0..names.len()).map(|_| None).collect();
    // All probes run at once. Keep collecting until the slowest one is done
    // (per-probe timeout in probe_with is PROBE_WINDOW_MS + 3500).
    let deadline = Duration::from_millis(PROBE_WINDOW_MS + 4000);
    let start = std::time::Instant::now();
    for (i, result) in rx.iter() {
        results[i] = result;
        if start.elapsed() > deadline {
            break;
        }
    }
    results
}

/// Continuous capture from a PipeWire source, feeding the shared ring buffer.
///
/// Spawns `parec` and a reader thread that converts s16 stereo to mono f32
/// and pushes samples into the buffer, exactly like the cpal callback does.
/// Dropping the handle kills the recorder.
pub struct PwCapture {
    stop: Arc<AtomicBool>,
    child: Child,
}

impl PwCapture {
    /// Start capturing `source_name` into `buffer`.
    pub fn start(source_name: &str, buffer: Arc<Mutex<Vec<f32>>>) -> Option<Self> {
        let mut child = Command::new("parec")
            .args([
                "--raw",
                "--format=s16le",
                &format!("--rate={}", PROBE_RATE),
                &format!("--channels={}", PROBE_CHANNELS),
                &format!("--device={}", source_name),
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| eprintln!("  Failed to spawn parec: {}", e))
            .ok()?;

        let stdout = child.stdout.take()?;
        let stop = Arc::new(AtomicBool::new(false));

        {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut reader = std::io::BufReader::new(stdout);
                let mut bytes = [0u8; 8192];
                while !stop.load(Ordering::Relaxed) {
                    match reader.read(&mut bytes) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let usable = n - (n % 4); // stereo frames
                            let mut frame = [0u8; 4];
                            let mut pushed = 0usize;
                            for chunk in bytes[..usable].chunks_exact(4) {
                                frame.copy_from_slice(chunk);
                                let l = i16::from_le_bytes([frame[0], frame[1]]) as f32;
                                let r = i16::from_le_bytes([frame[2], frame[3]]) as f32;
                                let sample = (l + r) / 2.0 / 32768.0;
                                let mut buf = match buffer.lock() {
                                    Ok(b) => b,
                                    Err(_) => break,
                                };
                                buf.remove(0);
                                buf.push(sample);
                                pushed += 1;
                            }
                            if pushed == 0 {
                                break;
                            }
                        }
                    }
                }
            });
        }

        Some(Self { stop, child })
    }
}

impl Drop for PwCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}