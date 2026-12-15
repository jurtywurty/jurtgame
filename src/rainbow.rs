//! Rainbow mode. Drop-in replacements for macroquad's 2D drawing calls: with rainbow mode
//! on, every colour that is not nearly black is swapped for a rainbow colour that moves
//! with the position on screen and with time, keeping its brightness and transparency.
//! Near-black colours (shadows and dimmed backdrops) are left alone.

use macroquad::prelude as mq;
use macroquad::prelude::Color;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Standard hue/saturation/value to RGB. `h` is in turns (wraps around).
pub fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let (i, f) = (h.floor() as i32, h.fract());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// The colour to really draw at screen position (x, y).
pub fn tint(c: Color, x: f32, y: f32) -> Color {
    if !ON.load(Ordering::Relaxed) {
        return c;
    }
    let v = c.r.max(c.g).max(c.b);
    if v < 0.12 {
        return c;
    }
    let hue = x * 0.0012 + y * 0.0009 + mq::get_time() as f32 * 0.35;
    let [r, g, b] = hsv(hue, 0.8, v);
    Color::new(r, g, b, c.a)
}

pub fn draw_rectangle(x: f32, y: f32, w: f32, h: f32, c: Color) {
    mq::draw_rectangle(x, y, w, h, tint(c, x + w / 2.0, y + h / 2.0));
}

pub fn draw_rectangle_lines(x: f32, y: f32, w: f32, h: f32, t: f32, c: Color) {
    mq::draw_rectangle_lines(x, y, w, h, t, tint(c, x + w / 2.0, y + h / 2.0));
}

pub fn draw_line(x1: f32, y1: f32, x2: f32, y2: f32, t: f32, c: Color) {
    mq::draw_line(x1, y1, x2, y2, t, tint(c, (x1 + x2) / 2.0, (y1 + y2) / 2.0));
}

/// Text gets a rainbow that runs along the letters, not one colour for the whole string.
pub fn draw_text(text: &str, x: f32, y: f32, size: f32, c: Color) {
    if !ON.load(Ordering::Relaxed) || c.r.max(c.g).max(c.b) < 0.12 {
        mq::draw_text(text, x, y, size, c);
        return;
    }
    let mut pen = x;
    let mut buf = [0u8; 4];
    for ch in text.chars() {
        let s: &str = ch.encode_utf8(&mut buf);
        mq::draw_text(s, pen, y, size, tint(c, pen, y));
        pen += mq::measure_text(s, None, size as u16, 1.0).width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_hits_the_primaries() {
        assert_eq!(hsv(0.0, 1.0, 1.0), [1.0, 0.0, 0.0]);
        assert_eq!(hsv(1.0 / 3.0, 1.0, 1.0), [0.0, 1.0, 0.0]);
        let [r, g, b] = hsv(2.0 / 3.0, 1.0, 1.0);
        assert!(r.abs() < 1e-5 && g.abs() < 1e-5 && (b - 1.0).abs() < 1e-5);
        assert_eq!(hsv(1.5, 0.0, 0.5), [0.5, 0.5, 0.5]);
        assert_eq!(hsv(-0.25, 1.0, 1.0), hsv(0.75, 1.0, 1.0));
    }
}
