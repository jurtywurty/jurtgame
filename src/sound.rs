//! Sound effects, all made in code when the game starts: filtered noise, plucked strings,
//! damped resonances and simple "voices" (a buzz through two vowel filters). Every effect
//! has a few variations, picked at random when played, so repeats never sound identical.
//!
//! Anywhere in the game, `emit(Sfx::.., Some(position))` queues a sound; once a frame the
//! main loop calls `Player::play_queued`, which plays them with the volume setting and
//! quieter with distance from the listener.

use crate::mobs::Kind;
use crate::world::Block;
use macroquad::prelude::Vec3;
use std::collections::HashMap;
use std::sync::Mutex;

const RATE: f32 = 44100.0;

/// What a block sounds like.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Material {
    Stone,
    Wood,
    Dirt,
    Grass,
    Gravel,
    Sand,
    Snow,
    Glass,
    Plant,
    Wool,
    Metal,
}

impl Material {
    pub const ALL: [Material; 11] = [
        Material::Stone,
        Material::Wood,
        Material::Dirt,
        Material::Grass,
        Material::Gravel,
        Material::Sand,
        Material::Snow,
        Material::Glass,
        Material::Plant,
        Material::Wool,
        Material::Metal,
    ];

    /// The material of a block; `None` for air and liquids.
    pub fn of(b: Block) -> Option<Material> {
        use Block::*;
        if b.liquid().is_some() || b == Air {
            return None;
        }
        if b.torch().is_some() || b.ladder().is_some() || b.door().is_some() || b.sign().is_some() {
            return Some(Material::Wood);
        }
        Some(match b {
            Grass => Material::Grass,
            Dirt | Clay | Farmland => Material::Dirt,
            Wood | Planks | CraftingTable | Chest => Material::Wood,
            Leaves | Sapling | WheatYoung | WheatGrowing | Wheat | RedFlower | YellowFlower | Mushroom => Material::Plant,
            Sand => Material::Sand,
            Gravel => Material::Gravel,
            Snow => Material::Snow,
            Glass => Material::Glass,
            Gold | Diamond => Material::Metal,
            WhiteWool | RedWool | OrangeWool | YellowWool | LimeWool | BlueWool | PurpleWool | PinkWool | BlackWool => Material::Wool,
            _ => Material::Stone,
        })
    }
}

/// Which noise a creature makes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Voice {
    Idle,
    Hurt,
    Death,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sfx {
    /// A block broken.
    Break(Material),
    /// Each knock while mining.
    Dig(Material),
    Place(Material),
    Step(Material),
    /// Landing from a jump or a fall.
    Land,
    Hurt,
    Death,
    Eat,
    Pickup,
    Throw,
    Swing,
    /// A melee hit landing on a creature.
    Hit,
    ToolBreak,
    BowShoot,
    ArrowHit,
    DoorOpen,
    DoorClose,
    ChestOpen,
    ChestClose,
    Craft,
    Click,
    Splash,
    Swim,
    BucketFill,
    BucketEmpty,
    LavaFill,
    LavaEmpty,
    LavaPop,
    /// Water meeting lava.
    Fizz,
    /// Breath running out under water.
    Bubbles,
    /// Standing in fire or lava.
    Burn,
    Paddle,
    Mob(Kind, Voice),
}

/// How loud each effect plays, before distance and the volume setting. Every sound is
/// made equally loud to the ear (see `finish`), so these alone set the mix: quiet for what
/// happens all the time (footsteps, digging), loud for what needs noticing (getting hurt).
fn loudness(s: Sfx) -> f32 {
    match s {
        Sfx::Click | Sfx::Swing | Sfx::LavaPop => 0.3,
        Sfx::Step(_) | Sfx::Paddle => 0.35,
        Sfx::Pickup | Sfx::Swim | Sfx::Throw => 0.4,
        Sfx::Dig(_) => 0.45,
        Sfx::Craft | Sfx::Bubbles | Sfx::Fizz | Sfx::ArrowHit | Sfx::Mob(_, Voice::Idle) => 0.5,
        Sfx::Place(_) | Sfx::Land | Sfx::Eat | Sfx::BowShoot => 0.55,
        Sfx::BucketFill | Sfx::BucketEmpty | Sfx::LavaFill | Sfx::LavaEmpty => 0.55,
        Sfx::DoorOpen | Sfx::DoorClose | Sfx::ChestOpen | Sfx::ChestClose | Sfx::Burn => 0.6,
        Sfx::Break(_) | Sfx::Hit | Sfx::Splash | Sfx::Mob(_, Voice::Hurt) => 0.65,
        Sfx::Mob(_, Voice::Death) | Sfx::ToolBreak => 0.75,
        Sfx::Hurt => 0.8,
        Sfx::Death => 0.85,
    }
}

