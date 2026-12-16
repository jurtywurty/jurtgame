//! The jurtgame server: one world shared by everyone connected to it.
//!
//! This is the `jurtgame-server` program, separate from the game: it keeps its files in
//! the folder it runs in, or the one given after `--dir`.
//!
//! The server keeps the world and everything in it that is shared: blocks, flowing water
//! and lava, growing crops, creatures, items on the ground, arrows, chests, furnaces,
//! signs, boats and the time of day. Each player's game moves its own player and sends what
//! they do; the server checks it, applies it and tells the others. A chest or furnace is
//! held by one player at a time while it is open.
//!
//! Files: `server.txt` (the settings, written with notes the first time), `<world>.vgs`
//! (the world, in the same format as saved games), `players/<name>.dat` (where each player
//! was and what they had, and `<name>.pw`, the password for that name if it has one) and
//! `banned.txt`. A `web` folder, if there is one, holds the browser version of the game,
//! which the server then serves to browsers on the same port players connect to.

use crate::crypto;
use crate::gameplay::{Boat, Game};
use crate::items::{Item, Thing};
use crate::light;
use crate::net::{self, BoatView, Conn, Container, Down, DropView, MobView, Snapshot, State, Up, Welcome};
use crate::save;
use crate::sound::{self, Sfx};
use crate::survival::{Difficulty, GameMode, Stack, SurvivalSave, CHEST_SLOTS, SIGN_LINE};
use crate::webserve;
use crate::world::{Block, World, WorldSize, WorldType, CHUNK};
use macroquad::prelude::{vec2, vec3, Vec2, Vec3};
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TICK: f32 = 0.05;
/// How far around a player creatures, items and boats are sent.
const VIEW: f32 = 96.0;
const HEAR: f32 = 32.0;
/// Seconds without a word from a player before they count as gone.
const TIMEOUT: f32 = 30.0;
/// Snapshots wait while this much is still queued for a player (the world, at first).
const BUSY: usize = 1 << 19;

// Settings ---------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub name: String,
    pub motd: String,
    pub port: u16,
    pub max_players: usize,
    pub password: String,
    /// Players must set a password for their name when they first join.
    pub require_name_password: bool,
    /// The game mode of players who have not been given one of their own.
    pub mode: GameMode,
    pub difficulty: Difficulty,
    pub keep_inventory: bool,
    pub monsters: bool,
    pub pvp: bool,
    /// Seconds in a day; 0 stops the time of day.
    pub day: f32,
    pub world: String,
    pub world_type: WorldType,
    pub world_size: WorldSize,
    pub seed: Option<u32>,
    pub autosave_minutes: f32,
    pub ops: Vec<String>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            name: "jurtgame server".into(),
            motd: "Welcome!".into(),
            port: net::DEFAULT_PORT,
            max_players: 8,
            password: String::new(),
            require_name_password: false,
            mode: GameMode::Survival,
            difficulty: Difficulty::Normal,
            keep_inventory: false,
            monsters: true,
            pvp: true,
            day: 300.0,
            world: "world".into(),
            world_type: WorldType::Inland,
            world_size: WorldSize::Medium,
            seed: None,
            autosave_minutes: 5.0,
            ops: vec![],
        }
    }
}

fn on_off(v: bool) -> &'static str {
    if v {
        "true"
    } else {
        "false"
    }
}

impl Config {
    /// Reads `server.txt`. Unknown names and bad values are reported and left at their
    /// defaults.
    pub fn from_text(text: &str) -> (Config, Vec<String>) {
        let mut c = Config::default();
        let mut problems = vec![];
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                problems.push(format!("server.txt line {}: expected name=value", n + 1));
                continue;
            };
            let (k, v) = (k.trim().to_lowercase(), v.trim());
            let flag = |v: &str| match v.to_lowercase().as_str() {
                "true" | "on" | "yes" | "1" => Some(true),
                "false" | "off" | "no" | "0" => Some(false),
                _ => None,
            };
            let ok = match k.as_str() {
                "name" => {
                    c.name = v.chars().take(40).collect();
                    true
                }
                "motd" => {
                    c.motd = v.chars().take(100).collect();
                    true
                }
                "port" => v.parse().map(|p| c.port = p).is_ok(),
                "max_players" => v.parse::<usize>().ok().filter(|n| (1..=64).contains(n)).map(|n| c.max_players = n).is_some(),
                "password" => {
                    c.password = v.into();
                    true
                }
                "require_name_password" => flag(v).map(|f| c.require_name_password = f).is_some(),
                "gamemode" => parse_mode(v).map(|m| c.mode = m).is_some(),
                "difficulty" => Difficulty::parse(v).map(|d| c.difficulty = d).is_some(),
                "keep_inventory" => flag(v).map(|f| c.keep_inventory = f).is_some(),
                "monsters" => flag(v).map(|f| c.monsters = f).is_some(),
                "pvp" => flag(v).map(|f| c.pvp = f).is_some(),
                "day_length" => v.parse::<f32>().ok().filter(|d| *d == 0.0 || (10.0..=86_400.0).contains(d)).map(|d| c.day = d).is_some(),
                "world" => {
                    let ok = !v.is_empty() && v.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
                    if ok {
                        c.world = v.into();
                    }
                    ok
                }
                "world_type" => WorldType::ALL.iter().find(|t| t.name().eq_ignore_ascii_case(v)).map(|t| c.world_type = *t).is_some(),
                "world_size" => WorldSize::ALL.iter().find(|s| s.name().eq_ignore_ascii_case(v)).map(|s| c.world_size = *s).is_some(),
                "seed" => {
                    if v.eq_ignore_ascii_case("random") || v.is_empty() {
                        c.seed = None;
                        true
                    } else {
                        v.parse().map(|s| c.seed = Some(s)).is_ok()
                    }
                }
                "autosave_minutes" => v.parse::<f32>().ok().filter(|m| *m >= 0.0).map(|m| c.autosave_minutes = m).is_some(),
                "ops" => {
                    c.ops = v.split(',').map(|s| s.trim().to_string()).filter(|s| net::valid_name(s)).collect();
                    true
                }
                _ => {
                    problems.push(format!("server.txt line {}: unknown setting {k}", n + 1));
                    continue;
                }
            };
            if !ok {
                problems.push(format!("server.txt line {}: bad value for {k}: {v}", n + 1));
            }
        }
        (c, problems)
    }

    /// The part of `server.txt` for the settings newer than the file may be.
    fn rules_text(&self) -> String {
        format!(
            "# peaceful (no monsters), easy, normal or hard\n\
             difficulty={}\n\
             # Players keep what they carry when they die.\n\
             keep_inventory={}\n",
            self.difficulty.name().to_lowercase(),
            on_off(self.keep_inventory),
        )
    }

    pub fn to_text(&self) -> String {
        format!(
            "# jurtgame server settings: one name=value a line; lines starting with # are notes.\n\
             # The server reads this when it starts.\n\
             \n\
             # Shown in the list of players and when someone joins.\n\
             name={}\n\
             motd={}\n\
             # The port players connect to (they type address:port when it is not {}).\n\
             port={}\n\
             max_players={}\n\
             # Leave empty to let anyone in.\n\
             password={}\n\
             # Players can lock their name with a password of their own (typed when they join\n\
             # the first time, or later with /password). With this on, they must.\n\
             require_name_password={}\n\
             # survival or creative: for players not given a mode of their own\n\
             gamemode={}\n\
             {}\
             # Monsters at night and in dark caves.\n\
             monsters={}\n\
             # Players can hurt each other.\n\
             pvp={}\n\
             # Seconds from one sunrise to the next; 0 stops the time of day.\n\
             day_length={}\n\
             \n\
             # The world is the file <world>.vgs in this folder. If there is none yet, a new\n\
             # one is made from the three settings after it.\n\
             world={}\n\
             # inland, island, floating or flat\n\
             world_type={}\n\
             # small (256 blocks across), medium (512) or large (1024)\n\
             world_size={}\n\
             # a number, or random\n\
             seed={}\n\
             \n\
             # How often the world is saved; 0 saves only when the server stops.\n\
             autosave_minutes={}\n\
             # Players who may use commands in the chat, separated by commas.\n\
             ops={}\n",
            self.name,
            self.motd,
            net::DEFAULT_PORT,
            self.port,
            self.max_players,
            self.password,
            on_off(self.require_name_password),
            self.mode.name().to_lowercase(),
            self.rules_text(),
            on_off(self.monsters),
            on_off(self.pvp),
            self.day,
            self.world,
            self.world_type.name().to_lowercase(),
            self.world_size.name().to_lowercase(),
            self.seed.map_or("random".to_string(), |s| s.to_string()),
            self.autosave_minutes,
            self.ops.join(","),
        )
    }
}

fn parse_mode(v: &str) -> Option<GameMode> {
    match v.to_lowercase().as_str() {
        "survival" | "s" | "0" => Some(GameMode::Survival),
        "creative" | "c" | "1" => Some(GameMode::Creative),
        _ => None,
    }
}

// The server ---------------------------------------------------------------------------------

struct Client {
    id: u32,
    conn: Conn,
    /// Empty until they said hello.
    name: String,
    joined: bool,
    state: State,
    mode: GameMode,
    /// Their latest record, written to `players/` when they leave and on saves.
    record: Option<Vec<u8>>,
    /// Their skin, to show the others; taken once.
    skin: Option<Vec<u8>>,
    heard: Instant,
    /// Leaving: no more messages are taken from them.
    leaving: Option<String>,
}

