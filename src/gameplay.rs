//! A world being played: the game mode, and in survival the player's health, items,
//! containers, growing crops and the creatures around them, plus the screens and HUD that
//! show them. The main loop owns movement and the camera and calls in here.

use crate::items::{ArmorPiece, Item, Thing, ToolKind};
use crate::mobs::{self, Mobs};
use crate::sound::{Material, Sfx};
use crate::rainbow::{draw_rectangle, draw_rectangle_lines, draw_text};
use crate::Remesh;
use crate::survival::{Difficulty, self, *};
use crate::liquid::Liquids;
use crate::world::{Block, Door, Hit, Liquid, Sign, World, H, SIDES};
use macroquad::prelude::{measure_text, screen_height, screen_width, vec2, vec3, Color, Rect, Texture2D, Vec2, Vec3, BLACK, WHITE};
use std::collections::HashMap;

/// How far a survival player reaches, in blocks.
pub const REACH: f32 = 4.5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Inventory,
    /// Crafting with every recipe.
    Table,
    Furnace([i32; 3]),
    Chest([i32; 3]),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SlotRef {
    Inv(usize),
    Armor(usize),
    Chest(usize),
    FurnaceIn,
    FurnaceFuel,
    FurnaceOut,
}

pub struct Game {
    pub mode: GameMode,
    /// Set with `set_difficulty`, so the creatures hear of it.
    pub difficulty: Difficulty,
    pub keep_inventory: bool,
    /// Time until health comes back a little in peaceful.
    mend: f32,
    pub health: f32,
    pub spawn: [f32; 3],
    pub inv: Inventory,
    /// The stack picked up in an item screen.
    pub carried: Slot,
    pub chests: HashMap<[i32; 3], Vec<Slot>>,
    pub furnaces: HashMap<[i32; 3], Furnace>,
    /// Saplings and wheat still growing.
    pub crops: Vec<[i32; 3]>,
    pub mobs: Mobs,
    pub screen: Option<Screen>,
    /// Crafting list page, and the recipe whose ingredients are shown.
    pub page: usize,
    pub shown: Option<usize>,
    /// Where the carried stack is drawn: the mouse, or the last tap.
    pub cursor: Vec2,
    /// Block being mined, seconds spent on it and seconds it takes.
    pub mining: Option<([i32; 3], f32, f32)>,
    mine_wait: f32,
    pub dead: bool,
    /// Red flash, and time before the next hit can land.
    pub hurt: f32,
    immune: f32,
    /// Highest point of the fall in progress.
    fall_top: Option<f32>,
    /// Knockback, blocks per second sideways.
    pub push: Vec2,
    grow: f32,
    use_cd: f32,
    rng: u64,
    /// Flowing water and lava.
    pub liquids: Liquids,
    /// The text of every sign.
    pub signs: HashMap<[i32; 3], [String; 4]>,
    /// The sign being written on, and the line.
    pub sign_edit: Option<([i32; 3], usize)>,
    pub boats: Vec<Boat>,
    /// The boat the player sits in.
    pub riding: Option<usize>,
    /// Seconds of breath left under water.
    pub air: f32,
    /// Seconds left burning after leaving lava.
    pub fire: f32,
    harm_tick: f32,
    /// Playing on a server: the world's chests, furnaces and boats live there, and what the
    /// player does to them goes out as `notes`.
    pub online: bool,
    pub notes: Vec<Note>,
}

/// Something an online player did that the server has to make happen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Note {
    /// Asks for a chest's or furnace's contents, to open it.
    Open([i32; 3]),
    /// Closed it: its contents (in `chests` or `furnaces`) go back.
    Close([i32; 3]),
    PlaceBoat(Vec3, f32),
    HitBoat(u32),
}

/// Seconds of breath.
pub const MAX_AIR: f32 = 10.0;

pub struct Boat {
    pub id: u32,
    /// Moved by someone else (a server's copy, or another player's boat): stays put here.
    pub held: bool,
    /// Bottom middle.
    pub pos: Vec3,
    pub yaw: f32,
    pub vel: Vec3,
    pub hits: u8,
    /// Rocks after a hit.
    pub shake: f32,
    /// Distance sailed since the last paddle sound.
    pub stroke: f32,
}

impl Boat {
    pub fn new(pos: Vec3, yaw: f32) -> Boat {
        Boat { id: mobs::next_id(), held: false, pos, yaw, vel: Vec3::ZERO, hits: 0, shake: 0.0, stroke: 0.0 }
    }
}

const BOAT_HALF: f32 = 0.45;
const BOAT_HEIGHT: f32 = 0.5;

/// Side number (as in `SIDES`) of a one-step offset, if it is sideways.
pub fn side_of(d: [i32; 3]) -> Option<usize> {
    SIDES.iter().position(|s| *s == d)
}

/// The side a horizontal direction mostly points to.
fn look_side(look: Vec3) -> usize {
    if look.x.abs() > look.z.abs() {
        if look.x < 0.0 { 0 } else { 1 }
    } else if look.z < 0.0 {
        2
    } else {
        3
    }
}

fn add(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn variant(first: Block, i: usize) -> Block {
    Block::from_id(first.id() + i as u8).unwrap()
}

/// The way `block` goes into `cell` when placed against the block at `against` while
/// looking along `look`, or `None` if it has nothing to hold on to there.
pub fn orient(world: &World, block: Block, cell: [i32; 3], against: Option<[i32; 3]>, look: Vec3) -> Option<Block> {
    let full = |c: [i32; 3]| world.get(c[0], c[1], c[2]).full();
    let below = add(cell, [0, -1, 0]);
    let wall = against.and_then(|a| side_of([a[0] - cell[0], a[1] - cell[1], a[2] - cell[2]])).filter(|s| full(add(cell, SIDES[*s])));
    let any_wall = || (0..4).find(|s| full(add(cell, SIDES[*s])));
    match block {
        Block::Torch => {
            if let Some(s) = wall {
                Some(variant(Block::TorchXn, s))
            } else if full(below) {
                Some(Block::Torch)
            } else {
                any_wall().map(|s| variant(Block::TorchXn, s))
            }
        }
        Block::Ladder => {
            let ahead = Some(look_side(look)).filter(|s| full(add(cell, SIDES[*s])));
            wall.or(ahead).or_else(any_wall).map(|s| variant(Block::Ladder, s))
        }
        b if b.plant() => supports(b, world.get(below[0], below[1], below[2])).then_some(b),
        b => Some(b),
    }
}

/// Whether an attached block at `cell` still has what it hangs on or stands on.
pub fn held_up(world: &World, cell: [i32; 3]) -> bool {
    let at = |d: [i32; 3]| {
        let c = add(cell, d);
        world.get(c[0], c[1], c[2])
    };
    let b = at([0, 0, 0]);
    let below = at([0, -1, 0]);
    if b.plant() {
        return supports(b, below);
    }
    if let Some(t) = b.torch() {
        return match t {
            None => below.full(),
            Some(s) => at(SIDES[s]).full(),
        };
    }
    if let Some(s) = b.ladder() {
        return at(SIDES[s]).full();
    }
    if let Some(sign) = b.sign() {
        return match sign {
            Sign::Wall(s) => at(SIDES[s]).full(),
            Sign::Post(_) => below.collides(),
        };
    }
    if let Some(d) = b.door() {
        return if d.top {
            below.door().map_or(false, |o| !o.top)
        } else {
            below.full() && at([0, 1, 0]).door().map_or(false, |o| o.top)
        };
    }
    true
}

/// The middle of a sign's board, facing out, for writing on it.
pub fn sign_face(b: Block, cell: [i32; 3]) -> Option<(Vec3, Vec3)> {
    let c = centre(cell);
    let s = |i: usize| vec3(SIDES[i][0] as f32, 0.0, SIDES[i][2] as f32);
    match b.sign()? {
        Sign::Wall(i) => Some((c + s(i) * 0.41, -s(i))),
        Sign::Post(i) => Some((c + vec3(0.0, 0.25, 0.0) + s(i) * 0.05, s(i))),
    }
}

/// Top of the water at a boat (or anything) floating at `pos`, if there is water there.
fn water_surface(world: &World, pos: Vec3) -> Option<f32> {
    let (x, z) = (pos.x.floor() as i32, pos.z.floor() as i32);
    for dy in [0.6, 0.0, -0.4] {
        let y = (pos.y + dy).floor() as i32;
        if let Some((Liquid::Water, l)) = world.get(x, y, z).liquid() {
            let covered = matches!(world.get(x, y + 1, z).liquid(), Some((Liquid::Water, _)));
            return Some(y as f32 + crate::mesher::liquid_height(Liquid::Water, l, covered));
        }
    }
    None
}

fn rand(seed: &mut u64) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    ((*seed >> 40) & 0xffff) as f32 / 65536.0
}

fn centre(c: [i32; 3]) -> Vec3 {
    vec3(c[0] as f32 + 0.5, c[1] as f32 + 0.5, c[2] as f32 + 0.5)
}

/// A sound at a block.
fn sound_at(s: Sfx, c: [i32; 3]) {
    crate::sound::emit(s, Some(centre(c)));
}

/// The sound of a block, if it has one.
fn block_sound(b: Block, make: fn(Material) -> Sfx, c: [i32; 3]) {
    if let Some(m) = Material::of(b) {
        sound_at(make(m), c);
    }
}

/// Whether `plant` can stand on `below`.
pub fn supports(plant: Block, below: Block) -> bool {
    match plant {
        Block::Sapling | Block::RedFlower | Block::YellowFlower => matches!(below, Block::Grass | Block::Dirt | Block::Farmland),
        Block::WheatYoung | Block::WheatGrowing | Block::Wheat => below == Block::Farmland,
        Block::Mushroom => below.opaque(),
        _ => true,
    }
}

impl Game {
    pub fn from_save(save: &SurvivalSave, seed: u64) -> Game {
        let mut mobs = Mobs::new(seed);
        mobs::restore(&mut mobs, &save.animals);
        mobs.difficulty = save.difficulty;
        Game {
            mode: save.mode,
            difficulty: save.difficulty,
            keep_inventory: save.keep_inventory,
            mend: 0.0,
            health: save.health.clamp(0.5, MAX_HEALTH),
            spawn: save.spawn,
            inv: save.inv.clone(),
            carried: None,
            chests: save.chests.iter().cloned().collect(),
            furnaces: save.furnaces.iter().cloned().collect(),
            crops: save.crops.clone(),
            mobs,
            screen: None,
            page: 0,
            shown: None,
            cursor: Vec2::ZERO,
            mining: None,
            mine_wait: 0.0,
            dead: false,
            hurt: 0.0,
            immune: 0.0,
            fall_top: None,
            push: Vec2::ZERO,
            grow: 0.0,
            use_cd: 0.0,
            rng: seed | 1,
            liquids: Liquids::default(),
            signs: save.signs.iter().cloned().collect(),
            sign_edit: None,
            boats: save.boats.iter().map(|(p, yaw)| Boat::new(Vec3::from(*p), *yaw)).collect(),
            riding: None,
            air: MAX_AIR,
            fire: 0.0,
            harm_tick: 0.0,
            online: false,
            notes: vec![],
        }
    }

