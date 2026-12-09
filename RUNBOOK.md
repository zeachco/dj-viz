# DJ-Viz Runbook

## Quick Start

```bash
cargo run           # Debug mode (400x300 window)
cargo run --release # Release mode (fullscreen)
```

## Controls

| Key | Action |
|-----|--------|
| `/` | Open the audio device search |
| `Shift+P` | (in search) measure the live level of every PipeWire source |
| `Enter` | (in search) select the highlighted device |
| `Escape` | (in search) cancel |

## Audio Device Setup

### Finding the Right Device

The visualizer needs an **input** source. To capture system audio (like Spotify), you need a **monitor** source.

dj-viz lists PipeWire sources on its own, so monitor sources are available
in the device search without extra setup. At startup it picks the first
monitor source that is already playing.

To find out which device is actually producing sound:

```bash
cargo run -- --probe
```

This prints one line per PipeWire source with its peak level and a verdict
(`LIVE`, `noise` or `silent`). Inside the app, press `/` then `Shift+P` for
the same measurement.

### PipeWire / PulseAudio (Linux)

1. **List current audio routing:**
   ```bash
   pactl list sink-inputs short
   ```

2. **List available sources (inputs):**
   ```bash
   pactl list sources short
   ```

3. **Find monitor sources:**
   Look for sources ending in `.monitor` - these capture output audio.

4. **Optional - virtual sink for capturing:**
   ```bash
   pactl load-module module-null-sink sink_name=visualizer sink_properties=device.description=Visualizer
   pactl load-module module-loopback source=visualizer.monitor sink=@DEFAULT_SINK@
   ```
   Then select "visualizer" as input in dj-viz. Only needed if you want a
   dedicated capture device instead of a monitor source.

### JACK (Linux/macOS)

Connect your audio source to dj-viz input using QjackCtl or similar.

### macOS

Use BlackHole or Loopback to create a virtual audio device for capturing system audio.

### Windows

Use VB-Cable or similar virtual audio cable software.

## Troubleshooting

### "Max sample: 0.000000"

- Wrong device selected - open the search with `/`, press `Shift+P`, and
  pick a source marked `LIVE`
- No audio playing on that device
- Need a monitor/loopback source for output capture

### A probe shows "n/a"

The source could not be recorded from within the probe window:

- Another program holds the device (check `fuser -v /dev/snd/*`). A stale
  dj-viz instance or a crashed app can keep a card busy; kill it.
- The audio server is resuming a suspended device slowly; run the probe
  again.
- Raw ALSA devices are never probed on purpose: opening them directly
  takes them away from PipeWire.

### No devices listed

- Check audio server is running: `systemctl --user status pipewire` or `pulseaudio --check`
- Check permissions for audio devices

### Laggy visualization

- Run in release mode: `cargo run --release`
- Close other GPU-intensive applications

## Configuration

Config is stored in `~/.dj-viz.toml`:

```toml
last_device = "pipewire"
last_device_is_input = false
```

## Debug Commands

Run with audio system diagnostics:
```bash
cargo run -- --audio-info
```

Measure live levels of every PipeWire source:
```bash
cargo run -- --probe
```

Capture one source for 3 seconds and print its peak level:
```bash
cargo run -- --test-capture alsa_output.<card>.analog-stereo.monitor
```
Exit status 0 means audio was heard.
