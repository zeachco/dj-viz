//! Shared skeleton palette: band->bone-colour table and hue shifting.
//! Used by dancing_skeletons and shuffling_skeletons (was copy-pasted).

use nannou::color::{rgb, Rgb};

pub fn band_to_color(band: usize) -> Rgb<u8> {
    match band {
        0 => rgb(255, 50, 50),
        1 => rgb(255, 120, 50),
        2 => rgb(255, 200, 50),
        3 => rgb(200, 255, 50),
        4 => rgb(50, 255, 100),
        5 => rgb(50, 200, 255),
        6 => rgb(100, 100, 255),
        7 => rgb(200, 100, 255),
        _ => rgb(255, 255, 255),
    }
}

pub fn shift_hue(color: Rgb<u8>, shift: f32) -> Rgb<u8> {
    let r = color.red as f32 / 255.0;
    let g = color.green as f32 / 255.0;
    let b = color.blue as f32 / 255.0;

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let mut h = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };

    if h < 0.0 {
        h += 360.0;
    }

    let s = if max == 0.0 { 0.0 } else { delta / max };
    let v = max;

    h = (h + shift * 360.0) % 360.0;

    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;

    let (r_prime, g_prime, b_prime) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    rgb(
        ((r_prime + m) * 255.0) as u8,
        ((g_prime + m) * 255.0) as u8,
        ((b_prime + m) * 255.0) as u8,
    )
}
