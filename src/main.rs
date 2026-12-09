mod audio;
mod renderer;
mod ui;
mod utils;

use audio::{AudioAnalysis, AudioAnalyzer, OutputCapture, SourcePipe, VIZ_CHANGE_ENERGY_THRESHOLD};
use nannou::prelude::*;
use nannou::winit::event::WindowEvent;
use renderer::{FeedbackRenderer, Renderer, Resolution, ScriptManager};
use std::cell::RefCell;
use std::env;
use std::path::PathBuf;
use ui::bindings::{parse_key, Action, Mode};
use ui::help_overlay::HelpOverlay;
use ui::device_picker::draw_device_picker;
use ui::viz_picker::{draw_viz_picker, VizPicker};
use utils::Config;

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.contains(&"--audio-info".to_string()) {
        utils::log_audio_info();
        return;
    }

    // --probe: measure the live level of every input endpoint and exit.
    if args.contains(&"--probe".to_string()) {
        probe_endpoints_from_cli();
        return;
    }

    // --test-capture <name>: capture from one device for a few seconds and
    // print the peak level, then exit. Verifies a device without the GUI.
    // A `.monitor` name is an output monitor, everything else an input.
    if let Some(pos) = args.iter().position(|a| a == "--test-capture") {
        if let Some(name) = args.get(pos + 1) {
            let is_input = !name.ends_with(".monitor");
            let ok = SourcePipe::test_capture(name, is_input, 3);
            std::process::exit(if ok { 0 } else { 1 });
        } else {
            eprintln!("--test-capture needs a device name");
            std::process::exit(2);
        }
    }

    // --list-devices: print the device list and exit, no window, no capture.
    if args.contains(&"--list-devices".to_string()) {
        SourcePipe::list_devices();
        return;
    }

    // List all devices at startup
    SourcePipe::list_devices();

    nannou::app(model).update(update).run();
}

/// Print every PipeWire source with its live level (silence / noise / LIVE).
///
/// Only PipeWire sources are probed. Raw ALSA devices are skipped on
/// purpose: opening them directly takes them away from PipeWire, which puts
/// the matching sources into an error state. Every real device is reachable
/// as a PipeWire source anyway (outputs appear as `.monitor` sources).
fn probe_endpoints_from_cli() {
    let names: Vec<String> = audio::pipewire::list_sources()
        .into_iter()
        .map(|s| s.name)
        .collect();

    println!("\n=== PipeWire Source Levels ({} ms window) ===\n", audio::pipewire::PROBE_WINDOW_MS);
    if names.is_empty() {
        println!("  (no PipeWire sources found - is pactl available?)\n");
        return;
    }
    let results = audio::pipewire::probe_all(&names);
    for (name, result) in names.iter().zip(results) {
        match result {
            Some(p) => println!("  {:>16}  {}", p.display(), name),
            None => println!("  {:>16}  {}", "n/a", name),
        }
    }
    println!();
}

struct Model {
    source: SourcePipe,
    analyzer: AudioAnalyzer,
    renderer: Renderer,
    output_capture: OutputCapture,
    viz_picker: VizPicker,
    help_overlay: HelpOverlay,
    feedback: RefCell<FeedbackRenderer>,
    // Hold-alive RAII guard: this field exists only to keep the screensaver
    // inhibitor alive for the whole app lifetime. It is never read by design.
    #[allow(dead_code)]
    screensaver_inhibitor: Option<utils::ScreensaverInhibitor>,
    phase_offset: f32,
    prev_energy: f32,
    last_analysis: AudioAnalysis,
    /// Real seconds accumulated since the last audio analysis run.
    analysis_accum: f32,
    /// Track shift key state from raw events (more reliable than app.keys.mods)
    shift_held: bool,
    /// Manages Rhai scripted visualizations
    script_manager: ScriptManager,
}

