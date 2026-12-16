//! The player's side of online play (see `net` for the messages and `server` for the
//! other side): joining, the world arriving, other players, chat, and keeping the game's
//! copies of the server's creatures, items and boats in step with it.
//!
//! The game runs as usual, with `Game::online` set: the player moves, breaks, places and
//! fights here, and what that changes goes to the server, which owns everything shared.
//! What the server sends comes in 20 times a second; creatures and other players glide
//! between those updates so they move smoothly.

use crate::skin::Skin;
use std::sync::Arc;
use crate::gameplay::{Boat, Game, Note, Screen};
use crate::mobs::{self, Mob, MobNote, Prop};
use crate::net::{self, Conn, Container, Down, State, Up, Welcome};
use crate::platform::Task;
use crate::save;
use crate::sound::{self, Sfx};
use crate::survival::GameMode;
use crate::world::World;
use macroquad::prelude::*;
use std::collections::{HashMap, VecDeque};

/// Another player.
pub struct Other {
    pub name: String,
    pub state: State,
    shown: Vec3,
    yaw: f32,
    pitch: f32,
    /// Worn unless they have a skin of their own: its shirt colour follows their name.
    plain: Arc<Skin>,
}

/// Something the main loop has to act on.
pub enum Event {
    Teleport(Vec3),
    Mode(GameMode),
    /// The connection ended, and why.
    Ended(String),
}

/// How joining is going, for the menu.
pub enum Joining {
    Wait(String, Option<f32>),
    Ready(Box<(World, save::Player)>),
    Failed(String),
}

type Opening = Task<Result<(World, save::Player), String>>;

pub struct Online {
    pub name: String,
    pub address: String,
    password: String,
    /// The player's own password for their name on this server.
    account: String,
    connecting: Option<Task<Result<Conn, String>>>,
    conn: Option<Conn>,
    pub welcome: Option<Welcome>,
    world: Vec<u8>,
    opening: Option<Opening>,
    /// What came after the world while it was still arriving, to apply once it is open.
    early: Vec<Down>,
    pub others: HashMap<u32, Other>,
    names: HashMap<u32, String>,
    /// The other players' skins, for those who have one.
    skins: HashMap<u32, Arc<Skin>>,
    /// Chat lines and when they came.
    pub chat: VecDeque<(String, f64)>,
    /// The line being typed, while the chat is open.
    pub typing: Option<String>,
    /// Where the server last said each creature, item and boat was.
    mob_to: HashMap<u32, (Vec3, f32)>,
    drop_to: HashMap<u32, Vec3>,
    boat_to: HashMap<u32, (Vec3, f32)>,
    /// Items asked for, and when.
    asked: HashMap<u32, f64>,
    since_state: f32,
    since_save: f32,
    /// The sign being written, sent when done.
    sign: Option<[i32; 3]>,
    heard: Vec<(Sfx, Vec3)>,
    /// The time of day the server last sent.
    pub time: Option<f32>,
}

/// A shirt colour for a name, the same every time.
pub fn colour_of(name: &str) -> [f32; 3] {
    const COLOURS: [[f32; 3]; 10] = [
        [0.85, 0.3, 0.3],
        [0.3, 0.55, 0.9],
        [0.35, 0.75, 0.35],
        [0.95, 0.75, 0.25],
        [0.7, 0.4, 0.85],
        [0.95, 0.5, 0.2],
        [0.3, 0.8, 0.8],
        [0.95, 0.5, 0.7],
        [0.55, 0.55, 0.6],
        [0.6, 0.85, 0.3],
    ];
    let h = name.bytes().fold(2_166_136_261u32, |h, b| (h ^ b.to_ascii_lowercase() as u32).wrapping_mul(16_777_619));
    COLOURS[h as usize % COLOURS.len()]
}

fn ease_angle(from: f32, to: f32, k: f32) -> f32 {
    let mut d = (to - from).rem_euclid(std::f32::consts::TAU);
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    }
    from + d * k
}

/// Sounds only the player themselves should hear.
fn private(s: Sfx) -> bool {
    matches!(s, Sfx::Click | Sfx::Pickup | Sfx::Bubbles | Sfx::Craft | Sfx::Mob(..))
}

