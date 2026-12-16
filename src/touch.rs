//! Touch controls in the manner of the pocket edition of a certain block game: a joystick
//! to walk, a drag anywhere to look, a tap on the world to use or place (or hit), a finger
//! held on it to break, and buttons that change with what is in reach. Left-handed mode
//! swaps the sides.
//!
//! This part only turns fingers into wishes; the game loop carries them out.

use macroquad::prelude::{vec2, Rect, Touch, TouchPhase, Vec2};

/// A finger resting this long on the world is breaking, not tapping.
const HOLD: f64 = 0.35;
/// A finger on a hotbar slot this long throws an item away.
const SLOT_HOLD: f64 = 0.6;
/// Two taps on JUMP this close together start or stop flying.
const DOUBLE_TAP: f64 = 0.3;
/// How far (in screen heights) a finger may wander and still be a tap or a hold.
const SLOP: f32 = 0.025;

/// What the changing button does, from what is in reach and in hand.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Context {
    Attack,
    Board,
    GetOut,
    Door,
    Use,
    Place,
    Eat,
    Shoot,
}

impl Context {
    pub fn label(self) -> &'static str {
        match self {
            Context::Attack => "ATTACK",
            Context::Board => "BOARD",
            Context::GetOut => "GET OUT",
            Context::Door => "DOOR",
            Context::Use => "USE",
            Context::Place => "PLACE",
            Context::Eat => "EAT",
            Context::Shoot => "SHOOT",
        }
    }
}

/// Where the controls are.
pub struct Layout {
    /// The joystick's centre when no finger is on it, and how far its knob travels.
    pub stick: Vec2,
    pub radius: f32,
    pub jump: Rect,
    pub sneak: Rect,
    pub action: Rect,
}

/// The controls on a screen of `w` x `h` whose hotbar is `hotbar`.
pub fn layout(w: f32, h: f32, hotbar: Rect, left_handed: bool) -> Layout {
    let size = h * 0.18;
    // Where the hotbar leaves too little room beside it, everything moves up above it.
    let lift = if hotbar.x < h * 0.5 { h - hotbar.y } else { 0.0 };
    // `from_side` is measured from the buttons' side of the screen.
    let button = |from_side: f32, from_bottom: f32| {
        let x = if left_handed { from_side } else { w - from_side };
        Rect::new(x - size / 2.0, h - from_bottom - lift - size / 2.0, size, size)
    };
    let stick_x = h * 0.24;
    Layout {
        stick: vec2(if left_handed { w - stick_x } else { stick_x }, h - h * 0.25 - lift),
        radius: h * 0.11,
        jump: button(h * 0.14, h * 0.15),
        sneak: button(h * 0.36, h * 0.15),
        action: button(h * 0.14, h * 0.39),
    }
}

/// What the fingers ask for this frame.
#[derive(Default, Debug)]
pub struct Wishes {
    /// Sideways and forward, at most 1 long.
    pub walk: Vec2,
    /// How far the looking finger moved, in screen heights.
    pub look: Vec2,
    pub jump: bool,
    /// JUMP was tapped twice.
    pub double_jump: bool,
    pub sneak: bool,
    /// The world was tapped here.
    pub tap: Option<Vec2>,
    /// A finger is breaking here, and whether it has just begun.
    pub hold: Option<Vec2>,
    pub hold_began: bool,
    /// The changing button was pressed.
    pub action: bool,
    pub slot_tapped: Option<usize>,
    pub slot_held: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum Finger {
    /// Could still become a tap, a hold or a look.
    New,
    Looking,
    Breaking,
}

struct OnWorld {
    id: u64,
    start: Vec2,
    last: Vec2,
    since: f64,
    doing: Finger,
}

#[derive(Default)]
pub struct State {
    /// The joystick's finger and where its centre is while held.
    stick: Option<(u64, Vec2, Vec2)>,
    world: Option<OnWorld>,
    jump: Option<u64>,
    sneak: Option<u64>,
    /// A finger on a hotbar slot, since when, and whether it has thrown.
    slot: Option<(u64, usize, f64, bool)>,
    sneaking: bool,
    last_jump: f64,
}

impl State {
    /// Where the joystick is drawn: its centre and knob.
    pub fn stick(&self, at: &Layout) -> (Vec2, Vec2) {
        match self.stick {
            Some((_, centre, finger)) => (centre, centre + (finger - centre).clamp_length_max(at.radius)),
            None => (at.stick, at.stick),
        }
    }

    /// Whether SNEAK is switched on.
    pub fn sneaking(&self) -> bool {
        self.sneaking
    }