    pub fn to_save(&self) -> SurvivalSave {
        let mut inv = self.inv.clone();
        // Something held in an open screen is saved back in the inventory.
        if let Some(c) = self.carried {
            inv.add(c);
        }
        let mut chests: Vec<_> = self.chests.iter().map(|(k, v)| (*k, v.clone())).collect();
        chests.sort_by_key(|c| c.0);
        let mut furnaces: Vec<_> = self.furnaces.iter().map(|(k, v)| (*k, *v)).collect();
        furnaces.sort_by_key(|c| c.0);
        SurvivalSave {
            mode: self.mode,
            health: if self.dead { MAX_HEALTH } else { self.health },
            spawn: self.spawn,
            inv,
            chests,
            furnaces,
            crops: self.crops.clone(),
            animals: mobs::saved_animals(&self.mobs),
            signs: {
                let mut v: Vec<_> = self.signs.iter().map(|(k, v)| (*k, v.clone())).collect();
                v.sort_by_key(|s| s.0);
                v
            },
            boats: self.boats.iter().map(|b| (b.pos.to_array(), b.yaw)).collect(),
            difficulty: self.difficulty,
            keep_inventory: self.keep_inventory,
        }
    }

    pub fn survival(&self) -> bool {
        self.mode == GameMode::Survival
    }

    pub fn set_difficulty(&mut self, difficulty: Difficulty) {
        self.difficulty = difficulty;
        self.mobs.difficulty = difficulty;
    }

    /// Changes between survival and creative in the middle of play.
    pub fn set_mode(&mut self, mode: GameMode) {
        self.mode = mode;
        self.fall_top = None;
        self.mining = None;
        (self.air, self.fire, self.hurt) = (MAX_AIR, 0.0, 0.0);
    }

    fn roll(&mut self) -> f32 {
        rand(&mut self.rng)
    }

    /// What is in the hand in survival.
    pub fn held(&self, selected: usize) -> Option<Item> {
        self.inv.slots[selected].map(|s| s.item)
    }

    /// Takes a hit. `from` pushes the player away from it. False when it did not land.
    pub fn damage(&mut self, amount: f32, from: Option<Vec3>, pos: [f32; 3]) -> bool {
        if !self.survival() || self.dead || self.immune > 0.0 || amount <= 0.0 {
            return false;
        }
        let points = self.inv.armor_points();
        let taken = absorb(amount, points);
        for slot in self.inv.armor.iter_mut() {
            wear(slot);
        }
        self.health -= taken;
        self.hurt = 0.4;
        self.immune = 0.5;
        if self.health > 0.0 {
            crate::sound::emit(Sfx::Hurt, None);
        }
        if let Some(from) = from {
            let away = vec2(pos[0] - from.x, pos[2] - from.z).normalize_or_zero();
            self.push = away * 7.0;
        }
        if self.health <= 0.0 {
            self.die(pos);
        }
        true
    }

    /// Everything carried falls where the player died, unless the inventory is kept.
    pub fn die(&mut self, pos: [f32; 3]) {
        if self.dead {
            return;
        }
        self.health = 0.0;
        self.dead = true;
        self.screen = None;
        crate::sound::emit(Sfx::Death, None);
        if self.keep_inventory {
            // What was picked up in an item screen goes back with the rest.
            if let Some(c) = self.carried {
                if self.inv.add(c).is_none() {
                    self.carried = None;
                }
            }
        }
        let mut all = if self.keep_inventory { vec![] } else { self.inv.take_all() };
        all.extend(self.carried.take());
        let at = Vec3::from(pos) + vec3(0.0, 1.0, 0.0);
        self.mobs.scatter(all, at);
        self.mining = None;
    }

    /// Back at the world spawn with full health. Returns where.
    pub fn respawn(&mut self) -> [f32; 3] {
        self.dead = false;
        self.air = MAX_AIR;
        self.fire = 0.0;
        self.riding = None;
        self.health = MAX_HEALTH;
        self.fall_top = None;
        self.push = Vec2::ZERO;
        self.hurt = 0.0;
        self.spawn
    }

    /// Fall damage: tracks the highest point while in the air and hurts on landing.
    pub fn track_fall(&mut self, y: f32, on_ground: bool, flying: bool) {
        if flying || !self.survival() || self.dead {
            self.fall_top = None;
            return;
        }
        if !on_ground {
            self.fall_top = Some(self.fall_top.map_or(y, |t| t.max(y)));
        } else if let Some(top) = self.fall_top.take() {
            let d = fall_damage(top - y);
            if d > 0.0 {
                self.immune = 0.0;
                self.damage(d, None, [0.0, y, 0.0]);
            }
        }
    }

    /// Moves time on for creatures, furnaces and the hurt flash. Night and day decide what
    /// spawns and what burns. Furnaces get their own time step: they keep smelting while
    /// an item screen holds everything else still.
    pub fn update(&mut self, world: &World, pos: [f32; 3], dt: f32, furnace_dt: f32, night: bool, day: bool, light: &dyn Fn([i32; 3]) -> (u8, u8)) -> Vec<Stack> {
        self.hurt = (self.hurt - dt).max(0.0);
        self.immune = (self.immune - dt).max(0.0);
        self.mine_wait = (self.mine_wait - dt).max(0.0);
        self.use_cd = (self.use_cd - dt).max(0.0);
        self.push *= (1.0 - dt * 8.0).max(0.0);
        let survival = self.survival() && !self.dead;
        let inv = if survival { Some(&mut self.inv) } else { None };
        // Online, the creatures are a copy of the server's, moved by what it sends.
        let report = if self.online { Default::default() } else { self.mobs.update(world, &[(Vec3::from(pos), survival)], dt, night, day, survival, inv, light) };
        for (_, amount, from) in report.hits {
            self.damage(amount, Some(from), pos);
        }
        // Lava burns up items that fall in.
        self.mobs.drops.retain(|d| !matches!(world.get(d.pos.x.floor() as i32, d.pos.y.floor() as i32, d.pos.z.floor() as i32).liquid(), Some((Liquid::Lava, _))));
        if dt > 0.0 {
            self.breathe(world, pos, dt);
            self.mend = (self.mend - dt).max(0.0);
            if self.difficulty == Difficulty::Peaceful && self.survival() && !self.dead && self.mend <= 0.0 {
                self.mend = 2.0;
                self.health = (self.health + 1.0).min(MAX_HEALTH);
            }
        }
        for f in self.furnaces.values_mut() {
            f.tick(furnace_dt);
        }
        report.picked
    }

    /// A hit with whatever is in hand on mob `i`.
    pub fn attack(&mut self, i: usize, selected: usize, from: Vec3) {
        let held = if self.survival() { self.held(selected) } else { None };
        let damage = if self.survival() { attack_damage(held) } else { 1000.0 };
        crate::sound::emit(Sfx::Swing, None);
        let at = self.mobs.list.get(i).map(|m| m.pos);
        let landed = self.mobs.hurt(i, damage, from);
        if landed {
            crate::sound::emit(Sfx::Hit, at);
        }
        if landed && self.survival() {
            let uses = if matches!(held, Some(Item::Thing(Thing::Tool(ToolKind::Sword, _)))) { 1 } else { 2 };
            for _ in 0..uses {
                if tool_of(held).is_some() {
                    wear(&mut self.inv.slots[selected]);
                }
            }
        }
        if !self.survival() {
            // Creative players do not collect anything.
            self.mobs.drops.clear();
        }
    }

    /// Mining while break is held. Returns true when the block broke this frame.
    pub fn mine(&mut self, world: &mut World, renderer: &mut dyn Remesh, cell: [i32; 3], selected: usize, dt: f32, player: [f32; 3]) -> bool {
        if self.mine_wait > 0.0 {
            return false;
        }
        let b = world.get(cell[0], cell[1], cell[2]);
        let held = self.held(selected);
        let Some(time) = break_time(b, held) else {
            self.mining = None;
            return false;
        };
        let spent = match self.mining {
            Some((c, t, _)) if c == cell => t + dt,
            _ => dt,
        };
        // A knock every quarter second while digging, the first one straight away.
        if spent == dt || ((spent - dt) / 0.25).floor() != (spent / 0.25).floor() {
            block_sound(b, Sfx::Dig, cell);
        }
        if spent < time {
            self.mining = Some((cell, spent, time));
            return false;
        }
        self.mining = None;
        self.mine_wait = 0.15;
        if hardness(b).unwrap_or(0.0) > 0.0 && tool_of(held).is_some() {
            wear(&mut self.inv.slots[selected]);
        }
        self.break_block(world, renderer, cell, held, player);
        true
    }

    /// Removes a block. In survival it drops what it should, and a container spills out.
    /// Plants on top lose their footing and sand or gravel above falls.
    pub fn break_block(&mut self, world: &mut World, renderer: &mut dyn Remesh, cell: [i32; 3], held: Option<Item>, player: [f32; 3]) {
        let mut b = world.get(cell[0], cell[1], cell[2]);
        crate::edit(world, renderer, cell, Block::Air, player);
        if world.get(cell[0], cell[1], cell[2]) != Block::Air {
            return;
        }
        block_sound(b, Sfx::Break, cell);
        // A door goes as a whole, and gives itself back whichever half was hit.
        if let Some(d) = b.door() {
            let other = add(cell, [0, if d.top { -1 } else { 1 }, 0]);
            if world.get(other[0], other[1], other[2]).door().is_some() {
                world.set(other[0], other[1], other[2], Block::Air);
                crate::rebuild(world, renderer, &[other]);
            }
            b = Door { top: false, ..d }.block();
        }
        self.signs.remove(&cell);
        let mut spill = vec![];
        if let Some(c) = self.chests.remove(&cell) {
            spill.extend(c.into_iter().flatten());
        }
        if let Some(mut f) = self.furnaces.remove(&cell) {
            spill.extend(f.take_all());
        }
        if self.survival() {
            let mut seed = self.rng;
            spill.extend(drops(b, held, &mut || rand(&mut seed)));
            self.rng = seed;
            self.mobs.scatter(spill, centre(cell));
        }
        self.after_change(world, renderer, cell, player);
    }

    /// Plants, torches, ladders, signs and doors around `cell` that lost their hold pop
    /// off; sand and gravel fall.
    pub fn after_change(&mut self, world: &mut World, renderer: &mut dyn Remesh, cell: [i32; 3], player: [f32; 3]) {
        self.pop_loose(world, renderer, vec![cell]);
        self.settle(world, renderer, cell, player);
    }

    /// Everything attached that lost its hold around the given cells comes off, and what
    /// was attached to that, and so on.
    pub fn pop_loose(&mut self, world: &mut World, renderer: &mut dyn Remesh, mut todo: Vec<[i32; 3]>) {
        const AROUND: [[i32; 3]; 7] = [[0, 0, 0], [-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]];
        let mut changed = vec![];
        let mut guard = 0;
        while let Some(c) = todo.pop() {
            guard += 1;
            if guard > 4096 {
                break;
            }
            for d in AROUND {
                let n = add(c, d);
                let b = world.get(n[0], n[1], n[2]);
                if b.attached() && !held_up(world, n) {
                    self.pop_plant(world, n);
                    self.signs.remove(&n);
                    changed.push(n);
                    todo.push(n);
                }
            }
        }
        if !changed.is_empty() {
            crate::rebuild(world, renderer, &changed);
        }
    }

    fn pop_plant(&mut self, world: &mut World, c: [i32; 3]) {
        let b = world.get(c[0], c[1], c[2]);
        world.set(c[0], c[1], c[2], Block::Air);
        // The top of a door drops nothing; the bottom half gives the door.
        if b.door().map_or(false, |d| d.top) {
            return;
        }
        if self.survival() {
            let mut seed = self.rng;
            let stacks = drops(b, None, &mut || rand(&mut seed));
            self.rng = seed;
            self.mobs.scatter(stacks, centre(c));
        }
    }

