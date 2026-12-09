//! Device picker overlay: two columns of audio devices with search.
//!
//! Outputs on the left, inputs on the right. One query filters both
//! columns. The overlay uses the full window height, and the list area
//! scrolls so the selection always stays visible.
//!
//! NOTE: nannou centers the text bounding box on `.xy()` and aligns the
//! text inside it (vertically by `y_align`, which defaults to Middle).
//! All helpers here therefore take the *center* of a text line, and
//! `draw_text_line` adds half the box width to place the left edge.

use crate::audio::output_capture::{Column, OutputCapture};
use nannou::prelude::*;

const PADDING: f32 = 40.0;
const COLUMN_GAP: f32 = 40.0;
const LINE_HEIGHT: f32 = 28.0;
const FONT_SIZE: u32 = 18;
const HEADER_FONT_SIZE: u32 = 16;

fn white() -> Rgba<f32> {
    rgba(1.0, 1.0, 1.0, 1.0)
}

fn dim() -> Rgba<f32> {
    rgba(1.0, 1.0, 1.0, 0.5)
}

fn highlight() -> Rgba<f32> {
    rgba(0.3, 0.8, 1.0, 1.0)
}

fn current_color() -> Rgba<f32> {
    rgba(0.6, 1.0, 0.6, 1.0)
}

/// Screen area of one device column.
struct ColumnArea {
    x: f32,
    width: f32,
    items_top: f32,
    items_bottom: f32,
}

/// Draw one line of text with its left edge at `left` and its vertical
/// center at `y_center`.
fn draw_text_line(
    draw: &Draw,
    text: &str,
    left: f32,
    y_center: f32,
    width: f32,
    font_size: u32,
    color: Rgba<f32>,
) {
    draw.text(text)
        .xy(pt2(left + width / 2.0, y_center))
        .wh(pt2(width, LINE_HEIGHT))
        .left_justify()
        .no_line_wrap()
        .color(color)
        .font_size(font_size);
}

/// Draw the device picker overlay.
///
/// `current` is the name and direction of the device being captured right
/// now; matching entries are marked in the lists and the device is named
/// above the search field.
pub fn draw_device_picker(
    draw: &Draw,
    bounds: Rect,
    picker: &OutputCapture,
    current: Option<(&str, bool)>,
) {
    let left = bounds.left();
    let right = bounds.right();
    let top = bounds.top();
    let bottom = bounds.bottom();

    // Full-screen dimmed background
    draw.rect()
        .x_y((left + right) / 2.0, (top + bottom) / 2.0)
        .w_h(bounds.w(), bounds.h())
        .color(rgba(0.0, 0.0, 0.0, 0.85));

    let content_left = left + PADDING;
    let content_w = bounds.w() - PADDING * 2.0;

    // Current device, above the search field
    let current_text = match current {
        Some((name, is_input)) => format!(
            "Using: {} ({})",
            name,
            if is_input { "input" } else { "output" }
        ),
        None => "Using: (none)".to_string(),
    };
    let current_center = top - PADDING - LINE_HEIGHT / 2.0;
    draw_text_line(
        draw,
        &current_text,
        content_left,
        current_center,
        content_w,
        FONT_SIZE,
        current_color(),
    );

    // Search field
    let search_center = current_center - LINE_HEIGHT;
    draw_text_line(
        draw,
        &format!("Search: {}_", picker.query),
        content_left,
        search_center,
        content_w,
        FONT_SIZE,
        white(),
    );

    // Key hints, right of the search field
    draw.text("Tab or ←/→: switch column · Enter: select · Esc: close")
        .xy(pt2(content_left + content_w / 2.0, search_center))
        .wh(pt2(content_w, LINE_HEIGHT))
        .right_justify()
        .no_line_wrap()
        .color(dim())
        .font_size(HEADER_FONT_SIZE);

    // Separator under the search field
    let sep_y = search_center - LINE_HEIGHT * 0.7;
    draw.line()
        .start(pt2(content_left, sep_y))
        .end(pt2(right - PADDING, sep_y))
        .color(rgba(1.0, 1.0, 1.0, 0.3))
        .weight(1.0);

    // Column geometry
    let col_w = (bounds.w() - PADDING * 2.0 - COLUMN_GAP) / 2.0;
    let out_x = content_left;
    let in_x = out_x + col_w + COLUMN_GAP;
    let header_center = sep_y - LINE_HEIGHT * 0.9;
    let items_top = header_center - LINE_HEIGHT * 0.7;
    let items_bottom = bottom + PADDING;

    draw_text_line(
        draw,
        &format!("OUTPUTS ({})", picker.outputs.len()),
        out_x,
        header_center,
        col_w,
        HEADER_FONT_SIZE,
        dim(),
    );
    draw_text_line(
        draw,
        &format!("INPUTS ({})", picker.inputs.len()),
        in_x,
        header_center,
        col_w,
        HEADER_FONT_SIZE,
        dim(),
    );

    draw_column(
        draw,
        picker,
        Column::Output,
        ColumnArea {
            x: out_x,
            width: col_w,
            items_top,
            items_bottom,
        },
        current,
    );
    draw_column(
        draw,
        picker,
        Column::Input,
        ColumnArea {
            x: in_x,
            width: col_w,
            items_top,
            items_bottom,
        },
        current,
    );
}