pub struct Server {
    pub config: Config,
    dir: PathBuf,
    world: World,
    game: Game,
    spawn: [f32; 3],
    time: f32,
    clients: Vec<Client>,
    listener: TcpListener,
    banned: Vec<String>,
    /// Chests and furnaces open, and who has them.
    locks: HashMap<[i32; 3], u32>,
    since_save: f32,
    stop: Arc<AtomicBool>,
    /// Light of chunks, for monster spawning, kept until the chunk changes.
    light: std::cell::RefCell<HashMap<usize, (u32, Arc<light::Region>)>>,
    /// Connections being worked out on their own threads (see `webserve`), and the ones
    /// that turned out to be players.
    arrivals: Receiver<(Conn, std::net::SocketAddr)>,
    arrivals_tx: Sender<(Conn, std::net::SocketAddr)>,
    pending: Arc<AtomicUsize>,
    /// Wrong passwords tried for each name lately, and when the last was.
    tries: HashMap<String, (u32, Instant)>,
}

/// Wrong passwords for one name before it is locked for a while.
const TRIES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);
/// Connections being sorted out at once, at most.
const PENDING: usize = 64;

fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn log(text: &str) {
    let s = now_secs() % 86_400;
    println!("[{:02}:{:02}:{:02}] {text}", s / 3600, s / 60 % 60, s % 60);
}

impl Server {
    /// Opens the port and loads the world (or makes it). `dir` holds the server's files.
    pub fn start(config: Config, dir: &Path, listener: Option<TcpListener>) -> Result<Server, String> {
        std::fs::create_dir_all(dir.join("players")).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
        let listener = match listener {
            Some(l) => l,
            None => open_port(config.port)?,
        };
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let file = dir.join(format!("{}.vgs", config.world));
        let (world, game, time) = match std::fs::read(&file) {
            Ok(bytes) => {
                let (world, p, meta) = save::decode(&bytes).map_err(|e| format!("{} could not be read: {e}", file.display()))?;
                log(&format!("Loaded {} ({} x {} {}, seed {})", file.display(), meta.width, meta.depth, meta.kind.name().to_lowercase(), meta.seed));
                let game = Game::from_save(&p.survival, meta.seed as u64 ^ now_secs());
                (world, game, p.time)
            }
            Err(_) => {
                let seed = config.seed.unwrap_or_else(|| (now_secs() as u32).wrapping_mul(2_654_435_761) ^ std::process::id());
                let side = config.world_size.side();
                log(&format!("Making a new {} {} world, seed {seed}...", config.world_size.name().to_lowercase(), config.world_type.name().to_lowercase()));
                let world = World::generate(seed, config.world_type, side, side);
                let spawn = crate::spawn_point(&world);
                let mut game = Game::from_save(&SurvivalSave::new(config.mode, spawn), seed as u64 | 1);
                game.mobs.populate(&world, Vec3::from(spawn));
                (world, game, 0.3)
            }
        };
        let spawn = crate::spawn_point(&world);
        let banned = std::fs::read_to_string(dir.join("banned.txt")).unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        let (arrivals_tx, arrivals) = channel();
        let mut s = Server {
            config,
            dir: dir.to_path_buf(),
            world,
            game,
            spawn,
            time,
            clients: vec![],
            listener,
            banned,
            locks: HashMap::new(),
            since_save: 0.0,
            stop: Arc::new(AtomicBool::new(false)),
            light: Default::default(),
            arrivals,
            arrivals_tx,
            pending: Arc::new(AtomicUsize::new(0)),
            tries: HashMap::new(),
        };
        s.game.mode = s.config.mode;
        s.game.set_difficulty(s.config.difficulty);
        s.game.keep_inventory = s.config.keep_inventory;
        s.world.changes.clear();
        s.save_world();
        Ok(s)
    }

    /// Set to stop the server (it saves first).
    pub fn stopper(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Runs until stopped. `console` brings typed commands.
    pub fn run(mut self, console: Option<Receiver<String>>) {
        let port = self.listener.local_addr().map_or(self.config.port, |a| a.port());
        log(&format!("{} is open on port {port} for up to {} players", self.config.name, self.config.max_players));
        let mut next = Instant::now();
        while !self.stop.load(Ordering::Relaxed) {
            self.accept();
            for i in 0..self.clients.len() {
                self.receive(i);
            }
            if let Some(c) = &console {
                while let Ok(line) = c.try_recv() {
                    for reply in self.command(&line, None) {
                        log(&reply);
                    }
                }
            }
            self.simulate(TICK);
            self.send_snapshots();
            self.drop_leavers();
            self.since_save += TICK;
            if self.config.autosave_minutes > 0.0 && self.since_save >= self.config.autosave_minutes * 60.0 {
                self.save_all();
            }
            next += Duration::from_secs_f32(TICK);
            let now = Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            } else if now - next > Duration::from_secs(1) {
                // Far behind (a slow save, a sleeping computer): do not try to catch up.
                next = now;
            }
        }
        for c in &mut self.clients {
            c.conn.send_down(&Down::Refused("THE SERVER STOPPED".into()));
        }
        self.save_all();
        // Let the goodbyes go out.
        std::thread::sleep(Duration::from_millis(200));
        log("Server stopped");
    }

    fn accept(&mut self) {
        while let Ok((stream, addr)) = self.listener.accept() {
            if self.pending.load(Ordering::Relaxed) >= PENDING {
                log(&format!("Too many connections starting at once: turned {addr} away"));
                continue;
            }
            self.pending.fetch_add(1, Ordering::Relaxed);
            let (tx, pending, web, name) = (self.arrivals_tx.clone(), self.pending.clone(), self.dir.join("web"), self.config.name.clone());
            let started = std::thread::Builder::new().name("net-accept".into()).spawn(move || {
                // Players come back through `arrivals`; a browser that only wanted a file
                // has had it by now.
                if let Some(conn) = webserve::accept(stream, &web, &name) {
                    let _ = tx.send((conn, addr));
                }
                pending.fetch_sub(1, Ordering::Relaxed);
            });
            if started.is_err() {
                self.pending.fetch_sub(1, Ordering::Relaxed);
            }
        }
        while let Ok((conn, addr)) = self.arrivals.try_recv() {
            log(&format!("Connection from {addr}"));
            self.clients.push(Client {
                id: crate::mobs::next_id(),
                conn,
                name: String::new(),
                joined: false,
                state: State { pos: Vec3::from(self.spawn), ..Default::default() },
                mode: self.config.mode,
                record: None,
                skin: None,
                heard: Instant::now(),
                leaving: None,
            });
        }
    }

    fn send_to(&self, i: usize, m: &Down) {
        self.clients[i].conn.send_down(m);
    }

    /// To every player in the game, except `but`.
    fn broadcast(&self, m: &Down, but: Option<usize>) {
        let frame = m.encode();
        for (i, c) in self.clients.iter().enumerate() {
            if c.joined && c.leaving.is_none() && Some(i) != but {
                c.conn.send_raw(frame.clone());
            }
        }
    }

    fn say(&self, text: &str) {
        log(text);
        self.broadcast(&Down::Chat(text.into()), None);
    }

    fn refuse(&mut self, i: usize, why: &str) {
        let c = &mut self.clients[i];
        c.conn.send_down(&Down::Refused(why.into()));
        c.leaving = Some(why.into());
    }

    fn index_of(&self, id: u32) -> Option<usize> {
        self.clients.iter().position(|c| c.id == id && c.joined)
    }

    fn named(&self, name: &str) -> Option<usize> {
        self.clients.iter().position(|c| c.joined && c.name.eq_ignore_ascii_case(name))
    }

    fn receive(&mut self, i: usize) {
        if self.clients[i].leaving.is_some() {
            return;
        }
        let frames = self.clients[i].conn.frames();
        if !frames.is_empty() {
            self.clients[i].heard = Instant::now();
        }
        for f in frames {
            match Up::decode(&f) {
                Ok(m) => self.handle(i, m),
                Err(e) => {
                    log(&format!("Bad message from {}: {e}", self.clients[i].name));
                    self.refuse(i, "BAD MESSAGE");
                }
            }
            if self.clients[i].leaving.is_some() {
                return;
            }
        }
        if let Some(why) = self.clients[i].conn.closed.clone() {
            self.clients[i].leaving = Some(why);
        } else if self.clients[i].heard.elapsed().as_secs_f32() > TIMEOUT {
            self.refuse(i, "TIMED OUT");
        }
    }

