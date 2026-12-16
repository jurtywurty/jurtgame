//! The pictures on the touch buttons, drawn from simple shapes so they stay sharp at any size.

use macroquad::prelude::*;

use crate::touch::Context;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Jump,
    Sneak,
    FlyUp,
    FlyDown,
    Do(Context),
    Pause,
    View,
    Chat,
    Inventory,
    Close,
}

/// Draws an icon centred on `centre` and reaching `size` from it each way: white over a
/// dark shadow, so it reads against both sky and cave.
pub fn draw(icon: Icon, centre: Vec2, size: f32) {
    let shadow = Color::new(0.0, 0.0, 0.0, 0.8);
    Pen { at: centre + Vec2::splat(size * 0.09), size, colour: shadow }.icon(icon);
    Pen { at: centre, size, colour: WHITE }.icon(icon);
}

/// Draws in units of the icon's size, with (0, 0) in its middle and y downwards.
struct Pen {
    at: Vec2,
    size: f32,
    colour: Color,
}

impl Pen {
    fn p(&self, x: f32, y: f32) -> Vec2 {
        self.at + vec2(x, y) * self.size
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        let c = self.p(x, y);
        draw_circle(c.x, c.y, r * self.size, self.colour);
    }

    /// Joined lines with round ends.
    fn stroke(&self, points: &[(f32, f32)], width: f32) {
        for w in points.windows(2) {
            let (a, b) = (self.p(w[0].0, w[0].1), self.p(w[1].0, w[1].1));
            draw_line(a.x, a.y, b.x, b.y, width * self.size, self.colour);
        }
        for &(x, y) in points {
            self.dot(x, y, width / 2.0);
        }
    }

    /// A filled convex shape.
    fn fill(&self, points: &[(f32, f32)]) {
        let at = |i: usize| self.p(points[i].0, points[i].1);
        for i in 1..points.len() - 1 {
            draw_triangle(at(0), at(i), at(i + 1), self.colour);
        }
    }