    /// Sand and gravel at or above `cell` drop down until they rest on something.
    fn settle(&mut self, world: &mut World, renderer: &mut dyn Remesh, cell: [i32; 3], player: [f32; 3]) {
        let [x, y0, z] = cell;
        let mut changed = vec![];
        let mut y = y0.max(1);
        while y < H {
            let b = world.get(x, y, z);
            if b == Block::Air || b.plant() {
                if y > y0 + 1 {
                    break;
                }
                y += 1;
                continue;
            }
            if !matches!(b, Block::Sand | Block::Gravel) {
                break;
            }
            let mut to = y;
            while to > 0 && !world.get(x, to - 1, z).collides() {
                to -= 1;
            }
            if to < y && !(to == 0 && world.get(x, 0, z) != Block::Air && world.get(x, 0, z).collides()) {
                if world.get(x, to, z).plant() {
                    self.pop_plant(world, [x, to, z]);
                }
                world.set(x, y, z, Block::Air);
                world.set(x, to, z, b);
                // Never bury the player: they stay standing on top instead.
                if world.collides(player) {
                    world.set(x, to, z, Block::Air);
                    world.set(x, y, z, b);
                    break;
                }
                changed.push([x, y, z]);
                changed.push([x, to, z]);
            }
            y += 1;
        }
        if !changed.is_empty() {
            crate::rebuild(world, renderer, &changed);
        }
    }

    /// Right click in survival: open a container, eat, till, sow, shoot, wear armour or
    /// place the block in hand. Returns true if something happened.
    #[allow(clippy::too_many_arguments)]
    pub fn use_item(&mut self, world: &mut World, renderer: &mut dyn Remesh, hit: Option<&Hit>, bridge: Option<[i32; 3]>, player: [f32; 3], eye: Vec3, look: Vec3, selected: usize) -> bool {
        if self.use_cd > 0.0 {
            return false;
        }
        if self.interact(world, renderer, hit) {
            return true;
        }
        if let Some(h) = hit {
            let c = h.block;
            match world.get(c[0], c[1], c[2]) {
                Block::CraftingTable => {
                    sound_at(Sfx::Place(Material::Wood), c);
                    self.open(Screen::Table);
                    return true;
                }
                Block::Furnace | Block::Chest if self.online && !self.furnaces.contains_key(&c) && !self.chests.contains_key(&c) => {
                    // The server sends what is inside, then it opens.
                    self.notes.push(Note::Open(c));
                    self.use_cd = 0.5;
                    return true;
                }
                Block::Furnace => {
                    self.furnaces.entry(c).or_default();
                    sound_at(Sfx::Dig(Material::Stone), c);
                    self.open(Screen::Furnace(c));
                    return true;
                }
                Block::Chest => {
                    self.chests.entry(c).or_insert_with(|| vec![None; CHEST_SLOTS]);
                    sound_at(Sfx::ChestOpen, c);
                    self.open(Screen::Chest(c));
                    return true;
                }
                _ => {}
            }
        }
        let Some(stack) = self.inv.slots[selected] else { return false };
        let item = stack.item;
        if let Some((heal, left)) = food(item) {
            if self.health >= MAX_HEALTH {
                return false;
            }
            self.health = (self.health + heal).min(MAX_HEALTH);
            crate::sound::emit(Sfx::Eat, None);
            self.take_one(selected);
            if let Some(left) = left {
                self.give(Stack::one(left), selected, player);
            }
            self.use_cd = 0.3;
            return true;
        }
        match item {
            Item::Thing(Thing::Bow) => {
                if self.inv.remove(Item::Thing(Thing::Arrow), 1) {
                    self.mobs.shoot(eye + look * 0.5, look * 30.0, true);
                    crate::sound::emit(Sfx::BowShoot, None);
                    wear(&mut self.inv.slots[selected]);
                    self.use_cd = 0.6;
                    return true;
                }
                return false;
            }
            Item::Thing(Thing::Armor(piece, _)) => {
                let i = ArmorPiece::ALL.iter().position(|p| *p == piece).unwrap();
                std::mem::swap(&mut self.inv.armor[i], &mut self.inv.slots[selected]);
                crate::sound::emit(Sfx::Place(Material::Metal), None);
                self.use_cd = 0.3;
                return true;
            }
            Item::Thing(Thing::Tool(ToolKind::Hoe, _)) => {
                let Some(h) = hit else { return false };
                let [x, y, z] = h.block;
                if matches!(world.get(x, y, z), Block::Grass | Block::Dirt) && world.get(x, y + 1, z) == Block::Air {
                    world.set(x, y, z, Block::Farmland);
                    sound_at(Sfx::Dig(Material::Dirt), h.block);
                    crate::rebuild(world, renderer, &[h.block]);
                    wear(&mut self.inv.slots[selected]);
                    if self.roll() < 0.1 {
                        self.mobs.scatter(vec![Stack::one(Item::Thing(Thing::Seeds))], centre([x, y + 1, z]));
                    }
                    return true;
                }
                return false;
            }
            Item::Thing(Thing::Seeds) => {
                let Some(h) = hit else { return false };
                let [x, y, z] = h.block;
                if world.get(x, y, z) == Block::Farmland && world.get(x, y + 1, z) == Block::Air {
                    world.set(x, y + 1, z, Block::WheatYoung);
                    sound_at(Sfx::Place(Material::Plant), [x, y + 1, z]);
                    crate::rebuild(world, renderer, &[[x, y + 1, z]]);
                    self.crops.push([x, y + 1, z]);
                    self.take_one(selected);
                    return true;
                }
                return false;
            }
            _ => {}
        }
        if matches!(item, Item::Block(Block::WheatYoung | Block::WheatGrowing | Block::Wheat)) {
            return false;
        }
        self.place(world, renderer, hit, bridge, player, eye, look, selected, item)
    }

    /// Right click on something that does something whatever is in hand: doors open and
    /// close.
    pub fn interact(&mut self, world: &mut World, renderer: &mut dyn Remesh, hit: Option<&Hit>) -> bool {
        let Some(h) = hit else { return false };
        let c = h.block;
        if let Some(d) = world.get(c[0], c[1], c[2]).door() {
            let other = add(c, [0, if d.top { -1 } else { 1 }, 0]);
            world.set(c[0], c[1], c[2], Door { open: !d.open, ..d }.block());
            sound_at(if d.open { Sfx::DoorClose } else { Sfx::DoorOpen }, c);
            if let Some(o) = world.get(other[0], other[1], other[2]).door() {
                world.set(other[0], other[1], other[2], Door { open: !d.open, ..o }.block());
            }
            crate::rebuild(world, renderer, &[c, other]);
            self.use_cd = 0.25;
            return true;
        }
        false
    }

    /// Puts down what is in hand, in either game mode: blocks (turned to fit), doors,
    /// signs, boats, and liquids from buckets, or fills an empty bucket. Survival uses up
    /// what was placed. `hit` looks through liquids; the liquid one is worked out here.
    #[allow(clippy::too_many_arguments)]
    pub fn place(&mut self, world: &mut World, renderer: &mut dyn Remesh, hit: Option<&Hit>, bridge: Option<[i32; 3]>, player: [f32; 3], eye: Vec3, look: Vec3, selected: usize, item: Item) -> bool {
        let reach = if self.survival() { REACH } else { 12.0 };
        let wet = world.raycast_liquids(eye.to_array(), look.to_array(), reach);
        let survival = self.survival();
        let mut done = false;
        match item {
            Item::Thing(Thing::Bucket) => {
                let Some(h) = wet else { return false };
                let c = h.block;
                if let Some((kind, 0)) = world.get(c[0], c[1], c[2]).liquid() {
                    crate::edit(world, renderer, c, Block::Air, player);
                    sound_at(if kind == Liquid::Water { Sfx::BucketFill } else { Sfx::LavaFill }, c);
                    if survival {
                        let full = if kind == Liquid::Water { Thing::WaterBucket } else { Thing::LavaBucket };
                        self.inv.slots[selected] = Some(Stack::one(Item::Thing(full)));
                    }
                    self.use_cd = 0.25;
                    return true;
                }
                return false;
            }
            Item::Thing(t @ (Thing::WaterBucket | Thing::LavaBucket)) => {
                let Some(h) = wet else { return false };
                let target = if world.get(h.block[0], h.block[1], h.block[2]).liquid().is_some() { h.block } else { h.before };
                let b = world.get(target[0], target[1], target[2]);
                if !b.replaceable() {
                    return false;
                }
                let source = if t == Thing::WaterBucket { Block::Water } else { Block::Lava };
                crate::edit(world, renderer, target, source, player);
                sound_at(if t == Thing::WaterBucket { Sfx::BucketEmpty } else { Sfx::LavaEmpty }, target);
                if survival {
                    self.inv.slots[selected] = Some(Stack::one(Item::Thing(Thing::Bucket)));
                }
                self.use_cd = 0.25;
                return true;
            }
            Item::Thing(Thing::Boat) => {
                let at = match wet {
                    Some(h) if world.get(h.block[0], h.block[1], h.block[2]).liquid().map_or(false, |l| l.0 == Liquid::Water) => {
                        let c = h.block;
                        vec3(c[0] as f32 + 0.5, c[1] as f32 + 0.6, c[2] as f32 + 0.5)
                    }
                    Some(h) => vec3(h.before[0] as f32 + 0.5, h.before[1] as f32, h.before[2] as f32 + 0.5),
                    None => return false,
                };
                if mobs::box_hits(world, at, BOAT_HALF, BOAT_HEIGHT) {
                    return false;
                }
                if self.online {
                    self.notes.push(Note::PlaceBoat(at, look.z.atan2(look.x)));
                } else {
                    self.boats.push(Boat::new(at, look.z.atan2(look.x)));
                }
                crate::sound::emit(Sfx::Place(Material::Wood), Some(at));
                done = true;
            }
            Item::Thing(Thing::Door) => {
                let Some(cell) = hit.map(|h| h.before) else { return false };
                let up = add(cell, [0, 1, 0]);
                let below = add(cell, [0, -1, 0]);
                let free = |c: [i32; 3]| world.get(c[0], c[1], c[2]).replaceable();
                if !free(cell) || !free(up) || !world.get(below[0], below[1], below[2]).full() || up[1] >= H {
                    return false;
                }
                let facing = look_side(look);
                world.set(cell[0], cell[1], cell[2], Door { top: false, facing, open: false }.block());
                world.set(up[0], up[1], up[2], Door { top: true, facing, open: false }.block());
                if world.collides(player) {
                    world.set(cell[0], cell[1], cell[2], Block::Air);
                    world.set(up[0], up[1], up[2], Block::Air);
                    return false;
                }
                crate::rebuild(world, renderer, &[cell, up]);
                sound_at(Sfx::Place(Material::Wood), cell);
                done = true;
            }
            Item::Thing(Thing::Sign) => {
                let Some(h) = hit else { return false };
                let cell = h.before;
                if !world.get(cell[0], cell[1], cell[2]).replaceable() {
                    return false;
                }
                let d = [h.block[0] - cell[0], h.block[1] - cell[1], h.block[2] - cell[2]];
                let wall = side_of(d).filter(|_| world.get(h.block[0], h.block[1], h.block[2]).full());
                let block = match wall {
                    Some(s) => variant(Block::SignXn, s),
                    None if world.get(cell[0], cell[1] - 1, cell[2]).collides() => variant(Block::SignS0, look_side(-look)),
                    None => return false,
                };
                crate::edit(world, renderer, cell, block, player);
                if world.get(cell[0], cell[1], cell[2]) != block {
                    return false;
                }
                self.signs.insert(cell, Default::default());
                sound_at(Sfx::Place(Material::Wood), cell);
                self.sign_edit = Some((cell, 0));
                done = true;
            }
            Item::Block(block) => {
                let Some(cell) = hit.map(|h| h.before).or(bridge) else { return false };
                let [x, y, z] = cell;
                if !world.get(x, y, z).replaceable() {
                    return false;
                }
                let Some(block) = orient(world, block, cell, hit.map(|h| h.block), look) else { return false };
                crate::edit(world, renderer, cell, block, player);
                if world.get(x, y, z) != block {
                    return false;
                }
                self.chests.remove(&cell);
                self.furnaces.remove(&cell);
                block_sound(block, Sfx::Place, cell);
                if survival {
                    match block {
                        Block::Chest => {
                            self.chests.insert(cell, vec![None; CHEST_SLOTS]);
                        }
                        Block::Furnace => {
                            self.furnaces.insert(cell, Furnace::default());
                        }
                        _ => {}
                    }
                }
                if block == Block::Sapling {
                    self.crops.push(cell);
                }
                self.after_change(world, renderer, cell, player);
                done = true;
            }
            _ => {}
        }
        if done && survival {
            self.take_one(selected);
        }
        done
    }

