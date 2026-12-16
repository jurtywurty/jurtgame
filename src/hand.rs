//! The invisible hand: a block that floats at the lower right of the view and moves
//! when you place, break or change blocks. There is no arm, only the block.

use macroquad::prelude::{vec3, Mat4, Quat};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Swing {
    None,
    Place,
    Break,
}

const PLACE_SECONDS: f32 = 0.28;
const BREAK_SECONDS: f32 = 0.32;
const SWAP_SECONDS: f32 = 0.2;

/// How the held item is shown, set in the cheats menu.
#[derive(Clone, Copy)]
pub struct Style {
    /// Spin angle around the item's own vertical axis, in radians.
    pub spin: f32,
    pub tool: bool,
    pub size: f32,
    /// 1 right hand, -1 left hand, 0 centred.
    pub side: f32,
}

impl Default for Style {
    fn default() -> Self {
        Style { spin: 0.0, tool: false, size: 1.0, side: 1.0 }
    }
}

pub struct Hand {
    swing: Swing,
    /// Seconds into the current swing.
    t: f32,
    /// Seconds into the swap pop-up; at or above `SWAP_SECONDS` it is finished.
    swap: f32,
    /// Walking bob phase, in radians.
    bob: f32,
    /// How strongly the bob shows, easing in and out as you start and stop walking.
    bob_amount: f32,
}

impl Default for Hand {
    fn default() -> Self {
        Hand { swing: Swing::None, t: 0.0, swap: SWAP_SECONDS, bob: 0.0, bob_amount: 0.0 }
    }
}

impl Hand {
    /// Starts a swing. A new one restarts the animation, so tapping fast keeps it lively.
    pub fn swing(&mut self, kind: Swing) {
        self.swing = kind;
        self.t = 0.0;
    }

    /// The block in hand changed: it pops up from below.
    pub fn swap(&mut self) {
        self.swap = 0.0;
    }

    pub fn update(&mut self, dt: f32, walking: bool) {
        if self.swing != Swing::None {
            self.t += dt;
            if self.t >= self.duration() {
                self.swing = Swing::None;
                self.t = 0.0;
            }
        }
        self.swap = (self.swap + dt).min(SWAP_SECONDS);
        let target = if walking { 1.0 } else { 0.0 };
        self.bob_amount += (target - self.bob_amount) * (dt * 8.0).min(1.0);
        if walking {
            self.bob += dt * 9.0;
        }
    }

    fn duration(&self) -> f32 {
        match self.swing {
            Swing::Place => PLACE_SECONDS,
            Swing::Break => BREAK_SECONDS,
            Swing::None => 1.0,
        }
    }

    pub fn is_swinging(&self) -> bool {
        self.swing != Swing::None
    }

    /// Model matrix of a plain block with the default style.
    #[cfg(test)]
    pub fn model(&self) -> Mat4 {
        self.pose(&Style::default())
    }

    /// The player's own arm, in view space: it moves as the block does, reaching in from
    /// below the corner of the view. `side` as in `Style`; the mesh hangs down -Y from
    /// the shoulder.
    pub fn arm_pose(&self, side: f32) -> Mat4 {
        let side = if side < 0.0 { -1.0 } else { 1.0 };
        // How far the block's own pose has moved from rest carries over to the arm.
        let held = self.pose(&Style { side, ..Style::default() });
        let rest = Hand::default().pose(&Style { side, ..Style::default() });
        let shift = held.w_axis.truncate() - rest.w_axis.truncate();
        let reach = vec3(-0.38 * side, 0.55, -1.0).normalize();
        Mat4::from_translation(vec3(0.62 * side, -0.62, -0.62) + shift)
            * Mat4::from_quat(Quat::from_rotation_arc(vec3(0.0, -1.0, 0.0), reach))
            * Mat4::from_rotation_y(0.6 * side)
            * Mat4::from_scale(vec3(0.8, 0.8, 0.8))
    }

