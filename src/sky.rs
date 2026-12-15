//! Day and night cycle: sky colour, world brightness and where the sun and moon are.

use macroquad::prelude::{vec3, Vec3};

pub struct Sky {
    pub colour: (f32, f32, f32),
    /// Multiplied into every lit block colour by the shader (rgb, last value unused).
    pub light: [f32; 4],
    /// Unit vector pointing at the sun. The moon is on the opposite side.
    pub sun: Vec3,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `time` is the fraction of a day: 0.0 midnight, 0.25 sunrise, 0.5 noon, 0.75 sunset.
pub fn at(time: f32) -> Sky {
    let a = time * std::f32::consts::TAU;
    let height = -a.cos();
    let day = smooth(-0.2, 0.2, height);
    // 1.0 right at sunrise or sunset, fading to 0.0 once the sun is well away from the horizon.
    let twilight = (1.0 - height.abs() / 0.3).clamp(0.0, 1.0);

    let sky = mix([0.03, 0.045, 0.13], [0.55, 0.75, 0.94], day);
    let sky = mix(sky, [1.0, 0.45, 0.16], twilight * 0.8);

    let light = mix([0.30, 0.36, 0.58], [1.0, 1.0, 1.0], day);
    let light = mix(light, [1.0, 0.78, 0.60], twilight * 0.4);

    Sky {
        colour: (sky[0], sky[1], sky[2]),
        light: [light[0], light[1], light[2], 1.0],
        sun: vec3(a.sin(), height, 0.35).normalize(),
    }
}

/// 24 hour clock text for a time of day.
pub fn clock(time: f32) -> String {
    let minutes = (time.rem_euclid(1.0) * 1440.0) as i32 % 1440;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The next of sunrise, noon, sunset and midnight after `time`.
pub fn next_phase(time: f32) -> f32 {
    let time = time.rem_euclid(1.0);
    for p in [0.25, 0.5, 0.75] {
        if time < p - 0.001 {
            return p;
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_is_bright_and_midnight_is_dark() {
        let (noon, night) = (at(0.5), at(0.0));
        assert!(noon.light[0] > 0.99 && noon.light[2] > 0.99);
        assert!(night.light[0] < 0.35 && night.light[2] > night.light[0]);
        assert!(noon.sun.y > 0.9 && night.sun.y < -0.9);
        assert!(noon.colour.2 > night.colour.2 * 5.0);
    }

    #[test]
    fn clock_and_phases() {
        assert_eq!(clock(0.5), "12:00");
        assert_eq!(clock(0.0), "00:00");
        assert_eq!(clock(0.25), "06:00");
        assert_eq!(next_phase(0.4), 0.5);
        assert_eq!(next_phase(0.5), 0.75);
        assert_eq!(next_phase(0.8), 0.0);
        assert_eq!(next_phase(0.0), 0.25);
    }
}