    fn block(&self, x: f32, y: f32, w: f32, h: f32) {
        self.fill(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
    }

    /// Part of a circle, from one angle to another in turns, clockwise from the right.
    fn arc(&self, x: f32, y: f32, r: f32, from: f32, to: f32, width: f32) {
        let points: Vec<(f32, f32)> = (0..=16)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / 16.0) * std::f32::consts::TAU;
                (x + a.cos() * r, y + a.sin() * r)
            })
            .collect();
        self.stroke(&points, width);
    }

    fn icon(&self, icon: Icon) {
        const W: f32 = 0.18;
        match icon {
            // An arrow leaving the ground, and one coming down to it.
            Icon::Jump => {
                self.fill(&[(0.0, -0.95), (0.7, -0.15), (-0.7, -0.15)]);
                self.block(-0.22, -0.2, 0.44, 0.65);
                self.stroke(&[(-0.7, 0.8), (0.7, 0.8)], W);
            }
            Icon::Sneak => {
                self.block(-0.22, -0.9, 0.44, 0.65);
                self.fill(&[(0.0, 0.55), (-0.7, -0.25), (0.7, -0.25)]);
                self.stroke(&[(-0.7, 0.8), (0.7, 0.8)], W);
            }
            // Two chevrons, for flying.
            Icon::FlyUp => {
                self.stroke(&[(-0.65, 0.0), (0.0, -0.65), (0.65, 0.0)], 0.24);
                self.stroke(&[(-0.65, 0.65), (0.0, 0.0), (0.65, 0.65)], 0.24);
            }
            Icon::FlyDown => {
                self.stroke(&[(-0.65, -0.65), (0.0, 0.0), (0.65, -0.65)], 0.24);
                self.stroke(&[(-0.65, 0.0), (0.0, 0.65), (0.65, 0.0)], 0.24);
            }
            // A sword.
            Icon::Do(Context::Attack) => {
                self.fill(&[(0.85, -0.85), (0.75, -0.45), (-0.2, 0.5), (-0.5, 0.2), (0.45, -0.75)]);
                self.stroke(&[(-0.65, 0.0), (0.0, 0.65)], W);
                self.stroke(&[(-0.35, 0.35), (-0.75, 0.75)], 0.22);
            }
            // A sailing boat.
            Icon::Do(Context::Board) => {
                self.fill(&[(-0.9, 0.25), (0.9, 0.25), (0.5, 0.75), (-0.5, 0.75)]);
                self.stroke(&[(-0.05, 0.2), (-0.05, -0.85)], 0.12);
                self.fill(&[(0.1, -0.8), (0.7, 0.05), (0.1, 0.05)]);
            }
            // An arrow out through a doorway.
            Icon::Do(Context::GetOut) => {
                self.stroke(&[(0.0, -0.8), (-0.75, -0.8), (-0.75, 0.8), (0.0, 0.8)], W);
                self.stroke(&[(-0.3, 0.0), (0.5, 0.0)], W);
                self.fill(&[(0.95, 0.0), (0.4, -0.5), (0.4, 0.5)]);
            }
            // A door and its knob.
            Icon::Do(Context::Door) => {
                self.stroke(&[(-0.55, 0.85), (-0.55, -0.85), (0.55, -0.85), (0.55, 0.85), (-0.55, 0.85)], W);
                self.dot(0.22, 0.05, 0.15);
            }
            // A touch: a dot with rings spreading from it.
            Icon::Do(Context::Use) => {
                self.dot(0.0, 0.0, 0.28);
                for turn in 0..4 {
                    let from = turn as f32 / 4.0 + 0.045;
                    self.arc(0.0, 0.0, 0.72, from, from + 0.16, W);
                }
            }
            // A cube.
            Icon::Do(Context::Place) => {
                let outline = [(0.0, -0.9), (0.8, -0.45), (0.8, 0.45), (0.0, 0.9), (-0.8, 0.45), (-0.8, -0.45), (0.0, -0.9)];
                self.stroke(&outline, W);
                self.stroke(&[(-0.8, -0.45), (0.0, 0.0), (0.8, -0.45)], W);
                self.stroke(&[(0.0, 0.0), (0.0, 0.9)], W);
            }
            // An apple.
            Icon::Do(Context::Eat) => {
                self.dot(-0.25, 0.2, 0.52);
                self.dot(0.25, 0.2, 0.52);
                self.dot(0.0, 0.38, 0.5);
                self.stroke(&[(0.0, -0.25), (0.08, -0.75)], 0.14);
                self.fill(&[(0.12, -0.65), (0.4, -0.92), (0.72, -0.85), (0.45, -0.6)]);
            }
            // A bow with an arrow drawn across it.
            Icon::Do(Context::Shoot) => {
                self.arc(-0.25, 0.25, 0.9, -0.5 + 0.02, 0.0 - 0.02, W);
                self.stroke(&[(-1.0, 0.25), (-0.25, 1.0)], 0.1);
                self.stroke(&[(-0.6, 0.6), (0.55, -0.55)], 0.14);
                self.fill(&[(0.9, -0.9), (0.75, -0.3), (0.3, -0.75)]);
            }
            Icon::Pause => {
                self.block(-0.6, -0.8, 0.4, 1.6);
                self.block(0.2, -0.8, 0.4, 1.6);
            }
            // An eye.
            Icon::View => {
                self.arc(0.0, 0.62, 1.15, 0.66, 0.84, W);
                self.arc(0.0, -0.62, 1.15, 0.16, 0.34, W);
                self.dot(0.0, 0.0, 0.34);
            }
            // A speech bubble.
            Icon::Chat => {
                self.stroke(&[(-0.9, -0.7), (0.9, -0.7), (0.9, 0.4), (-0.15, 0.4), (-0.6, 0.85), (-0.6, 0.4), (-0.9, 0.4), (-0.9, -0.7)], W);
                for x in [-0.4, 0.0, 0.4] {
                    self.dot(x, -0.15, 0.13);
                }
            }
            // Four slots.
            Icon::Inventory => {
                for (x, y) in [(-0.8, -0.8), (0.1, -0.8), (-0.8, 0.1), (0.1, 0.1)] {
                    self.block(x, y, 0.7, 0.7);
                }
            }
            Icon::Close => {
                self.stroke(&[(-0.65, -0.65), (0.65, 0.65)], 0.26);
                self.stroke(&[(0.65, -0.65), (-0.65, 0.65)], 0.26);
            }
        }
    }
}
