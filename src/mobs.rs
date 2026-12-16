//! Everything that moves besides the player: animals, monsters, items lying on the ground
//! and arrows. Their thinking, moving, spawning and the box models they are drawn with.
//!
//! Animals wander, and run when hit; killed, they drop food and materials. Monsters come
//! out at night and in deep caves: zombies walk at you, spiders leap and climb, skeletons
//! keep their distance and shoot. Zombies and skeletons burn in daylight.

use crate::render::{MeshData, Vert, LIT};
use crate::survival::{Inventory, Stack};
use crate::skin::Skin;
use crate::textures::WHITE_UV;
use std::sync::Arc;
use crate::items::{Item, Thing};
use crate::sound::{emit, Sfx, Voice};
use crate::world::{Block, World, H};
use macroquad::prelude::{vec2, vec3, Mat4, Quat, Vec3};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind { Pig, Cow, Chicken, Sheep, Zombie, Skeleton, Spider }

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::Pig, Kind::Cow, Kind::Chicken, Kind::Sheep, Kind::Zombie, Kind::Skeleton, Kind::Spider];
    pub const ANIMALS: [Kind; 4] = [Kind::Pig, Kind::Cow, Kind::Chicken, Kind::Sheep];
    pub const MONSTERS: [Kind; 3] = [Kind::Zombie, Kind::Skeleton, Kind::Spider];

    pub fn hostile(self) -> bool {
        Kind::MONSTERS.contains(&self)
    }
    pub fn id(self) -> u8 {
        Kind::ALL.iter().position(|k| *k == self).unwrap() as u8
    }
    pub fn from_id(id: u8) -> Option<Kind> {
        Kind::ALL.get(id as usize).copied()
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Pig => "Pig",
            Kind::Cow => "Cow",
            Kind::Chicken => "Chicken",
            Kind::Sheep => "Sheep",
            Kind::Zombie => "Zombie",
            Kind::Skeleton => "Skeleton",
            Kind::Spider => "Spider",
        }
    }
    pub fn max_health(self) -> f32 {
        match self {
            Kind::Chicken => 4.0,
            Kind::Sheep => 8.0,
            Kind::Pig | Kind::Cow => 10.0,
            Kind::Spider => 16.0,
            Kind::Zombie | Kind::Skeleton => 20.0,
        }
    }
    /// Half width and height of the hit box.
    pub fn size(self) -> (f32, f32) {
        match self {
            Kind::Pig => (0.45, 0.9),
            Kind::Cow | Kind::Sheep => (0.45, 1.3),
            Kind::Chicken => (0.2, 0.7),
            Kind::Zombie | Kind::Skeleton => (0.3, 1.8),
            Kind::Spider => (0.65, 0.9),
        }
    }
    fn speed(self) -> f32 {
        match self {
            Kind::Chicken => 1.6,
            Kind::Pig | Kind::Cow | Kind::Sheep => 1.4,
            Kind::Zombie => 2.4,
            Kind::Skeleton => 2.6,
            Kind::Spider => 3.6,
        }
    }
    /// Burns in sunlight.
    fn undead(self) -> bool {
        matches!(self, Kind::Zombie | Kind::Skeleton)
    }
}

/// A new id for a creature, item or boat, unique in this run of the program. A server
/// sends them, so the players can say which one they hit or picked up.
pub fn next_id() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

pub struct Mob {
    pub id: u32,
    pub kind: Kind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub health: f32,
    /// Seconds of red flash (and immunity) left after a hit.
    pub hurt: f32,
    /// Seconds of running away left (animals).
    panic: f32,
    /// Seconds until the next attack or shot.
    cooldown: f32,
    /// Wandering: seconds until a new decision, and whether it walks.
    think: f32,
    walking: bool,
    on_ground: bool,
    /// Leg swing, advanced as it walks.
    pub stride: f32,
    pub burning: bool,
    burn_tick: f32,
    /// Seconds until it next makes a noise.
    call: f32,
}

impl Mob {
    pub fn new(kind: Kind, pos: Vec3, yaw: f32) -> Mob {
        Mob {
            id: next_id(),
            kind,
            pos,
            vel: Vec3::ZERO,
            yaw,
            health: kind.max_health(),
            hurt: 0.0,
            panic: 0.0,
            cooldown: 1.0,
            think: 0.0,
            walking: false,
            on_ground: false,
            stride: 0.0,
            burning: false,
            burn_tick: 0.0,
            // Spread out, so a group spawned together does not call in chorus.
            call: 3.0 + (pos.x * 12.9898 + pos.z * 78.233).sin().abs() * 12.0,
        }
    }
}

/// An item lying on the ground.
pub struct Drop {
    pub id: u32,
    pub stack: Stack,
    pub pos: Vec3,
    pub vel: Vec3,
    pub age: f32,
    /// Seconds before the player can pick it up (so dropped items are not taken right back).
    pub delay: f32,
}

pub struct Arrow {
    pub pos: Vec3,
    pub vel: Vec3,
    /// Shot by the player (hurts monsters and animals) or by a skeleton (hurts the player).
    pub by_player: bool,
    pub age: f32,
}

/// What happened to the player during an update.
#[derive(Default)]
pub struct Report {
    /// Which player (index into the list given to `update`) took damage, how much, and
    /// where it came from (for knockback).
    pub hits: Vec<(usize, f32, Vec3)>,
    /// Things picked up, for a message.
    pub picked: Vec<Stack>,
}

/// What a player did to the creatures and items of an online game. The server's copies are
/// the real ones, so these are sent there instead of happening here.
pub enum MobNote {
    Hit { id: u32, damage: f32, from: Vec3 },
    Drop { stack: Stack, pos: Vec3, vel: Vec3, delay: f32 },
    Shoot { from: Vec3, vel: Vec3 },
}

#[derive(Default)]
pub struct Mobs {
    pub list: Vec<Mob>,
    pub drops: Vec<Drop>,
    pub arrows: Vec<Arrow>,
    spawn_wait: f32,
    seed: u64,
    /// Everything holds still (for the developer screenshots).
    pub still: bool,
    /// Whose turn it is for creatures to spawn around, with several players.
    turn: usize,
    /// A copy of what a server runs: hits, drops and shots become `notes`.
    pub online: bool,
    pub notes: Vec<MobNote>,
}

const GRAVITY: f32 = 25.0;

/// A simple random number generator, so spawning does not depend on the frame rate.
fn rand(seed: &mut u64) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    ((*seed >> 40) & 0xffff) as f32 / 65536.0
}

/// Whether a box (feet centre `p`, half width `hw`, height `h`) overlaps solid blocks.
pub fn box_hits(world: &World, p: Vec3, hw: f32, h: f32) -> bool {
    world.box_blocked([p.x - hw, p.y, p.z - hw], [p.x + hw, p.y + h, p.z + hw])
}

/// Moves a box along one axis in small steps. True if something blocked it.
pub fn slide(world: &World, p: &mut Vec3, axis: usize, delta: f32, hw: f32, h: f32) -> bool {
    let steps = (delta.abs() / 0.1).ceil().max(1.0) as i32;
    for _ in 0..steps {
        let mut next = *p;
        next[axis] += delta / steps as f32;
        if box_hits(world, next, hw, h) {
            return true;
        }
        *p = next;
    }
    false
}