impl Online {
    /// Starts connecting (on another thread). `password` is the server's, `account` the
    /// player's own for their name (the first join with a name sets it).
    pub fn connect(name: &str, address: &str, password: &str, account: &str) -> Online {
        let a = address.to_string();
        Online {
            name: name.into(),
            address: address.into(),
            password: password.into(),
            account: account.into(),
            connecting: Some(Task::spawn(move || Conn::connect(&a))),
            conn: None,
            welcome: None,
            world: vec![],
            opening: None,
            early: vec![],
            others: HashMap::new(),
            names: HashMap::new(),
            skins: HashMap::new(),
            chat: VecDeque::new(),
            typing: None,
            mob_to: HashMap::new(),
            drop_to: HashMap::new(),
            boat_to: HashMap::new(),
            asked: HashMap::new(),
            since_state: 0.0,
            since_save: 0.0,
            sign: None,
            heard: vec![],
            time: None,
        }
    }

    fn send(&self, m: &Up) {
        if let Some(c) = &self.conn {
            c.send(m);
        }
    }

    fn failed_reason(&self, why: String) -> String {
        why.to_uppercase()
    }

    /// Moves joining along; called every frame on the joining screen.
    pub fn joining(&mut self) -> Joining {
        if self.connecting.as_mut().is_some_and(|t| t.is_finished()) {
            match self.connecting.take().unwrap().join() {
                Some(Ok(c)) => {
                    c.send(&Up::Hello { protocol: net::PROTOCOL, name: self.name.clone(), password: self.password.clone(), account: self.account.clone() });
                    self.conn = Some(c);
                }
                Some(Err(e)) => return Joining::Failed(self.failed_reason(format!("could not connect: {e}"))),
                None => return Joining::Failed("COULD NOT CONNECT".into()),
            }
        }
        if self.connecting.is_some() {
            return Joining::Wait(format!("CONNECTING TO {}...", self.address.to_uppercase()), None);
        }
        if self.opening.as_mut().is_some_and(|t| t.is_finished()) {
            return match self.opening.take().unwrap().join() {
                Some(Ok(w)) => Joining::Ready(Box::new(w)),
                Some(Err(e)) => Joining::Failed(format!("THE WORLD COULD NOT BE READ: {e}").to_uppercase()),
                None => Joining::Failed("THE WORLD COULD NOT BE READ".into()),
            };
        }
        let Some(conn) = &mut self.conn else { return Joining::Failed("NOT CONNECTED".into()) };
        for f in conn.frames() {
            match Down::decode(&f) {
                Ok(Down::Welcome(w)) => self.welcome = Some(w),
                Ok(Down::WorldPart(b)) => self.world.extend_from_slice(&b),
                Ok(Down::Refused(why)) => return Joining::Failed(why),
                Ok(other) => self.early.push(other),
                Err(e) => return Joining::Failed(format!("BAD MESSAGE FROM THE SERVER: {e}").to_uppercase()),
            }
        }
        if let Some(why) = conn.closed.clone() {
            return Joining::Failed(self.failed_reason(why));
        }
        match &self.welcome {
            None => Joining::Wait("WAITING FOR THE SERVER...".into(), None),
            Some(w) if self.opening.is_none() && self.world.len() >= w.world as usize => {
                let bytes = std::mem::take(&mut self.world);
                self.opening = Some(Task::spawn(move || save::decode(&bytes).map(|(w, p, _)| (w, p))));
                Joining::Wait("OPENING THE WORLD...".into(), Some(1.0))
            }
            Some(_) if self.opening.is_some() => Joining::Wait("OPENING THE WORLD...".into(), Some(1.0)),
            Some(w) => Joining::Wait("DOWNLOADING THE WORLD...".into(), Some(self.world.len() as f32 / w.world.max(1) as f32)),
        }
    }

    /// The game has just opened the world: from now on it is a copy of the server's.
    pub fn enter(&mut self, game: &mut Game, skin: Option<&Skin>) {
        if let Some(s) = skin {
            self.send(&Up::Skin(s.to_bytes()));
        }
        game.online = true;
        game.mobs.online = true;
        game.mobs.clear();
        game.boats.clear();
        game.chests.clear();
        game.furnaces.clear();
        game.crops.clear();
        if let Some(w) = &self.welcome {
            game.mode = w.mode;
            game.set_difficulty(w.difficulty);
            game.keep_inventory = w.keep_inventory;
            self.say(&format!("CONNECTED TO {}", w.server.to_uppercase()));
        }
    }

    pub fn say(&mut self, text: &str) {
        self.chat.push_back((text.to_string(), get_time()));
        while self.chat.len() > 50 {
            self.chat.pop_front();
        }
    }