/// Every effect and its variations, as mono samples at 44.1 kHz.
pub fn library() -> Vec<(Sfx, Vec<Vec<f32>>)> {
    let mut rng = Rng(0x5eed_1234_abcd);
    let mut out: Vec<(Sfx, Vec<Vec<f32>>)> = vec![];
    let mut add = |s: Sfx, n: usize, rng: &mut Rng, f: &dyn Fn(&mut Rng) -> Vec<f32>| {
        out.push((s, (0..n).map(|_| finish(f(rng))).collect()));
    };
    for m in Material::ALL {
        add(Sfx::Break(m), 3, &mut rng, &|r| material(m, &BREAK, r));
        add(Sfx::Dig(m), 3, &mut rng, &|r| material(m, &DIG, r));
        add(Sfx::Place(m), 3, &mut rng, &|r| material(m, &PLACE, r));
        add(Sfx::Step(m), 4, &mut rng, &|r| material(m, &STEP, r));
    }
    add(Sfx::Land, 2, &mut rng, &land);
    add(Sfx::Hurt, 3, &mut rng, &hurt);
    add(Sfx::Death, 1, &mut rng, &death);
    add(Sfx::Eat, 3, &mut rng, &eat);
    add(Sfx::Pickup, 3, &mut rng, &pickup);
    add(Sfx::Throw, 2, &mut rng, &|r| whoosh(r, 0.22, 350.0, 1400.0));
    add(Sfx::Swing, 3, &mut rng, &|r| whoosh(r, 0.14, 700.0, 2600.0));
    add(Sfx::Hit, 3, &mut rng, &hit);
    add(Sfx::ToolBreak, 1, &mut rng, &tool_break);
    add(Sfx::BowShoot, 2, &mut rng, &bow);
    add(Sfx::ArrowHit, 2, &mut rng, &arrow_hit);
    add(Sfx::DoorOpen, 2, &mut rng, &|r| creak(r, 0.38, 320.0, 470.0, false));
    add(Sfx::DoorClose, 2, &mut rng, &|r| knock(r, 0.8, true));
    add(Sfx::ChestOpen, 2, &mut rng, &|r| creak(r, 0.42, 210.0, 280.0, true));
    add(Sfx::ChestClose, 2, &mut rng, &|r| knock(r, 0.6, true));
    add(Sfx::Craft, 2, &mut rng, &craft);
    add(Sfx::Click, 1, &mut rng, &click);
    add(Sfx::Splash, 2, &mut rng, &|r| splash(r, 0.55, 1.0));
    add(Sfx::Swim, 3, &mut rng, &|r| splash(r, 0.28, 0.5));
    add(Sfx::Paddle, 3, &mut rng, &|r| splash(r, 0.22, 0.35));
    add(Sfx::BucketFill, 2, &mut rng, &|r| glug(r, false, true));
    add(Sfx::BucketEmpty, 2, &mut rng, &|r| glug(r, false, false));
    add(Sfx::LavaFill, 2, &mut rng, &|r| glug(r, true, true));
    add(Sfx::LavaEmpty, 2, &mut rng, &|r| glug(r, true, false));
    add(Sfx::LavaPop, 3, &mut rng, &lava_pop);
    add(Sfx::Fizz, 2, &mut rng, &fizz);
    add(Sfx::Bubbles, 2, &mut rng, &bubbles);
    add(Sfx::Burn, 2, &mut rng, &burn);
    for k in Kind::ALL {
        for v in [Voice::Idle, Voice::Hurt, Voice::Death] {
            add(Sfx::Mob(k, v), if v == Voice::Death { 1 } else { 3 }, &mut rng, &|r| creature(k, v, r));
        }
    }
    out
}

// Synthesis -------------------------------------------------------------------------------

/// A small fast random generator (xorshift), so every launch makes the same sounds.
pub struct Rng(u64);

impl Rng {
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    /// White noise, -1 to 1.
    fn noise(&mut self) -> f32 {
        self.f() * 2.0 - 1.0
    }
}

