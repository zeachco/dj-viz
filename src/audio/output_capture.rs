//! Audio device search and selection UI.
//!
//! Manages the interactive fuzzy-search overlay for selecting audio input/output
//! devices at runtime.

use super::pipewire::ProbeResult;
use crate::ui::text_picker::{PickerItem, TextPickerState};

/// Represents an audio device entry for search/selection
#[derive(Clone, Debug)]
pub struct AudioDeviceEntry {
    pub index: usize,
    pub is_input: bool,
    /// True for PipeWire sources (captured via parec).
    pub is_pipewire: bool,
    pub name: String,
    /// Live level measurement, filled in by `probe_all`.
    pub probe: Option<ProbeResult>,
}

impl AudioDeviceEntry {
    pub fn display(&self) -> String {
        let tag = if self.is_pipewire {
            "pw in"
        } else if self.is_input {
            "in"
        } else {
            "out"
        };
        match self.probe {
            Some(p) => format!("{} {} - {} {}", self.index, tag, self.name, p.display()),
            None => format!("{} {} - {}", self.index, tag, self.name),
        }
    }
}

/// Manages audio device search and selection state
pub struct OutputCapture {
    pub search_active: bool,
    pub query: String,
    pub devices: Vec<AudioDeviceEntry>,
    pub filtered: Vec<AudioDeviceEntry>,
    pub selected_idx: usize,
}

impl OutputCapture {
    pub fn new() -> Self {
        Self {
            search_active: false,
            query: String::new(),
            devices: Vec::new(),
            filtered: Vec::new(),
            selected_idx: 0,
        }
    }

    /// Collect all capture endpoints: cpal devices (inputs first, then
    /// outputs), then PipeWire sources.
    fn collect_devices() -> Vec<AudioDeviceEntry> {
        super::enumerate_all()
            .into_iter()
            .enumerate()
            .map(|(index, s)| AudioDeviceEntry {
                index,
                is_input: s.is_input,
                is_pipewire: s.is_pipewire(),
                name: s.name,
                probe: None,
            })
            .collect()
    }

    /// Measure the live level of every PipeWire source in parallel and store
    /// the result on each entry. PipeWire sources cover every real device
    /// (each output shows up as a `.monitor` source), and probing raw ALSA
    /// devices would take them away from PipeWire, so ALSA entries get no
    /// measurement.
    ///
    /// Blocks the caller for about one probe window (plus process startup).
    pub fn probe_all(&mut self) {
        let targets: Vec<(usize, String)> = self
            .devices
            .iter()
            .filter(|d| d.is_pipewire)
            .map(|d| (d.index, d.name.clone()))
            .collect();
        if targets.is_empty() {
            return;
        }

        let names: Vec<String> = targets.iter().map(|(_, name)| name.clone()).collect();
        let results = super::pipewire::probe_all(&names);

        for ((entry_pos, _), result) in targets.iter().zip(results) {
            if let Some(entry) = self.devices.get_mut(*entry_pos) {
                entry.probe = result;
            }
        }
        self.filter();
    }

    /// Start search mode: enumerate audio devices and activate UI
    pub fn start_search(&mut self) {
        self.devices = Self::collect_devices();
        self.query.clear();
        self.selected_idx = 0;
        self.filter();
        self.search_active = true;
    }

    /// Filter devices by current query (case-insensitive)
    pub fn filter(&mut self) {
        let query_lower = self.query.to_lowercase();
        self.filtered = self
            .devices
            .iter()
            .filter(|device| {
                query_lower.is_empty() || device.name.to_lowercase().contains(&query_lower)
            })
            .cloned()
            .collect();

        // Reset selection if out of bounds
        if self.selected_idx >= self.filtered.len() {
            self.selected_idx = 0;
        }
    }

    /// Append a character to the search query
    pub fn append_char(&mut self, c: char) {
        self.query.push(c);
        self.filter();
    }

    /// Delete last character from query
    pub fn backspace(&mut self) {
        self.query.pop();
        self.filter();
    }

    /// Move selection up (cycles)
    pub fn move_up(&mut self) {
        if self.filtered.is_empty() {
            return;
        }
        if self.selected_idx == 0 {
            self.selected_idx = self.filtered.len() - 1;
        } else {
            self.selected_idx -= 1;
        }
    }

    /// Move selection down (cycles)
    pub fn move_down(&mut self) {
        if self.filtered.is_empty() {
            return;
        }
        self.selected_idx = (self.selected_idx + 1) % self.filtered.len();
    }

    /// Cancel search mode
    pub fn cancel(&mut self) {
        self.search_active = false;
        self.query.clear();
        self.devices.clear();
        self.filtered.clear();
        self.selected_idx = 0;
    }

    /// Get the currently selected device
    pub fn selected(&self) -> Option<&AudioDeviceEntry> {
        self.filtered.get(self.selected_idx)
    }

    /// Select the current item and leave search mode.
    pub fn select(&mut self) -> Option<AudioDeviceEntry> {
        let device = self.selected()?.clone();
        self.search_active = false;
        Some(device)
    }
}

impl Default for OutputCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl PickerItem for AudioDeviceEntry {
    fn display(&self) -> String {
        self.display()
    }
}

impl TextPickerState for OutputCapture {
    type Item = AudioDeviceEntry;

    fn is_active(&self) -> bool {
        self.search_active
    }

    fn query(&self) -> &str {
        &self.query
    }

    fn filtered_items(&self) -> &[Self::Item] {
        &self.filtered
    }

    fn selected_index(&self) -> usize {
        self.selected_idx
    }
}