    /// Takes what the server sent: called at the start of each frame of play.
    pub fn poll(&mut self, world: &mut World, renderer: &mut dyn crate::Remesh, game: &mut Game, pos: Vec3) -> Vec<Event> {
        let mut events = vec![];
        let mut messages = std::mem::take(&mut self.early);
        if let Some(c) = &mut self.conn {
            for f in c.frames() {
                match Down::decode(&f) {
                    Ok(m) => messages.push(m),
                    Err(e) => events.push(Event::Ended(format!("BAD MESSAGE FROM THE SERVER: {e}").to_uppercase())),
                }
            }
            if let Some(why) = c.closed.clone() {
                events.push(Event::Ended(format!("DISCONNECTED: {why}").to_uppercase()));
            }
        }
        let mut changed = vec![];
        for m in messages {
            match m {
                Down::Blocks(list) => {
                    for (c, b) in list {
                        if world.set(c[0], c[1], c[2], b) {
                            changed.push(c);
                            if b.sign().is_none() {
                                game.signs.remove(&c);
                            }
                        }
                    }
                }
                Down::Snapshot(s) => self.snapshot(game, s),
                Down::Joined { id, name } => {
                    self.names.insert(id, name);
                }
                Down::Left(id) => {
                    self.names.remove(&id);
                    self.others.remove(&id);
                    self.skins.remove(&id);
                }
                Down::Skin { id, data } => {
                    if let Some(s) = Skin::from_bytes(&data) {
                        self.skins.insert(id, Arc::new(s));
                    }
                }
                Down::Chat(t) => self.say(&t),
                Down::Hurt { damage, from } => {
                    game.damage(damage, Some(from), pos.to_array());
                }
                Down::Give(stack) => {
                    sound::emit(Sfx::Pickup, None);
                    if let Some(left) = game.inv.add(stack) {
                        self.send(&Up::Drop { stack: left, pos: pos + vec3(0.0, 1.2, 0.0), vel: Vec3::ZERO, delay: 2.0 });
                    }
                }
                Down::Opened(c, k) => {
                    match k {
                        Container::Chest(slots) => {
                            game.chests.insert(c, slots);
                            sound::emit(Sfx::ChestOpen, Some(vec3(c[0] as f32 + 0.5, c[1] as f32 + 0.5, c[2] as f32 + 0.5)));
                            game.open(Screen::Chest(c));
                        }
                        Container::Furnace(f) => {
                            game.furnaces.insert(c, f);
                            game.open(Screen::Furnace(c));
                        }
                    }
                }
                Down::Sign(c, lines) => {
                    game.signs.insert(c, lines);
                }
                Down::Mode(m) => events.push(Event::Mode(m)),
                Down::Rules { difficulty, keep_inventory } => {
                    game.set_difficulty(difficulty);
                    game.keep_inventory = keep_inventory;
                }
                Down::Sound(s, p) => self.heard.push((s, p)),
                Down::Teleport(p) => events.push(Event::Teleport(p)),
                Down::List(names) => self.say(&format!("ONLINE: {}", names.join(", "))),
                Down::Refused(why) => events.push(Event::Ended(why)),
                Down::Welcome(_) | Down::WorldPart(_) => {}
            }
        }
        if !changed.is_empty() {
            crate::rebuild(world, renderer, &changed);
        }
        // What the server changed is not news to send back.
        world.changes.clear();
        events
    }