    fn take_one(&mut self, selected: usize) {
        if let Some(s) = &mut self.inv.slots[selected] {
            s.count -= 1;
            if s.count == 0 {
                self.inv.slots[selected] = None;
            }
        }
    }

    /// Puts a stack in the hand slot if it is empty, else anywhere, else on the ground.
    fn give(&mut self, stack: Stack, selected: usize, player: [f32; 3]) {
        if self.inv.slots[selected].is_none() {
            self.inv.slots[selected] = Some(stack);
        } else if let Some(left) = self.inv.add(stack) {
            self.mobs.drop_item(left, Vec3::from(player) + vec3(0.0, 1.2, 0.0), Vec3::ZERO, 1.0);
        }
    }

    /// Throws one item from the hand (or the whole stack) forward.
    pub fn throw(&mut self, selected: usize, all: bool, eye: Vec3, look: Vec3) {
        let Some(s) = self.inv.slots[selected] else { return };
        let n = if all { s.count } else { 1 };
        let out = Stack { count: n, ..s };
        if n == s.count {
            self.inv.slots[selected] = None;
        } else {
            self.inv.slots[selected] = Some(Stack { count: s.count - n, ..s });
        }
        self.mobs.drop_item(out, eye - vec3(0.0, 0.3, 0.0), look * 6.0 + vec3(0.0, 2.0, 0.0), 1.5);
        crate::sound::emit(Sfx::Throw, None);
    }

    /// Every second some crops grow a stage and some saplings become trees.
    pub fn grow(&mut self, world: &mut World, renderer: &mut dyn Remesh, dt: f32, player: [f32; 3]) {
        self.grow += dt;
        while self.grow >= 1.0 {
            self.grow -= 1.0;
            let mut changed = vec![];
            let mut keep = vec![];
            let crops = std::mem::take(&mut self.crops);
            for c in crops {
                let [x, y, z] = c;
                let r = self.roll();
                match world.get(x, y, z) {
                    Block::Sapling => {
                        if r < 1.0 / 90.0 && self.grow_tree(world, c, player, &mut changed) {
                            continue;
                        }
                        keep.push(c);
                    }
                    Block::WheatYoung | Block::WheatGrowing => {
                        if r < 1.0 / 35.0 {
                            let next = if world.get(x, y, z) == Block::WheatYoung { Block::WheatGrowing } else { Block::Wheat };
                            world.set(x, y, z, next);
                            changed.push(c);
                        }
                        if world.get(x, y, z) != Block::Wheat {
                            keep.push(c);
                        }
                    }
                    _ => {}
                }
            }
            self.crops = keep;
            if !changed.is_empty() {
                crate::rebuild(world, renderer, &changed);
            }
        }
    }

