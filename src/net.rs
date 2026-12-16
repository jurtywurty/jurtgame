#![allow(dead_code)]
//! Online play: the messages players and servers send each other, and the connections
//! that carry them.
//!
//! Everything goes over one connection per player (see `conn`: TCP for the game, a
//! WebSocket for browsers). Each message is a frame, whose first byte says what kind it is.
//!
//! Joining: the player sends `Up::Hello` (with the server's password if it has one, and the
//! player's own password for their name, which the first join with a name sets); the server answers `Down::Welcome` (or
//! `Down::Refused`), then the world as a save file (see `save::encode`) in `Down::WorldPart`
//! pieces, carrying the player's own position, inventory and the world's signs and boats.
//! From then on the server sends what changes, and a `Snapshot` of what moves near the
//! player 20 times a second; the player sends where they are and what they did.

use crate::items::Item;
use crate::mobs::Kind;
use crate::save;
use crate::sound::Sfx;
use crate::survival::{Difficulty, Furnace, GameMode, Slot, Stack, SurvivalSave};
use crate::world::Block;
use macroquad::prelude::Vec3;

/// Changes whenever the messages change; players and servers must match.
pub const PROTOCOL: u16 = 4;
pub const DEFAULT_PORT: u16 = 27615;
/// Biggest frame either side accepts.
pub const MAX_FRAME: usize = 1 << 24;
/// Size of the pieces the world is sent in.
pub const WORLD_PIECE: usize = 1 << 16;
pub const NAME_MAX: usize = 16;
pub const CHAT_MAX: usize = 100;

/// Whether a player name is acceptable: 1 to 16 letters, digits or underscores.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= NAME_MAX && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Chat as it may be shown: printable ASCII, at most `CHAT_MAX` long.
pub fn clean_chat(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(CHAT_MAX).collect::<String>().trim().to_string()
}

// Encoding ---------------------------------------------------------------------------------

#[derive(Default)]
pub struct W(pub Vec<u8>);

impl W {
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn f32(&mut self, v: f32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn bool(&mut self, v: bool) -> &mut Self {
        self.u8(v as u8)
    }
    fn vec3(&mut self, v: Vec3) -> &mut Self {
        self.f32(v.x).f32(v.y).f32(v.z)
    }
    fn cell(&mut self, c: [i32; 3]) -> &mut Self {
        for v in c {
            self.0.extend_from_slice(&v.to_le_bytes());
        }
        self
    }
    fn str(&mut self, s: &str) -> &mut Self {
        let b = &s.as_bytes()[..s.len().min(255)];
        self.u8(b.len() as u8);
        self.0.extend_from_slice(b);
        self
    }
    fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.u32(b.len() as u32);
        self.0.extend_from_slice(b);
        self
    }
    fn len(&mut self, n: usize) -> &mut Self {
        self.u32(n as u32)
    }
    fn item(&mut self, i: Option<Item>) -> &mut Self {
        match i {
            Some(i) => self.u8(1).u8(i.id()),
            None => self.u8(0),
        }
    }
    fn stack(&mut self, s: Stack) -> &mut Self {
        self.u8(s.item.id()).u8(s.count).u16(s.wear)
    }
    fn slot(&mut self, s: Slot) -> &mut Self {
        match s {
            Some(s) => self.stack(s),
            None => self.u8(0).u8(0).u16(0),
        }
    }
    fn lines(&mut self, l: &[String; 4]) -> &mut Self {
        for s in l {
            self.str(s);
        }
        self
    }
}

pub struct R<'a> {
    b: &'a [u8],
    at: usize,
}

type Res<T> = Result<T, String>;

