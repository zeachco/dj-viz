//! Audio device capture and stream management.
//!
//! Handles audio input from system devices using cpal, managing device enumeration,
//! stream creation, and a ring buffer for sample storage.

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{Device, Stream, StreamConfig};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{pipewire, NamedSource, SourceKind};
use crate::utils::Config;

pub const BUFFER_SIZE: usize = 1024;

/// An active capture: either a cpal stream or a parec child process.
///
/// The inner values are never read directly: dropping this enum drops them,
/// and their `Drop` impls stop the stream / kill the recorder.
#[allow(dead_code)]
enum Capture {
    Cpal(Stream),
    PipeWire(pipewire::PwCapture),
}

pub struct SourcePipe {
    buffer: Arc<Mutex<Vec<f32>>>,
    devices: Vec<NamedSource>,
    current_device: usize,
    capture: Option<Capture>,
    // Auto-gain normalization state
    smoothed_peak: f32,
    target_level: f32,
}

impl SourcePipe {
    pub fn new() -> Self {
        let devices = Self::collect_devices();
        let buffer = Arc::new(Mutex::new(vec![0.0; BUFFER_SIZE]));

        // Try to load last used device from config
        let config = Config::load();
        let start_index = config
            .last_device
            .as_ref()
            .and_then(|name| {
                let is_input = config.last_device_is_input.unwrap_or(false);
                devices
                    .iter()
                    .position(|d| d.name == *name && d.is_input == is_input)
            })
            .or_else(|| Self::find_live_monitor(&devices))
            .or_else(|| {
                // Prefer pipewire or pulse input devices (more reliable on Linux)
                devices
                    .iter()
                    .position(|d| d.is_input && d.name == "pipewire")
            })
            .or_else(|| devices.iter().position(|d| d.is_input && d.name == "pulse"))
            .unwrap_or(0);

        // Try the configured device first, then sensible fallbacks, until
        // one capture builds. A device that fails to open (missing plugin,
        // busy endpoint) must not leave the app silent at startup.
        let mut candidates = vec![start_index];
        for fallback in [
            Self::find_live_monitor(&devices),
            devices.iter().position(|d| d.is_pipewire() && d.is_input),
            devices.iter().position(|d| d.is_input && d.name == "pulse"),
        ]
        .into_iter()
        .flatten()
        {
            if !candidates.contains(&fallback) {
                candidates.push(fallback);
            }
        }

        let mut capture = None;
        let mut chosen = start_index;
        if devices.is_empty() {
            eprintln!("No audio devices found!");
        } else {
            for i in candidates {
                match Self::build_capture(&devices[i], Arc::clone(&buffer)) {
                    Some(c) => {
                        capture = Some(c);
                        chosen = i;
                        break;
                    }
                    None => {
                        eprintln!("  Capture failed for {}, trying next candidate", devices[i].name)
                    }
                }
            }
        }

        if capture.is_some() {
            let info = &devices[chosen];
            let device_type = if info.is_pipewire() {
                "pipewire source"
            } else if info.is_input {
                "input"
            } else {
                "output"
            };
            println!(
                "[{}] Selected: {} ({})",
                chosen, info.name, device_type
            );
        }

        Self {
            buffer,
            devices,
            current_device: chosen,
            capture,
            smoothed_peak: 0.1, // Start with a reasonable default
            target_level: 0.5,  // Target peak level for normalization
        }
    }

    /// Find a PipeWire monitor source that is currently RUNNING.
    ///
    /// A RUNNING `.monitor` source is what an output device (like a USB DAC)
    /// is playing right now, so it is the best default when nothing was saved
    /// in the config.
    fn find_live_monitor(devices: &[NamedSource]) -> Option<usize> {
        devices.iter().position(|d| {
            d.is_pipewire() && d.name.ends_with(".monitor") && Self::source_is_running(&d.name)
        })
    }

    fn source_is_running(name: &str) -> bool {
        pipewire::list_sources()
            .iter()
            .any(|s| s.name == name && s.state == "RUNNING")
    }

    /// Name and direction of the device currently being captured.
    pub fn current_device(&self) -> Option<(&str, bool)> {
        self.devices
            .get(self.current_device)
            .map(|d| (d.name.as_str(), d.is_input))
    }

    pub fn list_devices() {
        println!("\n=== Audio Devices ===");

        for (idx, d) in super::enumerate_all().iter().enumerate() {
            let tag = if d.is_pipewire() {
                "pipewire source"
            } else if d.is_input {
                "input"
            } else {
                "output"
            };
            println!("  [{}] {} ({})", idx, d.name, tag);
        }
        println!("Press / to search and switch devices\n");
    }

    fn collect_devices() -> Vec<NamedSource> {
        super::enumerate_all()
    }

    fn device_timeout() -> Duration {
        Duration::from_secs(Config::load().device_timeout_secs())
    }

    /// Get device config with timeout (the config call often hangs on bad devices)
    fn get_config_with_timeout(device: &Device, is_input: bool) -> Option<StreamConfig> {
        let timeout = Self::device_timeout();
        let device_clone = device.clone();

        let (tx, rx) = std::sync::mpsc::channel();

        std::thread::spawn(move || {
            let config = if is_input {
                device_clone.default_input_config()
            } else {
                device_clone.default_output_config()
            };
            let _ = tx.send(config);
        });

        match rx.recv_timeout(timeout) {
            Ok(Ok(config)) => Some(config.into()),
            Ok(Err(e)) => {
                eprintln!("  Failed to get config: {}", e);
                None
            }
            Err(_) => {
                eprintln!("  Device config timed out after {:?}", timeout);
                None
            }
        }
    }

