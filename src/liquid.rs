//! Flowing water and lava.
//!
//! A source (level 0) feeds flowing liquid around it: each step sideways is one level
//! weaker, until water reaches level 7 and lava level 3. Liquid falling down a drop starts
//! again at level 1. Flowing liquid that loses what feeds it dries up. Two water sources
//! side by side fill the cell between them with a new source. Water meeting lava turns the
//! lava into obsidian (a source) or cobblestone (flowing lava), and lava flowing onto water
//! makes stone.
//!
//! Only cells near a change are looked at: the world reports every changed cell, and
//! those and their neighbours wait in a queue until the next step of their liquid.

use crate::world::{Block, Liquid, World, SIDES};
use std::collections::HashSet;

/// Seconds between steps.
const WATER_STEP: f32 = 0.25;
const LAVA_STEP: f32 = 1.5;
/// Most cells looked at in one step, so a flood never stalls a frame.
const STEP_LIMIT: usize = 6000;

#[derive(Default)]
pub struct Liquids {
    water: HashSet<[i32; 3]>,
    lava: HashSet<[i32; 3]>,
    water_wait: f32,
    lava_wait: f32,
}

const AROUND: [[i32; 3]; 7] = [[0, 0, 0], [-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]];

fn add(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

impl Liquids {
    /// Takes the world's list of changed cells and queues the liquids around them.
    pub fn notice(&mut self, world: &mut World) {
        let changes = std::mem::take(&mut world.changes);
        for c in changes {
            for d in AROUND {
                let n = add(c, d);
                match world.get(n[0], n[1], n[2]).liquid() {
                    Some((Liquid::Water, _)) => {
                        self.water.insert(n);
                    }
                    Some((Liquid::Lava, _)) => {
                        self.lava.insert(n);
                    }
                    None => {}
                }
            }
        }
    }

    #[cfg(test)]
    pub fn queued(&self) -> usize {
        self.water.len() + self.lava.len()
    }

    /// Runs the steps that are due. Returns the cells that changed.
    pub fn update(&mut self, world: &mut World, dt: f32) -> Vec<[i32; 3]> {
        self.notice(world);
        let mut changed = vec![];
        self.water_wait += dt;
        self.lava_wait += dt;
        if self.water_wait >= WATER_STEP {
            self.water_wait = 0.0;
            self.step(world, Liquid::Water, &mut changed);
        }
        if self.lava_wait >= LAVA_STEP {
            self.lava_wait = 0.0;
            self.step(world, Liquid::Lava, &mut changed);
        }
        changed
    }

    fn step(&mut self, world: &mut World, kind: Liquid, changed: &mut Vec<[i32; 3]>) {
        let queue = match kind {
            Liquid::Water => &mut self.water,
            Liquid::Lava => &mut self.lava,
        };
        let cells: Vec<[i32; 3]> = if queue.len() <= STEP_LIMIT {
            queue.drain().collect()
        } else {
            let some: Vec<_> = queue.iter().take(STEP_LIMIT).copied().collect();
            for c in &some {
                queue.remove(c);
            }
            some
        };
        let before = world.changes.len();
        for c in cells {
            flow(world, c, kind);
        }
        changed.extend_from_slice(&world.changes[before..]);
        // The changes stay in the world's list, so the next `notice` queues their neighbours.
    }
}

/// Whether liquid of `kind` at `level` may move into a cell holding `b`.
fn can_enter(b: Block, kind: Liquid, level: u8) -> bool {
    match b.liquid() {
        Some((k, l)) => k == kind && l > 0 && l > level,
        None => b.replaceable(),
    }
}

/// One step of the liquid in cell `c`.
fn flow(world: &mut World, c: [i32; 3], kind: Liquid) {
    let [x, y, z] = c;
    let Some((k, level)) = world.get(x, y, z).liquid() else { return };
    if k != kind {
        return;
    }
    let same = |b: Block| matches!(b.liquid(), Some((k, _)) if k == kind);
    // Lava touching water hardens.
    if kind == Liquid::Lava {
        let wet = AROUND[1..].iter().any(|d| matches!(world.get(x + d[0], y + d[1], z + d[2]).liquid(), Some((Liquid::Water, _))));
        if wet {
            world.set(x, y, z, if level == 0 { Block::Obsidian } else { Block::Cobble });
            crate::sound::emit(crate::sound::Sfx::Fizz, Some(macroquad::prelude::vec3(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5)));
            return;
        }
    }
    let mut level = level;
    if level > 0 {
        // What would feed this cell now: liquid above, or the strongest neighbour.
        let above = same(world.get(x, y + 1, z));
        let mut want = if above {
            1
        } else {
            let strongest = SIDES
                .iter()
                .filter_map(|d| match world.get(x + d[0], y, z + d[2]).liquid() {
                    Some((k, l)) if k == kind => Some(l),
                    _ => None,
                })
                .min();
            strongest.map_or(u8::MAX, |l| l + 1)
        };
        // Water between two sources, over something solid or more water, becomes one.
        if kind == Liquid::Water {
            let sources = SIDES.iter().filter(|d| world.get(x + d[0], y, z + d[2]) == Block::Water).count();
            let below = world.get(x, y - 1, z);
            if sources >= 2 && (below.full() || below == Block::Water) {
                want = 0;
            }
        }
        if want > kind.max_level() {
            world.set(x, y, z, Block::Air);
            return;
        }
        if want != level {
            world.set(x, y, z, kind.block(want));
            level = want;
        }
    }
    // Down first; only liquid with nowhere to fall spreads sideways.
    let below = world.get(x, y - 1, z);
    if y > 0 && below.liquid().map_or(false, |(k, _)| k != kind) && kind == Liquid::Lava {
        // Lava pouring onto water.
        world.set(x, y - 1, z, Block::Stone);
        return;
    }
    if y > 0 && can_enter(below, kind, 1) {
        world.set(x, y - 1, z, kind.block(1));
        return;
    }
    if y > 0 && same(below) && below != kind.block(0) {
        return;
    }
    let next = level + 1;
    if next > kind.max_level() {
        return;
    }
    for d in SIDES {
        let (nx, nz) = (x + d[0], z + d[2]);
        if nx < 0 || nz < 0 || nx >= world.width() || nz >= world.depth() {
            continue;
        }
        if can_enter(world.get(nx, y, nz), kind, next) {
            world.set(nx, y, nz, kind.block(next));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn basin() -> World {
        let mut w = World::empty(32, 32);
        for x in 0..32 {
            for z in 0..32 {
                w.set(x, 0, z, Block::Stone);
            }
        }
        w.changes.clear();
        w
    }

    fn run(l: &mut Liquids, w: &mut World, seconds: f32) {
        let mut t = 0.0;
        while t < seconds {
            l.update(w, 0.05);
            t += 0.05;
        }
    }

    #[test]
    fn water_spreads_seven_blocks_and_dries_up_without_its_source() {
        let mut w = basin();
        let mut l = Liquids::default();
        w.set(16, 1, 16, Block::Water);
        run(&mut l, &mut w, 10.0);
        assert_eq!(w.get(17, 1, 16), Block::Water1);
        assert_eq!(w.get(23, 1, 16), Block::Water7);
        assert_eq!(w.get(24, 1, 16), Block::Air);
        assert_eq!(w.get(20, 1, 19), Block::Water7, "spreads around corners too");
        w.set(16, 1, 16, Block::Air);
        run(&mut l, &mut w, 10.0);
        assert!((0..32).all(|x| (0..32).all(|z| w.get(x, 1, z) == Block::Air)), "all dried up");
        assert_eq!(l.queued(), 0);
    }

    #[test]
    fn water_falls_and_two_sources_make_a_third() {
        let mut w = basin();
        let mut l = Liquids::default();
        w.set(5, 6, 5, Block::Stone);
        w.set(5, 7, 5, Block::Water);
        run(&mut l, &mut w, 6.0);
        // Over the edge and down to the floor.
        assert!(w.get(4, 7, 5).liquid().is_some());
        assert!(w.get(4, 1, 5).liquid().is_some(), "{:?}", w.get(4, 1, 5));
        // A channel with sources at both ends fills with source water.
        let mut w = basin();
        for x in 10..14 {
            w.set(x, 1, 9, Block::Stone);
            w.set(x, 1, 11, Block::Stone);
        }
        w.set(9, 1, 10, Block::Stone);
        w.set(13, 1, 10, Block::Stone);
        w.set(10, 1, 10, Block::Water);
        w.set(12, 1, 10, Block::Water);
        run(&mut l, &mut w, 3.0);
        assert_eq!(w.get(11, 1, 10), Block::Water);
    }

    #[test]
    fn lava_is_slow_and_short_and_water_hardens_it() {
        let mut w = basin();
        let mut l = Liquids::default();
        w.set(16, 1, 16, Block::Lava);
        run(&mut l, &mut w, 1.0);
        assert_eq!(w.get(17, 1, 16), Block::Air, "lava has not moved yet");
        run(&mut l, &mut w, 10.0);
        assert_eq!(w.get(19, 1, 16), Block::Lava3);
        assert_eq!(w.get(20, 1, 16), Block::Air);
        w.set(16, 2, 16, Block::Water);
        run(&mut l, &mut w, 4.0);
        assert_eq!(w.get(16, 1, 16), Block::Obsidian);
    }

    #[test]
    fn a_flood_never_takes_long_in_one_frame() {
        use crate::world::WorldType;
        let mut w = World::generate(11, WorldType::Inland, 256, 256);
        let mut l = Liquids::default();
        // Sources on the ground all over the world, half of them lava, and some in caves.
        for i in 0..400 {
            let (x, z) = (8 + (i * 37) % 240, 8 + (i * 91) % 240);
            let y = if i % 5 == 0 { 20 } else { w.height(x, z) + 1 };
            w.set(x, y, z, if i % 2 == 0 { Block::Water } else { Block::Lava });
        }
        let (mut worst, mut total, mut cells) = (0.0f64, 0.0, 0);
        for _ in 0..60 * 30 {
            let t = std::time::Instant::now();
            cells += l.update(&mut w, 1.0 / 60.0).len();
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            worst = worst.max(ms);
            total += ms;
        }
        eprintln!("flood: {cells} changes, worst frame {worst:.2} ms, total {total:.0} ms");
        assert!(cells > 10_000);
        assert!(worst < 30.0, "{worst} ms");
    }
}