    fn snapshot(&mut self, game: &mut Game, s: net::Snapshot) {
        self.time = Some(s.time);
        // Creatures: the ones still near keep their place in the list (a hit aimed at one
        // stays on it), new ones appear, the rest go.
        self.mob_to.clear();
        for v in &s.mobs {
            self.mob_to.insert(v.id, (v.pos, v.yaw));
        }
        game.mobs.list.retain(|m| self.mob_to.contains_key(&m.id));
        for v in s.mobs {
            match game.mobs.list.iter_mut().find(|m| m.id == v.id) {
                Some(m) => {
                    m.stride = v.stride;
                    m.health = v.health;
                    m.burning = v.burning;
                    if v.hurt && m.hurt <= 0.0 {
                        m.hurt = 0.3;
                    }
                }
                None => {
                    let mut m = Mob::new(v.kind, v.pos, v.yaw);
                    (m.id, m.health, m.stride, m.burning) = (v.id, v.health, v.stride, v.burning);
                    game.mobs.list.push(m);
                }
            }
        }
        self.drop_to = s.drops.iter().map(|d| (d.id, d.pos)).collect();
        let mut drops: Vec<mobs::Drop> = vec![];
        for v in s.drops {
            let (pos, age) = game.mobs.drops.iter().find(|d| d.id == v.id).map_or((v.pos, 0.0), |d| (d.pos, d.age));
            drops.push(mobs::Drop { id: v.id, stack: v.stack, pos, vel: Vec3::ZERO, age, delay: if v.ready { 0.0 } else { 1.0 } });
        }
        game.mobs.drops = drops;
        game.mobs.arrows = s.arrows.iter().map(|(p, v)| mobs::Arrow { pos: *p, vel: *v, by_player: false, age: 0.0 }).collect();
        // Boats, except the one being ridden here, which this game moves.
        let mine = game.riding.and_then(|i| game.boats.get(i)).map(|b| b.id);
        self.boat_to = s.boats.iter().map(|b| (b.id, (b.pos, b.yaw))).collect();
        let boat_to = &self.boat_to;
        game.boats.retain(|b| Some(b.id) == mine || boat_to.contains_key(&b.id));
        // The ridden boat may have moved in the list.
        game.riding = mine.and_then(|id| game.boats.iter().position(|b| b.id == id));
        for v in s.boats {
            if Some(v.id) == mine {
                continue;
            }
            match game.boats.iter_mut().find(|b| b.id == v.id) {
                Some(b) => {
                    if v.shake && b.shake <= 0.0 {
                        b.shake = 0.3;
                    }
                }
                None => {
                    let mut b = Boat::new(v.pos, v.yaw);
                    (b.id, b.held) = (v.id, true);
                    game.boats.push(b);
                }
            }
        }
        // Other players.
        let seen: Vec<u32> = s.players.iter().map(|p| p.0).collect();
        self.others.retain(|id, _| seen.contains(id));
        for (id, st) in s.players {
            let name = self.names.get(&id).cloned().unwrap_or_else(|| "?".into());
            let o = self.others.entry(id).or_insert_with(|| Other { plain: Arc::new(Skin::plain(colour_of(&name))), name: name.clone(), state: st, shown: st.pos, yaw: st.yaw, pitch: st.pitch });
            o.state = st;
            if o.name != name {
                (o.name, o.plain) = (name.clone(), Arc::new(Skin::plain(colour_of(&name))));
            }
        }
    }