    fn handle(&mut self, i: usize, m: Up) {
        if !self.clients[i].joined {
            match m {
                Up::Hello { protocol, name, password, account } => self.hello(i, protocol, name, password, account),
                _ => self.refuse(i, "SAY HELLO FIRST"),
            }
            return;
        }
        let me = &self.clients[i];
        let (id, pos, survival) = (me.id, me.state.pos, me.mode == GameMode::Survival);
        // What players do happens near them; anything else is a mistake or a cheat.
        let near = |p: Vec3, r: f32| (p - pos).length() < r;
        match m {
            Up::Hello { .. } => {}
            Up::State(s) => {
                self.clients[i].state = s;
                if let Some((boat, p, yaw)) = s.boat {
                    if let Some(b) = self.game.boats.iter_mut().find(|b| b.id == boat) {
                        (b.pos, b.yaw, b.held) = (p, yaw, true);
                    }
                }
            }
            Up::Blocks(list) => {
                let mut done = vec![];
                for (c, b) in list.into_iter().take(4096) {
                    if !near(vec3(c[0] as f32, c[1] as f32, c[2] as f32), 64.0) {
                        continue;
                    }
                    if self.change_block(c, b) {
                        done.push((c, b));
                    }
                }
                if !done.is_empty() {
                    self.broadcast(&Down::Blocks(done), Some(i));
                }
            }
            Up::Drop { stack, pos: p, vel, delay } => {
                if near(p, 8.0) && self.game.mobs.drops.len() < 2000 {
                    self.game.mobs.drop_item(stack, p, vel.clamp_length_max(20.0), delay);
                }
            }
            Up::Pickup(drop) => {
                let at = self.game.mobs.drops.iter().position(|d| d.id == drop && d.delay <= 0.0 && (d.pos - (pos + vec3(0.0, 0.6, 0.0))).length() < 2.5);
                if let Some(at) = at {
                    let d = self.game.mobs.drops.swap_remove(at);
                    self.send_to(i, &Down::Give(d.stack));
                }
            }
            Up::HitMob { id: mob, damage, from } => {
                if let Some(at) = self.game.mobs.list.iter().position(|m| m.id == mob && near(m.pos, 10.0)) {
                    let before = self.game.mobs.drops.len();
                    self.game.mobs.hurt(at, damage.clamp(0.0, 1000.0), from);
                    if !survival {
                        // Creative players do not collect anything.
                        self.game.mobs.drops.truncate(before);
                    }
                }
            }
            Up::Shoot { from, vel } => {
                if near(from, 4.0) && self.game.mobs.arrows.len() < 500 {
                    self.game.mobs.shoot(from, vel.clamp_length_max(80.0), true);
                }
            }
            Up::HitPlayer { id: other, damage } => {
                if let Some(o) = self.index_of(other) {
                    let target = &self.clients[o];
                    if self.config.pvp && survival && target.mode == GameMode::Survival && near(target.state.pos, 8.0) {
                        self.send_to(o, &Down::Hurt { damage: damage.clamp(0.0, 20.0), from: pos });
                    }
                }
            }
            Up::Open(c) => {
                let b = self.world.get(c[0], c[1], c[2]);
                if !matches!(b, Block::Chest | Block::Furnace) {
                    return;
                }
                if let Some(who) = self.locks.get(&c).filter(|w| **w != id) {
                    let name = self.index_of(*who).map_or("SOMEONE".to_string(), |o| self.clients[o].name.clone());
                    self.send_to(i, &Down::Chat(format!("{name} IS USING THAT {}", if b == Block::Chest { "CHEST" } else { "FURNACE" })));
                    return;
                }
                self.locks.insert(c, id);
                let k = if b == Block::Chest {
                    Container::Chest(self.game.chests.entry(c).or_insert_with(|| vec![None; CHEST_SLOTS]).clone())
                } else {
                    Container::Furnace(*self.game.furnaces.entry(c).or_default())
                };
                self.send_to(i, &Down::Opened(c, k));
            }
            Up::Close(c, k) => {
                if self.locks.get(&c) != Some(&id) {
                    return;
                }
                self.locks.remove(&c);
                let b = self.world.get(c[0], c[1], c[2]);
                match k {
                    Container::Chest(mut slots) if b == Block::Chest => {
                        slots.resize(CHEST_SLOTS, None);
                        self.game.chests.insert(c, slots);
                    }
                    Container::Furnace(f) if b == Block::Furnace => {
                        self.game.furnaces.insert(c, f);
                    }
                    // Broken while open: what was inside falls out.
                    Container::Chest(slots) => self.game.mobs.scatter(slots.into_iter().flatten().collect(), centre(c)),
                    Container::Furnace(mut f) => self.game.mobs.scatter(f.take_all(), centre(c)),
                }
            }
            Up::Sign(c, lines) => {
                if self.world.get(c[0], c[1], c[2]).sign().is_some() && near(centre(c), 16.0) {
                    let lines = lines.map(|l| l.chars().filter(|ch| ch.is_ascii_graphic() || *ch == ' ').take(SIGN_LINE).collect::<String>());
                    self.game.signs.insert(c, lines.clone());
                    self.broadcast(&Down::Sign(c, lines), Some(i));
                }
            }
            Up::PlaceBoat(p, yaw) => {
                if near(p, 10.0) && self.game.boats.len() < 200 {
                    self.game.boats.push(Boat::new(p, yaw));
                }
            }
            Up::HitBoat(boat) => {
                if let Some(at) = self.game.boats.iter().position(|b| b.id == boat && near(b.pos, 10.0)) {
                    let b = &mut self.game.boats[at];
                    b.hits += 1;
                    b.shake = 0.3;
                    let broke = b.hits >= 3 || !survival;
                    let p = b.pos;
                    sound::emit(if broke { Sfx::Break(sound::Material::Wood) } else { Sfx::Dig(sound::Material::Wood) }, Some(p));
                    if broke {
                        self.game.boats.remove(at);
                        if survival {
                            self.game.mobs.scatter(vec![Stack::one(Item::Thing(Thing::Boat))], p + vec3(0.0, 0.5, 0.0));
                        }
                    }
                }
            }
            Up::Chat(text) => {
                let text = net::clean_chat(&text);
                if let Some(cmd) = text.strip_prefix('/') {
                    let mut words = cmd.split_whitespace();
                    if words.next().is_some_and(|w| w.eq_ignore_ascii_case("password")) {
                        // Kept out of the log and out of everyone's chat.
                        let reply = self.change_password(i, &words.collect::<Vec<_>>());
                        self.send_to(i, &Down::Chat(reply));
                        return;
                    }
                    let name = self.clients[i].name.clone();
                    let anyone = matches!(cmd.split_whitespace().next(), Some("list" | "seed"));
                    let replies = if anyone || self.is_op(&name) { self.command(cmd, Some(i)) } else { vec!["ONLY OPS CAN USE COMMANDS (TRY /list)".into()] };
                    log(&format!("{name} used /{cmd}"));
                    for r in replies {
                        if i < self.clients.len() {
                            self.send_to(i, &Down::Chat(r));
                        }
                    }
                } else if !text.is_empty() {
                    let name = self.clients[i].name.clone();
                    self.say(&format!("<{name}> {text}"));
                }
            }
            Up::Sound(sfx, p) => {
                if near(p, 16.0) {
                    let frame = Down::Sound(sfx, p).encode();
                    for (j, c) in self.clients.iter().enumerate() {
                        if j != i && c.joined && (c.state.pos - p).length() < HEAR {
                            c.conn.send_raw(frame.clone());
                        }
                    }
                }
            }
            Up::Skin(data) => {
                if self.clients[i].skin.is_none() && crate::skin::Skin::from_bytes(&data).is_some() {
                    self.broadcast(&Down::Skin { id, data: data.clone() }, Some(i));
                    self.clients[i].skin = Some(data);
                }
            }
            Up::Save(bytes) => {
                if net::decode_record(&bytes).is_ok() {
                    self.clients[i].record = Some(bytes);
                }
            }
        }
    }

    fn is_op(&self, name: &str) -> bool {
        self.config.ops.iter().any(|o| o.eq_ignore_ascii_case(name))
    }

    fn hello(&mut self, i: usize, protocol: u16, name: String, password: String, account: String) {
        if protocol != net::PROTOCOL {
            let v = crate::VERSION;
            return self.refuse(i, &format!("THIS SERVER RUNS JURTGAME {v}: UPDATE YOUR GAME TO MATCH"));
        }
        if !net::valid_name(&name) {
            return self.refuse(i, "NAMES ARE 1 TO 16 LETTERS, DIGITS OR _");
        }
        if self.banned.iter().any(|b| b.eq_ignore_ascii_case(&name)) {
            return self.refuse(i, "YOU ARE BANNED FROM THIS SERVER");
        }
        if !self.config.password.is_empty() && password != self.config.password {
            return self.refuse(i, "WRONG PASSWORD");
        }
        // The name's own password: checked if it has one, set if it has none and one was
        // given.
        let new_account = match self.check_account(&name, &account) {
            Ok(new) => new,
            Err(why) => return self.refuse(i, &why),
        };
        if self.named(&name).is_some() {
            return self.refuse(i, "SOMEONE WITH THAT NAME IS ALREADY PLAYING");
        }
        if self.clients.iter().filter(|c| c.joined).count() >= self.config.max_players {
            return self.refuse(i, "THE SERVER IS FULL");
        }
        if new_account {
            if let Err(e) = self.set_account(&name, &account) {
                log(&format!("Could not save the password of {name}: {e}"));
                return self.refuse(i, "THE SERVER COULD NOT SAVE YOUR PASSWORD");
            }
            log(&format!("{name} set a password for their name"));
        }
        let mode = self.mode_of(&name);
        // Where they were last time, or a fresh start at the spawn point (beside anyone
        // standing on it).
        let record = std::fs::read(self.player_file(&name)).ok();
        let start = self.free_spot();
        let mut player = record.as_deref().and_then(|b| net::decode_record(b).ok()).unwrap_or_else(|| save::Player {
            pos: start,
            yaw: 0.0,
            pitch: -0.3,
            time: 0.0,
            hotbar: crate::DEFAULT_HOTBAR,
            selected: 0,
            survival: SurvivalSave::new(self.config.mode, self.spawn),
        });
        player.time = self.time;
        player.survival.mode = mode;
        player.survival.difficulty = self.config.difficulty;
        player.survival.keep_inventory = self.config.keep_inventory;
        let mut signs: Vec<_> = self.game.signs.iter().map(|(k, v)| (*k, v.clone())).collect();
        signs.sort_by_key(|s| s.0);
        player.survival.signs = signs;
        let bytes = save::encode(&self.world, &player, now_secs());
        let c = &mut self.clients[i];
        (c.name, c.joined, c.mode, c.record) = (name.clone(), true, mode, record);
        c.state = State { pos: Vec3::from(player.pos), yaw: player.yaw, pitch: player.pitch, ..Default::default() };
        let id = c.id;
        let welcome = Welcome {
            id,
            mode,
            server: self.config.name.clone(),
            motd: self.config.motd.clone(),
            pvp: self.config.pvp,
            difficulty: self.config.difficulty,
            keep_inventory: self.config.keep_inventory,
            day: self.config.day,
            world: bytes.len() as u32,
        };
        c.conn.send_down(&Down::Welcome(welcome));
        for piece in bytes.chunks(net::WORLD_PIECE) {
            c.conn.send_down(&Down::WorldPart(piece.to_vec()));
        }
        for o in self.clients.iter().filter(|o| o.joined && o.id != id) {
            self.clients[i].conn.send_down(&Down::Joined { id: o.id, name: o.name.clone() });
            if let Some(data) = &o.skin {
                self.clients[i].conn.send_down(&Down::Skin { id: o.id, data: data.clone() });
            }
        }
        self.broadcast(&Down::Joined { id, name: name.clone() }, Some(i));
        let addr = self.clients[i].conn.peer().map_or(String::new(), |a| format!(" from {a}"));
        log(&format!("{name} joined{addr} ({} KB of world sent)", bytes.len() / 1024));
        self.broadcast(&Down::Chat(format!("{name} JOINED THE GAME")), Some(i));
        if !self.config.motd.is_empty() {
            self.send_to(i, &Down::Chat(self.config.motd.clone()));
        }
        if new_account {
            self.send_to(i, &Down::Chat("YOUR NAME NOW HAS THAT PASSWORD ON THIS SERVER".into()));
        } else if !self.config.require_name_password && !self.account_file(&name).exists() {
            self.send_to(i, &Down::Chat("LOCK YOUR NAME WITH /password <new password>".into()));
        }
    }