fn draw_column(
    draw: &Draw,
    picker: &OutputCapture,
    column: Column,
    area: ColumnArea,
    current: Option<(&str, bool)>,
) {
    let x = area.x;
    let width = area.width;
    let items_top = area.items_top;
    let items_bottom = area.items_bottom;
    let is_active = picker.column == column;
    let list = match column {
        Column::Output => &picker.outputs,
        Column::Input => &picker.inputs,
    };
    let selected = if is_active { picker.active_idx() } else { usize::MAX };

    // Center of row `r`; `up` shifts rows down by one when the "up"
    // indicator occupies row 0
    let row_center = |r: usize, up: f32| items_top - LINE_HEIGHT * (r as f32 + 1.0 + up);

    // Frame around the active column
    if is_active {
        let frame_h = items_top - items_bottom;
        draw.rect()
            .x_y(x + width / 2.0, items_top - frame_h / 2.0)
            .w_h(width + 20.0, frame_h)
            .stroke(rgba(1.0, 1.0, 1.0, 0.2))
            .stroke_weight(1.0)
            .no_fill();
    }

    if list.is_empty() {
        draw_text_line(draw, "(none)", x, row_center(0, 0.0), width, FONT_SIZE, dim());
        return;
    }

    // Scroll window that keeps the selection visible. The selection is
    // placed inside a window of `slots` rows, where `slots` reserves one
    // row for each possible "more" indicator, so the selection always
    // lands on a drawn row.
    let max_rows = (((items_top - items_bottom) / LINE_HEIGHT) as usize).max(3);
    let slots = max_rows.saturating_sub(2).max(1);
    let mut first = 0usize;
    if selected != usize::MAX {
        first = selected.saturating_sub(slots / 2);
        if selected >= first + slots {
            first = selected + 1 - slots;
        }
    }

    // Items that fit after the up indicator, then the down indicator row
    let mut drawn = max_rows.saturating_sub(if first > 0 { 1 } else { 0 });
    drawn = drawn.min(list.len().saturating_sub(first));
    let down_count = list.len().saturating_sub(first + drawn);
    if down_count > 0 {
        drawn = drawn.saturating_sub(1);
    }
    let up = if first > 0 { 1.0 } else { 0.0 };

    // Row highlight for the selected item
    if selected != usize::MAX && selected >= first && selected < first + drawn {
        let row = selected - first + if first > 0 { 1 } else { 0 };
        draw.rect()
            .x_y(x + width / 2.0, row_center(row, up))
            .w_h(width, LINE_HEIGHT)
            .color(rgba(0.3, 0.8, 1.0, 0.18));
    }

    if first > 0 {
        draw_text_line(
            draw,
            &format!("  ↑ {} more", first),
            x,
            row_center(0, 0.0),
            width,
            FONT_SIZE,
            dim(),
        );
    }

    for row in 0..drawn {
        let idx = first + row;
        let entry = &list[idx];
        let y = row_center(row + if first > 0 { 1 } else { 0 }, 0.0);

        let is_current = current
            .map(|(name, is_input)| entry.name == name && entry.is_input == is_input)
            .unwrap_or(false);

        let prefix = if idx == selected { "> " } else { "  " };
        let mut text = format!("{}{}", prefix, truncate(&entry.name, width));
        if let Some(probe) = &entry.probe {
            text.push_str(&format!("  {}", probe.display()));
        }
        if is_current {
            text.push_str("  (current)");
        }

        let color = if idx == selected {
            highlight()
        } else if is_current {
            current_color()
        } else {
            white()
        };

        draw_text_line(draw, &text, x, y, width, FONT_SIZE, color);
    }

    if down_count > 0 {
        let row = drawn + if first > 0 { 1 } else { 0 };
        draw_text_line(
            draw,
            &format!("  ↓ {} more", down_count),
            x,
            row_center(row, 0.0),
            width,
            FONT_SIZE,
            dim(),
        );
    }
}

/// Cut a long name so it fits the column width, with a trailing ellipsis.
fn truncate(text: &str, width: f32) -> String {
    // Rough glyph width for the default font at FONT_SIZE
    let max_chars = ((width - 30.0) / (FONT_SIZE as f32 * 0.55)).max(4.0) as usize;
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max_chars - 1).collect();
    cut.push('…');
    cut
}