/// A two-pole filter (the usual "cookbook" biquad).
#[derive(Clone, Copy)]
struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Filter {
    fn make(freq: f32, q: f32, kind: u8) -> Filter {
        let w = std::f32::consts::TAU * (freq / RATE).clamp(0.0005, 0.45);
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * q.max(0.1));
        let (b, a0, a1, a2) = match kind {
            // Low-pass.
            0 => ([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], 1.0 + alpha, -2.0 * c, 1.0 - alpha),
            // High-pass.
            1 => ([(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], 1.0 + alpha, -2.0 * c, 1.0 - alpha),
            // Band-pass, peak 1.
            _ => ([alpha, 0.0, -alpha], 1.0 + alpha, -2.0 * c, 1.0 - alpha),
        };
        Filter { b: [b[0] / a0, b[1] / a0, b[2] / a0], a: [a1 / a0, a2 / a0], x: [0.0; 2], y: [0.0; 2] }
    }
    fn low(freq: f32, q: f32) -> Filter {
        Filter::make(freq, q, 0)
    }
    fn high(freq: f32, q: f32) -> Filter {
        Filter::make(freq, q, 1)
    }
    fn band(freq: f32, q: f32) -> Filter {
        Filter::make(freq, q, 2)
    }
    /// Moves the filter to a new frequency, keeping its state (for sweeps).
    fn retune(&mut self, freq: f32, q: f32, kind: u8) {
        let f = Filter::make(freq, q, kind);
        self.b = f.b;
        self.a = f.a;
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

fn samples(secs: f32) -> usize {
    (secs * RATE) as usize
}

/// Rises over `attack` seconds, then dies away with time constant `decay`.
fn env(t: f32, attack: f32, decay: f32) -> f32 {
    let rise = if attack > 0.0 { (t / attack).min(1.0) } else { 1.0 };
    rise * (-(t - attack).max(0.0) / decay).exp()
}

/// A decaying sine.
fn ping(t: f32, freq: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    (std::f32::consts::TAU * freq * t).sin() * (-t / decay).exp()
}

/// Random clicks: each sample, how strongly a new grain starts (mostly 0).
struct Grains {
    rate: f32,
    level: f32,
    decay: f32,
}

impl Grains {
    fn new(per_second: f32, decay: f32) -> Grains {
        Grains { rate: per_second / RATE, level: 0.0, decay: (-1.0 / (decay * RATE)).exp() }
    }
    fn next(&mut self, r: &mut Rng) -> f32 {
        self.level *= self.decay;
        if r.f() < self.rate {
            self.level = self.level.max(r.range(0.4, 1.0));
        }
        self.level
    }
}

/// How loud a sound seems: the loudest 50 ms of it, with the low end (which ears hear
/// less) filtered out and the 2-5 kHz range (which they hear most) lifted.
fn perceived(s: &[f32]) -> f32 {
    let mut hp = Filter::high(200.0, 0.7);
    let mut presence = Filter::band(3200.0, 0.8);
    let w: Vec<f32> = s.iter().map(|x| {
        let y = hp.run(*x);
        y + 0.6 * presence.run(y)
    }).collect();
    let win = samples(0.05).max(1);
    let mut best = 0.0f32;
    let mut i = 0;
    while i < w.len() {
        let end = (i + win).min(w.len());
        let rms = (w[i..end].iter().map(|v| v * v).sum::<f32>() / win as f32).sqrt();
        best = best.max(rms);
        i += win / 2;
    }
    best
}

/// How loud every sound is made, as `perceived` measures it.
const LEVEL: f32 = 0.18;

/// Makes a sound as loud to the ear as every other (`LEVEL`), so `loudness` alone decides
/// the mix. Brief peaks that would then go past full scale are rounded off softly instead of
/// clipping, and the ends fade in and out over two milliseconds so nothing clicks.
fn finish(mut s: Vec<f32>) -> Vec<f32> {
    let n = s.len();
    let fade = samples(0.002).min(n / 2);
    for i in 0..fade {
        let k = i as f32 / fade as f32;
        s[i] *= k;
        s[n - 1 - i] *= k;
    }
    // Twice: the second pass makes up for what rounding off the peaks took away.
    for _ in 0..2 {
        let level = perceived(&s);
        if level > 0.0 {
            let gain = LEVEL / level;
            for v in &mut s {
                *v = limit(*v * gain);
            }
        }
    }
    s
}

/// Leaves quiet samples alone and bends louder ones smoothly towards 0.95.
fn limit(x: f32) -> f32 {
    const KNEE: f32 = 0.7;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        x.signum() * (KNEE + (0.95 - KNEE) * ((a - KNEE) / (0.95 - KNEE)).tanh())
    }
}

/// A buzzy source (sawtooth) at `freq` Hz; `phase` carries on between samples.
fn saw(phase: &mut f32, freq: f32) -> f32 {
    *phase = (*phase + freq / RATE).fract();
    *phase * 2.0 - 1.0
}

// Blocks ----------------------------------------------------------------------------------

/// How a block sound is shaped: length, how quickly it dies, pitch and grain density.
struct Shape {
    secs: f32,
    decay: f32,
    pitch: f32,
    grains: f32,
    /// Level of the low body thump.
    body: f32,
}

const BREAK: Shape = Shape { secs: 0.34, decay: 1.0, pitch: 1.0, grains: 1.0, body: 1.0 };
const DIG: Shape = Shape { secs: 0.13, decay: 0.45, pitch: 1.15, grains: 0.7, body: 0.6 };
const PLACE: Shape = Shape { secs: 0.18, decay: 0.55, pitch: 0.85, grains: 0.5, body: 1.2 };
const STEP: Shape = Shape { secs: 0.12, decay: 0.4, pitch: 0.9, grains: 0.5, body: 0.7 };

fn material(m: Material, sh: &Shape, r: &mut Rng) -> Vec<f32> {
    let v = r.range(0.88, 1.12) * sh.pitch;
    let n = samples(sh.secs);
    let d = sh.decay;
    let mut out = vec![0.0; n];
    match m {
        Material::Stone | Material::Metal => {
            let mut hi = Filter::band(1700.0 * v, 1.4);
            let mut lo = Filter::band(480.0 * v, 2.0);
            let mut g = Grains::new(70.0 * sh.grains, 0.007);
            let parts: [f32; 4] = [523.0, 1271.0, 2134.0, 3407.0];
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                let e = env(t, 0.001, 0.09 * d);
                let x = r.noise();
                let crackle = 0.45 + 0.8 * g.next(r);
                *o = (hi.run(x) + 0.7 * lo.run(x)) * e * crackle + sh.body * 0.6 * ping(t, 85.0 * v, 0.04 * d);
                if m == Material::Metal {
                    *o += parts.iter().enumerate().map(|(k, f)| ping(t, f * v, 0.35 * d / (k as f32 + 1.0))).sum::<f32>() * 0.35;
                }
            }
        }
        Material::Wood => {
            let modes = [(175.0, 0.11), (395.0, 0.07), (640.0, 0.045), (1010.0, 0.03)];
            let mut crunch = Filter::band(950.0 * v, 1.2);
            let mut g = Grains::new(45.0 * sh.grains, 0.01);
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                let knock: f32 = modes.iter().map(|(f, dec)| ping(t, f * v, dec * d)).sum();
                let x = crunch.run(r.noise()) * env(t, 0.001, 0.08 * d) * (0.3 + g.next(r));
                *o = knock * 0.6 * sh.body.min(1.0) + x * 0.9 + if t < 0.004 { r.noise() * 0.5 } else { 0.0 };
            }
        }
        Material::Dirt | Material::Grass | Material::Snow => {
            let (cut, dens) = match m {
                Material::Snow => (1300.0, 30.0),
                _ => (750.0, 90.0),
            };
            let mut lp = Filter::low(cut * v, 0.8);
            let mut rustle = Filter::high(2600.0, 0.7);
            let mut g = Grains::new(dens * sh.grains, 0.009);
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                let e = env(t, 0.003, 0.1 * d);
                let x = r.noise();
                *o = lp.run(x) * e * (0.35 + g.next(r)) * 1.6 + sh.body * 0.5 * ping(t, 70.0 * v, 0.035 * d);
                if m == Material::Grass {
                    *o += rustle.run(x) * env(t, 0.004, 0.05 * d) * 0.35;
                }
            }
        }
        Material::Gravel => {
            let mut bp = Filter::band(1900.0 * v, 0.9);
            let mut lp = Filter::low(600.0 * v, 0.7);
            let mut g = Grains::new(160.0 * sh.grains, 0.004);
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                let x = r.noise();
                let gr = g.next(r);
                *o = (bp.run(x) * gr * 1.4 + lp.run(x) * 0.5) * env(t, 0.002, 0.12 * d);
            }
        }
        Material::Sand => {
            let mut bp = Filter::band(2600.0 * v, 0.6);
            let mut g = Grains::new(40.0 * sh.grains, 0.02);
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                *o = bp.run(r.noise()) * env(t, 0.012, 0.11 * d) * (0.7 + 0.4 * g.next(r));
            }
        }
        Material::Plant => {
            let mut hp = Filter::high(2200.0 * v, 0.7);
            let mut g = Grains::new(110.0 * sh.grains, 0.006);
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                *o = hp.run(r.noise()) * env(t, 0.006, 0.07 * d) * (0.2 + g.next(r));
            }
        }
        Material::Wool => {
            let mut lp = Filter::low(380.0 * v, 0.7);
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                *o = lp.run(r.noise()) * env(t, 0.008, 0.06 * d) + 0.3 * sh.body * ping(t, 90.0 * v, 0.03);
            }
        }
        Material::Glass => {
            let mut hp = Filter::high(3200.0, 0.8);
            // A burst, then a shower of tiny high rings (fewer for a tap).
            let tinkles: Vec<(f32, f32, f32)> =
                (0..(10.0 * sh.grains) as usize + 2).map(|_| (r.range(0.0, sh.secs * 0.7), r.range(2400.0, 6500.0) * v, r.range(0.03, 0.12) * d)).collect();
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                let ring: f32 = tinkles.iter().map(|(at, f, dec)| ping(t - at, *f, *dec)).sum();
                *o = hp.run(r.noise()) * env(t, 0.001, 0.025 * d) * 1.2 + ring * 0.35;
            }
        }
    }
    out
}