/// Moves a body by its velocity with gravity. Returns (blocked sideways, landed).
fn physics(world: &World, pos: &mut Vec3, vel: &mut Vec3, hw: f32, h: f32, dt: f32) -> (bool, bool) {
    vel.y = (vel.y - GRAVITY * dt).max(-40.0);
    let bx = slide(world, pos, 0, vel.x * dt, hw, h);
    let bz = slide(world, pos, 2, vel.z * dt, hw, h);
    let by = slide(world, pos, 1, vel.y * dt, hw, h);
    let landed = by && vel.y < 0.0;
    if by {
        vel.y = 0.0;
    }
    if bx {
        vel.x = 0.0;
    }
    if bz {
        vel.z = 0.0;
    }
    (bx || bz, landed)
}

/// Where a ray first enters a box, if within `reach`.
pub fn ray_box(origin: Vec3, dir: Vec3, lo: Vec3, hi: Vec3, reach: f32) -> Option<f32> {
    let (mut t0, mut t1) = (0.0f32, reach);
    for i in 0..3 {
        if dir[i].abs() < 1e-6 {
            if origin[i] < lo[i] || origin[i] > hi[i] {
                return None;
            }
        } else {
            let (a, b) = ((lo[i] - origin[i]) / dir[i], (hi[i] - origin[i]) / dir[i]);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
            if t0 > t1 {
                return None;
            }
        }
    }
    Some(t0)
}

/// Clear line between two points (no solid block in between).
fn sees(world: &World, from: Vec3, to: Vec3) -> bool {
    let d = to - from;
    let len = d.length();
    match world.raycast(from.to_array(), (d / len.max(1e-4)).to_array(), len) {
        None => true,
        Some(h) => !world.solid(h.block[0], h.block[1], h.block[2]),
    }
}

/// What an animal or monster leaves behind.
fn loot(kind: Kind, r: &mut dyn FnMut() -> f32) -> Vec<Stack> {
    let t = |t: Thing, n: u8| Stack::new(Item::Thing(t), n);
    let n = |lo: u8, extra: f32, r: &mut dyn FnMut() -> f32| lo + (r() * (extra + 1.0)) as u8;
    let mut v = match kind {
        Kind::Pig => vec![t(Thing::RawPork, n(1, 2.0, r))],
        Kind::Cow => vec![t(Thing::RawBeef, n(1, 2.0, r)), t(Thing::Leather, n(0, 2.0, r))],
        Kind::Chicken => vec![t(Thing::RawChicken, 1), t(Thing::Feather, n(0, 2.0, r))],
        Kind::Sheep => vec![Stack::new(Item::Block(Block::WhiteWool), n(1, 1.0, r))],
        Kind::Zombie => vec![t(Thing::Feather, n(0, 2.0, r))],
        Kind::Skeleton => vec![t(Thing::Arrow, n(0, 2.0, r))],
        Kind::Spider => vec![t(Thing::String, n(0, 2.0, r))],
    };
    v.retain(|s| s.count > 0);
    v
}

impl Mobs {
    pub fn new(seed: u64) -> Mobs {
        Mobs { seed: seed | 1, ..Default::default() }
    }

    fn roll(&mut self) -> f32 {
        rand(&mut self.seed)
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.drops.clear();
        self.arrows.clear();
    }

    /// Drops an item into the world, tossed a little in `toss`.
    pub fn drop_item(&mut self, stack: Stack, pos: Vec3, toss: Vec3, delay: f32) {
        if self.online {
            self.notes.push(MobNote::Drop { stack, pos, vel: toss, delay });
            return;
        }
        self.drops.push(Drop { id: next_id(), stack, pos, vel: toss, age: 0.0, delay });
    }

    /// Scatters items where a block broke or something died.
    pub fn scatter(&mut self, stacks: Vec<Stack>, at: Vec3) {
        for s in stacks {
            let toss = vec3(self.roll() - 0.5, 3.0, self.roll() - 0.5) * vec3(3.0, 1.0, 3.0);
            self.drop_item(s, at, toss, 0.3);
        }
    }

    pub fn shoot(&mut self, from: Vec3, vel: Vec3, by_player: bool) {
        if self.online && by_player {
            self.notes.push(MobNote::Shoot { from, vel });
            return;
        }
        self.arrows.push(Arrow { pos: from, vel, by_player, age: 0.0 });
    }

