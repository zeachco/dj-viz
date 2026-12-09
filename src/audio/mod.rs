mod analyzer;
mod output_capture;
mod source_pipe;
pub mod utils;

pub use analyzer::{AudioAnalysis, AudioAnalyzer, NUM_BANDS, VIZ_CHANGE_ENERGY_THRESHOLD};
pub use output_capture::OutputCapture;
pub use source_pipe::SourcePipe;

use cpal::traits::{DeviceTrait, HostTrait};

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