impl<'a> R<'a> {
    pub fn new(b: &'a [u8]) -> R<'a> {
        R { b, at: 0 }
    }
    fn take(&mut self, n: usize) -> Res<&'a [u8]> {
        let s = self.b.get(self.at..self.at + n).ok_or("message ends early")?;
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> Res<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Res<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Res<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Res<f32> {
        let v = f32::from_le_bytes(self.take(4)?.try_into().unwrap());
        if v.is_finite() {
            Ok(v)
        } else {
            Err("bad number".into())
        }
    }
    fn bool(&mut self) -> Res<bool> {
        Ok(self.u8()? != 0)
    }
    fn vec3(&mut self) -> Res<Vec3> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
    fn cell(&mut self) -> Res<[i32; 3]> {
        let mut c = [0; 3];
        for v in &mut c {
            *v = i32::from_le_bytes(self.take(4)?.try_into().unwrap());
        }
        Ok(c)
    }
    fn str(&mut self) -> Res<String> {
        let n = self.u8()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| "bad text".into())
    }
    fn bytes(&mut self) -> Res<Vec<u8>> {
        let n = self.u32()? as usize;
        Ok(self.take(n)?.to_vec())
    }
    /// A count of things that follow, each at least `each` bytes, so a bad count cannot
    /// make a huge list.
    fn len(&mut self, each: usize) -> Res<usize> {
        let n = self.u32()? as usize;
        if n * each.max(1) > self.b.len() - self.at {
            return Err("bad count".into());
        }
        Ok(n)
    }
    fn item(&mut self) -> Res<Option<Item>> {
        Ok(match self.u8()? {
            0 => None,
            _ => Some(Item::from_id(self.u8()?).ok_or("unknown item")?),
        })
    }
    fn stack(&mut self) -> Res<Stack> {
        self.slot()?.ok_or_else(|| "empty stack".into())
    }
    fn slot(&mut self) -> Res<Slot> {
        let (id, count, wear) = (self.u8()?, self.u8()?, self.u16()?);
        if count == 0 {
            return Ok(None);
        }
        Ok(Some(Stack { item: Item::from_id(id).ok_or("unknown item")?, count, wear }))
    }
    fn lines(&mut self) -> Res<[String; 4]> {
        let mut l: [String; 4] = Default::default();
        for s in &mut l {
            *s = self.str()?;
        }
        Ok(l)
    }
    fn block(&mut self) -> Res<Block> {
        Block::from_id(self.u8()?).ok_or_else(|| "unknown block".into())
    }
    fn end(&self) -> Res<()> {
        if self.at == self.b.len() {
            Ok(())
        } else {
            Err("extra bytes in message".into())
        }
    }
}

// Messages ---------------------------------------------------------------------------------

/// What a player is doing, sent 20 times a second and passed on to the others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// How far they have walked, for the swing of the legs.
    pub stride: f32,
    pub held: Option<Item>,
    pub hurt: bool,
    pub dead: bool,
    /// The boat they sit in: its id, position and facing.
    pub boat: Option<(u32, Vec3, f32)>,
}

impl Default for State {
    fn default() -> State {
        State { pos: Vec3::ZERO, yaw: 0.0, pitch: 0.0, stride: 0.0, held: None, hurt: false, dead: false, boat: None }
    }
}

fn put_state(w: &mut W, s: &State) {
    w.vec3(s.pos).f32(s.yaw).f32(s.pitch).f32(s.stride).item(s.held).bool(s.hurt).bool(s.dead);
    match s.boat {
        Some((id, p, yaw)) => w.u8(1).u32(id).vec3(p).f32(yaw),
        None => w.u8(0),
    };
}

fn get_state(r: &mut R) -> Res<State> {
    let (pos, yaw, pitch, stride, held, hurt, dead) = (r.vec3()?, r.f32()?, r.f32()?, r.f32()?, r.item()?, r.bool()?, r.bool()?);
    let boat = match r.u8()? {
        0 => None,
        _ => Some((r.u32()?, r.vec3()?, r.f32()?)),
    };
    Ok(State { pos, yaw, pitch, stride, held, hurt, dead, boat })
}

