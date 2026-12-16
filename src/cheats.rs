//! Cheats, split into tabs. Movement, building and world tricks.

pub const TABS: [&str; 7] = ["MOVE", "BUILD", "ITEM", "WORLD", "FUN", "HUD", "MODE"];
/// The tab for changing game mode, offered in single-player only.
pub const MODE_TAB: usize = 6;

#[derive(Clone, Copy)]
pub struct Cheats {
    pub open: bool,
    /// Index into `TABS`.
    pub tab: usize,
    /// Places the selected block under your feet.
    pub scaffold: bool,
    speed: usize,
    gravity: usize,
    jump: usize,
    /// Fly where you look, but stay solid.
    pub fly: bool,
    /// Fly through walls too.
    pub noclip: bool,
    /// Jump again the moment you land while walking.
    pub bunny: bool,
    reach: usize,
    big: usize,
    break_speed: usize,
    /// Hold the place button to keep placing blocks.
    pub auto_place: bool,
    spin: usize,
    size: usize,
    side: usize,
    /// Daylight everywhere, always.
    pub fullbright: bool,
    /// Jump again in mid-air, as often as you like.
    pub air_jump: bool,
    /// Walk forward by yourself when the stick is idle.
    pub auto_walk: bool,
    time: usize,
    /// Clicks per second for break (left) and place (right), under the FPS counter.
    pub cps: bool,
    /// On-screen W, A, S, D and space keys that light up while held.
    pub keys: bool,
}

/// What the main loop must do after a row was tapped.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    None,
    Back,
    /// Switch between survival and creative.
    ToggleMode,
    TpSpawn,
    TpSky,
    /// Jump to the next of sunrise, noon, sunset and midnight.
    NextTime,
    /// Rainbow mode lives in the settings, so the main loop flips it.
    Rainbow,
    /// Fill the ground around you with the block in hand.
    Platform,
    /// Build a column of blocks under you and ride it up.
    Tower,
    /// Break everything in a cube around you.
    Clear,
}

const SPEEDS: [f32; 4] = [1.0, 2.0, 4.0, 8.0];
const GRAVITIES: [f32; 4] = [1.0, 0.5, 0.25, 0.1];
const JUMPS: [f32; 4] = [1.0, 1.5, 2.0, 3.0];
const REACHES: [f32; 5] = [5.0, 8.0, 12.0, 20.0, 40.0];
/// Radius of the cube broken around the targeted block.
const BIGS: [i32; 4] = [0, 1, 2, 3];
/// How long holding the break button waits between blocks, relative to normal.
const BREAK_SPEEDS: [f32; 4] = [1.0, 0.5, 0.2, 0.0];
/// Radians per second.
const SPINS: [f32; 3] = [0.0, 1.5, 6.0];
const SIZES: [f32; 4] = [1.0, 1.5, 2.0, 0.6];
const SIDES: [f32; 3] = [1.0, -1.0, 0.0];
/// Speed of the whole game.
const TIMES: [f32; 4] = [1.0, 0.5, 2.0, 0.25];

impl Default for Cheats {
    fn default() -> Self {
        Cheats {
            open: false,
            tab: 0,
            scaffold: false,
            speed: 0,
            gravity: 0,
            jump: 0,
            fly: false,
            noclip: false,
            bunny: false,
            reach: 0,
            big: 0,
            break_speed: 0,
            auto_place: false,
            spin: 0,
            size: 0,
            side: 0,
            fullbright: false,
            air_jump: false,
            auto_walk: false,
            time: 0,
            cps: false,
            keys: false,
        }
    }
}

fn on(b: bool) -> &'static str {
    if b { "ON" } else { "OFF" }
}

impl Cheats {
    pub fn speed(&self) -> f32 {
        SPEEDS[self.speed]
    }

    pub fn gravity(&self) -> f32 {
        GRAVITIES[self.gravity]
    }

    pub fn jump(&self) -> f32 {
        JUMPS[self.jump]
    }

    pub fn reach(&self) -> f32 {
        REACHES[self.reach]
    }

    /// Radius of the cube of blocks broken at once (0 is a single block).
    pub fn big_break(&self) -> i32 {
        BIGS[self.big]
    }

    /// Multiplier on the wait between blocks while the break button is held.
    pub fn break_wait(&self) -> f32 {
        BREAK_SPEEDS[self.break_speed]
    }

    /// Spin speed of the held item in radians per second, 0 when it holds still.
    pub fn spin(&self) -> f32 {
        SPINS[self.spin]
    }

    pub fn item_size(&self) -> f32 {
        SIZES[self.size]
    }

    /// 1 right hand, -1 left hand, 0 centred.
    pub fn side(&self) -> f32 {
        SIDES[self.side]
    }