    // Game modes of their own ----------------------------------------------------------------

    fn mode_file(&self, name: &str) -> PathBuf {
        self.dir.join("players").join(format!("{}.mode", name.to_lowercase()))
    }

    /// The mode given to `name`, if one was.
    fn own_mode(&self, name: &str) -> Option<GameMode> {
        parse_mode(std::fs::read_to_string(self.mode_file(name)).ok()?.trim())
    }

    fn mode_of(&self, name: &str) -> GameMode {
        self.own_mode(name).unwrap_or(self.config.mode)
    }

    fn switch_mode(&mut self, i: usize, mode: GameMode) {
        if self.clients[i].mode != mode {
            self.clients[i].mode = mode;
            self.send_to(i, &Down::Mode(mode));
            self.send_to(i, &Down::Chat(format!("YOU ARE NOW IN {}", mode.name())));
        }
    }

    /// Gives `name` a mode of their own, or with `None` the server's default again. They
    /// need not be online.
    fn give_mode(&mut self, name: &str, mode: Option<GameMode>) -> Result<(), String> {
        let file = self.mode_file(name);
        let done = match mode {
            Some(m) => write_file(&file, format!("{}\n", m.name().to_lowercase()).as_bytes()),
            None => std::fs::remove_file(&file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
        };
        done.map_err(|e| {
            log(&format!("Could not save the game mode of {name}: {e}"));
            "THE SERVER COULD NOT SAVE THAT".to_string()
        })?;
        if let Some(i) = self.named(name) {
            self.switch_mode(i, mode.unwrap_or(self.config.mode));
        }
        Ok(())
    }

    fn set_default_mode(&mut self, mode: GameMode) {
        self.config.mode = mode;
        self.game.mode = mode;
        self.write_config();
        for i in 0..self.clients.len() {
            if self.clients[i].joined && self.own_mode(&self.clients[i].name).is_none() {
                self.switch_mode(i, mode);
            }
        }
    }

    fn tell_rules(&self) {
        self.broadcast(&Down::Rules { difficulty: self.config.difficulty, keep_inventory: self.config.keep_inventory }, None);
    }

    // Passwords for names ---------------------------------------------------------------------

    fn account_file(&self, name: &str) -> PathBuf {
        self.dir.join("players").join(format!("{}.pw", name.to_lowercase()))
    }

    /// The salt and hash stored for `name`, if it has a password.
    fn read_account(&self, name: &str) -> Option<(Vec<u8>, Vec<u8>)> {
        let text = std::fs::read_to_string(self.account_file(name)).ok()?;
        let (salt, hash) = text.trim().split_once(':')?;
        Some((crypto::unhex(salt)?, crypto::unhex(hash)?))
    }

    fn set_account(&self, name: &str, password: &str) -> std::io::Result<()> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let seed = format!("{nanos}/{}/{}/{name}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let salt = &crypto::sha256(seed.as_bytes())[..16];
        let hash = crypto::stretch(salt, password);
        write_file(&self.account_file(name), format!("{}:{}\n", crypto::hex(salt), crypto::hex(&hash)).as_bytes())
    }

    /// Whether `password` is one the server accepts for a name.
    fn good_password(password: &str) -> Result<(), String> {
        if (4..=64).contains(&password.len()) && password.bytes().all(|b| b.is_ascii_graphic()) {
            Ok(())
        } else {
            Err("PASSWORDS ARE 4 TO 64 LETTERS, DIGITS OR SYMBOLS, WITHOUT SPACES".into())
        }
    }

    /// Lets `name` in with `typed`, or says why not. `Ok(true)` means the name had no
    /// password and `typed` is to become its password.
    fn check_account(&mut self, name: &str, typed: &str) -> Result<bool, String> {
        let key = name.to_lowercase();
        let Some((salt, hash)) = self.read_account(name) else {
            if typed.is_empty() {
                return if self.config.require_name_password { Err("THIS SERVER WANTS A PASSWORD FOR YOUR NAME: TYPE ONE IN YOUR PASSWORD FIELD".into()) } else { Ok(false) };
            }
            Self::good_password(typed)?;
            return Ok(true);
        };
        if self.tries.get(&key).is_some_and(|(n, last)| *n >= TRIES && last.elapsed() < LOCKOUT) {
            return Err("TOO MANY WRONG PASSWORDS FOR THAT NAME: WAIT A MINUTE".into());
        }
        if typed.is_empty() {
            return Err("THAT NAME HAS A PASSWORD: TYPE IT IN YOUR PASSWORD FIELD".into());
        }
        if crypto::same(&crypto::stretch(&salt, typed), &hash) {
            self.tries.remove(&key);
            return Ok(false);
        }
        let t = self.tries.entry(key).or_insert((0, Instant::now()));
        // Old mistakes are forgotten after a lockout's worth of quiet.
        if t.1.elapsed() >= LOCKOUT {
            t.0 = 0;
        }
        *t = (t.0 + 1, Instant::now());
        log(&format!("Wrong password for {name} ({} in a row)", t.0));
        Err("WRONG PASSWORD FOR THAT NAME".into())
    }

    /// `/password <new>` (a name without one) or `/password <old> <new>`, for the player
    /// at `i`. Not logged and not shown to anyone else.
    fn change_password(&mut self, i: usize, args: &[&str]) -> String {
        let name = self.clients[i].name.clone();
        let has = self.read_account(&name).is_some();
        let (old, new) = match (has, args) {
            (false, [new]) => ("", *new),
            (true, [old, new]) => (*old, *new),
            (false, _) => return "USE: /password <new password>".into(),
            (true, _) => return "USE: /password <old password> <new password>".into(),
        };
        if has {
            if let Err(e) = self.check_account(&name, old) {
                return e;
            }
        }
        if let Err(e) = Self::good_password(new) {
            return e;
        }
        match self.set_account(&name, new) {
            Ok(()) => {
                log(&format!("{name} {} their password", if has { "changed" } else { "set" }));
                "YOUR PASSWORD IS SET: YOU WILL NEED IT TO JOIN AS THIS NAME".into()
            }
            Err(e) => {
                log(&format!("Could not save the password of {name}: {e}"));
                "THE SERVER COULD NOT SAVE YOUR PASSWORD".into()
            }
        }
    }

    /// Standing room at or near the spawn point that no player is on.
    fn free_spot(&self) -> [f32; 3] {
        let [sx, _, sz] = self.spawn;
        for r in 0..6 {
            for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                if r == 0 && (dx, dz) != (0, 0) {
                    continue;
                }
                let (x, z) = ((sx + (dx * r * 2) as f32).floor() as i32, (sz + (dz * r * 2) as f32).floor() as i32);
                let top = self.world.height(x, z);
                if top < 0 || top + 3 >= crate::world::H || self.world.get(x, top, z).liquid().is_some() {
                    continue;
                }
                let p = [x as f32 + 0.5, top as f32 + 1.5, z as f32 + 0.5];
                let taken = self.clients.iter().any(|c| c.joined && vec2(c.state.pos.x - p[0], c.state.pos.z - p[2]).length() < 1.0);
                if !taken && !self.world.collides(p) {
                    return p;
                }
            }
        }
        self.spawn
    }

    fn player_file(&self, name: &str) -> PathBuf {
        self.dir.join("players").join(format!("{}.dat", name.to_lowercase()))
    }

    /// Applies one block a player changed. Containers broken spill out; signs broken go;
    /// planted crops start growing.
    fn change_block(&mut self, c: [i32; 3], b: Block) -> bool {
        let old = self.world.get(c[0], c[1], c[2]);
        if old == b || !self.world.set(c[0], c[1], c[2], b) {
            return false;
        }
        if old != b && !self.locks.contains_key(&c) {
            let mut spill = vec![];
            if let Some(v) = self.game.chests.remove(&c) {
                spill.extend(v.into_iter().flatten());
            }
            if let Some(mut f) = self.game.furnaces.remove(&c) {
                spill.extend(f.take_all());
            }
            if !spill.is_empty() {
                self.game.mobs.scatter(spill, centre(c));
            }
        }
        if old.sign().is_some() && b.sign().is_none() {
            self.game.signs.remove(&c);
        }
        if matches!(b, Block::Sapling | Block::WheatYoung | Block::WheatGrowing) && !self.game.crops.contains(&c) {
            self.game.crops.push(c);
        }
        true
    }