/// What is in a chest or furnace, sent when it opens and back when it closes.
#[derive(Clone, Debug, PartialEq)]
pub enum Container {
    Chest(Vec<Slot>),
    Furnace(Furnace),
}

fn put_container(w: &mut W, c: &Container) {
    match c {
        Container::Chest(slots) => {
            w.u8(0).len(slots.len());
            for s in slots {
                w.slot(*s);
            }
        }
        Container::Furnace(f) => {
            w.u8(1).slot(f.input).slot(f.fuel).slot(f.output).f32(f.burn).f32(f.burn_max).f32(f.cook);
        }
    }
}

fn get_container(r: &mut R) -> Res<Container> {
    Ok(match r.u8()? {
        0 => {
            let n = r.len(4)?;
            if n > crate::survival::CHEST_SLOTS {
                return Err("chest too big".into());
            }
            Container::Chest((0..n).map(|_| r.slot()).collect::<Res<_>>()?)
        }
        _ => Container::Furnace(Furnace { input: r.slot()?, fuel: r.slot()?, output: r.slot()?, burn: r.f32()?, burn_max: r.f32()?, cook: r.f32()? }),
    })
}

/// From a player to the server.
#[derive(Clone, Debug, PartialEq)]
pub enum Up {
    Hello { protocol: u16, name: String, password: String, account: String },
    State(State),
    /// Blocks the player changed (broke, placed, opened, or that fell or popped off).
    Blocks(Vec<([i32; 3], Block)>),
    Drop { stack: Stack, pos: Vec3, vel: Vec3, delay: f32 },
    Pickup(u32),
    HitMob { id: u32, damage: f32, from: Vec3 },
    Shoot { from: Vec3, vel: Vec3 },
    HitPlayer { id: u32, damage: f32 },
    Open([i32; 3]),
    Close([i32; 3], Container),
    Sign([i32; 3], [String; 4]),
    PlaceBoat(Vec3, f32),
    HitBoat(u32),
    Chat(String),
    /// A sound the player made, for the others near to hear.
    Sound(Sfx, Vec3),
    /// The player's own record (see `encode_record`), kept by the server for next time.
    Save(Vec<u8>),
    /// The player's skin (see `Skin::to_bytes`), sent once after joining.
    Skin(Vec<u8>),
}