    /// Every cheat off, for survival. The HUD extras and the held item's looks stay.
    pub fn survival_reset(&mut self) {
        *self = Cheats { open: self.open, tab: self.tab, cps: self.cps, keys: self.keys, spin: self.spin, size: self.size, side: self.side, ..Cheats::default() };
    }

    /// Game speed multiplier.
    pub fn time_scale(&self) -> f32 {
        TIMES[self.time]
    }

    /// Button labels of the current tab. The last one always closes the menu.
    pub fn rows(&self, rainbow: bool, survival: bool) -> Vec<String> {
        match self.tab {
            MODE_TAB => vec![format!("GAME MODE: {}", if survival { "SURVIVAL" } else { "CREATIVE" }), "BACK".into()],
            0 => vec![
                format!("SPEED: {}x", self.speed()),
                format!("GRAVITY: {}%", (self.gravity() * 100.0).round()),
                format!("JUMP BOOST: {}x", self.jump()),
                format!("FLY: {}", on(self.fly)),
                format!("NOCLIP: {}", on(self.noclip)),
                format!("BUNNY HOP: {}", on(self.bunny)),
                "BACK".into(),
            ],
            1 => vec![
                format!("SCAFFOLD: {}", on(self.scaffold)),
                format!("REACH: {} BLOCKS", self.reach()),
                format!("BIG BREAK: {}", match self.big_break() {
                    0 => "OFF".to_string(),
                    r => format!("{0}x{0}x{0}", r * 2 + 1),
                }),
                format!("HOLD BREAK SPEED: {}", match self.break_speed {
                    0 => "NORMAL".to_string(),
                    3 => "INSTANT".to_string(),
                    _ => format!("{}x", (1.0 / self.break_wait()).round()),
                }),
                format!("AUTO PLACE: {}", on(self.auto_place)),
                "BACK".into(),
            ],
            2 => vec![
                format!("SPIN ITEM: {}", ["OFF", "SLOW", "FAST"][self.spin]),
                format!("ITEM SIZE: {}x", self.item_size()),
                format!("ITEM SIDE: {}", ["RIGHT", "LEFT", "CENTRE"][self.side]),
                format!("RAINBOW UI: {}", on(rainbow)),
                "BACK".into(),
            ],
            3 => vec![
                format!("FULLBRIGHT: {}", on(self.fullbright)),
                "NEXT TIME OF DAY".into(),
                "TP TO SPAWN".into(),
                "TP TO SKY".into(),
                "RESET ALL CHEATS".into(),
                "BACK".into(),
            ],
            5 => vec![
                format!("CPS COUNTER: {}", on(self.cps)),
                format!("WASD KEYS: {}", on(self.keys)),
                "BACK".into(),
            ],
            _ => vec![
                format!("AIR JUMP: {}", on(self.air_jump)),
                format!("AUTO WALK: {}", on(self.auto_walk)),
                format!("GAME SPEED: {}x", self.time_scale()),
                "BUILD PLATFORM".into(),
                "BUILD TOWER".into(),
                "CLEAR AREA".into(),
                "BACK".into(),
            ],
        }
    }

    /// Taps a row of the current tab.
    pub fn tap(&mut self, row: usize) -> Action {
        if row + 1 >= self.rows(false, false).len() {
            self.open = false;
            return Action::Back;
        }
        fn next(i: &mut usize, n: usize) {
            *i = (*i + 1) % n;
        }
        match (self.tab, row) {
            (0, 0) => next(&mut self.speed, SPEEDS.len()),
            (0, 1) => next(&mut self.gravity, GRAVITIES.len()),
            (0, 2) => next(&mut self.jump, JUMPS.len()),
            (0, 3) => self.fly = !self.fly,
            (0, 4) => self.noclip = !self.noclip,
            (0, _) => self.bunny = !self.bunny,
            (1, 0) => self.scaffold = !self.scaffold,
            (1, 1) => next(&mut self.reach, REACHES.len()),
            (1, 2) => next(&mut self.big, BIGS.len()),
            (1, 3) => next(&mut self.break_speed, BREAK_SPEEDS.len()),
            (1, _) => self.auto_place = !self.auto_place,
            (2, 0) => next(&mut self.spin, SPINS.len()),
            (2, 1) => next(&mut self.size, SIZES.len()),
            (2, 2) => next(&mut self.side, SIDES.len()),
            (2, _) => return Action::Rainbow,
            (MODE_TAB, _) => return Action::ToggleMode,
            (3, 0) => self.fullbright = !self.fullbright,
            (3, 1) => return Action::NextTime,
            (4, 0) => self.air_jump = !self.air_jump,
            (4, 1) => self.auto_walk = !self.auto_walk,
            (4, 2) => next(&mut self.time, TIMES.len()),
            (4, 3) => return Action::Platform,
            (4, 4) => return Action::Tower,
            (4, _) => return Action::Clear,
            (5, 0) => self.cps = !self.cps,
            (5, _) => self.keys = !self.keys,
            (3, 2) => return Action::TpSpawn,
            (3, 3) => return Action::TpSky,
            _ => {
                let (open, tab) = (self.open, self.tab);
                *self = Cheats { open, tab, ..Cheats::default() };
            }
        }
        Action::None
    }
}