// The player and items -------------------------------------------------------------------

fn land(r: &mut Rng) -> Vec<f32> {
    let mut lp = Filter::low(320.0, 0.8);
    (0..samples(0.18))
        .map(|i| {
            let t = i as f32 / RATE;
            ping(t, r.range(55.0, 65.0), 0.06) + lp.run(r.noise()) * env(t, 0.002, 0.05) * 1.5
        })
        .collect()
}

/// A short vocal "uh": a buzz sliding down through two vowel filters.
fn voice(r: &mut Rng, secs: f32, from: f32, to: f32, vowels: (f32, f32), breath: f32, vibrato: f32) -> Vec<f32> {
    let mut f1 = Filter::band(vowels.0, 4.0);
    let mut f2 = Filter::band(vowels.1, 5.0);
    let mut air = Filter::band(vowels.0 * 1.5, 1.5);
    let mut phase = 0.0;
    (0..samples(secs))
        .map(|i| {
            let t = i as f32 / RATE;
            let k = t / secs;
            let f = (from + (to - from) * k) * (1.0 + vibrato * (t * 38.0).sin());
            let src = saw(&mut phase, f);
            let shape = (k * 12.0).min(1.0) * (1.0 - k).powf(0.7);
            (f1.run(src) * 1.4 + f2.run(src) * 0.8 + air.run(r.noise()) * breath) * shape
        })
        .collect()
}

fn hurt(r: &mut Rng) -> Vec<f32> {
    let p = r.range(0.92, 1.08);
    let mut v = voice(r, 0.2, 250.0 * p, 170.0 * p, (650.0, 1150.0), 0.4, 0.01);
    for (i, s) in v.iter_mut().enumerate() {
        *s += ping(i as f32 / RATE, 80.0, 0.05) * 0.6;
    }
    v
}

fn death(r: &mut Rng) -> Vec<f32> {
    voice(r, 0.8, 220.0, 70.0, (600.0, 1000.0), 0.5, 0.03)
}

fn eat(r: &mut Rng) -> Vec<f32> {
    let mut lp = Filter::low(1700.0, 0.8);
    let mut g = Grains::new(200.0, 0.004);
    let chomps = [0.0, r.range(0.13, 0.16), r.range(0.27, 0.31)];
    (0..samples(0.42))
        .map(|i| {
            let t = i as f32 / RATE;
            let e: f32 = chomps.iter().map(|c| if t >= *c { env(t - c, 0.004, 0.035) } else { 0.0 }).sum();
            lp.run(r.noise()) * e * (0.4 + g.next(r))
        })
        .collect()
}

fn pickup(r: &mut Rng) -> Vec<f32> {
    let base = r.range(620.0, 760.0);
    let mut phase = 0.0f32;
    (0..samples(0.09))
        .map(|i| {
            let t = i as f32 / RATE;
            let f = base * (1.0 + t / 0.09);
            phase += std::f32::consts::TAU * f / RATE;
            (phase.sin() + 0.3 * (2.0 * phase).sin()) * env(t, 0.002, 0.03)
        })
        .collect()
}

/// Air rushing past: noise through a band that sweeps up and back.
fn whoosh(r: &mut Rng, secs: f32, from: f32, to: f32) -> Vec<f32> {
    let mut bp = Filter::band(from, 1.5);
    let peak = r.range(0.4, 0.6);
    (0..samples(secs))
        .map(|i| {
            let k = i as f32 / samples(secs) as f32;
            let sweep = if k < peak { k / peak } else { (1.0 - k) / (1.0 - peak) };
            bp.retune(from + (to - from) * sweep, 1.5, 2);
            bp.run(r.noise()) * sweep.powf(1.5)
        })
        .collect()
}