/// What moves near a player, sent 20 times a second.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Snapshot {
    /// Time of day, 0 to 1.
    pub time: f32,
    pub mobs: Vec<MobView>,
    pub drops: Vec<DropView>,
    /// Arrows in flight: position and velocity.
    pub arrows: Vec<(Vec3, Vec3)>,
    pub players: Vec<(u32, State)>,
    pub boats: Vec<BoatView>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobView {
    pub id: u32,
    pub kind: Kind,
    pub pos: Vec3,
    pub yaw: f32,
    pub stride: f32,
    pub health: f32,
    pub hurt: bool,
    pub burning: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropView {
    pub id: u32,
    pub stack: Stack,
    pub pos: Vec3,
    /// Can be picked up now.
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoatView {
    pub id: u32,
    pub pos: Vec3,
    pub yaw: f32,
    pub shake: bool,
}

/// Settings of the server that players see.
#[derive(Clone, Debug, PartialEq)]
pub struct Welcome {
    pub id: u32,
    pub mode: GameMode,
    pub server: String,
    pub motd: String,
    pub pvp: bool,
    pub difficulty: Difficulty,
    pub keep_inventory: bool,
    /// Seconds in a day; 0 when the time of day stands still.
    pub day: f32,
    /// Bytes of world to come.
    pub world: u32,
}

/// From the server to a player.
#[derive(Clone, Debug, PartialEq)]
pub enum Down {
    Welcome(Welcome),
    Refused(String),
    WorldPart(Vec<u8>),
    Blocks(Vec<([i32; 3], Block)>),
    Snapshot(Snapshot),
    Joined { id: u32, name: String },
    Left(u32),
    Chat(String),
    Hurt { damage: f32, from: Vec3 },
    Give(Stack),
    Opened([i32; 3], Container),
    Sign([i32; 3], [String; 4]),
    Mode(GameMode),
    Sound(Sfx, Vec3),
    Teleport(Vec3),
    /// Players online, sent to whoever asked.
    List(Vec<String>),
    /// Another player's skin.
    Skin { id: u32, data: Vec<u8> },
    /// The server's rules changed.
    Rules { difficulty: Difficulty, keep_inventory: bool },
}

fn put_blocks(w: &mut W, blocks: &[([i32; 3], Block)]) {
    w.len(blocks.len());
    for (c, b) in blocks {
        w.cell(*c).u8(b.id());
    }
}

fn get_blocks(r: &mut R) -> Res<Vec<([i32; 3], Block)>> {
    (0..r.len(13)?).map(|_| Ok((r.cell()?, r.block()?))).collect()
}

fn difficulty(r: &mut R) -> Res<Difficulty> {
    Difficulty::from_id(r.u8()?).ok_or_else(|| "unknown difficulty".into())
}

fn sfx(r: &mut R) -> Res<Sfx> {
    Sfx::from_code([r.u8()?, r.u8()?]).ok_or_else(|| "unknown sound".into())
}

impl Up {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        match self {
            Up::Hello { protocol, name, password, account } => w.u8(0).u16(*protocol).str(name).str(password).str(account),
            Up::State(s) => {
                w.u8(1);
                put_state(&mut w, s);
                &mut w
            }
            Up::Blocks(b) => {
                w.u8(2);
                put_blocks(&mut w, b);
                &mut w
            }
            Up::Drop { stack, pos, vel, delay } => w.u8(3).stack(*stack).vec3(*pos).vec3(*vel).f32(*delay),
            Up::Pickup(id) => w.u8(4).u32(*id),
            Up::HitMob { id, damage, from } => w.u8(5).u32(*id).f32(*damage).vec3(*from),
            Up::Shoot { from, vel } => w.u8(6).vec3(*from).vec3(*vel),
            Up::HitPlayer { id, damage } => w.u8(7).u32(*id).f32(*damage),
            Up::Open(c) => w.u8(8).cell(*c),
            Up::Close(c, k) => {
                w.u8(9).cell(*c);
                put_container(&mut w, k);
                &mut w
            }
            Up::Sign(c, l) => w.u8(10).cell(*c).lines(l),
            Up::PlaceBoat(p, yaw) => w.u8(11).vec3(*p).f32(*yaw),
            Up::HitBoat(id) => w.u8(12).u32(*id),
            Up::Chat(t) => w.u8(13).str(t),
            Up::Sound(s, p) => {
                let [a, b] = s.code();
                w.u8(14).u8(a).u8(b).vec3(*p)
            }
            Up::Save(b) => w.u8(15).bytes(b),
            Up::Skin(b) => w.u8(16).bytes(b),
        };
        w.0
    }

    pub fn decode(b: &[u8]) -> Res<Up> {
        let mut r = R::new(b);
        let m = match r.u8()? {
            0 => Up::Hello { protocol: r.u16()?, name: r.str()?, password: r.str()?, account: r.str()? },
            1 => Up::State(get_state(&mut r)?),
            2 => Up::Blocks(get_blocks(&mut r)?),
            3 => Up::Drop { stack: r.stack()?, pos: r.vec3()?, vel: r.vec3()?, delay: r.f32()? },
            4 => Up::Pickup(r.u32()?),
            5 => Up::HitMob { id: r.u32()?, damage: r.f32()?, from: r.vec3()? },
            6 => Up::Shoot { from: r.vec3()?, vel: r.vec3()? },
            7 => Up::HitPlayer { id: r.u32()?, damage: r.f32()? },
            8 => Up::Open(r.cell()?),
            9 => Up::Close(r.cell()?, get_container(&mut r)?),
            10 => Up::Sign(r.cell()?, r.lines()?),
            11 => Up::PlaceBoat(r.vec3()?, r.f32()?),
            12 => Up::HitBoat(r.u32()?),
            13 => Up::Chat(r.str()?),
            14 => Up::Sound(sfx(&mut r)?, r.vec3()?),
            15 => Up::Save(r.bytes()?),
            16 => Up::Skin(r.bytes()?),
            k => return Err(format!("unknown message {k}")),
        };
        r.end()?;
        Ok(m)
    }
}

impl Down {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        match self {
            Down::Welcome(v) => w.u8(0).u32(v.id).u8(v.mode.id()).str(&v.server).str(&v.motd).bool(v.pvp).u8(v.difficulty.id()).bool(v.keep_inventory).f32(v.day).u32(v.world),
            Down::Refused(t) => w.u8(1).str(t),
            Down::WorldPart(b) => w.u8(2).bytes(b),
            Down::Blocks(b) => {
                w.u8(3);
                put_blocks(&mut w, b);
                &mut w
            }
            Down::Snapshot(s) => {
                w.u8(4).f32(s.time).len(s.mobs.len());
                for m in &s.mobs {
                    w.u32(m.id).u8(m.kind.id()).vec3(m.pos).f32(m.yaw).f32(m.stride).f32(m.health).bool(m.hurt).bool(m.burning);
                }
                w.len(s.drops.len());
                for d in &s.drops {
                    w.u32(d.id).stack(d.stack).vec3(d.pos).bool(d.ready);
                }
                w.len(s.arrows.len());
                for (p, v) in &s.arrows {
                    w.vec3(*p).vec3(*v);
                }
                w.len(s.players.len());
                for (id, st) in &s.players {
                    w.u32(*id);
                    put_state(&mut w, st);
                }
                w.len(s.boats.len());
                for b in &s.boats {
                    w.u32(b.id).vec3(b.pos).f32(b.yaw).bool(b.shake);
                }
                &mut w
            }
            Down::Joined { id, name } => w.u8(5).u32(*id).str(name),
            Down::Left(id) => w.u8(6).u32(*id),
            Down::Chat(t) => w.u8(7).str(t),
            Down::Hurt { damage, from } => w.u8(8).f32(*damage).vec3(*from),
            Down::Give(s) => w.u8(9).stack(*s),
            Down::Opened(c, k) => {
                w.u8(10).cell(*c);
                put_container(&mut w, k);
                &mut w
            }
            Down::Sign(c, l) => w.u8(11).cell(*c).lines(l),
            Down::Mode(m) => w.u8(12).u8(m.id()),
            Down::Sound(s, p) => {
                let [a, b] = s.code();
                w.u8(13).u8(a).u8(b).vec3(*p)
            }
            Down::Teleport(p) => w.u8(14).vec3(*p),
            Down::Skin { id, data } => w.u8(16).u32(*id).bytes(data),
            Down::Rules { difficulty, keep_inventory } => w.u8(17).u8(difficulty.id()).bool(*keep_inventory),
            Down::List(names) => {
                w.u8(15).len(names.len());
                for n in names {
                    w.str(n);
                }
                &mut w
            }
        };
        w.0
    }

    pub fn decode(b: &[u8]) -> Res<Down> {
        let mut r = R::new(b);
        let m = match r.u8()? {
            0 => Down::Welcome(Welcome {
                id: r.u32()?,
                mode: GameMode::from_id(r.u8()?).ok_or("unknown game mode")?,
                server: r.str()?,
                motd: r.str()?,
                pvp: r.bool()?,
                difficulty: difficulty(&mut r)?,
                keep_inventory: r.bool()?,
                day: r.f32()?,
                world: r.u32()?,
            }),
            1 => Down::Refused(r.str()?),
            2 => Down::WorldPart(r.bytes()?),
            3 => Down::Blocks(get_blocks(&mut r)?),
            4 => {
                let time = r.f32()?;
                let mobs = (0..r.len(31)?)
                    .map(|_| {
                        Ok(MobView {
                            id: r.u32()?,
                            kind: Kind::from_id(r.u8()?).ok_or("unknown creature")?,
                            pos: r.vec3()?,
                            yaw: r.f32()?,
                            stride: r.f32()?,
                            health: r.f32()?,
                            hurt: r.bool()?,
                            burning: r.bool()?,
                        })
                    })
                    .collect::<Res<_>>()?;
                let drops = (0..r.len(21)?).map(|_| Ok(DropView { id: r.u32()?, stack: r.stack()?, pos: r.vec3()?, ready: r.bool()? })).collect::<Res<_>>()?;
                let arrows = (0..r.len(24)?).map(|_| Ok((r.vec3()?, r.vec3()?))).collect::<Res<_>>()?;
                let players = (0..r.len(30)?).map(|_| Ok((r.u32()?, get_state(&mut r)?))).collect::<Res<_>>()?;
                let boats = (0..r.len(21)?).map(|_| Ok(BoatView { id: r.u32()?, pos: r.vec3()?, yaw: r.f32()?, shake: r.bool()? })).collect::<Res<_>>()?;
                Down::Snapshot(Snapshot { time, mobs, drops, arrows, players, boats })
            }
            5 => Down::Joined { id: r.u32()?, name: r.str()? },
            6 => Down::Left(r.u32()?),
            7 => Down::Chat(r.str()?),
            8 => Down::Hurt { damage: r.f32()?, from: r.vec3()? },
            9 => Down::Give(r.stack()?),
            10 => Down::Opened(r.cell()?, get_container(&mut r)?),
            11 => Down::Sign(r.cell()?, r.lines()?),
            12 => Down::Mode(GameMode::from_id(r.u8()?).ok_or("unknown game mode")?),
            13 => Down::Sound(sfx(&mut r)?, r.vec3()?),
            14 => Down::Teleport(r.vec3()?),
            15 => Down::List((0..r.len(1)?).map(|_| r.str()).collect::<Res<_>>()?),
            16 => Down::Skin { id: r.u32()?, data: r.bytes()? },
            17 => Down::Rules { difficulty: difficulty(&mut r)?, keep_inventory: r.bool()? },
            k => return Err(format!("unknown message {k}")),
        };
        r.end()?;
        Ok(m)
    }
}

