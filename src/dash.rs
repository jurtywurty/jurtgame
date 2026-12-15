//! A tiny endless auto-runner: the cube runs by itself, hold to jump over spikes and onto blocks.
//! Pure game logic, no drawing, so it can be tested.

/// Tiles per second squared.
const GRAVITY: f32 = 50.0;
/// Launch speed of a jump in tiles per second: about 3 tiles high.
const JUMP: f32 = 17.5;
/// Side of the player's cube in tiles.
pub const SIZE: f32 = 0.8;
/// Fixed physics step, in seconds.
const STEP: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Spike,
    /// A solid one-tile block you can stand on.
    Block,
}

#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub kind: Kind,
    /// Left edge in tiles along the level.
    pub x: f32,
}

pub struct Dash {
    /// Distance run in tiles: the player's x position in the level.
    pub x: f32,
    /// Height of the cube's bottom above the ground, in tiles.
    pub y: f32,
    vy: f32,
    pub on_ground: bool,
    pub dead: bool,
    /// Seconds since crashing.
    pub dead_for: f32,
    pub best: f32,
    /// How far the cube has spun, in radians.
    pub spin: f32,
    pub obstacles: Vec<Obstacle>,
    /// Where the next pattern starts.
    next_x: f32,
    rng: u32,
}

impl Dash {
    pub fn new(seed: u32) -> Dash {
        let mut d = Dash {
            x: 0.0,
            y: 0.0,
            vy: 0.0,
            on_ground: true,
            dead: false,
            dead_for: 0.0,
            best: 0.0,
            spin: 0.0,
            obstacles: vec![],
            next_x: 16.0,
            rng: seed | 1,
        };
        d.generate();
        d
    }

    /// Starts a new run, keeping the best distance.
    pub fn restart(&mut self) {
        let best = self.best;
        *self = Dash::new(self.rng);
        self.best = best;
    }