fn hit(r: &mut Rng) -> Vec<f32> {
    let mut lp = Filter::low(900.0, 0.8);
    let f = r.range(105.0, 135.0);
    (0..samples(0.12)).map(|i| {
        let t = i as f32 / RATE;
        ping(t, f, 0.04) + lp.run(r.noise()) * env(t, 0.001, 0.025)
    }).collect()
}

fn tool_break(r: &mut Rng) -> Vec<f32> {
    let mut m = material(Material::Wood, &BREAK, r);
    for (i, s) in m.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        *s = *s * 0.6 + ping(t, 1850.0, 0.08) * 0.5 + ping(t, 2760.0, 0.06) * 0.4;
    }
    m
}

/// A plucked string (Karplus-Strong) and the arrow leaving.
fn bow(r: &mut Rng) -> Vec<f32> {
    let period = (RATE / r.range(120.0, 150.0)) as usize;
    let mut line: Vec<f32> = (0..period).map(|_| r.noise()).collect();
    let n = samples(0.4);
    let air = whoosh(r, 0.25, 900.0, 3000.0);
    (0..n)
        .map(|i| {
            let k = i % period;
            let next = line[(k + 1) % period];
            let s = line[k];
            line[k] = 0.5 * (s + next) * 0.994;
            s * 0.8 + air.get(i).copied().unwrap_or(0.0) * 0.4
        })
        .collect()
}

fn arrow_hit(r: &mut Rng) -> Vec<f32> {
    let f = r.range(260.0, 330.0);
    (0..samples(0.15))
        .map(|i| {
            let t = i as f32 / RATE;
            ping(t, f, 0.04) + ping(t, f * 2.7, 0.02) * 0.5 + if t < 0.003 { r.noise() * 0.6 } else { 0.0 }
        })
        .collect()
}

/// A hinge: rough friction through a resonance that wanders upward.
fn creak(r: &mut Rng, secs: f32, from: f32, to: f32, latch: bool) -> Vec<f32> {
    let mut bp = Filter::band(from, 9.0);
    let mut bp2 = Filter::band(from * 2.1, 7.0);
    let mut g = Grains::new(r.range(70.0, 110.0), 0.004);
    let wobble = r.range(5.0, 9.0);
    let n = samples(secs);
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE;
            let k = i as f32 / n as f32;
            let f = from + (to - from) * k + 18.0 * (t * wobble * std::f32::consts::TAU).sin();
            bp.retune(f, 9.0, 2);
            bp2.retune(f * 2.1, 7.0, 2);
            let x = g.next(r) * r.noise();
            let shape = (k * 8.0).min(1.0) * (1.0 - k).powf(0.5);
            (bp.run(x) * 3.0 + bp2.run(x) * 1.5) * shape + if latch && t < 0.01 { ping(t, 2900.0, 0.004) * 0.5 } else { 0.0 }
        })
        .collect()
}

/// A wooden thud, with a latch click when shutting.
fn knock(r: &mut Rng, pitch: f32, latch: bool) -> Vec<f32> {
    let p = pitch * r.range(0.93, 1.07);
    (0..samples(0.22))
        .map(|i| {
            let t = i as f32 / RATE;
            ping(t, 140.0 * p, 0.07) + ping(t, 310.0 * p, 0.045) * 0.6 + ping(t, 560.0 * p, 0.025) * 0.3
                + if latch { ping(t - 0.012, 3100.0, 0.006) * 0.35 } else { 0.0 }
        })
        .collect()
}

fn craft(r: &mut Rng) -> Vec<f32> {
    let gap = r.range(0.07, 0.09);
    (0..samples(0.22))
        .map(|i| {
            let t = i as f32 / RATE;
            ping(t, 900.0, 0.02) * 0.6 + ping(t - gap, 1300.0, 0.02) * 0.5 + ping(t - gap * 1.6, 1750.0, 0.08) * 0.35
        })
        .collect()
}

fn click(_: &mut Rng) -> Vec<f32> {
    (0..samples(0.03)).map(|i| ping(i as f32 / RATE, 2100.0, 0.006)).collect()
}

// Water and lava --------------------------------------------------------------------------

/// A rising blip, as a bubble.
fn bubble(t: f32, freq: f32, len: f32) -> f32 {
    if t < 0.0 || t > len {
        return 0.0;
    }
    let f = freq * (1.0 + 1.5 * t / len);
    (std::f32::consts::TAU * f * t).sin() * (1.0 - t / len)
}

fn splash(r: &mut Rng, secs: f32, size: f32) -> Vec<f32> {
    let mut bp = Filter::band(1400.0, 0.6);
    let mut lp = Filter::low(500.0, 0.7);
    let bubbles: Vec<(f32, f32)> = (0..(8.0 * size) as usize + 2).map(|_| (r.range(0.02, secs * 0.8), r.range(350.0, 1100.0))).collect();
    (0..samples(secs))
        .map(|i| {
            let t = i as f32 / RATE;
            let x = r.noise();
            let b: f32 = bubbles.iter().map(|(at, f)| bubble(t - at, *f, 0.04)).sum();
            (bp.run(x) * 1.2 + lp.run(x) * size) * env(t, 0.005, secs * 0.3) + b * 0.25
        })
        .collect()
}

/// Filling (bubbles climbing) or pouring out (a falling rush); lava is lower and thicker.
fn glug(r: &mut Rng, lava: bool, fill: bool) -> Vec<f32> {
    let secs = 0.45;
    let base = if lava { 130.0 } else { 320.0 };
    let mut lp = Filter::low(if lava { 600.0 } else { 1600.0 }, 0.8);
    let count = if lava { 4 } else { 6 };
    let bubbles: Vec<(f32, f32)> = (0..count)
        .map(|k| {
            let k = k as f32 / count as f32;
            let f = if fill { base * (1.0 + 2.0 * k) } else { base * (3.0 - 2.0 * k) };
            (k * secs * 0.85 + r.range(0.0, 0.03), f * r.range(0.9, 1.1))
        })
        .collect();
    let len = if lava { 0.09 } else { 0.05 };
    (0..samples(secs))
        .map(|i| {
            let t = i as f32 / RATE;
            let b: f32 = bubbles.iter().map(|(at, f)| bubble(t - at, *f, len)).sum();
            let rush = if fill { 0.25 } else { 0.7 } * lp.run(r.noise()) * env(t, 0.03, 0.25);
            b * 0.6 + rush
        })
        .collect()
}