    /// A tree where a sapling stands, if there is room for its trunk.
    fn grow_tree(&mut self, world: &mut World, [x, y, z]: [i32; 3], player: [f32; 3], changed: &mut Vec<[i32; 3]>) -> bool {
        if y + 7 >= H || (1..6).any(|dy| world.get(x, y + dy, z) != Block::Air) {
            return false;
        }
        let mut cells = vec![];
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                for dy in 3..=5 {
                    let r: i32 = if dy == 5 { 1 } else { 2 };
                    let corner = dx.abs() == 2 && dz.abs() == 2 && self.roll() < 0.5;
                    if dx.abs() <= r && dz.abs() <= r && !corner && world.get(x + dx, y + dy, z + dz) == Block::Air {
                        cells.push(([x + dx, y + dy, z + dz], Block::Leaves));
                    }
                }
            }
        }
        for dy in 0..5 {
            cells.push(([x, y + dy, z], Block::Wood));
        }
        for (c, b) in &cells {
            world.set(c[0], c[1], c[2], *b);
        }
        // Not around the player: undo if they would be stuck inside it.
        if world.collides(player) {
            for (c, _) in &cells {
                world.set(c[0], c[1], c[2], Block::Air);
            }
            world.set(x, y, z, Block::Sapling);
            return false;
        }
        changed.extend(cells.iter().map(|c| c.0));
        true
    }

    /// For checking how survival looks without a person at the screen (`JURTGAME_SCENE`):
    /// fills the inventory, puts creatures and items in view and opens a screen.
    pub fn demo(&mut self, scene: &str, world: &World, pos: [f32; 3], yaw: f32) {
        use crate::items::{ArmorMaterial, Material};
        self.mode = GameMode::Survival;
        let t = |t: Thing, n: u8| Stack::new(Item::Thing(t), n);
        for s in [
            Stack::one(Item::Thing(Thing::Tool(ToolKind::Pickaxe, Material::Stone))),
            Stack::one(Item::Thing(Thing::Tool(ToolKind::Sword, Material::Iron))),
            t(Thing::Bread, 5),
            Stack::new(Item::Block(Block::Cobble), 40),
        ] {
            self.inv.add(s);
        }
        self.inv.slots[0].as_mut().unwrap().wear = 50;
        for s in [Stack::new(Item::Block(Block::Planks), 20), t(Thing::Stick, 8), t(Thing::Coal, 10), Stack::new(Item::Block(Block::IronOre), 6), t(Thing::Apple, 2), t(Thing::Wheat, 3), Stack::one(Item::Thing(Thing::Bow)), t(Thing::Arrow, 12)] {
            self.inv.add(s);
        }
        self.inv.armor[1] = Some(Stack::one(Item::Thing(Thing::Armor(ArmorPiece::Chestplate, ArmorMaterial::Iron))));
        self.inv.armor[3] = Some(Stack::one(Item::Thing(Thing::Armor(ArmorPiece::Boots, ArmorMaterial::Leather))));
        self.health = 13.0;
        let fwd = vec2(yaw.cos(), yaw.sin());
        let side = vec2(-fwd.y, fwd.x);
        let ground = |d: f32, s: f32| {
            let p = vec2(pos[0], pos[2]) + fwd * d + side * s;
            vec3(p.x, (world.height(p.x.floor() as i32, p.y.floor() as i32) + 1) as f32, p.y)
        };
        self.mobs.clear();
        // "fight" lets them move: monsters chase, skeletons shoot.
        self.mobs.still = scene != "fight";
        for (i, kind) in mobs::Kind::ALL.iter().enumerate() {
            let at = ground(5.0 + (i / 4) as f32 * 3.5, (i % 4) as f32 * 1.6 - 2.4);
            self.mobs.list.push(mobs::Mob::new(*kind, at, yaw + std::f32::consts::PI + 0.4 * i as f32));
        }
        for (i, item) in [Item::Thing(Thing::Diamond), Item::Block(Block::Wood), Item::Thing(Thing::RawPork)].iter().enumerate() {
            self.mobs.drop_item(Stack::one(*item), ground(3.0, i as f32 - 1.0) + vec3(0.0, 0.3, 0.0), Vec3::ZERO, 100.0);
        }
        let c = [pos[0] as i32, 0, pos[2] as i32];
        match scene {
            "inventory" => self.open(Screen::Inventory),
            "table" => self.open(Screen::Table),
            "furnace" => {
                let mut f = Furnace { input: Some(Stack::new(Item::Block(Block::IronOre), 4)), fuel: Some(Stack::new(Item::Thing(Thing::Coal), 3)), ..Default::default() };
                f.tick(SMELT_TIME * 1.5);
                self.furnaces.insert(c, f);
                self.open(Screen::Furnace(c));
            }
            "chest" => {
                let mut v = vec![None; CHEST_SLOTS];
                v[0] = Some(t(Thing::Diamond, 3));
                v[7] = Some(Stack::new(Item::Block(Block::Glass), 16));
                self.chests.insert(c, v);
                self.open(Screen::Chest(c));
            }
            "dead" => self.die(pos),
            _ => {}
        }
        if scene == "table" {
            self.shown = Some(5);
        }
    }

    // Water, lava, boats and signs --------------------------------------------------------

    /// Runs flowing liquids and redraws what they changed. What they wash away is gone.
    pub fn flow(&mut self, world: &mut World, renderer: &mut dyn Remesh, dt: f32) {
        let changed = self.liquids.update(world, dt);
        if !changed.is_empty() {
            for c in &changed {
                self.signs.remove(c);
            }
            crate::rebuild(world, renderer, &changed);
            self.pop_loose(world, renderer, changed);
        }
    }

    /// Breath under water, and burning in and after lava.
    fn breathe(&mut self, world: &World, pos: [f32; 3], dt: f32) {
        let at = |dy: f32| world.get(pos[0].floor() as i32, (pos[1] + dy).floor() as i32, pos[2].floor() as i32).liquid();
        let head = at(crate::world::EYE);
        let lava = [0.1, 0.9].iter().any(|dy| matches!(at(*dy), Some((Liquid::Lava, _))));
        let wet = at(0.1).is_some() || head.is_some();
        self.harm_tick = (self.harm_tick - dt).max(0.0);
        if matches!(head, Some((Liquid::Water, _))) && self.riding.is_none() {
            self.air -= dt;
            if self.air <= 0.0 && self.harm_tick <= 0.0 {
                self.harm_tick = 1.0;
                self.air = 0.0;
                self.immune = 0.0;
                if self.survival() {
                    crate::sound::emit(Sfx::Bubbles, None);
                }
                self.damage(2.0, None, pos);
            }
        } else {
            self.air = (self.air + dt * 4.0).min(MAX_AIR);
        }
        if lava {
            if self.survival() && self.immune <= 0.0 && !self.dead {
                crate::sound::emit(Sfx::Burn, None);
            }
            self.fire = 6.0;
            self.damage(4.0, None, pos);
        } else if wet {
            self.fire = 0.0;
        } else if self.fire > 0.0 {
            self.fire -= dt;
            if self.harm_tick <= 0.0 {
                self.harm_tick = 1.0;
                self.immune = 0.0;
                if self.survival() && !self.dead {
                    crate::sound::emit(Sfx::Burn, None);
                }
                self.damage(1.0, None, pos);
            }
        }
        if !self.survival() {
            self.fire = 0.0;
            self.air = MAX_AIR;
        }
    }

    /// The nearest boat under the crosshair, and how far.
    pub fn boat_ray(&self, eye: Vec3, look: Vec3, reach: f32) -> Option<(usize, f32)> {
        let mut best: Option<(usize, f32)> = None;
        for (i, b) in self.boats.iter().enumerate() {
            let lo = b.pos - vec3(0.7, 0.0, 0.7);
            let hi = b.pos + vec3(0.7, BOAT_HEIGHT, 0.7);
            if let Some(t) = mobs::ray_box(eye, look, lo, hi, reach) {
                if best.map_or(true, |(_, d)| t < d) {
                    best = Some((i, t));
                }
            }
        }
        best
    }

    /// A hit on boat `i`: the third breaks it (at once in creative).
    pub fn hit_boat(&mut self, i: usize) {
        let survival = self.survival();
        let b = &mut self.boats[i];
        if self.online {
            b.shake = 0.3;
            let id = b.id;
            self.notes.push(Note::HitBoat(id));
            return;
        }
        b.hits += 1;
        b.shake = 0.3;
        crate::sound::emit(if b.hits >= 3 || !survival { Sfx::Break(Material::Wood) } else { Sfx::Dig(Material::Wood) }, Some(b.pos));
        if b.hits >= 3 || !self.survival() {
            let b = self.boats.remove(i);
            if self.survival() {
                self.mobs.scatter(vec![Stack::one(Item::Thing(Thing::Boat))], b.pos + vec3(0.0, 0.5, 0.0));
            }
            self.riding = match self.riding {
                Some(r) if r == i => None,
                Some(r) if r > i => Some(r - 1),
                r => r,
            };
        }
    }

    /// Moves every boat; the one ridden goes where `steer` (a world direction, up to 1
    /// long) asks.
    pub fn move_boats(&mut self, world: &World, dt: f32, steer: Vec2) {
        for (i, b) in self.boats.iter_mut().enumerate() {
            b.shake = (b.shake - dt).max(0.0);
            if b.held && self.riding != Some(i) {
                continue;
            }
            let surface = water_surface(world, b.pos);
            if let Some(s) = surface {
                // Riding high: the floor stays just above the water.
                b.vel.y = ((s - 0.03) - b.pos.y) * 6.0;
            } else {
                b.vel.y = (b.vel.y - 25.0 * dt).max(-30.0);
            }
            let (top, grip) = if surface.is_some() { (7.0, 1.5) } else { (1.5, 6.0) };
            let want = if self.riding == Some(i) { steer * top } else { Vec2::ZERO };
            let k = (dt * grip).min(1.0);
            b.vel.x += (want.x - b.vel.x) * k;
            b.vel.z += (want.y - b.vel.z) * k;
            if want.length() > 0.2 {
                let to = want.y.atan2(want.x);
                let mut d = (to - b.yaw).rem_euclid(std::f32::consts::TAU);
                if d > std::f32::consts::PI {
                    d -= std::f32::consts::TAU;
                }
                b.yaw += d * (dt * 5.0).min(1.0);
            }
            if surface.is_some() && self.riding == Some(i) {
                b.stroke += vec2(b.vel.x, b.vel.z).length() * dt;
                if b.stroke > 2.2 {
                    b.stroke = 0.0;
                    crate::sound::emit(Sfx::Paddle, Some(b.pos));
                }
            }
            for axis in [0, 2, 1] {
                if mobs::slide(world, &mut b.pos, axis, b.vel[axis] * dt, BOAT_HALF, BOAT_HEIGHT) {
                    b.vel[axis] = 0.0;
                }
            }
        }
        self.boats.retain(|b| b.pos.y > -20.0);
        if self.riding.map_or(false, |r| r >= self.boats.len()) {
            self.riding = None;
        }
    }

    /// Gets out of the boat: on top of it, or beside it if that is blocked.
    pub fn dismount(&mut self, world: &World) -> Option<[f32; 3]> {
        let b = &self.boats[self.riding.take()?];
        for off in [vec3(0.0, 0.6, 0.0), vec3(1.2, 0.3, 0.0), vec3(-1.2, 0.3, 0.0), vec3(0.0, 0.3, 1.2), vec3(0.0, 0.3, -1.2), vec3(0.0, 1.5, 0.0)] {
            let p = (b.pos + off).to_array();
            if !world.collides(p) {
                return Some(p);
            }
        }
        Some((b.pos + vec3(0.0, 1.0, 0.0)).to_array())
    }

    /// Where the rider sits.
    pub fn seat(&self) -> Option<[f32; 3]> {
        self.riding.map(|i| (self.boats[i].pos + vec3(0.0, 0.15, 0.0)).to_array())
    }

    pub fn boat_props(&self, eye: Vec3, radius: f32) -> Vec<mobs::Prop> {
        use macroquad::prelude::Mat4;
        self.boats
            .iter()
            .filter(|b| (b.pos - eye).length() < radius)
            .map(|b| {
                let rock = (b.shake * 30.0).sin() * b.shake * 0.4;
                mobs::Prop {
                    mesh: mobs::PropMesh::Part(mobs::boat_mesh()),
                    model: Mat4::from_translation(b.pos) * Mat4::from_rotation_y(-b.yaw) * Mat4::from_rotation_x(rock),
                    tint: if b.shake > 0.0 { [1.4, 0.8, 0.8] } else { [1.0; 3] },
                    light: [1.0, 0.0],
                    cell: mobs::cell_of(b.pos),
                    skin: None,
                }
            })
            .collect()
    }

    /// Typing on the sign being edited: a character, Enter for the next line (closing
    /// after the last), Backspace. True when finished.
    pub fn type_sign(&mut self, ch: Option<char>, enter: bool, back: bool) -> bool {
        let Some((cell, line)) = self.sign_edit else { return true };
        let lines = self.signs.entry(cell).or_default();
        if let Some(c) = ch.filter(|c| c.is_ascii_graphic() || *c == ' ') {
            if lines[line].len() < SIGN_LINE {
                lines[line].push(c);
            }
        }
        if back {
            lines[line].pop();
        }
        if enter {
            if line == 3 {
                self.sign_edit = None;
                return true;
            }
            self.sign_edit = Some((cell, line + 1));
        }
        false
    }

    /// The sign editor; returns the line boxes and the DONE button.
    pub fn sign_editor_rects() -> ([Rect; 4], Rect) {
        let (sw, sh) = (screen_width(), screen_height());
        let w = (sh * 0.9).min(sw * 0.9);
        let lh = sh * 0.075;
        let x = sw / 2.0 - w / 2.0;
        let y0 = sh * 0.22;
        let lines = [0, 1, 2, 3].map(|i| Rect::new(x + w * 0.05, y0 + lh * 0.5 + i as f32 * lh * 1.1, w * 0.9, lh));
        let done = Rect::new(sw / 2.0 - w * 0.2, y0 + lh * 5.6, w * 0.4, lh * 1.1);
        (lines, done)
    }

    pub fn draw_sign_editor(&self, time: f64) {
        let Some((cell, line)) = self.sign_edit else { return };
        let (sw, sh) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.5));
        let (lines, done) = Game::sign_editor_rects();
        let board = Rect::new(lines[0].x - lines[0].w * 0.04, lines[0].y - lines[0].h * 0.5, lines[0].w * 1.08, lines[3].bottom() - lines[0].y + lines[0].h);
        draw_rectangle(board.x, board.y, board.w, board.h, Color::new(0.72, 0.56, 0.33, 1.0));
        draw_rectangle_lines(board.x, board.y, board.w, board.h, 4.0, Color::new(0.4, 0.28, 0.14, 1.0));
        let empty = Default::default();
        let text = self.signs.get(&cell).unwrap_or(&empty);
        for (i, r) in lines.iter().enumerate() {
            let mut t = text[i].clone();
            if i == line && (time * 2.0) as i64 % 2 == 0 {
                t.push('_');
            }
            let size = r.h * 0.8;
            let m = measure_text(&t, None, size as u16, 1.0);
            macroquad::prelude::draw_text(&t, r.x + r.w / 2.0 - m.width / 2.0, r.y + r.h * 0.75, size, Color::new(0.15, 0.1, 0.05, 1.0));
            if i == line {
                draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, Color::new(1.0, 1.0, 1.0, 0.5));
            }
        }
        draw_rectangle(done.x, done.y, done.w, done.h, Color::new(0.15, 0.1, 0.25, 0.9));
        draw_rectangle_lines(done.x, done.y, done.w, done.h, 2.0, WHITE);
        let size = done.h * 0.6;
        let m = measure_text("DONE", None, size as u16, 1.0);
        draw_text("DONE", done.x + done.w / 2.0 - m.width / 2.0, done.y + done.h * 0.7, size, WHITE);
        let hint = "TYPE, ENTER FOR THE NEXT LINE";
        let hs = sh * 0.035;
        let m = measure_text(hint, None, hs as u16, 1.0);
        draw_text(hint, sw / 2.0 - m.width / 2.0, sh * 0.15, hs, WHITE);
    }

    // Item screens -----------------------------------------------------------------------

    pub fn open(&mut self, screen: Screen) {
        self.screen = Some(screen);
        self.page = 0;
        self.shown = None;
        self.mining = None;
    }

    /// Closes the screen; a stack still held goes back into the inventory or on the ground.
    pub fn close_screen(&mut self, player: [f32; 3]) {
        if let Some(Screen::Chest(c)) = self.screen {
            sound_at(Sfx::ChestClose, c);
        }
        if let (true, Some(Screen::Chest(c) | Screen::Furnace(c))) = (self.online, self.screen) {
            self.notes.push(Note::Close(c));
        }
        self.screen = None;
        if let Some(c) = self.carried.take() {
            if let Some(left) = self.inv.add(c) {
                self.mobs.drop_item(left, Vec3::from(player) + vec3(0.0, 1.2, 0.0), Vec3::ZERO, 1.5);
            }
        }
    }

    fn recipe_list(&self) -> Vec<usize> {
        let table = self.screen == Some(Screen::Table);
        let all = recipes();
        let mut list: Vec<usize> = (0..all.len()).filter(|i| table || !all[*i].table).collect();
        // What can be made right now comes first.
        list.sort_by_key(|i| !self.inv.can_craft(&all[*i]));
        list
    }

    fn slot_mut(&mut self, r: SlotRef) -> Option<&mut Slot> {
        let screen = self.screen;
        match (r, screen) {
            (SlotRef::Inv(i), _) => self.inv.slots.get_mut(i),
            (SlotRef::Armor(i), _) => self.inv.armor.get_mut(i),
            (SlotRef::Chest(i), Some(Screen::Chest(c))) => self.chests.get_mut(&c).and_then(|v| v.get_mut(i)),
            (SlotRef::FurnaceIn, Some(Screen::Furnace(c))) => self.furnaces.get_mut(&c).map(|f| &mut f.input),
            (SlotRef::FurnaceFuel, Some(Screen::Furnace(c))) => self.furnaces.get_mut(&c).map(|f| &mut f.fuel),
            (SlotRef::FurnaceOut, Some(Screen::Furnace(c))) => self.furnaces.get_mut(&c).map(|f| &mut f.output),
            _ => None,
        }
    }

    fn slot(&self, r: SlotRef) -> Slot {
        match (r, self.screen) {
            (SlotRef::Inv(i), _) => self.inv.slots[i],
            (SlotRef::Armor(i), _) => self.inv.armor[i],
            (SlotRef::Chest(i), Some(Screen::Chest(c))) => self.chests.get(&c).and_then(|v| v.get(i).copied()).flatten(),
            (SlotRef::FurnaceIn, Some(Screen::Furnace(c))) => self.furnaces.get(&c).and_then(|f| f.input),
            (SlotRef::FurnaceFuel, Some(Screen::Furnace(c))) => self.furnaces.get(&c).and_then(|f| f.fuel),
            (SlotRef::FurnaceOut, Some(Screen::Furnace(c))) => self.furnaces.get(&c).and_then(|f| f.output),
            _ => None,
        }
    }

    /// A click on a slot: pick up, put down, merge or swap, with each slot's own rules.
    fn click_slot(&mut self, r: SlotRef, half: bool) {
        crate::sound::emit(Sfx::Click, None);
        let mut carried = self.carried.take();
        if let Some(slot) = self.slot_mut(r) {
            match r {
                SlotRef::Armor(i) => {
                    let fits = carried.map_or(true, |c| armor_piece(c.item) == Some(ArmorPiece::ALL[i]));
                    if fits {
                        std::mem::swap(slot, &mut carried);
                    }
                }
                SlotRef::FurnaceOut => match (&mut carried, slot.as_mut()) {
                    (None, _) => carried = slot.take(),
                    (Some(c), Some(s)) if c.item == s.item && c.count as u32 + s.count as u32 <= max_stack(c.item) as u32 => {
                        c.count += s.count;
                        *slot = None;
                    }
                    _ => {}
                },
                SlotRef::FurnaceFuel if carried.map_or(false, |c| fuel_time(c.item).is_none()) => {}
                _ => click(slot, &mut carried, half),
            }
        }
        self.carried = carried;
    }

    /// Shift-click: sends a stack across, between the inventory and the open container,
    /// or between the hotbar and the rest of the inventory.
    fn quick_move(&mut self, r: SlotRef) {
        let Some(stack) = self.slot(r) else { return };
        crate::sound::emit(Sfx::Click, None);
        let left = match (r, self.screen) {
            (SlotRef::Inv(_), Some(Screen::Chest(c))) => self.chests.get_mut(&c).and_then(|v| add_to(v, stack)),
            (SlotRef::Inv(_), Some(Screen::Furnace(c))) => {
                let f = self.furnaces.get_mut(&c).unwrap();
                let target = if smelt(stack.item).is_some() { &mut f.input } else if fuel_time(stack.item).is_some() { &mut f.fuel } else { return };
                add_to(std::slice::from_mut(target), stack)
            }
            (SlotRef::Inv(i), _) => {
                if let Some(p) = armor_piece(stack.item) {
                    let at = ArmorPiece::ALL.iter().position(|x| *x == p).unwrap();
                    if self.inv.armor[at].is_none() {
                        self.inv.armor[at] = Some(stack);
                        self.inv.slots[i] = None;
                        return;
                    }
                }
                let range = if i < HOTBAR { HOTBAR..SLOTS } else { 0..HOTBAR };
                add_to(&mut self.inv.slots[range], stack)
            }
            _ => self.inv.add(stack),
        };
        if let Some(s) = self.slot_mut(r) {
            *s = left;
        }
    }

    /// A tap or click in an item screen at `p`. Returns true when the screen was closed.
    pub fn ui_tap(&mut self, p: Vec2, half: bool, shift: bool, close: Rect, player: [f32; 3], look: Vec3) -> bool {
        self.cursor = p;
        if close.contains(p) {
            self.close_screen(player);
            return true;
        }
        let l = layout(self.screen.unwrap_or(Screen::Inventory));
        if let Some((r, _)) = l.slots.iter().find(|(_, rect)| rect.contains(p)) {
            if shift && self.carried.is_none() {
                self.quick_move(*r);
            } else {
                self.click_slot(*r, half);
            }
            return false;
        }
        let list = self.recipe_list();
        let pages = list.len().div_ceil(l.recipes.len().max(1)).max(1);
        self.page = self.page.min(pages - 1);
        if let Some(at) = l.recipes.iter().position(|r| r.contains(p)) {
            if let Some(&i) = list.get(self.page * l.recipes.len() + at) {
                self.shown = Some(i);
                let n = if shift { 64 } else { 1 };
                let mut made = false;
                for _ in 0..n {
                    if !self.inv.craft(&recipes()[i]) {
                        break;
                    }
                    made = true;
                }
                crate::sound::emit(if made { Sfx::Craft } else { Sfx::Click }, None);
            }
            return false;
        }
        if l.has_recipes && l.prev.contains(p) {
            self.page = (self.page + pages - 1) % pages;
            return false;
        }
        if l.has_recipes && l.next.contains(p) {
            self.page = (self.page + 1) % pages;
            return false;
        }
        // Outside the panel: throw what is carried.
        if !l.panel.contains(p) {
            if let Some(c) = self.carried.take() {
                let eye = Vec3::from(player) + vec3(0.0, 1.5, 0.0);
                self.mobs.drop_item(c, eye, look * 6.0 + vec3(0.0, 2.0, 0.0), 1.5);
            }
        }
        false
    }

    pub fn draw_screen(&self, icons: &Texture2D, mouse: Option<Vec2>) {
        let Some(screen) = self.screen else { return };
        let (sw, sh) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.62));
        let l = layout(screen);
        let p = l.panel;
        draw_rectangle(p.x, p.y, p.w, p.h, Color::new(0.16, 0.05, 0.14, 0.92));
        draw_rectangle_lines(p.x, p.y, p.w, p.h, 3.0, Color::new(1.0, 0.45, 0.8, 0.9));
        let title = match screen {
            Screen::Inventory => "INVENTORY",
            Screen::Table => "CRAFTING TABLE",
            Screen::Furnace(_) => "FURNACE",
            Screen::Chest(_) => "CHEST",
        };
        crate::label(title, l.left.x + l.left.w / 2.0, l.left.y - l.s * 0.25, l.s * 0.45, l.left.w);
        let mut hover: Option<String> = None;
        for (r, rect) in &l.slots {
            let stack = self.slot(*r);
            slot_back(*rect);
            if stack.is_none() {
                let hint = match r {
                    SlotRef::Armor(i) => ["HEAD", "BODY", "LEGS", "FEET"][*i],
                    SlotRef::FurnaceFuel => "FUEL",
                    SlotRef::FurnaceIn => "IN",
                    SlotRef::FurnaceOut => "OUT",
                    _ => "",
                };
                if !hint.is_empty() {
                    crate::label(hint, rect.x + rect.w / 2.0, rect.y + rect.h * 0.6, rect.h * 0.24, rect.w * 0.9);
                }
            }
            draw_stack(icons, stack, *rect);
            if let (Some(m), Some(s)) = (mouse, stack) {
                if rect.contains(m) {
                    hover = Some(s.item.name().to_string());
                }
            }
        }
        if let (Screen::Furnace(c), Some((flame, arrow))) = (screen, l.fire) {
            let f = self.furnaces.get(&c).copied().unwrap_or_default();
            draw_rectangle(flame.x, flame.y, flame.w, flame.h, Color::new(0.0, 0.0, 0.0, 0.4));
            if f.burn_max > 0.0 && f.burning() {
                let t = (f.burn / f.burn_max).clamp(0.0, 1.0);
                draw_rectangle(flame.x, flame.y + flame.h * (1.0 - t), flame.w, flame.h * t, Color::new(1.0, 0.55, 0.1, 1.0));
            }
            draw_rectangle(arrow.x, arrow.y, arrow.w, arrow.h, Color::new(0.0, 0.0, 0.0, 0.4));
            let t = (f.cook / SMELT_TIME).clamp(0.0, 1.0);
            draw_rectangle(arrow.x, arrow.y, arrow.w * t, arrow.h, WHITE);
        }
        if l.has_recipes {
            let list = self.recipe_list();
            let per = l.recipes.len().max(1);
            let pages = list.len().div_ceil(per).max(1);
            let page = self.page.min(pages - 1);
            let area = l.recipes[0];
            crate::label("CRAFTING", l.right.x + l.right.w / 2.0, area.y - l.s * 0.25, l.s * 0.45, l.right.w);
            for (rect, &i) in l.recipes.iter().zip(list.iter().skip(page * per)) {
                let r = &recipes()[i];
                let ok = self.inv.can_craft(r);
                slot_back(*rect);
                draw_stack(icons, Some(Stack::new(r.out, r.count)), *rect);
                if !ok {
                    draw_rectangle(rect.x, rect.y, rect.w, rect.h, Color::new(0.0, 0.0, 0.0, 0.6));
                }
                if self.shown == Some(i) {
                    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 3.0, WHITE);
                }
                if mouse.map_or(false, |m| rect.contains(m)) {
                    hover = Some(recipe_text(r, &self.inv));
                }
            }
            crate::velvet_button(l.prev, "<");
            crate::velvet_button(l.next, ">");
            crate::label(&format!("{}/{}", page + 1, pages), l.right.x + l.right.w / 2.0, l.prev.y + l.prev.h * 0.66, l.s * 0.4, l.s * 2.0);
        }
        let info = hover.or_else(|| self.shown.map(|i| recipe_text(&recipes()[i], &self.inv)));
        if let Some(text) = info {
            crate::label(&text, sw / 2.0, (p.y + p.h + sh * 0.05).min(sh * 0.985), sh * 0.035, sw * 0.95);
        }
        if let Some(c) = self.carried {
            let at = mouse.unwrap_or(self.cursor);
            draw_stack(icons, Some(c), Rect::new(at.x - l.s * 0.45, at.y - l.s * 0.45, l.s * 0.9, l.s * 0.9));
        }
    }

    // HUD --------------------------------------------------------------------------------

    /// Hearts and armour above the hotbar, the red flash when hurt and how far mining got.
    pub fn draw_hud(&self, slots: &[Rect; 6]) {
        let (sw, sh) = (screen_width(), screen_height());
        if self.hurt > 0.0 {
            draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.8, 0.0, 0.0, self.hurt * 0.5));
        }
        let size = (slots[0].w * 6.0 / 10.0 * 0.9).min(sh * 0.04);
        let y = slots[0].y - size * 1.25;
        for i in 0..10 {
            let x = slots[0].x + i as f32 * size * 1.0;
            let fill = (self.health - i as f32 * 2.0).clamp(0.0, 2.0);
            heart(x, y, size * 0.9, fill / 2.0);
        }
        let points = self.inv.armor_points();
        if points > 0.0 {
            let y = y - size * 1.05;
            for i in 0..10 {
                let x = slots[0].x + i as f32 * size;
                let fill = (points - i as f32 * 2.0).clamp(0.0, 2.0) / 2.0;
                shield(x, y, size * 0.9, fill);
            }
        }
        if self.air < MAX_AIR && self.survival() {
            let rows = if points > 0.0 { 2.1 } else { 1.05 };
            let y = y - size * rows;
            let left = (self.air / MAX_AIR * 10.0).ceil() as i32;
            for i in 0..left {
                let x = slots[0].x + i as f32 * size + size * 0.45;
                macroquad::prelude::draw_circle(x, y + size * 0.45, size * 0.36, Color::new(0.75, 0.9, 1.0, 0.95));
                macroquad::prelude::draw_circle_lines(x, y + size * 0.45, size * 0.36, 1.5, Color::new(0.1, 0.25, 0.5, 1.0));
            }
        }
        if self.fire > 0.0 && self.survival() {
            draw_rectangle(0.0, sh * 0.75, sw, sh * 0.25, Color::new(1.0, 0.45, 0.0, 0.18 + 0.08 * (self.fire * 9.0).sin()));
        }
        if let Some((_, spent, total)) = self.mining {
            let (mx, my) = (sw / 2.0, sh / 2.0);
            let w = sh * 0.08;
            draw_rectangle(mx - w / 2.0, my + sh * 0.03, w, sh * 0.012, Color::new(0.0, 0.0, 0.0, 0.6));
            let t = (spent / total.max(1e-3)).clamp(0.0, 1.0);
            draw_rectangle(mx - w / 2.0, my + sh * 0.03, w * t, sh * 0.012, WHITE);
        }
    }
}