    fn build_capture(
        device_info: &NamedSource,
        audio_buffer: Arc<Mutex<Vec<f32>>>,
    ) -> Option<Capture> {
        match &device_info.kind {
            SourceKind::PipeWire(name) => {
                pipewire::PwCapture::start(name, audio_buffer).map(Capture::PipeWire)
            }
            SourceKind::Cpal(device) => {
                // ALSA output devices have no capture stream; opening one
                // as an input fails or hangs. enumerate_all() already keeps
                // them out of the list, this is the second gate.
                if !device_info.is_input {
                    eprintln!(
                        "  Refusing to capture output device {} through cpal",
                        device_info.name
                    );
                    return None;
                }
                Self::build_cpal_stream(device, device_info.is_input, audio_buffer)
                    .map(Capture::Cpal)
            }
        }
    }

    fn build_cpal_stream(
        device: &Device,
        is_input: bool,
        audio_buffer: Arc<Mutex<Vec<f32>>>,
    ) -> Option<Stream> {
        let stream_config = Self::get_config_with_timeout(device, is_input)?;
        let channels = stream_config.channels as usize;

        let err_fn = |err| eprintln!("Audio stream error: {}", err);

        let stream = device.build_input_stream(
            &stream_config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                let mut buffer = audio_buffer.lock().unwrap();
                for chunk in data.chunks(channels) {
                    let sample: f32 = chunk.iter().sum::<f32>() / channels as f32;
                    buffer.remove(0);
                    buffer.push(sample);
                }
            },
            err_fn,
            None,
        );

        match stream {
            Ok(s) => {
                if let Err(e) = s.play() {
                    eprintln!("  Failed to play stream: {}", e);
                    return None;
                }
                Some(s)
            }
            Err(e) => {
                eprintln!("  Failed to build stream: {}", e);
                None
            }
        }
    }

    /// Select a device by name.
    ///
    /// Re-enumerates first, so the selection stays correct even when the
    /// device list changed since startup. Returns Some((name, success)) if a
    /// switch was attempted, None if the name is not in the list.
    pub fn select_device_by_name(&mut self, name: &str, is_input: bool) -> Option<(String, bool)> {
        self.devices = Self::collect_devices();
        let index = self
            .devices
            .iter()
            .position(|d| d.name == name && d.is_input == is_input)?;

        let info = &self.devices[index];
        let device_type = if info.is_pipewire() {
            "pipewire source"
        } else if info.is_input {
            "input"
        } else {
            "output"
        };
        println!("[{}] Selecting: {} ({})", index, info.name, device_type);

        // Clear the buffer
        {
            let mut buf = self.buffer.lock().unwrap();
            buf.iter_mut().for_each(|x| *x = 0.0);
        }

        // Drop the old capture before building the new one.
        self.capture = None;

        if let Some(capture) = Self::build_capture(info, Arc::clone(&self.buffer)) {
            println!("  -> OK");
            self.capture = Some(capture);
            self.current_device = index;

            // Save to config
            let mut config = Config::load();
            config.set_device(&info.name, info.is_input);

            Some((info.name.clone(), true))
        } else {
            println!("  -> FAILED");
            Some((info.name.clone(), false))
        }
    }

    /// Capture from a named device for a few seconds and print the peak level.
    ///
    /// Used by the `--test-capture` CLI flag to verify a device headlessly.
    pub fn test_capture(name: &str, is_input: bool, seconds: u64) -> bool {
        let devices = Self::collect_devices();
        let info = match devices.iter().find(|d| d.name == name && d.is_input == is_input) {
            Some(d) => d,
            None => {
                eprintln!("Device not found: {}", name);
                return false;
            }
        };

        let buffer = Arc::new(Mutex::new(vec![0.0f32; BUFFER_SIZE]));
        let capture = match Self::build_capture(info, Arc::clone(&buffer)) {
            Some(c) => c,
            None => {
                eprintln!("Failed to build capture for {}", name);
                return false;
            }
        };
        // Keep the capture alive for the whole test.
        let _capture = capture;

        let mut peak = 0.0f32;
        let mut sum_sq = 0.0f64;
        let mut count = 0u64;
        for _ in 0..seconds * 10 {
            std::thread::sleep(Duration::from_millis(100));
            let snapshot = buffer.lock().unwrap().clone();
            peak = peak.max(snapshot.iter().map(|s| s.abs()).fold(0.0f32, f32::max));
            sum_sq += snapshot.iter().map(|s| (s * s) as f64).sum::<f64>();
            count += snapshot.len() as u64;
        }

        let rms = if count > 0 {
            (sum_sq / count as f64).sqrt()
        } else {
            0.0
        };
        println!(
            "[test-capture] {} -> peak {:.4}, rms {:.4} over {}s",
            name, peak, rms, seconds
        );
        peak > 0.0
    }

    /// Get current audio samples with auto-gain normalization
    pub fn stream(&mut self) -> Vec<f32> {
        let buffer = self.buffer.lock().unwrap().clone();

        // Calculate current peak level (absolute max)
        let current_peak = buffer.iter().map(|s| s.abs()).fold(0.0f32, f32::max);

        // Smooth the peak tracking (slow attack, slower release for stability)
        if current_peak > self.smoothed_peak {
            // Fast attack when signal gets louder
            self.smoothed_peak = self.smoothed_peak * 0.8 + current_peak * 0.2;
        } else {
            // Slow release when signal gets quieter
            self.smoothed_peak = self.smoothed_peak * 0.995 + current_peak * 0.005;
        }

        // Prevent division by zero and limit gain range
        let safe_peak = self.smoothed_peak.max(0.001);
        let gain = (self.target_level / safe_peak).clamp(0.5, 10.0);

        // Apply gain normalization
        buffer.iter().map(|s| (s * gain).clamp(-1.0, 1.0)).collect()
    }
}