/// The cell directly under the player's feet, the one scaffold fills.
/// It always ends at or below the feet, so placing it can never trap the player.
pub fn scaffold_cell(pos: [f32; 3]) -> [i32; 3] {
    [pos[0].floor() as i32, pos[1].floor() as i32 - 1, pos[2].floor() as i32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_ends_with_back_and_every_other_row_does_something() {
        for tab in 0..TABS.len() {
            let mut h = Cheats { tab, open: true, ..Cheats::default() };
            let rows = h.rows(false, false);
            assert!(rows.len() >= 2 && rows.len() <= 7, "tab {tab} does not fit the screen");
            assert_eq!(h.tap(rows.len() - 1), Action::Back);
            assert!(!h.open);
            for row in 0..rows.len() - 1 {
                // Not at the defaults, so that RESET ALL has something to reset.
                let mut h = Cheats { tab, fullbright: true, ..Cheats::default() };
                let before = h.rows(false, false);
                let action = h.tap(row);
                assert!(h.rows(false, false) != before || action != Action::None, "tab {tab} row {row} does nothing");
            }
        }
    }

    #[test]
    fn options_cycle_and_wrap() {
        let mut h = Cheats::default();
        for _ in 0..4 {
            for row in [0, 1, 2] {
                h.tap(row);
            }
        }
        assert_eq!((h.speed(), h.gravity(), h.jump()), (1.0, 1.0, 1.0));
        h.tab = 1;
        h.tap(1);
        h.tap(2);
        assert_eq!((h.reach(), h.big_break()), (8.0, 1));
        h.tap(2);
        h.tap(2);
        h.tap(2);
        assert_eq!(h.big_break(), 0);
        for _ in 0..3 {
            h.tap(3);
        }
        assert_eq!(h.break_wait(), 0.0);
        assert!(h.rows(false, false)[3].contains("INSTANT"));
        h.tap(3);
        assert_eq!(h.break_wait(), 1.0);
        h.tab = 2;
        h.tap(0);
        h.tap(2);
        assert!(h.spin() > 0.0 && h.side() < 0.0);
        h.tap(2);
        assert_eq!(h.side(), 0.0);
    }

    #[test]
    fn actions_are_reported_and_reset_clears_everything_but_the_menu() {
        let mut h = Cheats { tab: 3, open: true, ..Cheats::default() };
        assert_eq!(h.tap(1), Action::NextTime);
        assert_eq!(h.tap(2), Action::TpSpawn);
        assert_eq!(h.tap(3), Action::TpSky);
        h.tab = 4;
        assert_eq!((h.tap(3), h.tap(4), h.tap(5)), (Action::Platform, Action::Tower, Action::Clear));
        h.tab = 3;
        h.tab = 2;
        assert_eq!(h.tap(3), Action::Rainbow);
        assert!(h.rows(true, false)[3].contains("ON") && h.rows(false, false)[3].contains("OFF"));
        h.tab = 3;
        h.fly = true;
        h.noclip = true;
        h.bunny = true;
        h.auto_place = true;
        h.scaffold = true;
        h.fullbright = true;
        h.speed = 3;
        h.reach = 3;
        h.spin = 2;
        h.air_jump = true;
        h.auto_walk = true;
        h.time = 2;
        h.cps = true;
        h.keys = true;
        assert_eq!(h.tap(4), Action::None);
        assert!(!h.cps && !h.keys);
        assert!(!h.fly && !h.noclip && !h.bunny && !h.air_jump && !h.auto_walk && h.time_scale() == 1.0 && !h.auto_place && !h.scaffold && !h.fullbright);
        assert_eq!((h.speed(), h.reach(), h.spin()), (1.0, 5.0, 0.0));
        assert!(h.open && h.tab == 3);
    }

    #[test]
    fn scaffold_cell_is_below_the_feet() {
        assert_eq!(scaffold_cell([5.5, 10.0, 7.2]), [5, 9, 7]);
        assert_eq!(scaffold_cell([5.5, 10.6, 7.2]), [5, 9, 7]);
        assert_eq!(scaffold_cell([-0.2, 3.0, 0.1]), [-1, 2, 0]);
    }
}