impl Game {
    /// The rows reserved under the hearts for the item name.
    pub fn hud_top(&self, slots: &[Rect; 6]) -> f32 {
        let size = (slots[0].w * 6.0 / 10.0 * 0.9).min(screen_height() * 0.04);
        let mut rows = if self.inv.armor_points() > 0.0 { 2.4 } else { 1.35 };
        if self.air < MAX_AIR && self.survival() {
            rows += 1.05;
        }
        slots[0].y - size * rows
    }
}

fn recipe_text(r: &Recipe, inv: &Inventory) -> String {
    let needs: Vec<String> = r.needs.iter().map(|(item, n)| format!("{} {}/{}", item.name(), inv.count(*item).min(*n as u32), n)).collect();
    let table = if r.table { " (TABLE)" } else { "" };
    format!("{}{}: {}", r.out.name(), table, needs.join(" + ")).to_uppercase()
}

fn slot_back(r: Rect) {
    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.45));
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, Color::new(1.0, 1.0, 1.0, 0.25));
}

/// An item stack in a slot: picture, count at the lower right, and a wear bar for tools.
pub fn draw_stack(icons: &Texture2D, stack: Slot, r: Rect) {
    let Some(s) = stack else { return };
    let pad = r.w * 0.12;
    crate::draw_item(icons, s.item, Rect::new(r.x + pad, r.y + pad, r.w - pad * 2.0, r.h - pad * 2.0));
    if s.count > 1 {
        let text = s.count.to_string();
        let size = r.h * 0.38;
        let m = measure_text(&text, None, size as u16, 1.0);
        let (x, y) = (r.x + r.w - m.width - r.w * 0.06, r.y + r.h - r.h * 0.07);
        draw_text(&text, x + 1.5, y + 1.5, size, BLACK);
        draw_text(&text, x, y, size, WHITE);
    }
    if let Some(max) = survival::durability(s.item) {
        if s.wear > 0 {
            let left = 1.0 - s.wear as f32 / max as f32;
            let (x, y, w, h) = (r.x + r.w * 0.12, r.y + r.h * 0.84, r.w * 0.76, r.h * 0.07);
            draw_rectangle(x, y, w, h, BLACK);
            draw_rectangle(x, y, w * left, h, Color::new(1.0 - left, left, 0.1, 1.0));
        }
    }
}

