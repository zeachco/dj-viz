mod analyzer;
pub mod output_capture;
pub mod pipewire;
mod source_pipe;
pub mod utils;

pub use analyzer::{AudioAnalysis, AudioAnalyzer, NUM_BANDS, VIZ_CHANGE_ENERGY_THRESHOLD};
pub use output_capture::OutputCapture;
pub use source_pipe::SourcePipe;

use cpal::traits::{DeviceTrait, HostTrait};

/// How an endpoint is captured.
pub enum SourceKind {
    /// A cpal (ALSA on Linux) device.
    Cpal(cpal::Device),
    /// A PipeWire source name, captured through `parec`.
    PipeWire(String),
}

/// One selectable audio endpoint: a cpal device or a PipeWire source.
pub struct NamedSource {
    pub name: String,
    pub is_input: bool,
    pub kind: SourceKind,
}

impl NamedSource {
    /// True for PipeWire sources (captured via parec, not cpal).
    pub fn is_pipewire(&self) -> bool {
        matches!(self.kind, SourceKind::PipeWire(_))
    }
}

/// Enumerates cpal audio devices, inputs first, then outputs.
/// Calls `emit(device, name, is_input)` for every device whose name reads.
pub fn enumerate_named_devices(mut emit: impl FnMut(cpal::Device, String, bool)) {
    let host = cpal::default_host();
    for (is_input, devices) in [(true, host.input_devices()), (false, host.output_devices())] {
        if let Ok(devices) = devices {
            for device in devices {
                if let Ok(name) = device.name() {
                    emit(device, name, is_input);
                }
            }
        }
    }
}

/// Enumerates every capture endpoint: cpal devices (inputs first, then
/// outputs), followed by all PipeWire sources (microphones and monitor
/// loopbacks). PipeWire sources are the only way to capture what an app
/// plays, because cpal/ALSA never lists monitor sources.
pub fn enumerate_all() -> Vec<NamedSource> {
    let mut sources = Vec::new();
    enumerate_named_devices(|device, name, is_input| {
        sources.push(NamedSource {
            name,
            is_input,
            kind: SourceKind::Cpal(device),
        });
    });
    for src in pipewire::list_sources() {
        sources.push(NamedSource {
            name: src.name.clone(),
            is_input: true,
            kind: SourceKind::PipeWire(src.name),
        });
    }
    sources
}