fn model(app: &App) -> Model {
    let args: Vec<String> = env::args().collect();
    let windowed = args.contains(&"--windowed".to_string()) || args.contains(&"-w".to_string());
    let resolution = Resolution::current(windowed);
    app.set_exit_on_escape(false);

    let mut win = app
        .new_window()
        .view(view)
        .key_pressed(key_pressed)
        .mouse_pressed(mouse_pressed)
        .mouse_wheel(mouse_wheel)
        .raw_event(raw_event)
        .resized(resized)
        .size(resolution.width, resolution.height)
        .min_size(400, 400);

    if resolution.fullscreen {
        win = win.fullscreen();
    }

    let window_id = win.build().unwrap();

    // Get window for wgpu resources
    let window = app.window(window_id).unwrap();

    // Hide cursor in fullscreen mode
    if resolution.fullscreen {
        window.set_cursor_visible(false);
    }
    let device = window.device();
    let size = window.inner_size_pixels();
    let sample_count = window.msaa_samples();

    // Log actual window size vs requested size
    println!(
        "Window size: {}x{} (requested: {}x{})",
        size.0, size.1, resolution.width, resolution.height
    );

    // Create feedback renderer
    let feedback = FeedbackRenderer::new(
        device,
        [size.0, size.1],
        sample_count,
        Frame::TEXTURE_FORMAT,
    );

    // Inhibit screensaver in release mode
    let screensaver_inhibitor = if !cfg!(debug_assertions) {
        utils::ScreensaverInhibitor::new()
    } else {
        None
    };

    // Load config and extract values for audio analyzer and renderer
    let config = Config::load();
    let detection_config = config.detection();
    let viz_energy_ranges = config.viz_energy_ranges();

    // Initialize script manager with scripts directory
    let scripts_dir = PathBuf::from("scripts");
    let script_manager = ScriptManager::new(scripts_dir);

    let mut model = Model {
        source: SourcePipe::new(),
        analyzer: AudioAnalyzer::with_config(44100.0, detection_config.clone()),
        renderer: Renderer::with_cycling(detection_config, viz_energy_ranges),
        output_capture: OutputCapture::new(),
        viz_picker: VizPicker::new(),
        help_overlay: HelpOverlay::new(),
        feedback: RefCell::new(feedback),
        screensaver_inhibitor,
        phase_offset: 0.0,
        prev_energy: 0.0,
        last_analysis: AudioAnalysis::default(),
        analysis_accum: 0.0,
        shift_held: false,
        script_manager,
    };

    // Enable debug visualization if --debug or -d flag was passed
    let debug_enabled = args.contains(&"--debug".to_string()) || args.contains(&"-d".to_string());
    if debug_enabled {
        model.renderer.toggle_debug_viz();
    }

    // Ensure feedback renderer is properly sized to actual window dimensions
    // This handles cases where OS window manager resizes the window
    if size.0 != resolution.width || size.1 != resolution.height {
        resized(app, &mut model, vec2(size.0 as f32, size.1 as f32));
    }

    model
}

/// Period of the feedback-zoom sine oscillation, in seconds.
const SINE_ZOOM_PERIOD_SECS: f32 = 30.0;

fn update(app: &App, model: &mut Model, update: Update) {
    // Run audio analysis at ~60 Hz. Every detection constant (BPM tracking,
    // kick detector, auto-gain, band smoothing) is tuned for 60 fps. The loop
    // runs at the display refresh rate (nannou RefreshSync), so on a 120/240 Hz
    // monitor it is much faster and those constants would run too fast. The
    // render still runs every frame with the latest analysis; holding analysis
    // values for one extra frame is not visible.
    const ANALYSIS_INTERVAL: f32 = 1.0 / 60.0;
    let analysis = {
        model.analysis_accum += update.since_last.as_secs_f32();
        if model.analysis_accum >= ANALYSIS_INTERVAL * 0.85 {
            // Analyze with the real accumulated time as dt.
            let dt = model.analysis_accum;
            model.analysis_accum = 0.0;
            let samples = model.source.stream();
            model.analyzer.analyze(&samples, dt)
        } else {
            // Not due yet: reuse the previous analysis.
            model.last_analysis.clone()
        }
    };

    // Store for use in key handlers
    model.last_analysis = analysis.clone();

    // Update scripted visualization if active
    let bounds = app.window_rect();

    model.renderer.update(&analysis, bounds);
    let viz_info = model.renderer.viz_info();
    model.script_manager.update(&analysis, bounds, &viz_info);

    // Detect energy peak and flip zoom direction
    if analysis.energy >= VIZ_CHANGE_ENERGY_THRESHOLD && model.prev_energy < VIZ_CHANGE_ENERGY_THRESHOLD {
        model.phase_offset += std::f32::consts::PI; // Add 180 degrees to reverse direction
    }
    model.prev_energy = analysis.energy;

    // Update feedback zoom based on beat intensity (bass + energy peaks)
    {
        let mut feedback = model.feedback.borrow_mut();
        // Sine wave oscillation: zooms in and out
        let phase = app.time * std::f32::consts::TAU / SINE_ZOOM_PERIOD_SECS + model.phase_offset;
        let direction = phase.sin(); // -1 to 1
                                     // Base zoom follows sine wave
        let base_offset = 0.006 * direction;
        // Bass amplifies the current direction (zoom in faster or out faster)
        let bass_boost = analysis.bass * 0.012 * direction;
        feedback.scale = 1.0 + base_offset + bass_boost;
    }
}