fn heart(x: f32, y: f32, s: f32, fill: f32) {
    use macroquad::prelude::{draw_circle, draw_triangle};
    let shape = |grow: f32, c: Color, half: bool| {
        let r = s * 0.27 + grow;
        draw_circle(x + s * 0.28, y + s * 0.32, r, c);
        if !half {
            draw_circle(x + s * 0.72, y + s * 0.32, r, c);
        }
        let right = if half { x + s * 0.5 } else { x + s + grow };
        draw_triangle(vec2(x - grow, y + s * 0.42), vec2(right, y + s * 0.42), vec2(x + s * 0.5, y + s + grow), c);
        if half {
            draw_triangle(vec2(x - grow, y + s * 0.42), vec2(x + s * 0.5, y + s * 0.2), vec2(x + s * 0.5, y + s + grow), c);
        }
    };
    shape(s * 0.08, Color::new(0.1, 0.0, 0.0, 0.9), false);
    shape(0.0, Color::new(0.3, 0.08, 0.1, 1.0), false);
    if fill >= 1.0 {
        shape(0.0, Color::new(0.9, 0.1, 0.15, 1.0), false);
    } else if fill > 0.0 {
        shape(0.0, Color::new(0.9, 0.1, 0.15, 1.0), true);
    }
}

fn shield(x: f32, y: f32, s: f32, fill: f32) {
    use macroquad::prelude::draw_rectangle as rect;
    rect(x, y, s, s * 0.8, Color::new(0.1, 0.1, 0.12, 0.9));
    rect(x + s * 0.1, y + s * 0.1, s * 0.8, s * 0.6, Color::new(0.3, 0.3, 0.34, 1.0));
    if fill > 0.0 {
        rect(x + s * 0.1, y + s * 0.1, s * 0.8 * fill, s * 0.6, Color::new(0.82, 0.84, 0.88, 1.0));
    }
}

/// Where everything in an item screen goes.
pub struct Layout {
    pub s: f32,
    pub panel: Rect,
    pub left: Rect,
    pub right: Rect,
    pub slots: Vec<(SlotRef, Rect)>,
    pub recipes: Vec<Rect>,
    pub has_recipes: bool,
    pub prev: Rect,
    pub next: Rect,
    /// Furnace: the flame and the progress bar.
    pub fire: Option<(Rect, Rect)>,
}

pub fn layout(screen: Screen) -> Layout {
    layout_sized(screen, screen_width(), screen_height())
}

fn layout_sized(screen: Screen, sw: f32, sh: f32) -> Layout {
    let has_recipes = matches!(screen, Screen::Inventory | Screen::Table);
    let top_rows = match screen {
        Screen::Chest(_) => 4.0,
        Screen::Furnace(_) => 3.0,
        _ => 1.0,
    };
    // Rows: the top part, a gap, four inventory rows, a gap, the hotbar.
    let rows = top_rows + 0.4 + 4.0 + 0.3 + 1.0;
    let width_units = if has_recipes { 12.6 } else { 6.0 };
    // The panel (with its titles) starts under the CLOSE button at the top right.
    let s = (sh * 0.8 / (rows + 1.0)).min(sw * 0.94 / width_units).min(sh * 0.1).max(4.0);
    let total = width_units * s;
    let x0 = (sw - total) / 2.0;
    let y0 = sh * 0.14 + 0.7 * s;
    let mut slots = vec![];
    let cell = |col: f32, row: f32| {
        let g = s * 0.05;
        Rect::new(x0 + col * s + g, y0 + row * s + g, s - 2.0 * g, s - 2.0 * g)
    };
    let mut fire = None;
    match screen {
        Screen::Chest(_) => {
            for i in 0..CHEST_SLOTS {
                slots.push((SlotRef::Chest(i), cell((i % 6) as f32, (i / 6) as f32)));
            }
        }
        Screen::Furnace(_) => {
            slots.push((SlotRef::FurnaceIn, cell(1.0, 0.0)));
            slots.push((SlotRef::FurnaceFuel, cell(1.0, 2.0)));
            slots.push((SlotRef::FurnaceOut, cell(4.0, 1.0)));
            let flame = cell(1.0, 1.0);
            let flame = Rect::new(flame.x + flame.w * 0.3, flame.y + flame.h * 0.1, flame.w * 0.4, flame.h * 0.8);
            let arrow = Rect::new(x0 + 2.2 * s, y0 + 1.4 * s, 1.6 * s, 0.2 * s);
            fire = Some((flame, arrow));
        }
        _ => {
            for i in 0..4 {
                slots.push((SlotRef::Armor(i), cell(i as f32, 0.0)));
            }
        }
    }
    let inv_top = top_rows + 0.4;
    for i in HOTBAR..SLOTS {
        let k = i - HOTBAR;
        slots.push((SlotRef::Inv(i), cell((k % 6) as f32, inv_top + (k / 6) as f32)));
    }
    for i in 0..HOTBAR {
        slots.push((SlotRef::Inv(i), cell(i as f32, inv_top + 4.3)));
    }
    let left = Rect::new(x0, y0, 6.0 * s, rows * s);
    let right = Rect::new(x0 + 6.6 * s, y0, 6.0 * s, rows * s);
    let mut recipes = vec![];
    let (mut prev, mut next) = (Rect::default(), Rect::default());
    if has_recipes {
        let recipe_rows = ((rows - 1.2).floor() as usize).max(1);
        for r in 0..recipe_rows {
            for c in 0..6 {
                let g = s * 0.05;
                recipes.push(Rect::new(right.x + c as f32 * s + g, y0 + r as f32 * s + g, s - 2.0 * g, s - 2.0 * g));
            }
        }
        let by = y0 + (rows - 1.0) * s;
        prev = Rect::new(right.x, by, s * 1.4, s * 0.9);
        next = Rect::new(right.x + right.w - s * 1.4, by, s * 1.4, s * 0.9);
    }
    let pad = s * 0.3;
    let panel = Rect::new(x0 - pad, y0 - s * 0.7, total + pad * 2.0, rows * s + s * 0.7 + pad);
    Layout { s, panel, left, right, slots, recipes, has_recipes, prev, next, fire }
}

/// Death screen buttons: respawn and quit.
pub fn death_buttons() -> [Rect; 2] {
    let rows = crate::menu_rows(6, 0.2);
    [rows[2], rows[3]]
}