/// A player's own record, kept by the server between visits: where they were and what
/// they had (`SurvivalSave` without the world's things).
pub fn encode_record(p: &save::Player) -> Vec<u8> {
    let mut w = W::default();
    w.vec3(Vec3::from(p.pos)).f32(p.yaw).f32(p.pitch).u8(p.selected as u8);
    for h in p.hotbar {
        w.u8(h.id());
    }
    let mut s = p.survival.clone();
    (s.chests, s.furnaces, s.crops, s.animals, s.signs, s.boats) = Default::default();
    w.bytes(&s.encode());
    w.0
}

pub fn decode_record(b: &[u8]) -> Res<save::Player> {
    let mut r = R::new(b);
    let (pos, yaw, pitch, selected) = (r.vec3()?, r.f32()?, r.f32()?, r.u8()? as usize);
    if selected >= 6 {
        return Err("bad hotbar slot".into());
    }
    let mut hotbar = [Item::Block(Block::Grass); 6];
    for h in &mut hotbar {
        *h = Item::from_id(r.u8()?).ok_or("unknown item")?;
    }
    let survival = SurvivalSave::decode(&r.bytes()?)?;
    r.end()?;
    Ok(save::Player { pos: pos.to_array(), yaw, pitch, time: 0.0, hotbar, selected, survival })
}