    /// Sends what the player did this frame, and moves the copies along. Called after the
    /// game's update.
    #[allow(clippy::too_many_arguments)]
    pub fn after(&mut self, world: &mut World, game: &mut Game, record: impl Fn(&Game) -> save::Player, state: State, dt: f32) {
        let pos = state.pos;
        // Blocks this game changed.
        let mut cells = std::mem::take(&mut world.changes);
        cells.sort();
        cells.dedup();
        if !cells.is_empty() {
            for chunk in cells.chunks(4096) {
                self.send(&Up::Blocks(chunk.iter().map(|c| (*c, world.get(c[0], c[1], c[2]))).collect()));
            }
        }
        for n in std::mem::take(&mut game.mobs.notes) {
            self.send(&match n {
                MobNote::Hit { id, damage, from } => Up::HitMob { id, damage, from },
                MobNote::Drop { stack, pos, vel, delay } => Up::Drop { stack, pos, vel, delay },
                MobNote::Shoot { from, vel } => Up::Shoot { from, vel },
            });
        }
        for n in std::mem::take(&mut game.notes) {
            match n {
                Note::Open(c) => self.send(&Up::Open(c)),
                Note::Close(c) => {
                    if let Some(slots) = game.chests.remove(&c) {
                        self.send(&Up::Close(c, Container::Chest(slots)));
                    } else if let Some(f) = game.furnaces.remove(&c) {
                        self.send(&Up::Close(c, Container::Furnace(f)));
                    }
                }
                Note::PlaceBoat(p, yaw) => self.send(&Up::PlaceBoat(p, yaw)),
                Note::HitBoat(id) => self.send(&Up::HitBoat(id)),
            }
        }
        // A sign finished.
        if let Some(c) = self.sign {
            if game.sign_edit.map(|e| e.0) != Some(c) {
                if let Some(lines) = game.signs.get(&c) {
                    self.send(&Up::Sign(c, lines.clone()));
                }
            }
        }
        self.sign = game.sign_edit.map(|e| e.0);
        // Items lying close are asked for; the server says who gets them.
        let now = get_time();
        self.asked.retain(|_, t| now - *t < 1.0);
        if game.survival() && !game.dead {
            for d in &game.mobs.drops {
                let close = (d.pos - (pos + vec3(0.0, 0.6, 0.0))).length() < 1.6;
                if close && d.delay <= 0.0 && !self.asked.contains_key(&d.id) {
                    let mut room = game.inv.clone();
                    if room.add(d.stack).map_or(true, |left| left.count < d.stack.count) {
                        self.asked.insert(d.id, now);
                        self.send(&Up::Pickup(d.id));
                    }
                }
            }
        }
        self.since_state += dt.max(get_frame_time().min(0.1));
        if self.since_state >= 0.05 {
            self.since_state = 0.0;
            self.send(&Up::State(state));
        }
        self.since_save += get_frame_time().min(0.1);
        if self.since_save >= 10.0 {
            self.since_save = 0.0;
            self.send(&Up::Save(net::encode_record(&record(game))));
        }
        // Everything glides towards where the server last said it was.
        let frame = get_frame_time().min(0.1);
        let k = 1.0 - (-frame * 14.0).exp();
        for m in &mut game.mobs.list {
            if let Some((to, yaw)) = self.mob_to.get(&m.id) {
                m.pos = if (*to - m.pos).length() > 8.0 { *to } else { m.pos + (*to - m.pos) * k };
                m.yaw = ease_angle(m.yaw, *yaw, k);
            }
            m.hurt = (m.hurt - frame).max(0.0);
        }
        for d in &mut game.mobs.drops {
            if let Some(to) = self.drop_to.get(&d.id) {
                d.pos = if (*to - d.pos).length() > 8.0 { *to } else { d.pos + (*to - d.pos) * k };
            }
            d.age += frame;
        }
        for a in &mut game.mobs.arrows {
            if a.vel != Vec3::ZERO {
                a.pos += a.vel * frame;
            }
        }
        let riding = game.riding;
        for (i, b) in game.boats.iter_mut().enumerate() {
            if Some(i) == riding {
                b.held = false;
                continue;
            }
            b.held = true;
            if let Some((to, yaw)) = self.boat_to.get(&b.id) {
                b.pos = if (*to - b.pos).length() > 8.0 { *to } else { b.pos + (*to - b.pos) * k };
                b.yaw = ease_angle(b.yaw, *yaw, k);
            }
            b.shake = (b.shake - frame).max(0.0);
        }
        for o in self.others.values_mut() {
            let to = o.state.pos;
            o.shown = if (to - o.shown).length() > 8.0 { to } else { o.shown + (to - o.shown) * k };
            o.yaw = ease_angle(o.yaw, o.state.yaw, k);
            o.pitch += (o.state.pitch - o.pitch) * k;
        }
        // This player's sounds go to the others; theirs and the server's play here.
        let mine = sound::drain();
        for (s, at) in mine.iter().filter(|(s, _)| !private(*s)).take(12) {
            self.send(&Up::Sound(*s, at.unwrap_or(pos)));
        }
        for (s, at) in mine {
            sound::emit(s, at);
        }
        for (s, p) in self.heard.drain(..) {
            sound::emit(s, Some(p));
        }
    }

    /// Other players to draw, except one the camera at `eye` is inside of.
    pub fn props(&self, eye: Vec3) -> Vec<Prop> {
        let mut out = vec![];
        let inside = |o: &Other| vec2(o.shown.x - eye.x, o.shown.z - eye.z).length() < 0.6 && (eye.y - o.shown.y).abs() < 2.0;
        for (id, o) in self.others.iter().filter(|(_, o)| !o.state.dead && !inside(o)) {
            out.extend(mobs::person_props(o.shown, o.yaw, o.pitch, o.state.stride, o.state.held, o.state.hurt, o.state.boat.is_some(), self.skins.get(id).unwrap_or(&o.plain)));
        }
        out
    }