    /// Model matrix in view space: +X right, +Y up, -Z forward.
    pub fn pose(&self, style: &Style) -> Mat4 {
        let (mut x, mut y, mut z) = (0.40f32, -0.33f32, -0.85f32);
        let (mut rx, mut ry, mut rz) = (0.25f32, -0.45f32, 0.0f32);

        // Walking: a small figure-eight.
        x += self.bob.cos() * 0.012 * self.bob_amount;
        y += (self.bob * 2.0).sin().abs() * 0.02 * self.bob_amount - 0.01 * self.bob_amount;

        // Pop up after changing blocks.
        let w = 1.0 - self.swap / SWAP_SECONDS;
        y -= w * w * 0.6;

        if self.swing != Swing::None {
            let p = (self.t / self.duration()).clamp(0.0, 1.0);
            let s = (std::f32::consts::PI * p).sin();
            match self.swing {
                // Push forward into the world and tip down, like pressing a block into place.
                Swing::Place => {
                    z -= 0.28 * s;
                    y -= 0.07 * s;
                    x -= 0.06 * s;
                    rx -= 0.4 * s;
                }
                // Chop: lift, then swing across and down.
                Swing::Break => {
                    let up = (std::f32::consts::PI * p.min(0.35) / 0.35 * 0.5).sin() * (1.0 - p);
                    rx -= 0.95 * s;
                    rz += 0.5 * s;
                    ry -= 0.25 * s;
                    x -= 0.2 * s;
                    y += 0.1 * up - 0.06 * s;
                    z -= 0.22 * s;
                }
                Swing::None => {}
            }
        }

        if style.tool {
            // Tools are held upright-ish with the head forward.
            rz -= 0.5;
            rx -= 0.3;
        }
        // Mirror for the left hand; the centre has no sideways lean at all.
        x *= style.side;
        ry *= style.side;
        rz *= style.side;
        let k = 0.2 * style.size;
        Mat4::from_translation(vec3(x, y, z))
            * Mat4::from_rotation_z(rz)
            * Mat4::from_rotation_y(ry)
            * Mat4::from_rotation_x(rx)
            * Mat4::from_scale(vec3(k, k, k))
            * Mat4::from_rotation_y(style.spin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finite(m: &Mat4) -> bool {
        m.to_cols_array().iter().all(|v| v.is_finite())
    }

    #[test]
    fn resting_hand_is_still_and_finite() {
        let h = Hand::default();
        assert!(finite(&h.model()));
        assert_eq!(h.model(), Hand::default().model());
        assert!(!h.is_swinging());
    }

    #[test]
    fn swings_move_the_block_and_end_at_rest() {
        for kind in [Swing::Place, Swing::Break] {
            let rest = Hand::default().model();
            let mut h = Hand::default();
            h.swing(kind);
            h.update(0.1, false);
            assert!(h.is_swinging());
            let mid = h.model();
            assert!(finite(&mid));
            assert!(mid != rest, "{kind:?} did not move the block");
            for _ in 0..10 {
                h.update(0.05, false);
            }
            assert!(!h.is_swinging());
            assert_eq!(h.model(), rest, "{kind:?} did not return to rest");
        }
    }

    #[test]
    fn place_and_break_look_different() {
        let (mut a, mut b) = (Hand::default(), Hand::default());
        a.swing(Swing::Place);
        b.swing(Swing::Break);
        a.update(0.14, false);
        b.update(0.14, false);
        assert!(a.model() != b.model());
    }

    #[test]
    fn style_changes_the_pose() {
        let h = Hand::default();
        let base = h.model();
        let spun = h.pose(&Style { spin: 1.0, ..Style::default() });
        let big = h.pose(&Style { size: 2.0, ..Style::default() });
        let left = h.pose(&Style { side: -1.0, ..Style::default() });
        let centre = h.pose(&Style { side: 0.0, ..Style::default() });
        let tool = h.pose(&Style { tool: true, ..Style::default() });
        for m in [spun, big, left, centre, tool] {
            assert!(finite(&m) && m != base);
        }
        assert!(left.w_axis.x < 0.0 && base.w_axis.x > 0.0 && centre.w_axis.x == 0.0);
    }

    #[test]
    fn swap_rises_from_below() {
        let rest = Hand::default().model();
        let mut h = Hand::default();
        h.swap();
        assert!(h.model().w_axis.y < rest.w_axis.y);
        h.update(1.0, false);
        assert_eq!(h.model(), rest);
    }

    #[test]
    fn walking_bobs_and_settles() {
        let rest = Hand::default().model();
        let mut h = Hand::default();
        for _ in 0..20 {
            h.update(0.05, true);
        }
        assert!(h.model() != rest);
        for _ in 0..200 {
            h.update(0.05, false);
        }
        assert!((h.model().w_axis.y - rest.w_axis.y).abs() < 0.001);
    }
}