    /// Lets go of everything, for when a menu takes over. SNEAK stays as it was.
    pub fn release(&mut self) {
        (self.stick, self.world, self.jump, self.sneak, self.slot) = (None, None, None, None, None);
    }

    /// Takes this frame's fingers. `h` is the screen's height; `action` whether the changing
    /// button is showing; `flying` makes SNEAK a button to hold, to sink.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, fingers: &[Touch], at: &Layout, slots: &[Rect], h: f32, now: f64, action: bool, flying: bool) -> Wishes {
        let mut out = Wishes::default();
        for t in fingers {
            let p = t.position;
            if t.phase == TouchPhase::Started {
                if action && at.action.contains(p) {
                    out.action = true;
                } else if at.jump.contains(p) {
                    self.jump = Some(t.id);
                    if now - self.last_jump < DOUBLE_TAP {
                        out.double_jump = true;
                        // A third tap starts a new pair.
                        self.last_jump = f64::NEG_INFINITY;
                    } else {
                        self.last_jump = now;
                    }
                } else if at.sneak.contains(p) {
                    self.sneak = Some(t.id);
                    if !flying {
                        self.sneaking = !self.sneaking;
                    }
                } else if let Some(i) = slots.iter().position(|r| r.contains(p)) {
                    self.slot = Some((t.id, i, now, false));
                } else if self.stick.is_none() && (p - at.stick).length() < at.radius * 2.0 {
                    self.stick = Some((t.id, p, p));
                } else if self.world.is_none() {
                    self.world = Some(OnWorld { id: t.id, start: p, last: p, since: now, doing: Finger::New });
                }
            }
            let ended = matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled);
            if let Some((id, centre, finger)) = &mut self.stick {
                if *id == t.id {
                    *finger = p;
                    out.walk = ((p - *centre) / at.radius).clamp_length_max(1.0);
                    out.walk.y = -out.walk.y;
                    if ended {
                        self.stick = None;
                    }
                }
            }
            if let Some(w) = self.world.as_mut().filter(|w| w.id == t.id) {
                let moved = (p - w.start).length() > h * SLOP;
                if w.doing == Finger::New && moved {
                    w.doing = Finger::Looking;
                    w.last = p;
                } else if w.doing == Finger::New && !ended && now - w.since >= HOLD {
                    w.doing = Finger::Breaking;
                    out.hold_began = true;
                }
                // A finger that is breaking may still turn the view and pick its target.
                if w.doing != Finger::New {
                    out.look += (p - w.last) / h;
                    w.last = p;
                }
                if w.doing == Finger::Breaking && !ended {
                    out.hold = Some(p);
                }
                if ended {
                    if w.doing == Finger::New && t.phase == TouchPhase::Ended && now - w.since < HOLD {
                        out.tap = Some(p);
                    }
                    self.world = None;
                }
            }
            if let Some((id, slot, since, thrown)) = &mut self.slot {
                if *id == t.id {
                    if !*thrown && !ended && now - *since >= SLOT_HOLD {
                        *thrown = true;
                        out.slot_held = Some(*slot);
                    }
                    if ended {
                        if !*thrown && t.phase == TouchPhase::Ended {
                            out.slot_tapped = Some(*slot);
                        }
                        self.slot = None;
                    }
                }
            }
            if ended {
                if self.jump == Some(t.id) {
                    // Pressed and let go within one frame still jumps.
                    out.jump = true;
                    self.jump = None;
                }
                if self.sneak == Some(t.id) {
                    self.sneak = None;
                }
            }
        }
        out.jump |= self.jump.is_some();
        out.sneak = if flying { self.sneak.is_some() } else { self.sneaking };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 1280.0;
    const H: f32 = 720.0;

    fn hotbar() -> Rect {
        Rect::new(363.0, 633.0, 554.0, 79.0)
    }

    fn finger(id: u64, phase: TouchPhase, p: Vec2) -> [Touch; 1] {
        [Touch { id, phase, position: p }]
    }

    fn run(s: &mut State, f: &[Touch], now: f64) -> Wishes {
        s.frame(f, &layout(W, H, hotbar(), false), &[hotbar()], H, now, true, false)
    }

    #[test]
    fn a_short_still_touch_is_a_tap_and_a_long_one_breaks() {
        let (mut s, p) = (State::default(), vec2(640.0, 300.0));
        run(&mut s, &finger(1, TouchPhase::Started, p), 1.0);
        assert_eq!(run(&mut s, &finger(1, TouchPhase::Ended, p), 1.1).tap, Some(p));
        run(&mut s, &finger(2, TouchPhase::Started, p), 2.0);
        let w = run(&mut s, &finger(2, TouchPhase::Stationary, p), 2.5);
        assert!(w.hold == Some(p) && w.hold_began);
        assert!(!run(&mut s, &finger(2, TouchPhase::Stationary, p), 2.6).hold_began);
        let w = run(&mut s, &finger(2, TouchPhase::Ended, p), 2.7);
        assert!(w.tap.is_none() && w.hold.is_none());
    }