pub fn draw_death(kept: bool) {
    let (sw, sh) = (screen_width(), screen_height());
    draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.45, 0.0, 0.0, 0.55));
    crate::label("YOU DIED", sw / 2.0, sh * 0.24, sh * 0.11, sw * 0.8);
    crate::label(if kept { "YOU KEPT YOUR ITEMS" } else { "YOUR ITEMS WERE DROPPED WHERE YOU FELL" }, sw / 2.0, sh * 0.32, sh * 0.04, sw * 0.9);
    let [a, b] = death_buttons();
    crate::velvet_button(a, "RESPAWN");
    crate::velvet_button(b, "SAVE AND QUIT TO MENU");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(mode: GameMode) -> Game {
        Game::from_save(&SurvivalSave::new(mode, [8.5, 3.0, 8.5]), 5)
    }

    fn flat() -> World {
        let mut w = World::empty(32, 32);
        for x in 0..32 {
            for z in 0..32 {
                w.set(x, 0, z, Block::Stone);
                w.set(x, 1, z, Block::Grass);
            }
        }
        w
    }

    #[test]
    fn damage_armour_death_and_respawn() {
        let mut g = game(GameMode::Survival);
        assert!(g.damage(4.0, None, [0.0; 3]));
        assert_eq!(g.health, 16.0);
        assert!(!g.damage(4.0, None, [0.0; 3]), "a moment of safety after a hit");
        g.immune = 0.0;
        g.inv.armor[1] = Some(Stack::one(Item::Thing(Thing::Armor(ArmorPiece::Chestplate, crate::items::ArmorMaterial::Diamond))));
        g.damage(10.0, None, [0.0; 3]);
        assert!((g.health - (16.0 - 10.0 * (1.0 - 0.32))).abs() < 1e-4);
        assert_eq!(g.inv.armor[1].unwrap().wear, 1);
        g.inv.add(Stack::new(Item::Block(Block::Dirt), 5));
        g.immune = 0.0;
        g.damage(100.0, None, [3.0, 4.0, 5.0]);
        assert!(g.dead);
        assert_eq!(g.inv.count(Item::Block(Block::Dirt)), 0);
        assert!(g.mobs.drops.len() >= 2, "items fall where you died");
        assert_eq!(g.respawn(), [8.5, 3.0, 8.5]);
        assert_eq!(g.health, MAX_HEALTH);
        // Creative players take no damage at all.
        let mut c = game(GameMode::Creative);
        assert!(!c.damage(100.0, None, [0.0; 3]));
    }

    #[test]
    fn keeping_the_inventory_and_peaceful_mending() {
        let mut g = game(GameMode::Survival);
        g.keep_inventory = true;
        g.inv.add(Stack::new(Item::Block(Block::Dirt), 5));
        g.damage(100.0, None, [3.0, 4.0, 5.0]);
        assert!(g.dead && g.mobs.drops.is_empty());
        g.respawn();
        assert_eq!(g.inv.count(Item::Block(Block::Dirt)), 5);
        g.set_difficulty(Difficulty::Peaceful);
        g.mobs.list.push(mobs::Mob::new(mobs::Kind::Zombie, vec3(9.5, 2.0, 8.5), 0.0));
        g.health = 10.0;
        let world = flat();
        for _ in 0..100 {
            g.update(&world, [8.5, 2.0, 8.5], 0.05, 0.05, true, false, &|_| (0, 0));
        }
        assert!(g.health >= 12.0, "health comes back");
        assert!(g.mobs.list.iter().all(|m| !m.kind.hostile()), "no monsters");
        // Kept only when changed, and read back.
        let save = g.to_save();
        assert_eq!(SurvivalSave::decode(&save.encode()).unwrap(), save);
        let plain = game(GameMode::Survival).to_save();
        assert_eq!(SurvivalSave::decode(&plain.encode()).unwrap(), plain);
        assert_eq!(save.encode().len() - plain.encode().len() > 0, true);
    }

    #[test]
    fn harder_monsters_hit_harder() {
        let world = flat();
        let hit = |difficulty| {
            let mut g = game(GameMode::Survival);
            g.set_difficulty(difficulty);
            g.mobs.list.push(mobs::Mob::new(mobs::Kind::Zombie, vec3(9.0, 2.0, 8.5), 0.0));
            for _ in 0..40 {
                g.update(&world, [8.5, 2.0, 8.5], 0.05, 0.05, false, false, &|_| (15, 15));
                if g.health < MAX_HEALTH {
                    break;
                }
            }
            MAX_HEALTH - g.health
        };
        assert_eq!((hit(Difficulty::Easy), hit(Difficulty::Normal), hit(Difficulty::Hard)), (1.5, 3.0, 4.5));
    }

    #[test]
    fn falls_hurt_only_when_high_enough() {
        let mut g = game(GameMode::Survival);
        g.track_fall(10.0, false, false);
        g.track_fall(8.0, false, false);
        g.track_fall(7.5, true, false);
        assert_eq!(g.health, MAX_HEALTH);
        g.track_fall(20.0, false, false);
        g.track_fall(10.0, true, false);
        assert_eq!(g.health, MAX_HEALTH - 7.0);
    }

    #[test]
    fn a_night_of_fighting_ends() {
        let mut w = World::generate(9, crate::world::WorldType::Flat, 128, 128);
        let ground = w.height(4, 4);
        for x in 40..88 {
            for z in 40..88 {
                for y in ground + 1..H {
                    w.set(x, y, z, Block::Air);
                }
            }
        }
        let pos = [50.5, ground as f32 + 1.0, 52.5];
        let mut g = game(GameMode::Survival);
        g.demo("fight", &w, pos, 0.6);
        let start = std::time::Instant::now();
        for i in 0..3000 {
            g.update(&w, pos, 1.0 / 60.0, 1.0 / 60.0, true, false, &|_| (0, 0));
            if g.dead {
                g.respawn();
            }
            assert!(start.elapsed().as_secs() < 20, "stuck after {i} steps");
        }
    }

    #[test]
    fn boats_float_and_sail_faster_on_water() {
        let mut w = flat();
        for x in 4..28 {
            for z in 4..12 {
                w.set(x, 1, z, Block::Water);
            }
        }
        let mut g = game(GameMode::Survival);
        g.boats.push(Boat::new(vec3(6.5, 1.75, 8.5), 0.0));
        g.boats.push(Boat::new(vec3(6.5, 2.0, 20.5), 0.0));
        g.riding = Some(0);
        for _ in 0..120 {
            g.move_boats(&w, 1.0 / 60.0, vec2(1.0, 0.0));
        }
        let (on_water, on_land) = (g.boats[0].pos, g.boats[1].pos);
        assert!(on_water.y > 1.75 && on_water.y < 1.95, "floats at {on_water}");
        assert!(on_water.x > 10.0, "sailed to {on_water}");
        assert!((on_land.y - 2.0).abs() < 0.01, "rests on the grass at {on_land}");
        g.riding = Some(1);
        for _ in 0..120 {
            g.move_boats(&w, 1.0 / 60.0, vec2(0.0, 1.0));
        }
        assert!(g.boats[1].pos.z - 20.5 < 3.0, "slow on land");
        let off = g.dismount(&w).unwrap();
        assert!(!w.collides(off) && g.riding.is_none());
        g.hit_boat(1);
        g.hit_boat(1);
        assert_eq!(g.boats.len(), 2);
        g.hit_boat(1);
        assert_eq!(g.boats.len(), 1);
        assert_eq!(g.mobs.drops.len(), 1, "the boat drops itself");
    }

    #[test]
    fn doors_torches_ladders_and_buckets() {
        let mut w = flat();
        // A wall to hang things on.
        for y in 2..6 {
            w.set(10, y, 10, Block::Stone);
        }
        let look = vec3(1.0, 0.0, 0.0);
        assert_eq!(orient(&w, Block::Torch, [9, 3, 10], Some([10, 3, 10]), look), Some(Block::TorchXp));
        assert_eq!(orient(&w, Block::Torch, [5, 2, 5], Some([5, 1, 5]), look), Some(Block::Torch));
        assert_eq!(orient(&w, Block::Torch, [5, 4, 5], None, look), None, "nothing to hold on to");
        assert_eq!(orient(&w, Block::Ladder, [9, 3, 10], Some([10, 3, 10]), look), Some(Block::LadderXp));
        // A torch on the wall falls when the wall goes.
        w.set(9, 3, 10, Block::TorchXp);
        assert!(held_up(&w, [9, 3, 10]));
        w.set(10, 3, 10, Block::Air);
        assert!(!held_up(&w, [9, 3, 10]));
        // Door halves hold each other up.
        w.set(5, 2, 5, Door { top: false, facing: 1, open: false }.block());
        w.set(5, 3, 5, Door { top: true, facing: 1, open: false }.block());
        assert!(held_up(&w, [5, 2, 5]) && held_up(&w, [5, 3, 5]));
        // A closed door blocks the way through its panel, an open one lets you pass there.
        assert!(w.collides([5.9, 2.0, 5.5]));
        assert!(!w.collides([5.3, 2.0, 5.5]) || Door { top: false, facing: 1, open: false }.side() == 0);
        w.set(5, 2, 5, Door { top: false, facing: 1, open: true }.block());
        w.set(5, 3, 5, Door { top: true, facing: 1, open: true }.block());
        assert!(!w.collides([5.5, 2.0, 5.3]) || !w.collides([5.5, 2.0, 5.7]));
        w.set(5, 1, 5, Block::Air);
        assert!(!held_up(&w, [5, 2, 5]), "no floor under the door");
        // Liquids are not in the way, and not solid.
        w.set(20, 2, 20, Block::Water);
        assert!(!w.collides([20.5, 2.0, 20.5]));
    }

    #[test]
    fn plants_need_the_right_ground() {
        assert!(supports(Block::Sapling, Block::Grass));
        assert!(!supports(Block::Sapling, Block::Stone));
        assert!(supports(Block::WheatYoung, Block::Farmland));
        assert!(!supports(Block::Wheat, Block::Dirt));
        assert!(supports(Block::Mushroom, Block::Stone));
        assert!(!supports(Block::Mushroom, Block::Glass));
        let w = flat();
        assert_eq!(w.get(3, 1, 3), Block::Grass);
    }

    #[test]
    fn screens_move_items_and_craft() {
        let mut g = game(GameMode::Survival);
        g.inv.slots[0] = Some(Stack::new(Item::Block(Block::Wood), 2));
        g.open(Screen::Inventory);
        // Pick the logs up and put them in a storage slot.
        g.click_slot(SlotRef::Inv(0), false);
        assert!(g.carried.is_some() && g.inv.slots[0].is_none());
        g.click_slot(SlotRef::Inv(10), false);
        assert_eq!(g.inv.slots[10].unwrap().count, 2);
        // Armour slots only take the right piece.
        g.carried = Some(Stack::one(Item::Thing(Thing::Armor(ArmorPiece::Boots, crate::items::ArmorMaterial::Iron))));
        g.click_slot(SlotRef::Armor(0), false);
        assert!(g.inv.armor[0].is_none() && g.carried.is_some());
        g.click_slot(SlotRef::Armor(3), false);
        assert!(g.inv.armor[3].is_some() && g.carried.is_none());
        // Shift-click moves storage to the hotbar.
        g.quick_move(SlotRef::Inv(10));
        assert!(g.inv.slots[10].is_none());
        assert_eq!(g.inv.count(Item::Block(Block::Wood)), 2);
        // Closing with something held puts it back.
        g.click_slot(SlotRef::Inv(0), false);
        g.close_screen([0.0; 3]);
        assert_eq!(g.inv.count(Item::Block(Block::Wood)), 2);
        // A chest keeps what is put in it, and the inventory list only has small recipes.
        g.chests.insert([1, 2, 3], vec![None; CHEST_SLOTS]);
        g.open(Screen::Chest([1, 2, 3]));
        g.quick_move(SlotRef::Inv(0));
        assert_eq!(g.chests[&[1, 2, 3]][0].unwrap().count, 2);
        g.open(Screen::Inventory);
        assert!(g.recipe_list().iter().all(|i| !recipes()[*i].table));
        g.open(Screen::Table);
        assert_eq!(g.recipe_list().len(), recipes().len());
    }

    #[test]
    fn layouts_fit_on_screen_and_do_not_overlap() {
        for screen in [Screen::Inventory, Screen::Table, Screen::Furnace([0; 3]), Screen::Chest([0; 3])] {
            let l = layout_for(screen, 1280.0, 720.0);
            for (w, h) in [(800.0, 600.0), (2400.0, 1080.0), (600.0, 900.0)] {
                let o = layout_for(screen, w, h);
                assert!(o.panel.x >= 0.0 && o.panel.right() <= w && o.panel.bottom() <= h && o.panel.y >= h * 0.14 - 0.01, "{screen:?} at {w}x{h}");
            }
            let rects: Vec<Rect> = l.slots.iter().map(|s| s.1).chain(l.recipes.iter().copied()).collect();
            assert!(l.panel.y >= 720.0 * 0.14 - 0.01, "{screen:?} runs under the close button");
            assert!(l.panel.bottom() <= 720.0, "{screen:?} runs off the bottom");
            for (i, a) in rects.iter().enumerate() {
                assert!(a.x >= 0.0 && a.y >= 0.0 && a.right() <= 1280.0 && a.bottom() <= 720.0, "{screen:?} {a:?}");
                for b in &rects[i + 1..] {
                    assert!(a.intersect(*b).is_none(), "{screen:?}: {a:?} overlaps {b:?}");
                }
            }
            assert_eq!(l.slots.iter().filter(|s| matches!(s.0, SlotRef::Inv(_))).count(), SLOTS);
        }
    }

    fn layout_for(screen: Screen, w: f32, h: f32) -> Layout {
        layout_sized(screen, w, h)
    }
}