fn lava_pop(r: &mut Rng) -> Vec<f32> {
    let f = r.range(90.0, 150.0);
    let mut g = Grains::new(120.0, 0.003);
    let mut hp = Filter::high(2500.0, 0.7);
    (0..samples(0.2))
        .map(|i| {
            let t = i as f32 / RATE;
            bubble(t, f, 0.08) + hp.run(r.noise()) * g.next(r) * env(t, 0.01, 0.06) * 0.6
        })
        .collect()
}

fn fizz(r: &mut Rng) -> Vec<f32> {
    let mut hp = Filter::high(3000.0, 0.7);
    let mut g = Grains::new(300.0, 0.002);
    (0..samples(0.6))
        .map(|i| {
            let t = i as f32 / RATE;
            hp.run(r.noise()) * env(t, 0.005, 0.2) * (0.5 + g.next(r))
        })
        .collect()
}

fn bubbles(r: &mut Rng) -> Vec<f32> {
    let list: Vec<(f32, f32)> = (0..5).map(|k| (k as f32 * 0.07 + r.range(0.0, 0.02), r.range(400.0, 900.0))).collect();
    (0..samples(0.45))
        .map(|i| {
            let t = i as f32 / RATE;
            list.iter().map(|(at, f)| bubble(t - at, *f, 0.05)).sum::<f32>()
        })
        .collect()
}

fn burn(r: &mut Rng) -> Vec<f32> {
    let mut hp = Filter::high(1800.0, 0.7);
    let mut g = Grains::new(60.0, 0.003);
    let mut lp = Filter::low(400.0, 0.7);
    (0..samples(0.5))
        .map(|i| {
            let t = i as f32 / RATE;
            let x = r.noise();
            (hp.run(x) * g.next(r) * 1.5 + lp.run(x) * 0.4 + hp.run(x) * 0.15) * env(t, 0.02, 0.25)
        })
        .collect()
}

// Creatures -------------------------------------------------------------------------------

/// Joins pieces end to end, starting each at the given time.
fn mix(parts: Vec<(f32, Vec<f32>)>) -> Vec<f32> {
    let len = parts.iter().map(|(at, p)| samples(*at) + p.len()).max().unwrap_or(0);
    let mut out = vec![0.0; len];
    for (at, p) in parts {
        let start = samples(at);
        for (i, v) in p.into_iter().enumerate() {
            out[start + i] += v;
        }
    }
    out
}

/// Dry clicks, as bones.
fn rattle(r: &mut Rng, secs: f32, count: usize) -> Vec<f32> {
    let clicks: Vec<(f32, f32)> = (0..count).map(|_| (r.range(0.0, secs * 0.85), r.range(900.0, 2200.0))).collect();
    (0..samples(secs))
        .map(|i| {
            let t = i as f32 / RATE;
            clicks.iter().map(|(at, f)| ping(t - at, *f, 0.008) + ping(t - at, f * 1.6, 0.005) * 0.5).sum()
        })
        .collect()
}

/// A hiss with a fast chitter.
fn hiss(r: &mut Rng, secs: f32, centre: f32, chitter: f32, falling: bool) -> Vec<f32> {
    let mut bp = Filter::band(centre, 1.2);
    let n = samples(secs);
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE;
            let k = i as f32 / n as f32;
            if falling {
                bp.retune(centre * (1.0 - 0.5 * k), 1.2, 2);
            }
            let am = 0.55 + 0.45 * (t * chitter * std::f32::consts::TAU).sin();
            bp.run(r.noise()) * am * (k * 10.0).min(1.0) * (1.0 - k)
        })
        .collect()
}