fn view(app: &App, model: &Model, frame: Frame) {
    let window = app.main_window();
    let device = window.device();
    let queue = window.queue();
    let bounds = app.window_rect();

    // If a script is active, render it directly (no feedback effects)
    if model.script_manager.is_active() {
        let script_draw = app.draw();
        model.script_manager.draw(&script_draw, bounds);
        script_draw.to_frame(app, &frame).unwrap();
    } else {
        // Create draw context for primary visualization
        let primary_draw = app.draw();
        model.renderer.draw_primary(&primary_draw, bounds);

        // Create draw contexts for overlay visualizations
        let overlay_count = model.renderer.overlay_count();
        let overlay_draws: Vec<nannou::Draw> = (0..overlay_count).map(|_| app.draw()).collect();
        let overlay_draw_refs: Vec<&nannou::Draw> = overlay_draws.iter().collect();
        model.renderer.draw_overlays(&overlay_draw_refs, bounds);

        // Render through feedback buffer with burn blending and output to frame
        {
            let mut feedback = model.feedback.borrow_mut();
            feedback.render_with_overlays(
                device,
                queue,
                &primary_draw,
                &overlay_draw_refs,
                frame.texture_view(),
                Frame::TEXTURE_FORMAT,
                window.msaa_samples(),
            );
        }
    }

    // Draw debug visualization directly to frame (not through feedback)
    let debug_draw = app.draw();
    model.renderer.draw_debug_viz(&debug_draw, bounds);
    debug_draw.to_frame(app, &frame).unwrap();

    // Draw notification overlay directly to frame (not through feedback)
    let notification_draw = app.draw();
    model.renderer.draw_notification(&notification_draw, bounds);
    notification_draw.to_frame(app, &frame).unwrap();

    // Draw search overlay directly to frame (not through feedback)
    if model.output_capture.is_active() {
        let search_draw = app.draw();
        draw_device_picker(
            &search_draw,
            bounds,
            &model.output_capture,
            model.source.current_device(),
        );
        search_draw.to_frame(app, &frame).unwrap();
    }

    // Draw viz picker overlay directly to frame
    if model.viz_picker.active {
        let picker_draw = app.draw();
        draw_viz_picker(&picker_draw, bounds, &model.viz_picker);
        picker_draw.to_frame(app, &frame).unwrap();
    }

    // Draw help overlay directly to frame
    if model.help_overlay.visible {
        let help_draw = app.draw();
        model
            .help_overlay
            .draw(&help_draw, bounds, model.renderer.is_locked());
        help_draw.to_frame(app, &frame).unwrap();
    }
}

fn resized(app: &App, model: &mut Model, size: Vec2) {
    let window = app.main_window();
    let device = window.device();
    let sample_count = window.msaa_samples();

    model.feedback.borrow_mut().resize(
        device,
        [size.x as u32, size.y as u32],
        sample_count,
        Frame::TEXTURE_FORMAT,
    );
}

fn raw_event(_app: &App, model: &mut Model, event: &WindowEvent) {
    // Track shift key state from raw events for reliable modifier detection
    if let WindowEvent::ModifiersChanged(mods) = event {
        model.shift_held = mods.shift();
    }
}