    fn light_at(&self, [x, y, z]: [i32; 3]) -> (u8, u8) {
        let (cx, cz) = (x.div_euclid(CHUNK), z.div_euclid(CHUNK));
        let Some(i) = self.world.chunk_index(cx, cz) else { return (15, 0) };
        let edits = self.world.edits()[i];
        let mut cache = self.light.borrow_mut();
        let region = match cache.get(&i) {
            Some((e, r)) if *e == edits => r.clone(),
            _ => {
                if cache.len() > 256 {
                    cache.clear();
                }
                let r = Arc::new(light::Region::new(&self.world.hood(cx, cz)));
                cache.insert(i, (edits, r.clone()));
                r
            }
        };
        region.get(x - cx * CHUNK, y, z - cz * CHUNK)
    }

    fn simulate(&mut self, dt: f32) {
        if self.config.day > 0.0 {
            self.time = (self.time + dt / self.config.day).rem_euclid(1.0);
        }
        let sun = crate::sky::at(self.time).sun.y;
        let players: Vec<(Vec3, bool)> =
            self.clients.iter().filter(|c| c.joined && c.leaving.is_none()).map(|c| (c.state.pos, c.mode == GameMode::Survival && !c.state.dead)).collect();
        // Liquids notice what changed since the last tick (players' blocks and their own
        // flowing), then flow; crops grow.
        self.game.liquids.notice(&mut self.world);
        self.game.flow(&mut self.world, &mut crate::NoRemesh, dt);
        let near_tree = players.first().map_or([-1e6; 3], |p| p.0.to_array());
        self.game.grow(&mut self.world, &mut crate::NoRemesh, dt, near_tree);
        let mut changed: Vec<[i32; 3]> = self.world.changes.clone();
        changed.sort();
        changed.dedup();
        for c in &changed {
            if !self.locks.contains_key(c) {
                let b = self.world.get(c[0], c[1], c[2]);
                if b != Block::Chest {
                    self.game.chests.remove(c);
                }
                if b != Block::Furnace {
                    self.game.furnaces.remove(c);
                }
            }
        }
        if !changed.is_empty() {
            let blocks = changed.iter().map(|c| (*c, self.world.get(c[0], c[1], c[2]))).collect();
            self.broadcast(&Down::Blocks(blocks), None);
        }
        // Creatures, items and arrows.
        if !players.is_empty() {
            let mut mobs = std::mem::take(&mut self.game.mobs);
            let report = mobs.update(&self.world, &players, dt, sun < -0.05, sun > 0.15, self.config.monsters, None, &|c| self.light_at(c));
            self.game.mobs = mobs;
            let ids: Vec<usize> = self.clients.iter().enumerate().filter(|(_, c)| c.joined && c.leaving.is_none()).map(|(i, _)| i).collect();
            for (who, damage, from) in report.hits {
                if let Some(i) = ids.get(who) {
                    self.send_to(*i, &Down::Hurt { damage, from });
                }
            }
        }
        let world = &self.world;
        self.game.mobs.drops.retain(|d| !matches!(world.get(d.pos.x.floor() as i32, d.pos.y.floor() as i32, d.pos.z.floor() as i32).liquid(), Some((crate::world::Liquid::Lava, _))));
        for (c, f) in self.game.furnaces.iter_mut() {
            if !self.locks.contains_key(c) {
                f.tick(dt);
            }
        }
        // Boats float and drift unless someone sits in them.
        let ridden: Vec<u32> = self.clients.iter().filter(|c| c.joined).filter_map(|c| c.state.boat.map(|b| b.0)).collect();
        for b in &mut self.game.boats {
            b.held = ridden.contains(&b.id);
        }
        self.game.riding = None;
        self.game.move_boats(&self.world, dt, Vec2::ZERO);
        // Sounds made here go to whoever is near enough to hear them.
        for (sfx, at) in sound::drain() {
            let Some(p) = at else { continue };
            let frame = Down::Sound(sfx, p).encode();
            for c in self.clients.iter().filter(|c| c.joined && (c.state.pos - p).length() < HEAR) {
                c.conn.send_raw(frame.clone());
            }
        }
    }

    fn send_snapshots(&mut self) {
        for (i, c) in self.clients.iter().enumerate() {
            if !c.joined || c.leaving.is_some() || c.conn.backlog() > BUSY {
                continue;
            }
            let p = c.state.pos;
            let close = |q: Vec3, r: f32| vec2(q.x - p.x, q.z - p.z).length() < r;
            let mobs = &self.game.mobs;
            let snap = Snapshot {
                time: self.time,
                mobs: mobs
                    .list
                    .iter()
                    .filter(|m| close(m.pos, VIEW))
                    .map(|m| MobView { id: m.id, kind: m.kind, pos: m.pos, yaw: m.yaw, stride: m.stride, health: m.health, hurt: m.hurt > 0.0, burning: m.burning })
                    .collect(),
                drops: mobs.drops.iter().filter(|d| close(d.pos, 64.0)).take(400).map(|d| DropView { id: d.id, stack: d.stack, pos: d.pos, ready: d.delay <= 0.0 }).collect(),
                arrows: mobs.arrows.iter().filter(|a| close(a.pos, 64.0)).take(200).map(|a| (a.pos, a.vel)).collect(),
                players: self.clients.iter().enumerate().filter(|(j, o)| *j != i && o.joined && close(o.state.pos, VIEW * 2.0)).map(|(_, o)| (o.id, o.state)).collect(),
                boats: self.game.boats.iter().filter(|b| close(b.pos, VIEW)).map(|b| BoatView { id: b.id, pos: b.pos, yaw: b.yaw, shake: b.shake > 0.0 }).collect(),
            };
            c.conn.send_down(&Down::Snapshot(snap));
        }
    }

    fn drop_leavers(&mut self) {
        let mut i = 0;
        while i < self.clients.len() {
            let Some(why) = self.clients[i].leaving.clone() else {
                i += 1;
                continue;
            };
            let mut c = self.clients.remove(i);
            if c.joined {
                if let Some(r) = &c.record {
                    if let Err(e) = write_file(&self.player_file(&c.name), r) {
                        log(&format!("Could not save {}: {e}", c.name));
                    }
                }
                // Whatever they had open closes as it was.
                self.locks.retain(|_, who| *who != c.id);
                log(&format!("{} left ({})", c.name, why.to_lowercase()));
                self.broadcast(&Down::Left(c.id), None);
                self.broadcast(&Down::Chat(format!("{} LEFT THE GAME", c.name)), None);
            }
            c.conn.close();
        }
    }

    fn save_world(&mut self) {
        let mut survival = self.game.to_save();
        survival.mode = self.config.mode;
        let p = save::Player { pos: self.spawn, yaw: 0.0, pitch: 0.0, time: self.time, hotbar: crate::DEFAULT_HOTBAR, selected: 0, survival };
        let file = self.dir.join(format!("{}.vgs", self.config.world));
        if let Err(e) = write_file(&file, &save::encode(&self.world, &p, now_secs())) {
            log(&format!("Could not save the world: {e}"));
        }
    }

    pub fn save_all(&mut self) {
        self.save_world();
        for c in self.clients.iter().filter(|c| c.joined) {
            if let Some(r) = &c.record {
                let _ = write_file(&self.player_file(&c.name), r);
            }
        }
        self.since_save = 0.0;
        log("Saved the world");
    }

    fn write_config(&self) {
        let _ = std::fs::write(self.dir.join("server.txt"), self.config.to_text());
    }