fn creature(k: Kind, v: Voice, r: &mut Rng) -> Vec<f32> {
    let p = r.range(0.92, 1.08);
    match (k, v) {
        // Short nasal grunts.
        (Kind::Pig, Voice::Idle) => mix(vec![
            (0.0, voice(r, 0.13, 115.0 * p, 100.0 * p, (520.0, 1300.0), 0.35, 0.0)),
            (r.range(0.15, 0.2), voice(r, 0.11, 130.0 * p, 110.0 * p, (520.0, 1300.0), 0.35, 0.0)),
        ]),
        (Kind::Pig, Voice::Hurt) => voice(r, 0.2, 330.0 * p, 230.0 * p, (700.0, 1500.0), 0.4, 0.02),
        (Kind::Pig, Voice::Death) => voice(r, 0.5, 240.0, 90.0, (600.0, 1300.0), 0.4, 0.02),
        // A long low "mmooo" that opens up and closes.
        (Kind::Cow, Voice::Idle) => {
            let secs = r.range(0.9, 1.2);
            let mut lp = Filter::low(300.0, 2.0);
            let mut phase = 0.0;
            let n = samples(secs);
            (0..n)
                .map(|i| {
                    let k = i as f32 / n as f32;
                    let bend = (k * std::f32::consts::PI).sin();
                    let f = (88.0 + 22.0 * bend) * p;
                    lp.retune(280.0 + 520.0 * bend, 2.0, 0);
                    lp.run(saw(&mut phase, f)) * (k * 6.0).min(1.0) * (1.0 - k).powf(0.6)
                })
                .collect()
        }
        (Kind::Cow, Voice::Hurt) => voice(r, 0.35, 150.0 * p, 115.0 * p, (450.0, 900.0), 0.3, 0.02),
        (Kind::Cow, Voice::Death) => voice(r, 1.0, 120.0, 55.0, (420.0, 850.0), 0.3, 0.02),
        // Quick high clucks.
        (Kind::Chicken, Voice::Idle) => {
            let n = 2 + (r.f() * 2.0) as usize;
            mix((0..n).map(|i| (i as f32 * r.range(0.09, 0.12), voice(r, 0.06, 720.0 * p, 480.0 * p, (1500.0, 2900.0), 0.2, 0.0))).collect())
        }
        (Kind::Chicken, Voice::Hurt) => voice(r, 0.22, 950.0 * p, 620.0 * p, (1700.0, 3100.0), 0.6, 0.04),
        (Kind::Chicken, Voice::Death) => voice(r, 0.4, 900.0, 300.0, (1600.0, 3000.0), 0.6, 0.04),
        // A wavering bleat.
        (Kind::Sheep, Voice::Idle) => {
            let secs = r.range(0.5, 0.7);
            voice(r, secs, 290.0 * p, 270.0 * p, (620.0, 1750.0), 0.25, 0.06)
        }
        (Kind::Sheep, Voice::Hurt) => voice(r, 0.28, 380.0 * p, 320.0 * p, (650.0, 1800.0), 0.3, 0.06),
        (Kind::Sheep, Voice::Death) => voice(r, 0.7, 300.0, 140.0, (600.0, 1700.0), 0.3, 0.07),
        // A rough, low moan.
        (Kind::Zombie, Voice::Idle) => {
            let secs = r.range(0.8, 1.1);
            voice(r, secs, 78.0 * p, 70.0 * p, (420.0, 900.0), 0.9, 0.05)
        }
        (Kind::Zombie, Voice::Hurt) => voice(r, 0.28, 120.0 * p, 85.0 * p, (500.0, 1000.0), 0.8, 0.03),
        (Kind::Zombie, Voice::Death) => voice(r, 1.1, 95.0, 42.0, (400.0, 850.0), 1.0, 0.05),
        // Bones.
        (Kind::Skeleton, Voice::Idle) => rattle(r, 0.4, 8),
        (Kind::Skeleton, Voice::Hurt) => mix(vec![(0.0, rattle(r, 0.18, 6)), (0.0, (0..samples(0.06)).map(|i| ping(i as f32 / RATE, 1400.0, 0.015)).collect())]),
        (Kind::Skeleton, Voice::Death) => rattle(r, 0.85, 26),
        // Hissing and chittering.
        (Kind::Spider, Voice::Idle) => {
            let secs = r.range(0.45, 0.6);
            hiss(r, secs, 3600.0 * p, 24.0, false)
        }
        (Kind::Spider, Voice::Hurt) => hiss(r, 0.2, 4200.0 * p, 40.0, false),
        (Kind::Spider, Voice::Death) => hiss(r, 0.7, 4000.0, 18.0, true),
    }
}

// Playing ---------------------------------------------------------------------------------

thread_local! {
    /// Sounds waiting for the main loop: the effect and where it happened (`None`: at the
    /// listener, such as the player's own sounds and the menus). One queue per thread, so
    /// a server running inside the game keeps its sounds apart from the player's.
    static QUEUE: std::cell::RefCell<Vec<(Sfx, Option<Vec3>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Queues a sound; see `Player::play_queued`.
pub fn emit(s: Sfx, at: Option<Vec3>) {
    QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        // A burst of the same sound in one frame (a hammer breaking 27 blocks) plays at most
        // three times, so it does not clip.
        if q.len() < 64 && q.iter().filter(|(o, _)| *o == s).count() < 3 {
            q.push((s, at));
        }
    });
}

/// Takes everything this thread queued (a server sends it on to the players near).
pub fn drain() -> Vec<(Sfx, Option<Vec3>)> {
    QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// The effects without a material or creature, in a fixed order for `Sfx::code`.
const PLAIN: [Sfx; 28] = [
    Sfx::Land,
    Sfx::Hurt,
    Sfx::Death,
    Sfx::Eat,
    Sfx::Pickup,
    Sfx::Throw,
    Sfx::Swing,
    Sfx::Hit,
    Sfx::ToolBreak,
    Sfx::BowShoot,
    Sfx::ArrowHit,
    Sfx::DoorOpen,
    Sfx::DoorClose,
    Sfx::ChestOpen,
    Sfx::ChestClose,
    Sfx::Craft,
    Sfx::Click,
    Sfx::Splash,
    Sfx::Swim,
    Sfx::BucketFill,
    Sfx::BucketEmpty,
    Sfx::LavaFill,
    Sfx::LavaEmpty,
    Sfx::LavaPop,
    Sfx::Fizz,
    Sfx::Bubbles,
    Sfx::Burn,
    Sfx::Paddle,
];

impl Sfx {
    /// Two bytes naming the effect, for sending it over the network.
    pub fn code(self) -> [u8; 2] {
        let m = |m: Material| Material::ALL.iter().position(|x| *x == m).unwrap() as u8;
        match self {
            Sfx::Break(x) => [0, m(x)],
            Sfx::Dig(x) => [1, m(x)],
            Sfx::Place(x) => [2, m(x)],
            Sfx::Step(x) => [3, m(x)],
            Sfx::Mob(k, v) => [4, k.id() * 3 + v as u8],
            plain => [5, PLAIN.iter().position(|x| *x == plain).unwrap() as u8],
        }
    }

    pub fn from_code([a, b]: [u8; 2]) -> Option<Sfx> {
        let m = || Material::ALL.get(b as usize).copied();
        Some(match a {
            0 => Sfx::Break(m()?),
            1 => Sfx::Dig(m()?),
            2 => Sfx::Place(m()?),
            3 => Sfx::Step(m()?),
            4 => Sfx::Mob(Kind::from_id(b / 3)?, [Voice::Idle, Voice::Hurt, Voice::Death][b as usize % 3]),
            5 => *PLAIN.get(b as usize)?,
            _ => return None,
        })
    }
}

/// A WAV file (16-bit mono) of the samples, which the audio backends load.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data = samples.len() * 2;
    let mut out = Vec::with_capacity(44 + data);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(RATE as u32).to_le_bytes());
    out.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data as u32).to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// Holds the loaded sounds and plays the queue.