    /// The other player a ray hits first within `reach`, and how far along.
    pub fn player_ray(&self, eye: Vec3, look: Vec3, reach: f32) -> Option<(u32, f32)> {
        self.others
            .iter()
            .filter(|(_, o)| !o.state.dead)
            .filter_map(|(id, o)| mobs::ray_box(eye, look, o.shown - vec3(0.3, 0.0, 0.3), o.shown + vec3(0.3, 1.8, 0.3), reach).map(|t| (*id, t)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub fn hit_player(&self, id: u32, damage: f32) {
        self.send(&Up::HitPlayer { id, damage });
    }

    /// Sends the typed line: chat, or a command starting with /.
    pub fn send_chat(&mut self, text: &str) {
        let t = net::clean_chat(text);
        if !t.is_empty() {
            self.send(&Up::Chat(t));
        }
    }

    /// Leaves the server, saving this player's record there first.
    pub fn leave(&mut self, record: Option<save::Player>) {
        if let (Some(c), Some(r)) = (&self.conn, record) {
            c.send(&Up::Save(net::encode_record(&r)));
        }
        if let Some(c) = &mut self.conn {
            c.close();
        }
        self.conn = None;
    }

    /// Names above the other players' heads, when nothing is in the way.
    pub fn draw_names(&self, world: &World, mvp: Mat4, eye: Vec3, screen: Vec2) {
        for o in self.others.values().filter(|o| !o.state.dead) {
            let top = o.shown + vec3(0.0, if o.state.boat.is_some() { 1.55 } else { 2.1 }, 0.0);
            let to = top - eye;
            let dist = to.length();
            if dist > 64.0 || dist < 0.5 {
                continue;
            }
            if world.raycast(eye.to_array(), (to / dist).to_array(), dist).is_some() {
                continue;
            }
            let c = mvp * top.extend(1.0);
            if c.w <= 0.05 {
                continue;
            }
            let p = vec2((c.x / c.w + 1.0) / 2.0 * screen.x, (1.0 - c.y / c.w) / 2.0 * screen.y);
            let size = (screen.y * 0.5 / dist).clamp(screen.y * 0.018, screen.y * 0.04);
            let m = measure_text(&o.name, None, size as u16, 1.0);
            draw_rectangle(p.x - m.width / 2.0 - size * 0.2, p.y - size * 0.85, m.width + size * 0.4, size * 1.1, Color::new(0.0, 0.0, 0.0, 0.45));
            draw_text(&o.name, p.x - m.width / 2.0, p.y, size, WHITE);
        }
    }

    /// Recent chat at the bottom left; all of it, and the line being typed, while typing.
    pub fn draw_chat(&self, screen: Vec2) {
        let now = get_time();
        let size = (screen.y * 0.032).max(12.0);
        let x = screen.y * 0.02;
        let mut y = screen.y * 0.78;
        if let Some(t) = &self.typing {
            let cursor = if (now * 2.0) as i64 % 2 == 0 { "_" } else { "" };
            let text = format!("> {t}{cursor}");
            draw_rectangle(0.0, y - size, screen.x * 0.6, size * 1.35, Color::new(0.0, 0.0, 0.0, 0.6));
            draw_text(&text, x, y, size, WHITE);
            y -= size * 1.45;
            let mut names: Vec<&str> = self.names.values().map(|s| s.as_str()).collect();
            names.sort_unstable();
            let list = format!("ONLINE: {}{}{}", self.name, if names.is_empty() { "" } else { ", " }, names.join(", "));
            let m = measure_text(&list, None, size as u16, 1.0);
            draw_rectangle(screen.x - m.width - x * 2.0, screen.y * 0.02, m.width + x * 1.5, size * 1.4, Color::new(0.0, 0.0, 0.0, 0.5));
            draw_text(&list, screen.x - m.width - x * 1.25, screen.y * 0.02 + size, size, WHITE);
        }
        let typing = self.typing.is_some();
        let shown: Vec<&(String, f64)> = self.chat.iter().rev().filter(|(_, t)| typing || now - t < 10.0).take(if typing { 12 } else { 6 }).collect();
        for (text, t) in shown {
            let fade = if typing { 1.0 } else { ((10.0 - (now - t)) as f32).clamp(0.0, 1.0) };
            let m = measure_text(text, None, size as u16, 1.0);
            draw_rectangle(0.0, y - size, m.width + x * 2.0, size * 1.3, Color::new(0.0, 0.0, 0.0, 0.4 * fade));
            draw_text(text, x, y, size, Color::new(1.0, 1.0, 1.0, fade));
            y -= size * 1.3;
        }
    }
}

impl Drop for Online {
    fn drop(&mut self) {
        self.leave(None);
    }
}