    /// Runs a command from the console (`from` is `None`) or an op's chat. Returns what to
    /// tell whoever typed it.
    pub fn command(&mut self, line: &str, from: Option<usize>) -> Vec<String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(cmd) = words.first().map(|w| w.trim_start_matches('/').to_lowercase()) else { return vec![] };
        let rest = |n: usize| words.get(n..).map_or(String::new(), |w| w.join(" "));
        let target = |s: &Server, n: usize| -> Result<Vec<usize>, String> {
            match words.get(n) {
                Some(name) => s.named(name).map(|i| vec![i]).ok_or_else(|| format!("{name} IS NOT ONLINE")),
                None => Ok(from.into_iter().collect()),
            }
        };
        let out = |s: &str| vec![s.to_string()];
        match cmd.as_str() {
            "help" | "?" => vec![
                "COMMANDS: list, say <text>, kick <name>, ban <name>, unban <name>".into(),
                "gamemode <survival|creative|default> [name], defaultgamemode <survival|creative>".into(),
                "difficulty <peaceful|easy|normal|hard>, keepinventory <on|off>".into(),
                "time <day|night|0-1>, tp <name> <name|x y z|~x ~y ~z>".into(),
                "summon <creature> [name], pvp <on|off>, monsters <on|off>, op <name>, deop <name>, seed, save, stop".into(),
                "resetpassword <name> (console only: frees a name whose password was forgotten); everyone can use /password".into(),
            ],
            "list" => {
                let names: Vec<String> = self.clients.iter().filter(|c| c.joined).map(|c| c.name.clone()).collect();
                out(&format!("{} OF {} PLAYERS ONLINE: {}", names.len(), self.config.max_players, names.join(", ")))
            }
            "say" => {
                let who = from.map_or("SERVER".to_string(), |i| self.clients[i].name.clone());
                self.say(&format!("[{who}] {}", net::clean_chat(&rest(1))));
                vec![]
            }
            "kick" | "ban" => {
                let Some(name) = words.get(1) else { return out(&format!("USE: {cmd} <name>")) };
                if cmd == "ban" && !self.banned.iter().any(|b| b.eq_ignore_ascii_case(name)) {
                    self.banned.push(name.to_string());
                    let _ = std::fs::write(self.dir.join("banned.txt"), self.banned.join("\n") + "\n");
                }
                if let Some(i) = self.named(name) {
                    self.refuse(i, if cmd == "ban" { "YOU WERE BANNED" } else { "YOU WERE KICKED" });
                }
                self.say(&format!("{name} WAS {}", if cmd == "ban" { "BANNED" } else { "KICKED" }));
                vec![]
            }
            "unban" => {
                let Some(name) = words.get(1) else { return out("USE: unban <name>") };
                self.banned.retain(|b| !b.eq_ignore_ascii_case(name));
                let _ = std::fs::write(self.dir.join("banned.txt"), self.banned.join("\n") + "\n");
                out(&format!("{name} MAY JOIN AGAIN"))
            }
            "gamemode" | "gm" => {
                let usage = "USE: gamemode <survival|creative|default> [name]";
                let word = words.get(1).map_or(String::new(), |w| w.to_lowercase());
                let mode = parse_mode(&word);
                if mode.is_none() && word != "default" {
                    return out(usage);
                }
                let name = match (words.get(2), from) {
                    (Some(n), _) if net::valid_name(n) => n.to_string(),
                    (Some(_), _) => return out(usage),
                    (None, Some(i)) => self.clients[i].name.clone(),
                    // From the console without a name: the server's default.
                    (None, None) => match mode {
                        Some(m) => {
                            self.set_default_mode(m);
                            return out(&format!("DEFAULT GAME MODE SET TO {}", m.name()));
                        }
                        None => return out(usage),
                    },
                };
                match self.give_mode(&name, mode) {
                    Ok(()) => out(&format!("{name} IS IN {}{}", self.mode_of(&name).name(), if mode.is_none() { " (THE DEFAULT)" } else { "" })),
                    Err(e) => vec![e],
                }
            }
            "defaultgamemode" => {
                let Some(mode) = words.get(1).and_then(|w| parse_mode(w)) else { return out("USE: defaultgamemode <survival|creative>") };
                self.set_default_mode(mode);
                out(&format!("DEFAULT GAME MODE SET TO {}", mode.name()))
            }
            "difficulty" => {
                let Some(word) = words.get(1) else { return out(&format!("DIFFICULTY: {}", self.config.difficulty.name())) };
                let Some(d) = Difficulty::parse(word) else { return out("USE: difficulty <peaceful|easy|normal|hard>") };
                self.config.difficulty = d;
                self.game.set_difficulty(d);
                if d == Difficulty::Peaceful {
                    self.game.mobs.list.retain(|m| !m.kind.hostile());
                }
                self.write_config();
                self.tell_rules();
                self.say(&format!("DIFFICULTY SET TO {}", d.name()));
                vec![]
            }
            "keepinventory" => {
                let v = match words.get(1).map(|w| w.to_lowercase()).as_deref() {
                    Some("on" | "true") => true,
                    Some("off" | "false") => false,
                    _ => return out("USE: keepinventory <on|off>"),
                };
                self.config.keep_inventory = v;
                self.game.keep_inventory = v;
                self.write_config();
                self.tell_rules();
                self.say(&format!("KEEP INVENTORY {}", if v { "ON" } else { "OFF" }));
                vec![]
            }
            "time" => {
                let t = match words.get(1).map(|w| w.to_lowercase()) {
                    Some(w) if w == "day" || w == "morning" => 0.3,
                    Some(w) if w == "noon" => 0.5,
                    Some(w) if w == "night" || w == "evening" => 0.8,
                    Some(w) if w == "midnight" => 0.0,
                    Some(w) => match w.parse::<f32>() {
                        Ok(v) if (0.0..=1.0).contains(&v) => v,
                        _ => return out("USE: time <day|noon|night|midnight|0-1>"),
                    },
                    None => return out(&format!("IT IS {}", crate::sky::clock(self.time))),
                };
                self.time = t;
                out(&format!("THE TIME IS NOW {}", crate::sky::clock(t)))
            }
            "tp" => {
                let who = match target(self, 1) {
                    Ok(v) if !v.is_empty() => v[0],
                    Ok(_) => return out("USE: tp <name> <name|x y z>"),
                    Err(e) => return vec![e],
                };
                let to = if words.len() >= 5 {
                    // A ~ counts from where they are now: "tp Bob ~ ~10 ~" lifts Bob 10 up.
                    let now = self.clients[who].state.pos;
                    let axis = |w: &str, from: f32| match w.strip_prefix('~') {
                        Some("") => Some(from),
                        Some(d) => d.parse::<f32>().ok().map(|d| from + d),
                        None => w.parse::<f32>().ok(),
                    };
                    match (axis(words[2], now.x), axis(words[3], now.y), axis(words[4], now.z)) {
                        (Some(x), Some(y), Some(z)) if x.is_finite() && y.is_finite() && z.is_finite() => vec3(x, y, z),
                        _ => return out("USE: tp <name> <x y z> (~ for where they are)"),
                    }
                } else {
                    match words.get(2).and_then(|n| self.named(n)) {
                        Some(o) => self.clients[o].state.pos,
                        None => return out("USE: tp <name> <name|x y z>"),
                    }
                };
                self.clients[who].state.pos = to;
                self.send_to(who, &Down::Teleport(to));
                out(&format!("MOVED {} TO {:.0} {:.0} {:.0}", self.clients[who].name, to.x, to.y, to.z))
            }
            "pvp" | "monsters" => {
                let v = match words.get(1).map(|w| w.to_lowercase()).as_deref() {
                    Some("on" | "true") => true,
                    Some("off" | "false") => false,
                    _ => return out(&format!("USE: {cmd} <on|off>")),
                };
                if cmd == "pvp" {
                    self.config.pvp = v;
                } else {
                    self.config.monsters = v;
                    if !v {
                        self.game.mobs.list.retain(|m| !m.kind.hostile());
                    }
                }
                self.write_config();
                self.say(&format!("{} {}", cmd.to_uppercase(), if v { "ON" } else { "OFF" }));
                vec![]
            }
            "resetpassword" => {
                let Some(name) = words.get(1).filter(|n| net::valid_name(n)) else { return out("USE: resetpassword <name>") };
                if from.is_some() {
                    return out("ONLY THE SERVER'S CONSOLE CAN DO THAT");
                }
                match std::fs::remove_file(self.account_file(name)) {
                    Ok(()) => {
                        self.tries.remove(&name.to_lowercase());
                        out(&format!("{name} HAS NO PASSWORD NOW: THE NEXT PLAYER TO JOIN WITH THAT NAME CAN SET ONE"))
                    }
                    Err(_) => out(&format!("{name} HAS NO PASSWORD")),
                }
            }
            "op" | "deop" => {
                let Some(name) = words.get(1).filter(|n| net::valid_name(n)) else { return out(&format!("USE: {cmd} <name>")) };
                self.config.ops.retain(|o| !o.eq_ignore_ascii_case(name));
                if cmd == "op" {
                    self.config.ops.push(name.to_string());
                }
                self.write_config();
                out(&format!("{name} {} USE COMMANDS", if cmd == "op" { "CAN NOW" } else { "CAN NO LONGER" }))
            }
            "summon" => {
                let Some(kind) = words.get(1).and_then(|w| crate::mobs::Kind::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(w))) else {
                    return out("USE: summon <pig|cow|chicken|sheep|zombie|skeleton|spider> [name]");
                };
                if kind.hostile() && self.config.difficulty == Difficulty::Peaceful {
                    return out("THERE ARE NO MONSTERS IN PEACEFUL");
                }
                let who = match target(self, 2) {
                    Ok(v) if !v.is_empty() => v[0],
                    Ok(_) => return out("USE: summon <creature> <name>"),
                    Err(e) => return vec![e],
                };
                let st = self.clients[who].state;
                // Three blocks in front of them, on top of whatever is there.
                let mut at = st.pos + vec3(st.yaw.cos() * 3.0, 0.1, st.yaw.sin() * 3.0);
                let (hw, h) = kind.size();
                for _ in 0..8 {
                    if !crate::mobs::box_hits(&self.world, at, hw, h) {
                        break;
                    }
                    at.y = at.y.floor() + 1.0;
                }
                self.game.mobs.list.push(crate::mobs::Mob::new(kind, at, st.yaw + std::f32::consts::PI));
                out(&format!("A {} APPEARS BY {}", kind.name().to_uppercase(), self.clients[who].name))
            }
            "seed" => out(&format!("SEED: {}", self.world.gen.seed)),
            "save" => {
                self.save_all();
                out("SAVED")
            }
            "stop" => {
                self.stop.store(true, Ordering::Relaxed);
                out("STOPPING")
            }
            _ => out(&format!("UNKNOWN COMMAND {cmd}: TRY help")),
        }
    }
}

fn open_port(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind(("0.0.0.0", port)).or_else(|_| TcpListener::bind(("::", port))).map_err(|e| format!("could not open port {port}: {e}"))
}

fn centre(c: [i32; 3]) -> Vec3 {
    vec3(c[0] as f32 + 0.5, c[1] as f32 + 0.5, c[2] as f32 + 0.5)
}

// Starting ---------------------------------------------------------------------------------