    fn random(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Running speed in tiles per second; it picks up the further you get.
    pub fn speed(&self) -> f32 {
        8.0 + (self.x / 120.0).min(4.0)
    }

    /// Adds patterns until the level is built far enough ahead.
    fn generate(&mut self) {
        while self.next_x < self.x + 40.0 {
            let at = self.next_x;
            let pick = self.random();
            let used = if pick < 0.28 {
                self.spikes(at, 1)
            } else if pick < 0.5 {
                self.spikes(at, 2)
            } else if pick < 0.64 {
                self.spikes(at, 3)
            } else if pick < 0.8 {
                // A block to hop onto.
                self.obstacles.push(Obstacle { kind: Kind::Block, x: at });
                1.0
            } else {
                // A block with a spike right behind it: land on the block, then jump again.
                self.obstacles.push(Obstacle { kind: Kind::Block, x: at });
                self.obstacles.push(Obstacle { kind: Kind::Spike, x: at + 2.0 });
                3.0
            };
            // Room to land and line up the next jump; faster runs need more.
            let gap = 5.5 + self.random() * 4.0 + (self.speed() - 8.0) * 0.8;
            self.next_x = at + used + gap;
        }
        // Forget what is far behind.
        let behind = self.x - 10.0;
        self.obstacles.retain(|o| o.x + 1.0 > behind);
    }

    fn spikes(&mut self, at: f32, n: usize) -> f32 {
        for i in 0..n {
            self.obstacles.push(Obstacle { kind: Kind::Spike, x: at + i as f32 });
        }
        n as f32
    }

    /// Advances the game. `held` is whether the player is holding the jump control.
    pub fn update(&mut self, dt: f32, held: bool) {
        if self.dead {
            self.dead_for += dt;
            return;
        }
        let mut left = dt;
        while left > 0.0 && !self.dead {
            let h = left.min(STEP);
            left -= h;
            self.step(h, held);
        }
        self.best = self.best.max(self.x);
        self.generate();
    }

    fn step(&mut self, dt: f32, held: bool) {
        self.x += self.speed() * dt;
        if held && self.on_ground {
            self.vy = JUMP;
        }
        self.vy -= GRAVITY * dt;
        let old_y = self.y;
        let mut new_y = self.y + self.vy * dt;
        self.on_ground = false;

        let (left, right) = (self.x - SIZE / 2.0, self.x + SIZE / 2.0);
        // Land on the ground or on top of a block.
        if self.vy <= 0.0 {
            let mut floor = if new_y <= 0.0 { Some(0.0) } else { None };
            for o in self.obstacles.iter().filter(|o| o.kind == Kind::Block) {
                if right > o.x && left < o.x + 1.0 && old_y >= 1.0 - 0.05 && new_y <= 1.0 {
                    floor = Some(1.0);
                }
            }
            if let Some(f) = floor {
                new_y = f;
                self.vy = 0.0;
                self.on_ground = true;
            }
        }
        self.y = new_y;
        if self.on_ground {
            // Snap to the nearest quarter turn when landing.
            let quarter = std::f32::consts::FRAC_PI_2;
            self.spin = (self.spin / quarter).round() * quarter;
        } else {
            self.spin += 7.0 * dt;
        }

        for o in &self.obstacles {
            match o.kind {
                Kind::Block => {
                    // Hitting the side or underside of a block is fatal.
                    if right > o.x && left < o.x + 1.0 && self.y < 1.0 - 0.08 {
                        self.dead = true;
                    }
                }
                Kind::Spike => {
                    // The deadly part is a bit smaller than the drawn triangle.
                    if right > o.x + 0.25 && left < o.x + 0.75 && self.y < 0.6 {
                        self.dead = true;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(d: &mut Dash, seconds: f32, held: impl Fn(&Dash) -> bool) {
        let mut t = 0.0;
        while t < seconds && !d.dead {
            let h = held(d);
            d.update(1.0 / 60.0, h);
            t += 1.0 / 60.0;
        }
    }

    #[test]
    fn running_without_jumping_hits_the_first_obstacle() {
        let mut d = Dash::new(7);
        run(&mut d, 5.0, |_| false);
        assert!(d.dead);
        assert!(d.x > 10.0 && d.x < 30.0, "crashed at {}", d.x);
    }

    #[test]
    fn a_jump_leaves_the_ground_and_comes_back() {
        let mut d = Dash::new(1);
        d.obstacles.clear();
        d.update(1.0 / 60.0, true);
        assert!(!d.on_ground && d.y > 0.0);
        let mut peak = d.y;
        for _ in 0..120 {
            d.update(1.0 / 60.0, false);
            peak = peak.max(d.y);
        }
        assert!(peak > 2.5 && peak < 3.5, "peak {peak}");
        assert!(d.on_ground && d.y == 0.0);
    }

    #[test]
    fn a_player_who_jumps_just_before_each_spike_survives_a_long_run() {
        for seed in [1, 2, 3, 4, 5] {
            let mut d = Dash::new(seed);
            // Jump a little over a tile before the nearest obstacle.
            run(&mut d, 60.0, |d| {
                let next = d.obstacles.iter().map(|o| o.x - d.x).filter(|a| *a > 0.0).fold(f32::MAX, f32::min);
                next > 1.1 && next < 1.4
            });
            assert!(!d.dead, "seed {seed} crashed at {}", d.x);
            assert!(d.x > 400.0);
        }
    }

    #[test]
    fn blocks_can_be_stood_on_and_hit_from_the_side() {
        let mut d = Dash::new(1);
        d.obstacles = vec![Obstacle { kind: Kind::Block, x: 3.0 }];
        d.next_x = 1000.0;
        // Standing on the ground and running into it kills.
        run(&mut d, 2.0, |_| false);
        assert!(d.dead);
        // Jumping from about four and a half tiles away lands on top.
        let mut d = Dash::new(1);
        d.obstacles = vec![Obstacle { kind: Kind::Block, x: 8.0 }];
        d.next_x = 1000.0;
        let mut stood = false;
        for _ in 0..120 {
            let held = d.x > 3.5 && d.x < 3.7;
            d.update(1.0 / 60.0, held);
            stood |= d.on_ground && d.y == 1.0;
        }
        assert!(stood && !d.dead, "stood {stood} dead {}", d.dead);
    }

    #[test]
    fn restart_keeps_the_best_distance_and_gets_faster_with_distance() {
        let mut d = Dash::new(3);
        run(&mut d, 5.0, |_| false);
        let best = d.best;
        assert!(best > 0.0);
        d.restart();
        assert!(!d.dead && d.x == 0.0 && d.best == best);
        assert!(Dash { x: 400.0, ..Dash::new(1) }.speed() > Dash::new(1).speed());
    }

    #[test]
    fn levels_are_built_ahead_and_old_parts_dropped() {
        let mut d = Dash::new(9);
        assert!(d.obstacles.iter().all(|o| o.x >= 16.0));
        assert!(d.obstacles.iter().any(|o| o.x > 30.0));
        d.obstacles.clear();
        d.x = 500.0;
        d.next_x = 500.0;
        d.update(0.001, false);
        assert!(d.obstacles.iter().all(|o| o.x > 480.0));
    }
}