    /// The mob a ray hits first within `reach`, and how far along.
    pub fn ray(&self, origin: Vec3, dir: Vec3, reach: f32) -> Option<(usize, f32)> {
        self.list
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let (hw, h) = m.kind.size();
                ray_box(origin, dir, m.pos - vec3(hw, 0.0, hw), m.pos + vec3(hw, h, hw), reach).map(|t| (i, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Hurts mob `i`, pushing it away from `from`. Dead mobs drop their loot. Returns true
    /// if the hit landed (not while it is still flashing from the last one).
    pub fn hurt(&mut self, i: usize, damage: f32, from: Vec3) -> bool {
        let m = &mut self.list[i];
        if m.hurt > 0.0 {
            return false;
        }
        if self.online {
            // It flashes now; the server works out the rest and sends the cry.
            m.hurt = 0.45;
            self.notes.push(MobNote::Hit { id: m.id, damage, from });
            return true;
        }
        m.health -= damage;
        m.hurt = 0.45;
        m.panic = 5.0;
        let away = (m.pos - from) * vec3(1.0, 0.0, 1.0);
        let away = away.normalize_or_zero();
        m.vel += away * 6.0 + vec3(0.0, 4.5, 0.0);
        let mid = m.pos + vec3(0.0, m.kind.size().1 * 0.6, 0.0);
        emit(Sfx::Mob(m.kind, if m.health <= 0.0 { Voice::Death } else { Voice::Hurt }), Some(mid));
        if m.health <= 0.0 {
            let m = self.list.swap_remove(i);
            let mut seed = self.seed;
            let stacks = loot(m.kind, &mut || rand(&mut seed));
            self.seed = seed;
            self.scatter(stacks, m.pos + vec3(0.0, 0.5, 0.0));
        }
        true
    }

    /// Moves everything on by `dt`. `players` are where the players stand, and whether
    /// monsters go for them (survival players who are alive). `night` lets monsters spawn
    /// on the surface, `monsters` at all, and `day` sets undead on fire. With `inv`, the
    /// first player picks up the items near them.
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, world: &World, players: &[(Vec3, bool)], dt: f32, night: bool, day: bool, monsters: bool, inv: Option<&mut Inventory>, light: &dyn Fn([i32; 3]) -> (u8, u8)) -> Report {
        let mut report = Report::default();
        if dt <= 0.0 || self.still || players.is_empty() {
            return report;
        }
        self.turn = (self.turn + 1) % players.len();
        let around = players[self.turn].0;
        self.spawn(world, around, players, dt, night, monsters, light);
        let mut shots = vec![];
        for i in 0..self.list.len() {
            let r1 = self.roll();
            let r2 = self.roll();
            let m = &mut self.list[i];
            let (hw, h) = m.kind.size();
            m.hurt = (m.hurt - dt).max(0.0);
            m.panic = (m.panic - dt).max(0.0);
            m.cooldown = (m.cooldown - dt).max(0.0);
            m.think -= dt;
            m.call -= dt;
            if m.call <= 0.0 {
                m.call = 6.0 + r2 * 14.0;
                emit(Sfx::Mob(m.kind, Voice::Idle), Some(m.pos + vec3(0.0, h * 0.7, 0.0)));
            }
            // Monsters go for the nearest player they can hurt; animals run from the
            // nearest of all.
            let pos = m.pos;
            let nearest = |prey_only: bool| {
                players.iter().enumerate().filter(|(_, p)| p.1 || !prey_only).min_by(|a, b| (a.1 .0 - pos).length_squared().total_cmp(&(b.1 .0 - pos).length_squared()))
            };
            let target = nearest(m.kind.hostile());
            let (who, player) = target.map_or((0, pos + vec3(1000.0, 0.0, 0.0)), |(i, p)| (i, p.0));
            let player_mid = player + vec3(0.0, 0.9, 0.0);
            let to_player = player - m.pos;
            let flat = vec2(to_player.x, to_player.z);
            let dist = flat.length();
            let mut want = None;
            let mut speed = m.kind.speed();
            if m.kind.hostile() && target.is_some() && dist < 20.0 && (to_player.y).abs() < 8.0 {
                let yaw = flat.y.atan2(flat.x);
                match m.kind {
                    Kind::Skeleton => {
                        m.yaw = yaw;
                        let eye = m.pos + vec3(0.0, 1.5, 0.0);
                        let clear = sees(world, eye, player_mid);
                        if dist > 11.0 || !clear {
                            want = Some(yaw);
                        } else if dist < 6.0 {
                            want = Some(yaw + std::f32::consts::PI);
                        }
                        if clear && dist < 16.0 && m.cooldown <= 0.0 {
                            m.cooldown = 2.2;
                            emit(Sfx::BowShoot, Some(m.pos));
                            // Aim a little above, to make up for the drop.
                            let d = player_mid - eye;
                            let v = d.normalize() * 18.0 + vec3(0.0, d.length() * 0.7, 0.0);
                            shots.push((eye + d.normalize() * 0.6, v));
                        }
                    }
                    _ => {
                        want = Some(yaw);
                        let reach = hw + 0.75;
                        if dist < reach && to_player.y > -h && to_player.y < 1.8 && m.cooldown <= 0.0 {
                            m.cooldown = 1.0;
                            report.hits.push((who, if m.kind == Kind::Spider { 2.0 } else { 3.0 }, m.pos));
                        }
                        // Spiders pounce from a few blocks away.
                        if m.kind == Kind::Spider && m.on_ground && dist < 4.0 && dist > 1.5 && r1 < dt * 2.0 {
                            m.vel += vec3(flat.x / dist * 5.0, 5.5, flat.y / dist * 5.0);
                        }
                    }
                }
            } else if m.panic > 0.0 {
                // Running from whatever hit it, zig-zagging a little.
                want = Some((-flat.y).atan2(-flat.x) + (r1 - 0.5) * 0.8);
                speed *= 2.0;
            } else {
                if m.think <= 0.0 {
                    m.think = 1.5 + r1 * 4.0;
                    m.walking = r2 < 0.5;
                    m.yaw += (r1 - 0.5) * 3.0;
                }
                if m.walking {
                    want = Some(m.yaw);
                }
            }
            let mut moving = vec3(0.0, 0.0, 0.0);
            if let Some(y) = want {
                m.yaw = y;
                moving = vec3(y.cos(), 0.0, y.sin()) * speed;
            }
            // Ease towards the wanted speed; knockback fades the same way.
            let k = (dt * if m.on_ground { 10.0 } else { 2.0 }).min(1.0);
            m.vel.x += (moving.x - m.vel.x) * k;
            m.vel.z += (moving.z - m.vel.z) * k;
            // In water they float up and paddle; lava burns.
            let middle = m.pos + vec3(0.0, h * 0.4, 0.0);
            let wet = world.get(middle.x.floor() as i32, middle.y.floor() as i32, middle.z.floor() as i32).liquid();
            if wet.is_some() {
                m.vel.y = (m.vel.y + (GRAVITY + 8.0) * dt).min(2.0);
            }
            let (blocked, landed) = physics(world, &mut m.pos, &mut m.vel, hw, h, dt);
            m.on_ground = landed || (wet.is_some() && blocked);
            if blocked && moving.length() > 0.1 {
                if m.kind == Kind::Spider {
                    // Spiders climb walls.
                    m.vel.y = 4.0;
                } else if m.on_ground {
                    m.vel.y = 7.5;
                }
            }
            m.stride += moving.length() * dt * 3.0;
            // Undead under the open sky catch fire in daylight.
            let top = world.height(m.pos.x.floor() as i32, m.pos.z.floor() as i32);
            let head = [m.pos.x.floor() as i32, (m.pos.y + h - 0.1).floor() as i32, m.pos.z.floor() as i32];
            let sunny = (top as f32) < m.pos.y + 0.1 && light(head).0 >= 14;
            let in_lava = matches!(wet, Some((crate::world::Liquid::Lava, _)));
            m.burning = (m.kind.undead() && day && sunny && wet.is_none()) || in_lava;
            if in_lava {
                m.burn_tick = m.burn_tick.min(0.25);
            }
            if m.burning {
                m.burn_tick -= dt;
                if m.burn_tick <= 0.0 {
                    m.burn_tick = 1.0;
                    m.health -= 1.0;
                    m.hurt = 0.2;
                    emit(Sfx::Burn, Some(m.pos));
                    emit(Sfx::Mob(m.kind, if m.health <= 0.0 { Voice::Death } else { Voice::Hurt }), Some(m.pos));
                }
            }
            if m.pos.y < -20.0 {
                m.health = 0.0;
            }
        }
        // The sun and the void take their toll without dropping loot.
        self.list.retain(|m| m.health > 0.0);
        let near = |m: &Mob, r: f32| players.iter().any(|p| vec2(m.pos.x - p.0.x, m.pos.z - p.0.z).length() < r);
        // With many animals about, the ones far away wander off for good.
        if self.list.iter().filter(|m| !m.kind.hostile()).count() > 48 * players.len() {
            self.list.retain(|m| m.kind.hostile() || near(m, 128.0));
        }
        // Monsters far away are forgotten.
        self.list.retain(|m| !m.kind.hostile() || near(m, 96.0));
        for (from, v) in shots {
            self.shoot(from, v, false);
        }
        self.update_arrows(world, players, dt, &mut report);
        self.update_drops(world, players[0].0, dt, inv, &mut report);
        report
    }

    fn update_arrows(&mut self, world: &World, players: &[(Vec3, bool)], dt: f32, report: &mut Report) {
        let mut i = 0;
        while i < self.arrows.len() {
            let a = &mut self.arrows[i];
            a.age += dt;
            let mut gone = a.age > 8.0;
            let stuck = a.vel == Vec3::ZERO;
            if !stuck && !gone {
                a.vel.y -= GRAVITY * 0.6 * dt;
                let step = a.vel * dt;
                let n = (step.length() / 0.2).ceil().max(1.0) as i32;
                for _ in 0..n {
                    a.pos += step / n as f32;
                    let c = a.pos.floor();
                    if world.solid(c.x as i32, c.y as i32, c.z as i32) {
                        a.vel = Vec3::ZERO;
                        emit(Sfx::ArrowHit, Some(a.pos));
                        break;
                    }
                    if !a.by_player {
                        let hit = players.iter().position(|(p, prey)| {
                            let d = a.pos - *p;
                            *prey && d.x.abs() < 0.4 && d.z.abs() < 0.4 && d.y > 0.0 && d.y < 1.8
                        });
                        if let Some(who) = hit {
                            report.hits.push((who, 3.0, a.pos - a.vel.normalize_or_zero()));
                            gone = true;
                            break;
                        }
                    }
                }
            }
            let a = &self.arrows[i];
            if a.by_player && !gone && a.vel != Vec3::ZERO {
                let (pos, speed, dir) = (a.pos, a.vel.length(), a.vel.normalize_or_zero());
                let hit = self.list.iter().position(|m| {
                    let (hw, h) = m.kind.size();
                    let d = pos - m.pos;
                    d.x.abs() < hw + 0.1 && d.z.abs() < hw + 0.1 && d.y > -0.1 && d.y < h + 0.1
                });
                if let Some(m) = hit {
                    emit(Sfx::ArrowHit, Some(pos));
                    self.hurt(m, (speed * 0.3).clamp(2.0, 9.0), pos - dir);
                    gone = true;
                }
            }
            let a = &self.arrows[i];
            if a.vel == Vec3::ZERO && a.by_player && !gone {
                // A player's arrow that landed can be picked up again.
                let pos = a.pos;
                self.drops.push(Drop { id: next_id(), stack: Stack::one(Item::Thing(Thing::Arrow)), pos, vel: Vec3::ZERO, age: 0.0, delay: 0.5 });
                gone = true;
            }
            if gone {
                self.arrows.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn update_drops(&mut self, world: &World, player: Vec3, dt: f32, mut inv: Option<&mut Inventory>, report: &mut Report) {
        let mut i = 0;
        while i < self.drops.len() {
            let d = &mut self.drops[i];
            d.age += dt;
            d.delay = (d.delay - dt).max(0.0);
            let (_, landed) = physics(world, &mut d.pos, &mut d.vel, 0.12, 0.25, dt);
            if landed {
                d.vel.x *= 0.5;
                d.vel.z *= 0.5;
            }
            let close = (d.pos - (player + vec3(0.0, 0.6, 0.0))).length() < 1.6;
            let mut gone = d.age > 300.0 || d.pos.y < -20.0;
            if close && d.delay <= 0.0 {
                if let Some(inv) = inv.as_deref_mut() {
                    let stack = d.stack;
                    match inv.add(stack) {
                        None => {
                            report.picked.push(stack);
                            emit(Sfx::Pickup, None);
                            gone = true;
                        }
                        Some(left) => {
                            if left.count < stack.count {
                                emit(Sfx::Pickup, None);
                                report.picked.push(Stack { count: stack.count - left.count, ..stack });
                            }
                            d.stack = left;
                        }
                    }
                }
            }
            if gone {
                self.drops.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Brings animals and (in survival, at night or deep underground) monsters to life
    /// around the player, out of sight distance.
    #[allow(clippy::too_many_arguments)]
    fn spawn(&mut self, world: &World, player: Vec3, players: &[(Vec3, bool)], dt: f32, night: bool, monsters: bool, light: &dyn Fn([i32; 3]) -> (u8, u8)) {
        self.spawn_wait -= dt;
        if self.spawn_wait > 0.0 {
            return;
        }
        // Each player gets a turn, so the wait is shared out between them.
        self.spawn_wait = 1.0 / players.len() as f32;
        let near = |m: &&Mob| vec2(m.pos.x - player.x, m.pos.z - player.z).length() < 80.0;
        let animals = self.list.iter().filter(|m| !m.kind.hostile()).filter(near).count();
        let hostile = self.list.iter().filter(|m| m.kind.hostile()).filter(near).count();
        // Nothing appears right next to anyone else either.
        let clear = |at: &Vec3| players.iter().all(|p| (p.0 - *at).length() > 16.0);
        if animals < 12 {
            let kind = Kind::ANIMALS[(self.roll() * 4.0) as usize % 4];
            if let Some(at) = self.find_spot(world, player, 24.0, 64.0, false).filter(clear) {
                let group = 2 + (self.roll() * 3.0) as usize;
                for _ in 0..group {
                    let off = vec3(self.roll() * 3.0 - 1.5, 0.0, self.roll() * 3.0 - 1.5);
                    let p = at + off;
                    let (hw, h) = kind.size();
                    if !box_hits(world, p, hw, h) && world.get(p.x.floor() as i32, p.y as i32 - 1, p.z.floor() as i32) == Block::Grass {
                        let yaw = self.roll() * 6.28;
                        self.list.push(Mob::new(kind, p, yaw));
                    }
                }
            }
        }
        if monsters && hostile < 10 {
            let cave = !night || self.roll() < 0.3;
            if let Some(at) = self.find_spot(world, player, 18.0, 44.0, cave).filter(clear) {
                let kind = Kind::MONSTERS[(self.roll() * 3.0) as usize % 3];
                let (hw, h) = kind.size();
                // Only in the dark: torches keep them away, and the sky does by day.
                let (sky, lamp) = light([at.x.floor() as i32, at.y.floor() as i32, at.z.floor() as i32]);
                let dark = lamp <= 7 && (sky <= 7 || night);
                if dark && !box_hits(world, at, hw, h) {
                    let yaw = self.roll() * 6.28;
                    self.list.push(Mob::new(kind, at, yaw));
                }
            }
        }
    }

    /// A random place to stand between `min` and `max` blocks from the player: on grass on
    /// the surface, or in a cave well below it.
    fn find_spot(&mut self, world: &World, player: Vec3, min: f32, max: f32, cave: bool) -> Option<Vec3> {
        for _ in 0..6 {
            let a = self.roll() * std::f32::consts::TAU;
            let r = min + self.roll() * (max - min);
            let (x, z) = ((player.x + a.cos() * r).floor() as i32, (player.z + a.sin() * r).floor() as i32);
            if x < 1 || z < 1 || x >= world.width() - 1 || z >= world.depth() - 1 {
                continue;
            }
            let top = world.height(x, z);
            if top < 1 {
                continue;
            }
            if cave {
                // A cave floor at least eight blocks under the surface.
                let y0 = (self.roll() * (top - 8).max(1) as f32) as i32 + 1;
                for y in y0..(top - 8).max(y0) {
                    if world.solid(x, y - 1, z) && !world.solid(x, y, z) && !world.solid(x, y + 1, z) {
                        return Some(vec3(x as f32 + 0.5, y as f32, z as f32 + 0.5));
                    }
                }
            } else {
                let ground = world.get(x, top, z);
                let spot = if ground.plant() { top } else { top + 1 };
                if top + 3 < H && (ground == Block::Grass || ground.plant() && world.get(x, top - 1, z) == Block::Grass) {
                    return Some(vec3(x as f32 + 0.5, spot as f32, z as f32 + 0.5));
                }
            }
        }
        None
    }

    /// Wild animals for a fresh world, so it does not start empty.
    pub fn populate(&mut self, world: &World, around: Vec3) {
        for _ in 0..40 {
            self.spawn_wait = 0.0;
            self.spawn(world, around, &[(around, false)], 1.0, false, false, &|_| (15, 0));
        }
    }
}

// Models -------------------------------------------------------------------------------

/// Which part of a body moves how.
#[derive(Clone, Copy, PartialEq)]
enum Swing {
    Still,
    /// Swings back and forth with the stride; `true` swings the other way.
    Leg(bool),
    /// Spider legs: a small sideways wiggle.
    Wiggle(bool),
}

/// One box of a model: mesh index into `part_meshes`, pivot (in model space, facing +x,
/// feet at the origin) and how it moves.
struct Part {
    mesh: usize,
    pivot: Vec3,
    swing: Swing,
}

/// Boxes making up each model, and the meshes they use.
struct Models {
    meshes: Vec<MeshData>,
    parts: Vec<Vec<Part>>,
    arrow: usize,
    boat: usize,
    /// Other players: the shirt (drawn tinted with their colour) comes first.
    person: Vec<Part>,
    /// The same parts in the same order, textured by a skin: [wide arms, slim arms].
    skinned: [Vec<Part>; 2],
}

/// One pixel of a skin in blocks: a player is 32 of them tall.
const PIXEL: f32 = 1.8 / 32.0;

/// A box of a skinned model: `lo` to `hi` in pixels from the part's pivot (the model faces
/// +x, its right side is +z), showing the box of `size` (w, h, d) unfolded at `uv`. An
/// `outer` layer is drawn from both sides, as it has holes.
fn skin_box(m: &mut MeshData, lo: [f32; 3], hi: [f32; 3], uv: (usize, usize), size: (usize, usize, usize), outer: bool) {
    let start = m.vertices.len();
    let first = m.indices.len();
    shade_box(m, lo.map(|v| v * PIXEL), hi.map(|v| v * PIXEL), [1.0; 3]);
    let rects = crate::skin::faces(uv.0, uv.1, size.0, size.1, size.2);
    let grow = |i: usize, v: &Vert| if v.pos[i] > (lo[i] + hi[i]) * PIXEL / 2.0 { 1.0f32 } else { 0.0 };
    for (n, v) in m.vertices[start..].iter_mut().enumerate() {
        let face = n / 4;
        let (cx, cy, cz) = (grow(0, v), grow(1, v), grow(2, v));
        // Where the corner is on its face's picture, seen from outside: (right, down).
        let (s, t) = match face {
            0 => (cz, 1.0 - cy),
            1 => (1.0 - cz, 1.0 - cy),
            2 | 3 => (1.0 - cz, cx),
            4 => (1.0 - cx, 1.0 - cy),
            _ => (cx, 1.0 - cy),
        };
        let (x, y, w, h) = rects[face];
        // Kept a hair inside, so an edge never picks up the neighbouring picture.
        let at = |from: usize, len: usize, k: f32| (from as f32 + 0.01 + k * (len as f32 - 0.02)) / crate::skin::SIZE as f32;
        v.uv = [at(x, w, s), at(y, h, t)];
    }
    if outer {
        let back: Vec<u16> = m.indices[first..].chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect();
        m.indices.extend(back);
    }
}

/// The parts of a skinned player, adding their meshes: body, head, right and left legs and
/// arms in the order of the plain model's.
fn skinned_parts(meshes: &mut Vec<MeshData>, slim: bool) -> Vec<Part> {
    // A layer of the body and the outer layer just over it.
    let mut part = |lo: [f32; 3], hi: [f32; 3], size: (usize, usize, usize), uv: (usize, usize), over: (usize, usize), out: f32, pivot: [f32; 3], swing: Swing| {
        let mut m = MeshData::default();
        skin_box(&mut m, lo, hi, uv, size, false);
        skin_box(&mut m, lo.map(|v| v - out), hi.map(|v| v + out), over, size, true);
        meshes.push(m);
        Part { mesh: meshes.len() - 1, pivot: Vec3::from(pivot) * PIXEL, swing }
    };
    let arm = if slim { 3 } else { 4 };
    let a = arm as f32 / 2.0;
    let shoulder = 4.0 + a;
    let leg = |z: f32| ([-2.0, -12.0, -2.0], [2.0, 0.0, 2.0], [0.0, 12.0, z]);
    let (l, r) = (leg(-2.0), leg(2.0));
    vec![
        part([-2.0, 0.0, -4.0], [2.0, 12.0, 4.0], (8, 12, 4), (16, 16), (16, 32), 0.25, [0.0, 12.0, 0.0], Swing::Still),
        part([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], (8, 8, 8), (0, 0), (32, 0), 0.5, [0.0, 24.0, 0.0], Swing::Still),
        part(l.0, l.1, (4, 12, 4), (16, 48), (0, 48), 0.25, l.2, Swing::Leg(false)),
        part(r.0, r.1, (4, 12, 4), (0, 16), (0, 32), 0.25, r.2, Swing::Leg(true)),
        part([-2.0, -10.0, -a], [2.0, 2.0, a], (arm, 12, 4), (32, 48), (48, 48), 0.25, [0.0, 22.0, -shoulder], Swing::Leg(true)),
        part([-2.0, -10.0, -a], [2.0, 2.0, a], (arm, 12, 4), (40, 16), (40, 32), 0.25, [0.0, 22.0, shoulder], Swing::Leg(false)),
    ]
}

/// The mesh of a skin's right arm, for the view from the player's own eyes.
pub fn arm_mesh(slim: bool) -> usize {
    models().skinned[slim as usize][5].mesh
}

/// The mesh of a boat, centred on the origin with its bottom at y = 0, pointing along +x.
pub fn boat_mesh() -> usize {
    models().boat
}

fn shade_box(m: &mut MeshData, lo: [f32; 3], hi: [f32; 3], rgb: [f32; 3]) {
    const LIGHT: [f32; 6] = [0.7, 0.7, 1.0, 0.5, 0.85, 0.85];
    const CORNERS: [[[f32; 3]; 4]; 6] = [
        [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]],
        [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
        [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
        [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
        [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
        [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
    ];
    const NORMALS: [[u8; 3]; 6] = [[0, 1, 1], [2, 1, 1], [1, 2, 1], [1, 0, 1], [1, 1, 0], [1, 1, 2]];
    for (face, corners) in CORNERS.iter().enumerate() {
        let start = m.vertices.len() as u16;
        let k = LIGHT[face];
        for c in corners {
            m.vertices.push(Vert {
                pos: [0, 1, 2].map(|i| lo[i] + (hi[i] - lo[i]) * c[i]),
                colour: [(rgb[0] * k * 255.0) as u8, (rgb[1] * k * 255.0) as u8, (rgb[2] * k * 255.0) as u8, LIT],
                uv: WHITE_UV,
                info: [NORMALS[face][0], NORMALS[face][1], NORMALS[face][2], 0],
                light: crate::render::BRIGHT,
            });
        }
        m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
    }
}

fn models() -> &'static Models {
    static M: std::sync::OnceLock<Models> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let mut meshes: Vec<MeshData> = vec![];
        // A part: boxes given relative to its pivot.
        let mut add = |boxes: &[([f32; 3], [f32; 3], [f32; 3])]| {
            let mut m = MeshData::default();
            for (lo, hi, c) in boxes {
                shade_box(&mut m, *lo, *hi, *c);
            }
            meshes.push(m);
            meshes.len() - 1
        };
        let p = |mesh: usize, pivot: [f32; 3], swing: Swing| Part { mesh, pivot: Vec3::from(pivot), swing };
        let mut parts = vec![];
        for kind in Kind::ALL {
            let v = match kind {
                Kind::Pig | Kind::Cow | Kind::Sheep => {
                    let (skin, dark, leg_h, body, head_c) = match kind {
                        Kind::Pig => ([0.93, 0.62, 0.62], [0.8, 0.45, 0.48], 0.35, ([0.9, 0.5, 0.6]), [0.93, 0.62, 0.62]),
                        Kind::Cow => ([0.42, 0.28, 0.18], [0.92, 0.9, 0.86], 0.5, ([1.1, 0.65, 0.7]), [0.42, 0.28, 0.18]),
                        _ => ([0.92, 0.92, 0.9], [0.4, 0.38, 0.36], 0.5, ([1.0, 0.7, 0.75]), [0.4, 0.38, 0.36]),
                    };
                    let [bl, bh, bw] = body;
                    let torso = add(&[([-bl / 2.0, 0.0, -bw / 2.0], [bl / 2.0, bh, bw / 2.0], skin)]);
                    let hs = if kind == Kind::Pig { 0.45 } else { 0.42 };
                    let mut head_boxes = vec![([0.0, -hs / 2.0, -hs / 2.0], [hs, hs / 2.0, hs / 2.0], head_c)];
                    // Eyes, and a snout, muzzle or nose.
                    head_boxes.push(([hs, 0.02, -0.16], [hs + 0.01, 0.1, -0.08], [0.1, 0.1, 0.1]));
                    head_boxes.push(([hs, 0.02, 0.08], [hs + 0.01, 0.1, 0.16], [0.1, 0.1, 0.1]));
                    head_boxes.push(([hs, -0.18, -0.11], [hs + 0.08, -0.02, 0.11], dark));
                    if kind == Kind::Cow {
                        head_boxes.push(([0.15, 0.2, -0.3], [0.25, 0.32, -0.2], [0.85, 0.82, 0.75]));
                        head_boxes.push(([0.15, 0.2, 0.2], [0.25, 0.32, 0.3], [0.85, 0.82, 0.75]));
                    }
                    let head = add(&head_boxes);
                    let leg_c = if kind == Kind::Sheep { dark } else { skin };
                    let leg = add(&[([-0.1, -leg_h, -0.1], [0.1, 0.0, 0.1], leg_c)]);
                    let (lx, lz) = (bl / 2.0 - 0.14, bw / 2.0 - 0.12);
                    vec![
                        p(torso, [0.0, leg_h, 0.0], Swing::Still),
                        p(head, [bl / 2.0 - 0.05, leg_h + bh * 0.85, 0.0], Swing::Still),
                        p(leg, [lx, leg_h, -lz], Swing::Leg(false)),
                        p(leg, [lx, leg_h, lz], Swing::Leg(true)),
                        p(leg, [-lx, leg_h, -lz], Swing::Leg(true)),
                        p(leg, [-lx, leg_h, lz], Swing::Leg(false)),
                    ]
                }
                Kind::Chicken => {
                    let white = [0.96, 0.96, 0.94];
                    let body = add(&[([-0.2, 0.0, -0.16], [0.2, 0.3, 0.16], white), ([-0.12, 0.05, -0.19], [0.12, 0.25, 0.19], [0.9, 0.9, 0.88])]);
                    let head = add(&[
                        ([0.0, 0.0, -0.1], [0.18, 0.25, 0.1], white),
                        ([0.18, 0.08, -0.05], [0.28, 0.14, 0.05], [0.95, 0.6, 0.15]),
                        ([0.18, -0.02, -0.03], [0.22, 0.08, 0.03], [0.85, 0.15, 0.15]),
                        ([0.18, 0.16, -0.08], [0.19, 0.2, -0.04], [0.05, 0.05, 0.05]),
                        ([0.18, 0.16, 0.04], [0.19, 0.2, 0.08], [0.05, 0.05, 0.05]),
                    ]);
                    let leg = add(&[([-0.03, -0.25, -0.03], [0.03, 0.0, 0.03], [0.95, 0.7, 0.2])]);
                    vec![
                        p(body, [0.0, 0.25, 0.0], Swing::Still),
                        p(head, [0.12, 0.45, 0.0], Swing::Still),
                        p(leg, [0.0, 0.25, -0.08], Swing::Leg(false)),
                        p(leg, [0.0, 0.25, 0.08], Swing::Leg(true)),
                    ]
                }
                Kind::Zombie | Kind::Skeleton => {
                    let zombie = kind == Kind::Zombie;
                    let (skin, shirt, pants, limb) = if zombie {
                        ([0.38, 0.58, 0.36], [0.22, 0.5, 0.55], [0.3, 0.26, 0.5], 0.125)
                    } else {
                        ([0.84, 0.84, 0.8], [0.84, 0.84, 0.8], [0.78, 0.78, 0.74], 0.06)
                    };
                    let body = add(&[([-0.125, 0.0, -0.25], [0.125, 0.75, 0.25], shirt)]);
                    let eye = if zombie { [0.05, 0.05, 0.05] } else { [0.15, 0.15, 0.15] };
                    let head = add(&[
                        ([-0.25, 0.0, -0.25], [0.25, 0.5, 0.25], skin),
                        ([0.25, 0.22, -0.17], [0.26, 0.3, -0.06], eye),
                        ([0.25, 0.22, 0.06], [0.26, 0.3, 0.17], eye),
                    ]);
                    let leg = add(&[([-limb, -0.75, -limb], [limb, 0.0, limb], pants)]);
                    // Arms held out in front, the zombie way; skeletons hold theirs out to aim.
                    let arm = add(&[([0.0, -limb, -limb], [0.7, limb, limb], if zombie { skin } else { shirt })]);
                    vec![
                        p(body, [0.0, 0.75, 0.0], Swing::Still),
                        p(head, [0.0, 1.5, 0.0], Swing::Still),
                        p(leg, [0.0, 0.75, -0.125], Swing::Leg(false)),
                        p(leg, [0.0, 0.75, 0.125], Swing::Leg(true)),
                        p(arm, [0.0, 1.35, -0.375], Swing::Still),
                        p(arm, [0.0, 1.35, 0.375], Swing::Still),
                    ]
                }
                Kind::Spider => {
                    let dark = [0.2, 0.17, 0.16];
                    let body = add(&[([-0.7, -0.25, -0.4], [0.05, 0.3, 0.4], dark), ([0.05, -0.15, -0.2], [0.35, 0.15, 0.2], [0.25, 0.22, 0.2])]);
                    let head = add(&[
                        ([0.0, -0.22, -0.28], [0.45, 0.25, 0.28], dark),
                        ([0.45, 0.05, -0.2], [0.46, 0.13, -0.08], [0.85, 0.1, 0.1]),
                        ([0.45, 0.05, 0.08], [0.46, 0.13, 0.2], [0.85, 0.1, 0.1]),
                    ]);
                    let leg_l = add(&[([-0.04, -0.04, -0.85], [0.04, 0.04, 0.0], dark)]);
                    let leg_r = add(&[([-0.04, -0.04, 0.0], [0.04, 0.04, 0.85], dark)]);
                    let mut v = vec![p(body, [0.0, 0.5, 0.0], Swing::Still), p(head, [0.3, 0.5, 0.0], Swing::Still)];
                    for (i, x) in [-0.35f32, -0.1, 0.15, 0.4].iter().enumerate() {
                        v.push(p(leg_l, [*x * 0.6, 0.5, -0.25], Swing::Wiggle(i % 2 == 0)));
                        v.push(p(leg_r, [*x * 0.6, 0.5, 0.25], Swing::Wiggle(i % 2 == 1)));
                    }
                    v
                }
            };
            parts.push(v);
        }
        let arrow = add(&[
            ([-0.4, -0.02, -0.02], [0.4, 0.02, 0.02], [0.55, 0.38, 0.2]),
            ([0.4, -0.05, -0.05], [0.5, 0.05, 0.05], [0.6, 0.6, 0.62]),
            ([-0.45, -0.06, -0.01], [-0.3, 0.06, 0.01], [0.95, 0.95, 0.95]),
        ]);
        let wood = [0.66, 0.48, 0.27];
        let dark = [0.5, 0.35, 0.19];
        let boat = add(&[
            ([-0.75, 0.0, -0.5], [0.75, 0.08, 0.5], dark),
            ([-0.75, 0.08, -0.5], [0.75, 0.45, -0.42], wood),
            ([-0.75, 0.08, 0.42], [0.75, 0.45, 0.5], wood),
            ([-0.75, 0.08, -0.42], [-0.67, 0.45, 0.42], wood),
            ([0.67, 0.08, -0.42], [0.75, 0.45, 0.42], wood),
            ([-0.1, 0.08, -0.42], [0.1, 0.25, 0.42], dark),
        ]);
        let skin = [0.86, 0.66, 0.5];
        let hair = [0.24, 0.16, 0.1];
        let shirt = add(&[([-0.13, 0.0, -0.24], [0.13, 0.7, 0.24], [0.9, 0.9, 0.9]), ([-0.135, 0.0, -0.245], [0.135, 0.06, 0.245], [0.45, 0.45, 0.45])]);
        let head = add(&[
            ([-0.22, 0.0, -0.22], [0.22, 0.44, 0.22], skin),
            // Hair over the top and the back, and a fringe.
            ([-0.24, 0.36, -0.24], [0.2, 0.48, 0.24], hair),
            ([-0.24, 0.1, -0.24], [-0.16, 0.48, 0.24], hair),
            ([0.12, 0.36, -0.23], [0.23, 0.42, 0.05], hair),
            ([0.22, 0.2, -0.14], [0.23, 0.28, -0.06], [0.95, 0.95, 0.95]),
            ([0.22, 0.2, 0.06], [0.23, 0.28, 0.14], [0.95, 0.95, 0.95]),
            ([0.225, 0.2, -0.11], [0.235, 0.27, -0.07], [0.2, 0.3, 0.45]),
            ([0.225, 0.2, 0.07], [0.235, 0.27, 0.11], [0.2, 0.3, 0.45]),
        ]);
        let arm = add(&[([-0.09, -0.66, -0.09], [0.09, 0.0, 0.09], skin), ([-0.095, -0.2, -0.095], [0.095, 0.0, 0.095], [0.75, 0.75, 0.75])]);
        let leg = add(&[([-0.11, -0.75, -0.11], [0.11, 0.0, 0.11], [0.22, 0.24, 0.3]), ([-0.115, -0.75, -0.115], [0.16, -0.62, 0.115], [0.32, 0.2, 0.11])]);
        let person = vec![
            p(shirt, [0.0, 0.75, 0.0], Swing::Still),
            p(head, [0.0, 1.45, 0.0], Swing::Still),
            p(leg, [0.0, 0.75, -0.12], Swing::Leg(false)),
            p(leg, [0.0, 0.75, 0.12], Swing::Leg(true)),
            p(arm, [0.0, 1.42, -0.33], Swing::Leg(true)),
            p(arm, [0.0, 1.42, 0.33], Swing::Leg(false)),
        ];
        let skinned = [skinned_parts(&mut meshes, false), skinned_parts(&mut meshes, true)];
        Models { meshes, parts, arrow, boat, person, skinned }
    })
}

/// Meshes for every model part, uploaded once; `Prop::mesh` indexes into them.
pub fn part_meshes() -> &'static [MeshData] {
    &models().meshes
}

/// Something to draw: a part mesh or a held-item mesh, placed by `model`, tinted.
pub struct Prop {
    pub mesh: PropMesh,
    pub model: Mat4,
    pub tint: [f32; 3],
    /// Sky and block light (0 to 1) where it is; filled in by the game from the renderer.
    pub light: [f32; 2],
    /// The cell it is in, to look the light up.
    pub cell: [i32; 3],
    /// The skin whose picture the mesh shows, instead of the block textures.
    pub skin: Option<Arc<Skin>>,
}

/// The cell a point is in.
pub fn cell_of(p: Vec3) -> [i32; 3] {
    [p[0].floor() as i32, (p[1] + 0.3).floor() as i32, p[2].floor() as i32]
}

#[derive(Clone, Copy)]
pub enum PropMesh {
    Part(usize),
    Held(usize),
}

impl Mobs {
    /// Everything to draw within `radius` of `eye`.
    pub fn props(&self, eye: Vec3, radius: f32, time: f32) -> Vec<Prop> {
        let models = models();
        let mut out = vec![];
        let close = |p: Vec3| (p - eye).length() < radius;
        for m in self.list.iter().filter(|m| close(m.pos)) {
            let tint = if m.hurt > 0.0 {
                [1.6, 0.5, 0.45]
            } else if m.burning && (time * 8.0).sin() > 0.0 {
                [1.5, 0.9, 0.5]
            } else {
                [1.0, 1.0, 1.0]
            };
            let base = Mat4::from_translation(m.pos) * Mat4::from_rotation_y(-m.yaw);
            let swing = (m.stride * 2.0).sin();
            for part in &models.parts[m.kind.id() as usize] {
                let turn = match part.swing {
                    Swing::Still => Mat4::IDENTITY,
                    Swing::Leg(other) => Mat4::from_rotation_z(swing * 0.6 * if other { -1.0 } else { 1.0 }),
                    Swing::Wiggle(other) => Mat4::from_rotation_y(swing * 0.25 * if other { -1.0 } else { 1.0 }),
                };
                out.push(Prop { mesh: PropMesh::Part(part.mesh), model: base * Mat4::from_translation(part.pivot) * turn, tint, light: [1.0, 0.0], cell: cell_of(m.pos), skin: None });
            }
        }
        for d in self.drops.iter().filter(|d| close(d.pos)) {
            let bob = (time * 2.0 + d.age).sin() * 0.06 + 0.25;
            let size = if matches!(d.stack.item, Item::Block(b) if !b.plant()) { 0.25 } else { 0.22 };
            let model = Mat4::from_translation(d.pos + vec3(0.0, bob, 0.0))
                * Mat4::from_rotation_y(time * 1.5 + d.age)
                * Mat4::from_scale(Vec3::splat(size));
            out.push(Prop { mesh: PropMesh::Held(d.stack.item.mesh_index()), model, tint: [1.0, 1.0, 1.0], light: [1.0, 0.0], cell: cell_of(d.pos), skin: None });
        }
        for a in self.arrows.iter().filter(|a| close(a.pos)) {
            let dir = a.vel.normalize_or_zero();
            let turn = if dir == Vec3::ZERO { Quat::IDENTITY } else { Quat::from_rotation_arc(Vec3::X, dir) };
            out.push(Prop { mesh: PropMesh::Part(models.arrow), model: Mat4::from_rotation_translation(turn, a.pos), tint: [1.0, 1.0, 1.0], light: [1.0, 0.0], cell: cell_of(a.pos), skin: None });
        }
        out
    }
}

/// A player, seen from outside: where they stand, which way they face and look, how
/// far they have walked (for the stride), their shirt colour and what they hold. The head
/// turns up and down with the look; the right arm reaches forward with something in hand.
/// With a skin the model has a skin's proportions; without, the plain one in their colour.
#[allow(clippy::too_many_arguments)]
pub fn person_props(pos: Vec3, yaw: f32, pitch: f32, stride: f32, shirt: [f32; 3], held: Option<Item>, hurt: bool, sitting: bool, skin: Option<&Arc<Skin>>) -> Vec<Prop> {
    let models = models();
    let (parts, hip, fist) = match skin {
        Some(s) => (&models.skinned[s.slim as usize], 0.48, -9.0 * PIXEL),
        None => (&models.person, 0.55, -0.62),
    };
    let base = Mat4::from_translation(pos - vec3(0.0, if sitting { hip } else { 0.0 }, 0.0)) * Mat4::from_rotation_y(-yaw);
    let swing = (stride * 2.0).sin();
    let tint = |t: [f32; 3]| if hurt { [t[0] * 1.6, t[1] * 0.5, t[2] * 0.45] } else { t };
    let mut out = vec![];
    for (i, part) in parts.iter().enumerate() {
        let turn = match (i, part.swing) {
            (1, _) => Mat4::from_rotation_z(pitch.clamp(-1.2, 1.2)),
            // Sitting in a boat: legs forward.
            (2 | 3, _) if sitting => Mat4::from_rotation_z(1.4),
            (5, _) if held.is_some() => Mat4::from_rotation_z(0.6 + swing * 0.15),
            (_, Swing::Leg(other)) => Mat4::from_rotation_z(swing * 0.6 * if other { -1.0 } else { 1.0 }),
            _ => Mat4::IDENTITY,
        };
        let model = base * Mat4::from_translation(part.pivot) * turn;
        out.push(Prop { mesh: PropMesh::Part(part.mesh), model, tint: tint(if i == 0 && skin.is_none() { shirt } else { [1.0; 3] }), light: [1.0, 0.0], cell: cell_of(pos), skin: skin.cloned() });
        if i == 5 {
            if let Some(item) = held {
                let hand = model * Mat4::from_translation(vec3(0.0, fist, 0.0)) * Mat4::from_rotation_z(-0.6) * Mat4::from_scale(Vec3::splat(0.3));
                out.push(Prop { mesh: PropMesh::Held(item.mesh_index()), model: hand, tint: [1.0; 3], light: [1.0, 0.0], cell: cell_of(pos), skin: None });
            }
        }
    }
    out
}

/// Saved animals: kind, position, facing and health.
pub fn saved_animals(mobs: &Mobs) -> Vec<(Kind, [f32; 3], f32, f32)> {
    mobs.list.iter().filter(|m| !m.kind.hostile()).map(|m| (m.kind, m.pos.to_array(), m.yaw, m.health)).collect()
}

pub fn restore(mobs: &mut Mobs, animals: &[(Kind, [f32; 3], f32, f32)]) {
    mobs.clear();
    for (kind, pos, yaw, health) in animals {
        let mut m = Mob::new(*kind, Vec3::from(*pos), *yaw);
        m.health = health.clamp(1.0, kind.max_health());
        mobs.list.push(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldType;

    fn flat() -> World {
        let mut w = World::empty(64, 64);
        for x in 0..64 {
            for z in 0..64 {
                w.set(x, 0, z, Block::Dirt);
                w.set(x, 1, z, Block::Grass);
            }
        }
        w
    }

    #[test]
    fn animals_spawn_on_grass_and_stand_on_it() {
        let w = flat();
        let mut mobs = Mobs::new(42);
        mobs.populate(&w, vec3(32.0, 2.0, 32.0));
        assert!(!mobs.list.is_empty());
        assert!(mobs.list.iter().all(|m| !m.kind.hostile()));
        for _ in 0..200 {
            mobs.update(&w, &[(vec3(32.0, 2.0, 32.0), false)], 0.05, false, true, false, None, &|_| (15, 0));
        }
        for m in &mobs.list {
            assert!((m.pos.y - 2.0).abs() < 0.05, "{:?} at {}", m.kind, m.pos);
            assert!(!box_hits(&w, m.pos, m.kind.size().0, m.kind.size().1));
        }
    }

    #[test]
    fn killing_an_animal_drops_its_loot_and_the_player_picks_it_up() {
        let w = flat();
        let mut mobs = Mobs::new(7);
        mobs.list.push(Mob::new(Kind::Pig, vec3(10.5, 2.0, 10.5), 0.0));
        let from = vec3(9.0, 2.0, 10.5);
        assert!(mobs.hurt(0, 6.0, from));
        assert!(!mobs.hurt(0, 6.0, from), "no second hit while it flashes");
        mobs.list[0].hurt = 0.0;
        assert!(mobs.hurt(0, 6.0, from));
        assert!(mobs.list.is_empty());
        assert!(!mobs.drops.is_empty());
        let mut inv = Inventory::default();
        for _ in 0..100 {
            mobs.update(&w, &[(vec3(10.5, 2.0, 10.5), true)], 0.05, false, true, false, Some(&mut inv), &|_| (15, 0));
        }
        assert!(inv.count(Item::Thing(Thing::RawPork)) >= 1);
        assert!(mobs.drops.is_empty());
    }

    #[test]
    fn zombies_chase_and_hit_and_burn_in_the_sun() {
        let w = flat();
        let mut mobs = Mobs::new(3);
        mobs.list.push(Mob::new(Kind::Zombie, vec3(20.5, 2.0, 10.5), 0.0));
        let player = vec3(10.5, 2.0, 10.5);
        let mut hits = 0;
        for _ in 0..200 {
            hits += mobs.update(&w, &[(player, true)], 0.05, true, false, true, None, &|_| (15, 0)).hits.len();
            mobs.list.retain(|m| m.kind == Kind::Zombie);
        }
        assert!(hits > 0, "the zombie should reach the player");
        // By day, under the open sky, it burns away.
        for _ in 0..800 {
            mobs.update(&w, &[(player + vec3(0.0, 0.0, 30.0), true)], 0.05, false, true, true, None, &|_| (15, 0));
            mobs.list.retain(|m| m.kind == Kind::Zombie);
        }
        assert!(mobs.list.is_empty());
    }

    #[test]
    fn several_players_share_the_monsters() {
        let w = flat();
        let mut mobs = Mobs::new(9);
        mobs.list.push(Mob::new(Kind::Zombie, vec3(28.5, 2.0, 10.5), 0.0));
        // The nearer player is in creative, so the zombie goes for the other one.
        let players = [(vec3(10.5, 2.0, 10.5), true), (vec3(31.5, 2.0, 10.5), false)];
        let mut hits = vec![];
        for _ in 0..300 {
            hits.extend(mobs.update(&w, &players, 0.05, true, false, true, None, &|_| (15, 0)).hits);
            mobs.list.retain(|m| m.kind == Kind::Zombie);
        }
        assert!(!hits.is_empty(), "the zombie walks past the creative player to the other");
        assert!(hits.iter().all(|h| h.0 == 0));
        // Online copies report hits and drops instead of acting on them.
        let mut copy = Mobs { online: true, ..Mobs::new(1) };
        copy.list.push(Mob::new(Kind::Pig, vec3(5.0, 2.0, 5.0), 0.0));
        let id = copy.list[0].id;
        assert!(copy.hurt(0, 50.0, vec3(4.0, 2.0, 5.0)));
        assert_eq!(copy.list.len(), 1, "only the server kills it");
        copy.drop_item(Stack::one(Item::Thing(Thing::Apple)), Vec3::ZERO, Vec3::ZERO, 0.0);
        assert!(copy.drops.is_empty());
        assert!(matches!(copy.notes[..], [MobNote::Hit { id: i, .. }, MobNote::Drop { .. }] if i == id));
        assert!(person_props(Vec3::ZERO, 0.0, 0.0, 0.0, [1.0; 3], Some(Item::Thing(Thing::Apple)), false, false, None).len() == 7);
    }

    #[test]
    fn rays_find_the_nearest_mob() {
        let mut mobs = Mobs::new(1);
        mobs.list.push(Mob::new(Kind::Cow, vec3(5.0, 0.0, 0.0), 0.0));
        mobs.list.push(Mob::new(Kind::Cow, vec3(3.0, 0.0, 0.0), 0.0));
        let (i, t) = mobs.ray(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), 10.0).unwrap();
        assert_eq!(i, 1);
        assert!((t - 2.55).abs() < 0.01);
        assert!(mobs.ray(vec3(0.0, 1.0, 0.0), vec3(-1.0, 0.0, 0.0), 10.0).is_none());
    }

    #[test]
    fn every_kind_has_a_model() {
        let _ = WorldType::Flat;
        for k in Kind::ALL {
            let props = Mobs { list: vec![Mob::new(k, Vec3::ZERO, 0.0)], ..Default::default() }.props(Vec3::ZERO, 10.0, 0.0);
            assert!(props.len() >= 2, "{k:?}");
            assert_eq!(Kind::from_id(k.id()), Some(k));
        }
    }
}