/// An address others on the same network can reach this computer at, found by asking the
/// system which way it would send to the internet (nothing is sent).
pub fn lan_address() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    Some(s.local_addr().ok()?.ip()).filter(|ip| !ip.is_unspecified())
}

/// The `jurtgame-server` program: `jurtgame-server [--dir FOLDER]`, a server in a terminal,
/// with typed commands.
pub fn run_dedicated(args: &[String]) {
    let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dir" => match it.next() {
                Some(d) => dir = PathBuf::from(d),
                None => return eprintln!("--dir needs a folder"),
            },
            "--help" | "-h" => {
                println!("jurtgame-server {}\n\nUsage: jurtgame-server [--dir FOLDER]\n\nThe settings are in server.txt in the folder (made the first time). Type help\nwhile it runs for the commands.", crate::VERSION);
                return;
            }
            other => return eprintln!("unknown option {other} (try --help)"),
        }
    }
    let _ = std::fs::create_dir_all(&dir);
    let cfg_file = dir.join("server.txt");
    let config = match std::fs::read_to_string(&cfg_file) {
        Ok(text) => {
            let (c, problems) = Config::from_text(&text);
            for p in problems {
                log(&p);
            }
            // A file from an older version: add the new settings to it, keeping the rest.
            let has = |name: &str| text.lines().any(|l| l.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(name)));
            if !has("difficulty") && !has("keep_inventory") {
                match std::fs::write(&cfg_file, format!("{}\n\n{}", text.trim_end(), c.rules_text())) {
                    Ok(()) => log("Added difficulty and keep_inventory to server.txt"),
                    Err(e) => log(&format!("Could not add to {}: {e}", cfg_file.display())),
                }
            }
            c
        }
        Err(_) => {
            let c = Config::default();
            match std::fs::write(&cfg_file, c.to_text()) {
                Ok(()) => log(&format!("Wrote the settings to {}: change them there and start again", cfg_file.display())),
                Err(e) => log(&format!("Could not write {}: {e}", cfg_file.display())),
            }
            c
        }
    };
    log(&format!("jurtgame-server {} in {}", crate::VERSION, dir.display()));
    let server = match Server::start(config, &dir, None) {
        Ok(s) => s,
        Err(e) => {
            log(&format!("The server could not start: {e}"));
            std::process::exit(1);
        }
    };
    if let Some(ip) = lan_address() {
        log(&format!("Players on this network can join at {ip}{}", if server.config.port == net::DEFAULT_PORT { String::new() } else { format!(":{}", server.config.port) }));
    }
    if dir.join("web").join("index.html").exists() {
        log(&format!("The browser version is served from the web folder: players open http://this-address:{}", server.config.port));
    } else {
        log("There is no web folder, so the browser version is not served (see the README).");
    }
    log("Players elsewhere need the port forwarded on your router. Type help for the commands.");
    // Typed commands come from a thread that waits on the terminal; Ctrl+C stops it too.
    let (tx, rx) = std::sync::mpsc::channel();
    let stop = server.stopper();
    std::thread::spawn(move || {
        let mut line = String::new();
        loop {
            line.clear();
            match std::io::stdin().read_line(&mut line) {
                // No terminal (a service): commands are not available.
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send(line.trim().to_string()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    console::on_interrupt(stop);
    server.run(Some(rx));
}

/// Ctrl+C and stop requests from the system.
mod console {
    #[allow(unused_imports)]
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    static STOP: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();

    /// Ctrl+C saves and stops instead of killing the server mid-save.
    #[cfg(unix)]
    pub fn on_interrupt(stop: Arc<AtomicBool>) {
        extern "C" fn handler(_: i32) {
            if let Some(s) = STOP.get() {
                if s.swap(true, Ordering::Relaxed) {
                    // A second Ctrl+C means now.
                    std::process::exit(130);
                }
            }
        }
        extern "C" {
            fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
        }
        let _ = STOP.set(stop);
        unsafe {
            signal(2, handler);
            signal(15, handler);
        }
    }

    #[cfg(windows)]
    pub fn on_interrupt(stop: Arc<AtomicBool>) {
        extern "system" fn handler(_: u32) -> i32 {
            if let Some(s) = STOP.get() {
                s.store(true, Ordering::Relaxed);
            }
            // Handled: the server stops by itself after saving.
            1
        }
        extern "system" {
            fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
        }
        let _ = STOP.set(stop);
        unsafe {
            SetConsoleCtrlHandler(handler, 1);
        }
    }

    #[cfg(not(any(unix, windows)))]
    pub fn on_interrupt(_: Arc<AtomicBool>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test player: the connection and what came in but was not looked at yet.
    struct Peer(Conn, std::collections::VecDeque<Down>);

    impl Peer {
        fn connect(port: u16) -> Peer {
            Peer(Conn::connect(&format!("127.0.0.1:{port}")).unwrap(), Default::default())
        }
        fn send(&self, m: &Up) {
            self.0.send(m);
        }
        /// Messages from the server until one matches, for up to five seconds.
        fn wait(&mut self, what: &str, mut ok: impl FnMut(&Down) -> bool) -> Down {
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                while let Some(m) = self.1.pop_front() {
                    if ok(&m) {
                        return m;
                    }
                }
                assert!(Instant::now() < end, "no {what}");
                assert!(self.0.closed.is_none(), "closed while waiting for {what}: {:?}", self.0.closed);
                for f in self.0.frames() {
                    self.1.push_back(Down::decode(&f).expect("a good message"));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// Joins as `name` (with no password of its own): the welcome, and the world as it
    /// arrived.
    fn join(port: u16, name: &str) -> (Peer, Welcome, World, save::Player) {
        join_with(port, name, "").expect("let in")
    }

    /// Joins as `name` with `account` as the password for it, or says why not.
    fn join_with(port: u16, name: &str, account: &str) -> Result<(Peer, Welcome, World, save::Player), String> {
        let mut c = Peer::connect(port);
        c.send(&Up::Hello { protocol: net::PROTOCOL, name: name.into(), password: String::new(), account: account.into() });
        let first = c.wait("welcome or refusal", |m| matches!(m, Down::Welcome(_) | Down::Refused(_)));
        let Down::Welcome(w) = first else {
            let Down::Refused(why) = first else { unreachable!() };
            return Err(why);
        };
        let mut bytes = vec![];
        while bytes.len() < w.world as usize {
            if let Down::WorldPart(b) = c.wait("world", |m| matches!(m, Down::WorldPart(_))) {
                bytes.extend(b);
            }
        }
        let (world, p, _) = save::decode(&bytes).unwrap();
        Ok((c, w, world, p))
    }

    /// A small flat server on a free port: the port, how to stop it, and its folder.
    fn test_server(tag: &str, config: Config) -> (u16, Arc<AtomicBool>, std::thread::JoinHandle<()>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("jurtgame-{tag}-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let config = Config { world_type: WorldType::Flat, world_size: WorldSize::Small, seed: Some(7), monsters: false, ..config };
        let server = Server::start(config, &dir, Some(listener)).unwrap();
        let stop = server.stopper();
        (port, stop, std::thread::spawn(move || server.run(None)), dir)
    }

    #[test]
    fn a_name_can_be_locked_with_a_password() {
        let (port, stop, thread, dir) = test_server("accounts", Config::default());
        // The first join with a name and a password sets it.
        let (mut alice, ..) = join_with(port, "Alice", "hunter22").expect("sets the password");
        alice.wait("the note", |m| matches!(m, Down::Chat(t) if t.contains("NOW HAS THAT PASSWORD")));
        // Never stored as typed.
        let stored = std::fs::read_to_string(dir.join("players/alice.pw")).unwrap();
        assert!(!stored.contains("hunter22") && stored.contains(':'), "{stored}");
        // Bob is in the game while Alice's password is changed in the chat: only she hears.
        let (mut bob, ..) = join(port, "Bob");
        alice.send(&Up::Chat("/password hunter22 better-one".into()));
        alice.wait("the reply", |m| matches!(m, Down::Chat(t) if t.contains("YOUR PASSWORD IS SET")));
        alice.send(&Up::Chat("/password wrong newer-one".into()));
        alice.wait("the refusal", |m| matches!(m, Down::Chat(t) if t == "WRONG PASSWORD FOR THAT NAME"));
        alice.send(&Up::Chat("hello".into()));
        // Everything Bob heard after joining is the join and the hello, nothing of the passwords.
        let seen = bob.wait("hello", |m| matches!(m, Down::Chat(t) if t == "<Alice> hello"));
        assert!(matches!(seen, Down::Chat(_)));
        assert!(bob.1.iter().all(|m| !matches!(m, Down::Chat(t) if t.contains("better") || t.contains("hunter"))));
        drop(alice);
        bob.wait("Alice leaving", |m| matches!(m, Down::Left(_)));
        // Anyone arriving as Alice needs the password, whatever the case of the name.
        for (name, typed, says) in [("Alice", "", "HAS A PASSWORD"), ("alice", "hunter22", "WRONG PASSWORD"), ("ALICE", "nope-nope", "WRONG PASSWORD")] {
            let why = join_with(port, name, typed).err().unwrap_or_else(|| panic!("{name} with {typed:?} got in"));
            assert!(why.contains(says), "{why}");
        }
        // The new password works.
        let (alice, ..) = join_with(port, "alice", "better-one").expect("the right password");
        drop(alice);
        // A name with no password stays open, and a password must be a reasonable one.
        join_with(port, "Carol", "").expect("Carol has no password");
        let why = join_with(port, "Dave", "a b").err().expect("spaces are not allowed");
        assert!(why.contains("PASSWORDS ARE"), "{why}");
        let why = join_with(port, "Erin", "abc").err().expect("too short");
        assert!(why.contains("PASSWORDS ARE"), "{why}");
        // Five wrong guesses lock the name for a while, even for the right password.
        for _ in 0..5 {
            join_with(port, "Alice", "guess-guess").err().expect("wrong");
        }
        let why = join_with(port, "Alice", "better-one").err().expect("locked out");
        assert!(why.contains("TOO MANY"), "{why}");
        stop.store(true, Ordering::Relaxed);
        thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn game_modes_and_rules_can_be_changed() {
        let config = Config { ops: vec!["Alice".into()], ..Default::default() };
        let (port, stop, thread, dir) = test_server("rules", config);
        let (mut alice, w, ..) = join(port, "Alice");
        assert_eq!((w.mode, w.difficulty, w.keep_inventory), (GameMode::Survival, Difficulty::Normal, false));
        let (mut bob, ..) = join(port, "Bob");
        // An op gives Bob a mode of his own, and changes the rules.
        alice.send(&Up::Chat("/gamemode creative bob".into()));
        bob.wait("creative", |m| matches!(m, Down::Mode(GameMode::Creative)));
        alice.send(&Up::Chat("/difficulty hard".into()));
        bob.wait("hard", |m| matches!(m, Down::Rules { difficulty: Difficulty::Hard, .. }));
        alice.send(&Up::Chat("/keepinventory on".into()));
        bob.wait("keep", |m| matches!(m, Down::Rules { keep_inventory: true, .. }));
        let saved = std::fs::read_to_string(dir.join("server.txt")).unwrap();
        let (saved, problems) = Config::from_text(&saved);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!((saved.difficulty, saved.keep_inventory), (Difficulty::Hard, true));
        // Someone who is not online can be given one too.
        alice.send(&Up::Chat("/gamemode creative Carol".into()));
        alice.wait("done", |m| matches!(m, Down::Chat(t) if t == "Carol IS IN CREATIVE"));
        let (_carol, w, _, p) = join(port, "Carol");
        assert_eq!((w.mode, p.survival.mode, w.difficulty, p.survival.keep_inventory), (GameMode::Creative, GameMode::Creative, Difficulty::Hard, true));
        // His own mode stays when he comes back and when the default changes.
        drop(bob);
        alice.wait("Bob leaving", |m| matches!(m, Down::Left(_)));
        let (mut bob, w, ..) = join(port, "Bob");
        assert_eq!(w.mode, GameMode::Creative);
        alice.send(&Up::Chat("/defaultgamemode creative".into()));
        alice.wait("creative", |m| matches!(m, Down::Mode(GameMode::Creative)));
        alice.send(&Up::Chat("/gamemode default bob".into()));
        alice.send(&Up::Chat("/defaultgamemode survival".into()));
        bob.wait("survival again", |m| matches!(m, Down::Mode(GameMode::Survival)));
        stop.store(true, Ordering::Relaxed);
        thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_server_can_insist_on_passwords_for_names() {
        let (port, stop, thread, dir) = test_server("required", Config { require_name_password: true, ..Default::default() });
        let why = join_with(port, "Alice", "").err().expect("wants a password");
        assert!(why.contains("WANTS A PASSWORD"), "{why}");
        join_with(port, "Alice", "long-enough").expect("sets one");
        stop.store(true, Ordering::Relaxed);
        thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn players_share_one_world() {
        let (port, stop, thread, dir) = test_server("server", Config { max_players: 2, ..Default::default() });

        let (mut a, welcome, world, me) = join(port, "Alice");
        assert_eq!((welcome.mode, world.width()), (GameMode::Survival, 256));
        let (mut b, _, _, bob) = join(port, "Bob");
        assert!(vec2(bob.pos[0] - me.pos[0], bob.pos[2] - me.pos[2]).length() > 1.0, "new players do not land on each other");
        a.wait("Bob joining", |m| matches!(m, Down::Joined { name, .. } if name == "Bob"));
        // A third is turned away: the server is full, and the name is taken anyway.
        let mut c = Peer::connect(port);
        c.send(&Up::Hello { protocol: net::PROTOCOL, name: "alice".into(), password: String::new(), account: String::new() });
        assert!(matches!(c.wait("refusal", |m| matches!(m, Down::Refused(_))), Down::Refused(why) if why.contains("NAME")));

        // Alice moves; Bob sees her in his snapshots.
        let at = Vec3::from(me.pos);
        a.send(&Up::State(State { pos: at + vec3(1.0, 0.0, 0.0), ..Default::default() }));
        b.wait("Alice in a snapshot", |m| matches!(m, Down::Snapshot(s) if s.players.iter().any(|p| (p.1.pos - at).x > 0.9)));

        // A block Alice places reaches Bob; a chest she places and opens is hers until closed.
        let cell = [at.x as i32 + 2, at.y as i32 + 2, at.z as i32];
        let chest = [cell[0], cell[1], cell[2] + 2];
        a.send(&Up::Blocks(vec![(cell, Block::Gold), (chest, Block::Chest)]));
        b.wait("the gold", |m| matches!(m, Down::Blocks(v) if v.contains(&(cell, Block::Gold))));
        a.send(&Up::Open(chest));
        let Down::Opened(_, Container::Chest(mut slots)) = a.wait("the chest", |m| matches!(m, Down::Opened(..))) else { panic!("not a chest") };
        b.send(&Up::Open(chest));
        b.wait("being told it is in use", |m| matches!(m, Down::Chat(t) if t.contains("Alice IS USING")));
        slots[3] = Some(Stack::new(Item::Thing(Thing::Apple), 5));
        a.send(&Up::Close(chest, Container::Chest(slots)));
        b.send(&Up::Open(chest));
        let Down::Opened(_, Container::Chest(slots)) = b.wait("the chest", |m| matches!(m, Down::Opened(..))) else { panic!("not a chest") };
        assert!(slots[3].is_some_and(|s| s.count == 5));
        b.send(&Up::Close(chest, Container::Chest(slots)));

        // Something Alice drops, Bob can pick up.
        a.send(&Up::Drop { stack: Stack::new(Item::Thing(Thing::Stick), 2), pos: at + vec3(0.0, 0.5, 0.0), vel: Vec3::ZERO, delay: 0.0 });
        let Down::Snapshot(s) = b.wait("the stick", |m| matches!(m, Down::Snapshot(s) if s.drops.iter().any(|d| d.ready && d.stack.item == Item::Thing(Thing::Stick)))) else { unreachable!() };
        let stick = s.drops.iter().find(|d| d.stack.item == Item::Thing(Thing::Stick)).unwrap();
        b.send(&Up::State(State { pos: stick.pos, ..Default::default() }));
        b.send(&Up::Pickup(stick.id));
        b.wait("the stick", |m| matches!(m, Down::Give(s) if s.count == 2));

        // Animals are about; one Bob kills is gone for everyone and leaves its loot.
        let Down::Snapshot(s) = b.wait("animals", |m| matches!(m, Down::Snapshot(s) if !s.mobs.is_empty())) else { unreachable!() };
        let pig = s.mobs[0];
        b.send(&Up::State(State { pos: pig.pos + vec3(1.0, 0.0, 0.0), ..Default::default() }));
        b.send(&Up::HitMob { id: pig.id, damage: 100.0, from: pig.pos + vec3(1.0, 0.0, 0.0) });
        b.wait("its cry", |m| matches!(m, Down::Sound(Sfx::Mob(_, sound::Voice::Death), _)));
        b.wait("it gone", |m| matches!(m, Down::Snapshot(s) if s.mobs.iter().all(|m| m.id != pig.id) && s.drops.iter().any(|d| (d.pos - pig.pos).length() < 4.0)));

        // Chat goes to everyone; commands are for ops only.
        b.send(&Up::Chat("hi".into()));
        a.wait("chat", |m| matches!(m, Down::Chat(t) if t == "<Bob> hi"));
        b.send(&Up::Chat("/stop".into()));
        b.wait("no", |m| matches!(m, Down::Chat(t) if t.contains("ONLY OPS")));

        // Leaving saves where the player was; stopping saves the world with the chest.
        let mut record = me.clone();
        record.pos = [10.0, 80.0, 10.0];
        a.send(&Up::Save(net::encode_record(&record)));
        // Leaving as the game does: what is queued goes out first.
        drop(a);
        b.wait("Alice leaving", |m| matches!(m, Down::Left(_)));
        stop.store(true, Ordering::Relaxed);
        thread.join().unwrap();
        let (saved, p, _) = save::decode(&std::fs::read(dir.join("world.vgs")).unwrap()).unwrap();
        assert_eq!(saved.get(cell[0], cell[1], cell[2]), Block::Gold);
        assert!(p.survival.chests.iter().any(|(c, s)| *c == chest && s[3].is_some()));
        let alice = net::decode_record(&std::fs::read(dir.join("players").join("alice.dat")).unwrap()).unwrap();
        assert_eq!(alice.pos, [10.0, 80.0, 10.0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_read_back_what_was_written() {
        let mut c = Config::default();
        (c.max_players, c.mode, c.pvp, c.world_type, c.world_size, c.seed, c.ops, c.day) =
            (20, GameMode::Creative, false, WorldType::Island, WorldSize::Large, Some(42), vec!["jurt".into()], 0.0);
        let (back, problems) = Config::from_text(&c.to_text());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(back, c);
        let (d, problems) = Config::from_text("max_players=0\nnonsense\nfoo=1\ngamemode=CREATIVE\nworld=../x\n");
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert_eq!((d.max_players, d.mode, d.world.as_str()), (8, GameMode::Creative, "world"));
    }
}