pub use crate::conn::Conn;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::Thing;
    use std::time::Duration;

    fn sample_state() -> State {
        State { pos: Vec3::new(1.0, 2.0, 3.0), yaw: 0.5, pitch: -0.2, stride: 7.0, held: Some(Item::Thing(Thing::Apple)), hurt: true, dead: false, boat: Some((9, Vec3::ONE, 1.0)) }
    }

    #[test]
    fn every_message_survives_a_round_trip() {
        let stack = Stack { item: Item::Block(Block::Stone), count: 12, wear: 3 };
        let furnace = Furnace { input: Some(stack), fuel: None, output: Some(Stack::new(Item::Thing(Thing::Coal), 2)), burn: 1.0, burn_max: 2.0, cook: 0.5 };
        let ups = vec![
            Up::Hello { protocol: PROTOCOL, name: "jurt_1".into(), password: "".into(), account: "secret".into() },
            Up::State(sample_state()),
            Up::State(State::default()),
            Up::Blocks(vec![([1, -2, 3], Block::Glass), ([4, 5, 6], Block::Air)]),
            Up::Drop { stack, pos: Vec3::ONE, vel: Vec3::Y, delay: 1.5 },
            Up::Pickup(77),
            Up::HitMob { id: 5, damage: 4.0, from: Vec3::X },
            Up::Shoot { from: Vec3::Z, vel: Vec3::X },
            Up::HitPlayer { id: 2, damage: 1.0 },
            Up::Open([7, 8, 9]),
            Up::Close([7, 8, 9], Container::Chest(vec![None, Some(stack), None])),
            Up::Close([7, 8, 9], Container::Furnace(furnace)),
            Up::Sign([1, 1, 1], ["A".into(), "".into(), "HELLO THERE".into(), "x".into()]),
            Up::PlaceBoat(Vec3::ONE, 2.0),
            Up::HitBoat(4),
            Up::Chat("hi all".into()),
            Up::Sound(Sfx::Break(crate::sound::Material::Glass), Vec3::ONE),
            Up::Save(vec![1, 2, 3]),
            Up::Skin(vec![4; 8]),
        ];
        for m in ups {
            assert_eq!(Up::decode(&m.encode()), Ok(m.clone()), "{m:?}");
            let e = m.encode();
            assert!(Up::decode(&e[..e.len() - 1]).is_err() || e.len() == 1, "cut short: {m:?}");
        }
        let downs = vec![
            Down::Welcome(Welcome { id: 3, mode: GameMode::Survival, server: "S".into(), motd: "M".into(), pvp: true, difficulty: Difficulty::Hard, keep_inventory: true, day: 600.0, world: 12345 }),
            Down::Refused("full".into()),
            Down::WorldPart(vec![9; 100]),
            Down::Blocks(vec![([0, 0, 0], Block::Water)]),
            Down::Snapshot(Snapshot {
                time: 0.25,
                mobs: vec![MobView { id: 1, kind: Kind::Cow, pos: Vec3::ONE, yaw: 1.0, stride: 2.0, health: 7.0, hurt: false, burning: true }],
                drops: vec![DropView { id: 2, stack, pos: Vec3::ZERO, ready: true }],
                arrows: vec![(Vec3::ONE, Vec3::X)],
                players: vec![(4, sample_state())],
                boats: vec![BoatView { id: 5, pos: Vec3::Y, yaw: 0.3, shake: false }],
            }),
            Down::Snapshot(Snapshot::default()),
            Down::Joined { id: 2, name: "a".into() },
            Down::Left(2),
            Down::Chat("x".into()),
            Down::Hurt { damage: 3.0, from: Vec3::ONE },
            Down::Give(stack),
            Down::Opened([1, 2, 3], Container::Furnace(furnace)),
            Down::Sign([1, 2, 3], Default::default()),
            Down::Mode(GameMode::Creative),
            Down::Sound(Sfx::Mob(Kind::Zombie, crate::sound::Voice::Hurt), Vec3::ONE),
            Down::Teleport(Vec3::ONE),
            Down::List(vec!["a".into(), "b".into()]),
            Down::Skin { id: 2, data: vec![5; 8] },
        ];
        for m in downs {
            assert_eq!(Down::decode(&m.encode()), Ok(m.clone()), "{m:?}");
        }
        // Lists at the very end of a message, as long as they can be: the size checks
        // must not refuse them.
        let mob = MobView { id: 1, kind: Kind::Pig, pos: Vec3::ONE, yaw: 0.0, stride: 0.0, health: 1.0, hurt: false, burning: false };
        let drop = DropView { id: 2, stack, pos: Vec3::ZERO, ready: false };
        let quiet = State { held: None, boat: None, ..sample_state() };
        for n in [1, 2, 50] {
            let lists = [
                Snapshot { mobs: vec![mob; n], ..Default::default() },
                Snapshot { drops: vec![drop; n], ..Default::default() },
                Snapshot { arrows: vec![(Vec3::ONE, Vec3::ONE); n], ..Default::default() },
                Snapshot { players: vec![(1, quiet); n], ..Default::default() },
                Snapshot { boats: vec![BoatView { id: 1, pos: Vec3::ONE, yaw: 0.0, shake: false }; n], ..Default::default() },
            ];
            for l in lists {
                let m = Down::Snapshot(l);
                assert_eq!(Down::decode(&m.encode()), Ok(m.clone()), "{n}");
            }
            let b = Down::Blocks(vec![([1, 2, 3], Block::Stone); n]);
            assert_eq!(Down::decode(&b.encode()), Ok(b.clone()));
            let l = Down::List(vec![String::new(); n]);
            assert_eq!(Down::decode(&l.encode()), Ok(l.clone()));
        }
        assert!(Down::decode(&[200]).is_err());
        assert!(Up::decode(&[]).is_err());
        // A count far bigger than the message is refused rather than allocated.
        assert!(Up::decode(&[2, 255, 255, 255, 127]).is_err());
    }

    #[test]
    fn records_and_names() {
        let mut s = SurvivalSave::new(GameMode::Survival, [1.0, 2.0, 3.0]);
        s.inv.add(Stack::new(Item::Thing(Thing::Apple), 5));
        s.health = 9.0;
        s.signs.push(([0, 0, 0], Default::default()));
        let p = save::Player { pos: [4.0, 5.0, 6.0], yaw: 1.0, pitch: 0.5, time: 0.0, hotbar: [Item::Block(Block::Stone); 6], selected: 2, survival: s };
        let back = decode_record(&encode_record(&p)).unwrap();
        assert_eq!((back.pos, back.selected, back.survival.health), (p.pos, 2, 9.0));
        assert_eq!(back.survival.inv, p.survival.inv);
        assert!(back.survival.signs.is_empty(), "the world's things are not the player's");
        assert!(valid_name("Jurt_99") && !valid_name("") && !valid_name("a b") && !valid_name("seventeen_letters"));
        assert_eq!(clean_chat("  hi\u{7}there\u{e9} "), "hithere");
    }

    #[test]
    fn a_connection_carries_frames_both_ways() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::thread::spawn(move || Conn::connect(&format!("127.0.0.1:{port}")).unwrap());
        let (s, _) = listener.accept().unwrap();
        let mut server = Conn::new(s).unwrap();
        let mut client = client.join().unwrap();
        client.send(&Up::Chat("hello".into()));
        let big = Down::WorldPart(vec![7; 300_000]);
        server.send_down(&big);
        let wait = |c: &mut Conn| {
            for _ in 0..200 {
                let f = c.frames();
                if !f.is_empty() {
                    return f;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("nothing came");
        };
        assert_eq!(Up::decode(&wait(&mut server)[0]), Ok(Up::Chat("hello".into())));
        assert_eq!(Down::decode(&wait(&mut client)[0]), Ok(big));
        client.abort();
        for _ in 0..200 {
            server.frames();
            if server.closed.is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the server never noticed the player leave");
    }
}