pub struct Player {
    sounds: std::sync::Arc<Mutex<HashMap<Sfx, Vec<macroquad::audio::Sound>>>>,
    pick: Rng,
}

impl Player {
    /// Makes the sounds and starts loading them. In a browser each one is decoded in the
    /// background, all at once; until a sound is ready, playing it does nothing.
    pub fn start() -> Player {
        let sounds: std::sync::Arc<Mutex<HashMap<Sfx, Vec<macroquad::audio::Sound>>>> = Default::default();
        for (sfx, variants) in library() {
            for v in variants {
                let (fill, bytes) = (sounds.clone(), wav(&v));
                macroquad::experimental::coroutines::start_coroutine(async move {
                    if let Ok(s) = macroquad::audio::load_sound_from_bytes(&bytes).await {
                        if let Ok(mut m) = fill.lock() {
                            m.entry(sfx).or_default().push(s);
                        }
                    }
                });
            }
        }
        Player { sounds, pick: Rng(0x1234_5678_9abc) }
    }

    /// Plays everything queued since the last call. `ear` is the listener's position and
    /// `volume` the setting (0 to 1). Sounds fade out with distance, gone at 24 blocks.
    pub fn play_queued(&mut self, ear: Vec3, volume: f32) {
        let queued = drain();
        if volume <= 0.0 {
            return;
        }
        let Ok(sounds) = self.sounds.lock() else { return };
        for (sfx, at) in queued {
            let fall = at.map_or(1.0, |p| {
                let d = (p - ear).length();
                (1.0 - (d - 2.0).max(0.0) / 22.0).clamp(0.0, 1.0).powi(2)
            });
            let level = volume * loudness(sfx) * fall;
            if level < 0.01 {
                continue;
            }
            let Some(list) = sounds.get(&sfx).filter(|l| !l.is_empty()) else { continue };
            let s = &list[(self.pick.f() * list.len() as f32) as usize % list.len()];
            macroquad::audio::play_sound(s, macroquad::audio::PlaySoundParams { looped: false, volume: level });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_has_a_network_code() {
        let mut all: Vec<Sfx> = PLAIN.to_vec();
        for m in Material::ALL {
            all.extend([Sfx::Break(m), Sfx::Dig(m), Sfx::Place(m), Sfx::Step(m)]);
        }
        for k in Kind::ALL {
            all.extend([Voice::Idle, Voice::Hurt, Voice::Death].map(|v| Sfx::Mob(k, v)));
        }
        let mut codes = std::collections::HashSet::new();
        for s in all {
            assert!(codes.insert(s.code()), "{s:?} shares a code");
            assert_eq!(Sfx::from_code(s.code()), Some(s));
        }
        assert_eq!(Sfx::from_code([9, 0]), None);
        assert_eq!(Sfx::from_code([5, 200]), None);
    }

    #[test]
    fn every_sound_is_made_clean_and_short() {
        let start = std::time::Instant::now();
        let lib = library();
        let made = start.elapsed();
        let mut total = 0;
        for (sfx, variants) in &lib {
            assert!(!variants.is_empty(), "{sfx:?}");
            for v in variants {
                assert!(v.len() > 100 && v.len() < samples(1.5), "{sfx:?} is {} samples", v.len());
                assert!(v.iter().all(|s| s.is_finite() && s.abs() <= 0.95), "{sfx:?} clips or breaks");
                // Balanced: every sound within 2 dB of the same loudness.
                let db = 20.0 * (perceived(v) / LEVEL).log10();
                assert!(db.abs() < 2.0, "{sfx:?} is {db:.1} dB off");
                // Audible, not silence.
                assert!(v.iter().map(|s| s * s).sum::<f32>() / v.len() as f32 > 1e-4, "{sfx:?} is silent");
                total += v.len();
            }
        }
        eprintln!("{} effects, {:.1} s of sound, made in {made:?}", lib.len(), total as f32 / RATE);
        assert!(made.as_secs_f32() < 2.0);
        // Every block that can be broken has a sound, and different materials differ.
        for b in Block::ALL {
            if b.liquid().is_none() {
                assert!(Material::of(b).is_some(), "{b:?}");
            }
        }
        let a = &lib.iter().find(|(s, _)| *s == Sfx::Break(Material::Stone)).unwrap().1[0];
        let b = &lib.iter().find(|(s, _)| *s == Sfx::Break(Material::Wool)).unwrap().1[0];
        assert_ne!(a.len(), 0);
        assert_ne!(a, b);
    }

    #[test]
    #[ignore]
    fn print_levels() {
        for (sfx, v) in library() {
            let l: f32 = v.iter().map(|x| perceived(x)).sum::<f32>() / v.len() as f32;
            let peak = v.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
            eprintln!("{:6.1} dB  peak {peak:.2}  x{:.2}  {sfx:?}", 20.0 * (l / LEVEL).log10(), loudness(sfx));
        }
    }

    #[test]
    fn wav_files_have_the_right_header() {
        let w = wav(&[0.0, 0.5, -0.5]);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(i16::from_le_bytes([w[46], w[47]]), 16383);
    }
}
