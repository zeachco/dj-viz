//! Audio device search and selection state.
//!
//! Holds the device list for the device picker overlay, split into two
//! columns: outputs on the left, inputs on the right. One search query
//! filters both columns.

use super::pipewire::ProbeResult;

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

/// Which column the selection is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Output,
    Input,
}

/// Manages audio device search and selection state.
pub struct OutputCapture {
    pub search_active: bool,
    pub query: String,
    /// All devices, unfiltered.
    pub devices: Vec<AudioDeviceEntry>,
    /// Filtered outputs (left column).
    pub outputs: Vec<AudioDeviceEntry>,
    /// Filtered inputs (right column).
    pub inputs: Vec<AudioDeviceEntry>,
    /// Column the selection is in.
    pub column: Column,
    /// Selection index inside the output column.
    pub output_idx: usize,
    /// Selection index inside the input column.
    pub input_idx: usize,
}

impl OutputCapture {
    pub fn new() -> Self {
        Self {
            search_active: false,
            query: String::new(),
            devices: Vec::new(),
            outputs: Vec::new(),
            inputs: Vec::new(),
            column: Column::Output,
            output_idx: 0,
            input_idx: 0,
        }
    }

    /// Whether the picker overlay is open.
    pub fn is_active(&self) -> bool {
        self.search_active
    }

    /// Collect all capture endpoints (see `enumerate_all`): cpal inputs,
    /// then PipeWire sources (monitors in the outputs column, the rest in
    /// the inputs column).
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
        self.column = Column::Output;
        self.output_idx = 0;
        self.input_idx = 0;
        self.filter();
        self.search_active = true;
    }

    /// Filter devices by current query (case-insensitive) into both columns
    pub fn filter(&mut self) {
        let query_lower = self.query.to_lowercase();
        let matches = |d: &AudioDeviceEntry| {
            query_lower.is_empty() || d.name.to_lowercase().contains(&query_lower)
        };
        self.outputs = self
            .devices
            .iter()
            .filter(|d| !d.is_input && matches(d))
            .cloned()
            .collect();
        self.inputs = self
            .devices
            .iter()
            .filter(|d| d.is_input && matches(d))
            .cloned()
            .collect();

        self.clamp_selection();
    }

    /// Keep both column indices inside their lists
    fn clamp_selection(&mut self) {
        if self.output_idx >= self.outputs.len() {
            self.output_idx = self.outputs.len().saturating_sub(1);
        }
        if self.input_idx >= self.inputs.len() {
            self.input_idx = self.inputs.len().saturating_sub(1);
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

    /// The filtered list of the active column
    pub fn active_list(&self) -> &[AudioDeviceEntry] {
        match self.column {
            Column::Output => &self.outputs,
            Column::Input => &self.inputs,
        }
    }

    /// The selection index inside the active column
    pub fn active_idx(&self) -> usize {
        match self.column {
            Column::Output => self.output_idx,
            Column::Input => self.input_idx,
        }
    }

    fn set_active_idx(&mut self, idx: usize) {
        match self.column {
            Column::Output => self.output_idx = idx,
            Column::Input => self.input_idx = idx,
        }
    }

    /// Move selection up inside the active column (cycles)
    pub fn move_up(&mut self) {
        let len = self.active_list().len();
        if len == 0 {
            return;
        }
        let idx = self.active_idx();
        self.set_active_idx(if idx == 0 { len - 1 } else { idx - 1 });
    }

    /// Move selection down inside the active column (cycles)
    pub fn move_down(&mut self) {
        let len = self.active_list().len();
        if len == 0 {
            return;
        }
        self.set_active_idx((self.active_idx() + 1) % len);
    }

    /// Move the selection to the other column (no-op if it is empty)
    pub fn switch_column(&mut self) {
        match self.column {
            Column::Output if !self.inputs.is_empty() => self.column = Column::Input,
            Column::Input if !self.outputs.is_empty() => self.column = Column::Output,
            _ => {}
        }
    }

    /// Cancel search mode
    pub fn cancel(&mut self) {
        self.search_active = false;
        self.query.clear();
        self.devices.clear();
        self.outputs.clear();
        self.inputs.clear();
        self.column = Column::Output;
        self.output_idx = 0;
        self.input_idx = 0;
    }

    /// Get the currently selected device
    pub fn selected(&self) -> Option<&AudioDeviceEntry> {
        self.active_list().get(self.active_idx())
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