    #[test]
    fn a_drag_looks_and_is_neither() {
        let mut s = State::default();
        let (a, b) = (vec2(640.0, 300.0), vec2(712.0, 300.0));
        run(&mut s, &finger(1, TouchPhase::Started, a), 1.0);
        run(&mut s, &finger(1, TouchPhase::Moved, b), 1.05);
        let w = run(&mut s, &finger(1, TouchPhase::Moved, b + vec2(72.0, 0.0)), 1.1);
        assert!((w.look.x - 0.1).abs() < 1e-5);
        let w = run(&mut s, &finger(1, TouchPhase::Ended, b + vec2(72.0, 0.0)), 1.2);
        assert!(w.tap.is_none() && w.hold.is_none());
    }

    #[test]
    fn the_stick_walks_and_changes_sides_for_left_hands() {
        let right = layout(W, H, hotbar(), false);
        let left = layout(W, H, hotbar(), true);
        assert!(right.stick.x < W / 2.0 && right.jump.x > W / 2.0);
        assert!(left.stick.x > W / 2.0 && left.jump.x < W / 2.0);
        let mut s = State::default();
        run(&mut s, &finger(1, TouchPhase::Started, right.stick), 1.0);
        let w = run(&mut s, &finger(1, TouchPhase::Moved, right.stick - vec2(0.0, 500.0)), 1.1);
        assert_eq!(w.walk, vec2(0.0, 1.0));
    }

    #[test]
    fn jump_double_taps_and_sneak_stays_on() {
        let at = layout(W, H, hotbar(), false);
        let mut s = State::default();
        let j = at.jump.center();
        assert!(run(&mut s, &finger(1, TouchPhase::Started, j), 1.0).jump);
        run(&mut s, &finger(1, TouchPhase::Ended, j), 1.05);
        assert!(run(&mut s, &finger(2, TouchPhase::Started, j), 1.2).double_jump);
        let k = at.sneak.center();
        assert!(run(&mut s, &finger(3, TouchPhase::Started, k), 2.0).sneak);
        run(&mut s, &finger(3, TouchPhase::Ended, k), 2.1);
        assert!(run(&mut s, &[], 2.2).sneak);
        assert!(!run(&mut s, &finger(4, TouchPhase::Started, k), 3.0).sneak);
    }

    #[test]
    fn a_slot_is_tapped_or_held() {
        let (mut s, p) = (State::default(), hotbar().center());
        run(&mut s, &finger(1, TouchPhase::Started, p), 1.0);
        assert_eq!(run(&mut s, &finger(1, TouchPhase::Ended, p), 1.1).slot_tapped, Some(0));
        run(&mut s, &finger(2, TouchPhase::Started, p), 2.0);
        assert_eq!(run(&mut s, &finger(2, TouchPhase::Stationary, p), 2.7).slot_held, Some(0));
        assert_eq!(run(&mut s, &finger(2, TouchPhase::Ended, p), 2.8).slot_tapped, None);
    }

    #[test]
    fn controls_stay_on_screen_and_apart() {
        for (w, h) in [(1280.0f32, 720.0f32), (2400.0, 1080.0), (800.0, 600.0), (1024.0, 768.0)] {
            // The hotbar as the game lays it out: seven slots in the middle.
            let slot = (h * 0.11).min(((w - h * 0.95) / 7.0).max(w * 0.9 / 7.0));
            let bar = Rect::new((w - slot * 7.0) / 2.0, h - slot - 8.0, slot * 7.0, slot);
            for left in [false, true] {
                let at = layout(w, h, bar, left);
                let stick = Rect::new(at.stick.x - at.radius, at.stick.y - at.radius, at.radius * 2.0, at.radius * 2.0);
                let all = [stick, at.jump, at.sneak, at.action, bar];
                for (i, a) in all.iter().enumerate() {
                    assert!(a.x >= 0.0 && a.y >= 0.0 && a.right() <= w && a.bottom() <= h, "{w}x{h} {left} {i}");
                    for b in &all[i + 1..] {
                        assert!(!a.overlaps(b), "{w}x{h} {left}: {a:?} over {b:?}");
                    }
                }
            }
        }
    }
}