fn key_pressed(app: &App, model: &mut Model, key: Key) {
    // Search takes priority over the picker, matching the old parameter order
    let mode = if model.output_capture.search_active {
        Mode::Search
    } else if model.viz_picker.active {
        Mode::VizPicker
    } else {
        Mode::Normal
    };
    let action = parse_key(key, app.keys.mods.shift(), mode);

    match action {
        Some(Action::Quit) => app.quit(),
        Some(Action::ShowHelp) => {
            model.help_overlay.toggle();
            model.viz_picker.hide(); // Close picker when showing help
        }

        // Search mode actions (audio device search)
        Some(Action::SearchCancel) => model.output_capture.cancel(),
        Some(Action::SearchMoveUp) => model.output_capture.move_up(),
        Some(Action::SearchMoveDown) => model.output_capture.move_down(),
        Some(Action::SearchSwitchLeft) | Some(Action::SearchSwitchRight) => {
            model.output_capture.switch_column()
        }
        Some(Action::SearchBackspace) => model.output_capture.backspace(),
        Some(Action::SearchInput(c)) => model.output_capture.append_char(c),
        Some(Action::SearchConfirm) => {
            if let Some(entry) = model.output_capture.select() {
                // Select by name, not by index: the device list may have
                // changed since the search overlay was opened.
                let msg =
                    if let Some((_, success)) = model.source.select_device_by_name(&entry.name, entry.is_input) {
                        if success {
                            format!("{}", entry.name)
                        } else {
                            format!("{} - FAILED", entry.name)
                        }
                    } else {
                        format!("{} - INVALID", entry.name)
                    };
                model.renderer.show_notification(msg);
            }
            model.output_capture.cancel();
        }
        Some(Action::SearchProbe) => {
            model.output_capture.probe_all();
            model.renderer.show_notification("Probed PipeWire source levels".to_string());
        }

        // Viz picker mode actions
        Some(Action::VizPickerShow) => {
            model.help_overlay.hide();
            model.viz_picker.update_active_states(
                model.renderer.current_idx(),
                model.renderer.overlay_indices(),
            );
            model.viz_picker.show();
        }
        Some(Action::VizPickerHide) => model.viz_picker.hide(),
        Some(Action::VizPickerMoveUp) => model.viz_picker.move_up(),
        Some(Action::VizPickerMoveDown) => model.viz_picker.move_down(),
        Some(Action::VizPickerSelect) => {
            if let Some(idx) = model.viz_picker.selected_viz_index() {
                model.script_manager.deactivate();
                if let Some(name) = model.renderer.set_visualization(idx) {
                    model
                        .renderer
                        .show_notification(format!("[{}] {}", idx, name));
                }
                model.viz_picker.update_active_states(
                    model.renderer.current_idx(),
                    model.renderer.overlay_indices(),
                );
            }
            model.viz_picker.hide();
        }
        Some(Action::VizPickerToggle) => {
            if let Some(idx) = model.viz_picker.selected_viz_index() {
                model.renderer.toggle_overlay(idx);
                model.viz_picker.update_active_states(
                    model.renderer.current_idx(),
                    model.renderer.overlay_indices(),
                );
            }
        }

        // Normal mode actions
        Some(Action::StartSearch) => model.output_capture.start_search(),
        Some(Action::ToggleDebugViz) => model.renderer.toggle_debug_viz(),
        Some(Action::ToggleLock) => {
            model.renderer.toggle_lock();
            let status = if model.renderer.is_locked() {
                "LOCKED"
            } else {
                "UNLOCKED"
            };
            model
                .renderer
                .show_notification(format!("Auto-cycling: {}", status));
        }
        Some(Action::CycleNext) => {
            model.script_manager.deactivate();
            model.renderer.cycle_next(&model.last_analysis);
        }
        Some(Action::CycleScript) => {
            if let Some(name) = model.script_manager.cycle_next() {
                model
                    .renderer
                    .show_notification(format!("Script: {}", name));
            } else {
                model
                    .renderer
                    .show_notification("No scripts found in scripts/".to_string());
            }
        }

        None => {} // Unhandled key
    }
}

fn mouse_pressed(_app: &App, model: &mut Model, button: MouseButton) {
    if !model.viz_picker.active {
        return;
    }

    match button {
        MouseButton::Left => {
            // Select the visualization
            if let Some(idx) = model.viz_picker.selected_viz_index() {
                model.script_manager.deactivate();
                if let Some(name) = model.renderer.set_visualization(idx) {
                    model
                        .renderer
                        .show_notification(format!("[{}] {}", idx, name));
                }
                model.viz_picker.update_active_states(
                    model.renderer.current_idx(),
                    model.renderer.overlay_indices(),
                );
            }
            model.viz_picker.hide();
        }
        MouseButton::Right => {
            // Toggle as overlay
            if let Some(idx) = model.viz_picker.selected_viz_index() {
                model.renderer.toggle_overlay(idx);
                model.viz_picker.update_active_states(
                    model.renderer.current_idx(),
                    model.renderer.overlay_indices(),
                );
            }
        }
        _ => {}
    }
}

fn mouse_wheel(_app: &App, model: &mut Model, delta: MouseScrollDelta, _phase: TouchPhase) {
    // Close help when scrolling
    model.help_overlay.hide();

    // If picker not active, show it first
    if !model.viz_picker.active {
        model.viz_picker.update_active_states(
            model.renderer.current_idx(),
            model.renderer.overlay_indices(),
        );
        model.viz_picker.show();
    }

    // Navigate based on scroll direction
    match delta {
        MouseScrollDelta::LineDelta(_, y) => {
            if y > 0.0 {
                model.viz_picker.move_up();
            } else if y < 0.0 {
                model.viz_picker.move_down();
            }
        }
        MouseScrollDelta::PixelDelta(pos) => {
            if pos.y > 10.0 {
                model.viz_picker.move_up();
            } else if pos.y < -10.0 {
                model.viz_picker.move_down();
            }
        }
    }
}
