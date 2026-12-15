//! Saving worlds to disk: five slots, each one file.
//!
//! File layout (little endian): magic `VGSV`, version, seed, time saved (unix seconds),
//! player position, yaw, pitch, time of day, selected slot, six hotbar items. Then:
//!
//! - version 3: as version 2, with the survival data (`SurvivalSave::encode`) as a u32 byte
//!   count and its bytes between the world type and the chunks.
//! - version 2: world width and depth (u16 each), world type (u8), then every chunk in
//!   `World::chunk_index` order as a u32 byte count and the chunk's block ids, deflated.
//!   Chunks are compressed and decompressed on all cores.
//! - version 1 (the original 96 x 48 x 96 worlds): the blocks as run-length pairs, block
//!   id and run length as a varint, x fastest, then z, then y. Still loaded, never written.

use crate::items::Item;
use crate::survival::{GameMode, SurvivalSave};
use crate::par;
use crate::world::{Block, Chunk, Gen, World, WorldType, CHUNK_VOLUME};
use crate::platform;
use std::sync::{Arc, Mutex};

pub const SLOTS: usize = 5;
const MAGIC: &[u8; 4] = b"VGSV";
const VERSION: u8 = 3;
const HEADER: usize = 4 + 1 + 4 + 8 + 12 + 4 + 4 + 4 + 1 + 6;
/// Width, depth and type after the version 2 header.
const SHAPE: usize = 2 + 2 + 1;
/// Size of version 1 worlds.
const OLD: (i32, i32, i32) = (96, 48, 96);

#[derive(Clone, PartialEq, Debug)]
pub struct Player {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub time: f32,
    pub hotbar: [Item; 6],
    pub selected: usize,
    /// Older saves load as creative worlds.
    pub survival: SurvivalSave,
}

/// What the world list shows without loading the whole world.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Meta {
    pub seed: u32,
    pub saved_at: u64,
    pub width: i32,
    pub depth: i32,
    pub kind: WorldType,
    pub mode: GameMode,
}

/// The compressed chunks of the world saved or loaded last, each with the chunk's edit
/// count at the time, so the next save of that world only compresses what changed. That
/// keeps autosaves quick, which matters most in a browser, where they cannot run on another
/// thread.
static PACKED: Mutex<(u64, Vec<Option<(u32, Vec<u8>)>>)> = Mutex::new((0, Vec::new()));

fn packed_cache() -> std::sync::MutexGuard<'static, (u64, Vec<Option<(u32, Vec<u8>)>>)> {
    PACKED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn encode(world: &World, p: &Player, saved_at: u64) -> Vec<u8> {
    let (chunks, edits) = (world.chunks(), world.edits());
    let mut cache = packed_cache();
    if cache.0 != world.id() || cache.1.len() != chunks.len() {
        *cache = (world.id(), vec![None; chunks.len()]);
    }
    let stale: Vec<usize> = (0..chunks.len()).filter(|&i| cache.1[i].as_ref().map_or(true, |(e, _)| *e != edits[i])).collect();
    let fresh = par::map(stale.len(), |k| {
        let ids: Vec<u8> = chunks[stale[k]].iter().map(|b| b.id()).collect();
        miniz_oxide::deflate::compress_to_vec(&ids, 6)
    });
    for (i, bytes) in stale.into_iter().zip(fresh) {
        cache.1[i] = Some((edits[i], bytes));
    }
    let packed = cache.1.iter().map(|c| &c.as_ref().expect("every chunk is packed").1);
    let mut out = Vec::with_capacity(HEADER + SHAPE + packed.clone().map(|c| c.len() + 4).sum::<usize>());
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&world.gen.seed.to_le_bytes());
    out.extend_from_slice(&saved_at.to_le_bytes());
    for v in p.pos.into_iter().chain([p.yaw, p.pitch, p.time]) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.push(p.selected as u8);
    out.extend(p.hotbar.iter().map(|b| b.id()));
    out.extend_from_slice(&(world.width() as u16).to_le_bytes());
    out.extend_from_slice(&(world.depth() as u16).to_le_bytes());
    out.push(world.gen.kind.id());
    let extra = p.survival.encode();
    out.extend_from_slice(&(extra.len() as u32).to_le_bytes());
    out.extend_from_slice(&extra);
    for c in packed {
        out.extend_from_slice(&(c.len() as u32).to_le_bytes());
        out.extend_from_slice(c);
    }
    out
}

pub fn peek(bytes: &[u8]) -> Option<Meta> {
    if bytes.len() < HEADER || &bytes[..4] != MAGIC {
        return None;
    }
    let (width, depth, kind) = match bytes[4] {
        1 => (OLD.0, OLD.2, WorldType::Inland),
        2 | 3 if bytes.len() >= HEADER + SHAPE => {
            let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as i32;
            (u16_at(HEADER), u16_at(HEADER + 2), WorldType::from_id(bytes[HEADER + 4])?)
        }
        _ => return None,
    };
    let mode = match bytes[4] {
        3 => GameMode::from_id(*bytes.get(HEADER + SHAPE + 4)?)?,
        _ => GameMode::Creative,
    };
    Some(Meta {
        seed: u32::from_le_bytes(bytes[5..9].try_into().ok()?),
        saved_at: u64::from_le_bytes(bytes[9..17].try_into().ok()?),
        width,
        depth,
        kind,
        mode,
    })
}

pub fn decode(bytes: &[u8]) -> Result<(World, Player, Meta), String> {
    let meta = peek(bytes).ok_or("not a jurtgame save")?;
    let f = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let floats: Vec<f32> = (0..6).map(|i| f(17 + i * 4)).collect();
    if floats.iter().any(|v| !v.is_finite()) {
        return Err("bad player data".into());
    }
    let selected = bytes[41] as usize;
    if selected >= 6 {
        return Err("bad hotbar slot".into());
    }
    let mut hotbar = [Item::Block(Block::Grass); 6];
    for (i, h) in hotbar.iter_mut().enumerate() {
        *h = Item::from_id(bytes[42 + i]).ok_or("unknown block in hotbar")?;
    }
    let pos = [floats[0], floats[1], floats[2]];
    let mut survival = SurvivalSave::new(GameMode::Creative, pos);
    let world = match bytes[4] {
        1 => decode_v1(&bytes[HEADER..], meta.seed)?,
        2 => decode_v2(&bytes[HEADER + SHAPE..], &meta)?,
        _ => {
            let rest = &bytes[HEADER + SHAPE..];
            let len = u32::from_le_bytes(rest.get(..4).ok_or("save ends early")?.try_into().unwrap()) as usize;
            let extra = rest.get(4..4 + len).ok_or("save ends early")?;
            survival = SurvivalSave::decode(extra)?;
            decode_v2(&rest[4 + len..], &meta)?
        }
    };
    let player = Player { pos, yaw: floats[3], pitch: floats[4], time: floats[5], hotbar, selected, survival };
    Ok((world, player, meta))
}

fn decode_v2(mut bytes: &[u8], meta: &Meta) -> Result<World, String> {
    let (w, d) = (meta.width, meta.depth);
    if w <= 0 || d <= 0 || w % 16 != 0 || d % 16 != 0 || w > 4096 || d > 4096 {
        return Err("bad world size".into());
    }
    let count = ((w / 16) * (d / 16)) as usize;
    let mut packed = Vec::with_capacity(count);
    for _ in 0..count {
        let len = bytes.get(..4).ok_or("save ends early")?;
        let len = u32::from_le_bytes(len.try_into().unwrap()) as usize;
        packed.push(bytes.get(4..4 + len).ok_or("save ends early")?);
        bytes = &bytes[4 + len..];
    }
    if !bytes.is_empty() {
        return Err("extra data after the world".into());
    }
    let chunks = par::map(count, |i| -> Result<Arc<Chunk>, String> {
        let ids = miniz_oxide::inflate::decompress_to_vec_with_limit(packed[i], CHUNK_VOLUME).map_err(|_| "damaged chunk")?;
        if ids.len() != CHUNK_VOLUME {
            return Err("damaged chunk".into());
        }
        let mut c = [Block::Air; CHUNK_VOLUME];
        for (b, id) in c.iter_mut().zip(ids) {
            *b = Block::from_id(id).ok_or("unknown block in world")?;
        }
        Ok(Arc::new(c))
    });
    let chunks = chunks.into_iter().collect::<Result<Vec<_>, _>>()?;
    let world = World::from_chunks(Gen::new(meta.seed, meta.kind, w, d), w, d, chunks);
    // Saving it again later only has to compress the chunks edited in the meantime.
    *packed_cache() = (world.id(), packed.iter().map(|p| Some((0, p.to_vec()))).collect());
    Ok(world)
}

/// The original format: one 96 x 48 x 96 run-length list. The world keeps its size and
/// gains the full height limit above.
fn decode_v1(bytes: &[u8], seed: u32) -> Result<World, String> {
    let (w, h, d) = OLD;
    let total = (w * h * d) as usize;
    let mut world = World::empty(w, d);
    world.gen = Gen::new(seed, WorldType::Inland, w, d);
    let (mut at, mut filled) = (0, 0usize);
    while at < bytes.len() {
        let block = Block::from_id(bytes[at]).ok_or("unknown block in world")?;
        at += 1;
        let (mut run, mut shift) = (0usize, 0);
        loop {
            let b = *bytes.get(at).ok_or("save ends early")?;
            at += 1;
            run |= ((b & 0x7f) as usize) << shift;
            shift += 7;
            if b < 0x80 {
                break;
            }
            if shift > 28 {
                return Err("bad run length".into());
            }
        }
        if run == 0 || filled + run > total {
            return Err("world size does not match".into());
        }
        if block != Block::Air {
            for i in filled..filled + run {
                let i = i as i32;
                world.set(i % w, i / (w * d), (i / w) % d, block);
            }
        }
        filled += run;
    }
    if filled != total {
        return Err("world is incomplete".into());
    }
    Ok(world)
}

/// "JUST NOW", "5 MIN AGO", "3 H AGO", "2 DAYS AGO".
pub fn ago(now: u64, then: u64) -> String {
    let s = now.saturating_sub(then);
    match s {
        0..=59 => "JUST NOW".into(),
        60..=3599 => format!("{} MIN AGO", s / 60),
        3600..=86_399 => format!("{} H AGO", s / 3600),
        _ => format!("{} DAYS AGO", s / 86_400),
    }
}

fn file(slot: usize) -> String {
    format!("world{}.vgs", slot + 1)
}

/// Writes to a temporary file first so a crash mid-save never destroys the old save.
pub fn save(slot: usize, world: &World, player: &Player, saved_at: u64) -> Result<(), String> {
    platform::write(&file(slot), &encode(world, player, saved_at))
}

pub fn load(slot: usize) -> Result<(World, Player, Meta), String> {
    decode(&platform::read(&file(slot)).ok_or("the save could not be read")?)
}

pub fn meta(slot: usize) -> Option<Meta> {
    peek(&platform::read(&file(slot))?)
}

/// A slot's save file as it is stored, for exporting.
pub fn raw(slot: usize) -> Option<Vec<u8>> {
    platform::read(&file(slot))
}

/// Stores a save file (already checked) in a slot, for importing.
pub fn write_raw(slot: usize, bytes: &[u8]) -> Result<(), String> {
    platform::write(&file(slot), bytes)
}

pub fn delete(slot: usize) {
    platform::remove(&file(slot));
}

const SETTINGS: &str = "settings.txt";

/// The saved settings file, if there is one.
pub fn read_settings() -> Option<String> {
    String::from_utf8(platform::read(SETTINGS)?).ok()
}

pub fn write_settings(text: &str) -> Result<(), String> {
    platform::write(SETTINGS, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::Tool;
    use crate::world::H;

    fn player() -> Player {
        Player {
            pos: [12.5, 20.0, 33.25],
            yaw: 1.5,
            pitch: -0.4,
            time: 0.7,
            hotbar: [Item::Block(Block::Gold), Item::Block(Block::Dirt), Item::Tool(Tool::Pickaxe), Item::Block(Block::Planks), Item::Tool(Tool::Drill), Item::Block(Block::Sand)],
            selected: 3,
            survival: {
                let mut s = SurvivalSave::new(GameMode::Survival, [3.0, 4.0, 5.0]);
                s.health = 7.5;
                s.inv.add(crate::survival::Stack::new(Item::Block(Block::Wood), 12));
                s
            },
        }
    }

    fn same_blocks(a: &World, b: &World) -> bool {
        a.width() == b.width() && a.depth() == b.depth() && a.chunks().iter().zip(b.chunks()).all(|(x, y)| x[..] == y[..])
    }

    #[test]
    fn a_world_survives_a_round_trip_with_edits() {
        let mut w = World::generate(31337, WorldType::Island, 256, 256);
        w.set(10, 30, 10, Block::Diamond);
        w.set(11, 30, 10, Block::Air);
        let bytes = encode(&w, &player(), 1_700_000_000);
        assert!(bytes.len() < 3_000_000, "save is {} bytes", bytes.len());
        let (back, p, meta) = decode(&bytes).unwrap();
        assert!(same_blocks(&back, &w));
        assert_eq!(p, player());
        assert_eq!(meta, Meta { seed: 31337, saved_at: 1_700_000_000, width: 256, depth: 256, kind: WorldType::Island, mode: GameMode::Survival });
        assert_eq!(back.height(40, 40), w.height(40, 40));
    }

    #[test]
    fn original_saves_still_load() {
        // A version 1 file as the original game wrote it: one stone floor, a gold block.
        let (w, h, d) = OLD;
        let mut blocks = vec![Block::Air; (w * h * d) as usize];
        for i in 0..(w * d) as usize {
            blocks[i] = Block::Stone;
        }
        blocks[(5 + w * (7 + d * 3)) as usize] = Block::Gold;
        let mut bytes = encode(&World::empty(16, 16), &player(), 9)[..HEADER].to_vec();
        bytes[4] = 1;
        let mut i = 0;
        while i < blocks.len() {
            let mut run = 1;
            while i + run < blocks.len() && blocks[i + run] == blocks[i] {
                run += 1;
            }
            bytes.push(blocks[i].id());
            let mut n = run;
            while n >= 0x80 {
                bytes.push((n & 0x7f) as u8 | 0x80);
                n >>= 7;
            }
            bytes.push(n as u8);
            i += run;
        }
        let (world, p, meta) = decode(&bytes).unwrap();
        assert_eq!((meta.width, meta.depth, meta.kind), (96, 96, WorldType::Inland));
        assert_eq!((world.width(), world.depth()), (96, 96));
        assert_eq!(world.get(5, 3, 7), Block::Gold);
        assert_eq!(world.get(95, 0, 95), Block::Stone);
        assert_eq!(world.get(95, 1, 95), Block::Air);
        assert_eq!(world.height(40, 40), 0);
        assert_eq!(world.get(5, H - 1, 7), Block::Air);
        // Version 1 had no survival data: it comes back as a creative world.
        assert_eq!((p.pos, p.hotbar, p.selected), (player().pos, player().hotbar, player().selected));
        assert_eq!(p.survival.mode, GameMode::Creative);
        assert_eq!(meta.mode, GameMode::Creative);
    }

    #[test]
    fn damaged_files_are_refused_instead_of_crashing() {
        let bytes = encode(&World::generate(1, WorldType::Inland, 64, 64), &player(), 5);
        assert!(decode(&bytes[..bytes.len() - 3]).is_err(), "cut short");
        assert!(decode(&bytes[..20]).is_err(), "only a header");
        assert!(decode(&[]).is_err());
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert!(decode(&bad).is_err(), "wrong magic");
        let mut bad = bytes.clone();
        let extra = player().survival.encode().len();
        bad[HEADER + SHAPE + 4 + extra + 6] ^= 0xff;
        assert!(decode(&bad).is_err(), "damaged chunk data");
        let mut bad = bytes.clone();
        bad[HEADER] = 7;
        assert!(decode(&bad).is_err(), "size that is not whole chunks");
        let mut bad = bytes.clone();
        bad[HEADER + 4] = 9;
        assert!(decode(&bad).is_err(), "unknown world type");
        let mut bad = bytes.clone();
        bad[41] = 9;
        assert!(decode(&bad).is_err(), "bad hotbar slot");
        let mut bad = bytes.clone();
        bad.extend([1, 2, 3]);
        assert!(decode(&bad).is_err(), "extra data");
        let mut bad = bytes;
        bad[17..21].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&bad).is_err(), "NaN position");
    }

    #[test]
    fn saving_again_only_repacks_edited_chunks() {
        let mut w = World::generate(5, WorldType::Inland, 64, 64);
        let first = encode(&w, &player(), 0);
        w.set(3, 60, 3, Block::Gold);
        w.set(40, 2, 50, Block::Glass);
        let second = encode(&w, &player(), 0);
        assert_ne!(first, second);
        let back = decode(&second).unwrap().0;
        assert!(same_blocks(&back, &w));
        // A loaded world saves from what was read, and edits still land.
        let mut back = back;
        back.set(10, 70, 10, Block::Bricks);
        let third = decode(&encode(&back, &player(), 0)).unwrap().0;
        assert!(same_blocks(&third, &back));
        assert_eq!(third.get(10, 70, 10), Block::Bricks);
    }

    /// Timings for the biggest world: `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn large_world_timings() {
        use std::time::Instant;
        for kind in WorldType::ALL {
            let t = Instant::now();
            let w = World::generate(42, kind, 1024, 1024);
            let made = t.elapsed();
            let t = Instant::now();
            let bytes = encode(&w, &player(), 0);
            let saved = t.elapsed();
            let mut edited = w.clone();
            for i in 0..50 {
                edited.set(i * 20, 40, i * 20, Block::Gold);
            }
            let t = Instant::now();
            let _ = encode(&edited, &player(), 0);
            let again = t.elapsed();
            let t = Instant::now();
            let back = decode(&bytes).unwrap().0;
            let loaded = t.elapsed();
            assert!(same_blocks(&back, &w));
            println!("{kind:?}: generate {made:.2?}, save {saved:.2?} ({:.1} MB), save after 50 edits {again:.2?}, load {loaded:.2?}", bytes.len() as f64 / 1e6);
        }
    }

    #[test]
    fn ages_read_naturally() {
        assert_eq!(ago(1000, 1000), "JUST NOW");
        assert_eq!(ago(1000, 1000 - 300), "5 MIN AGO");
        assert_eq!(ago(100_000, 100_000 - 7300), "2 H AGO");
        assert_eq!(ago(1_000_000, 1_000_000 - 3 * 86_400), "3 DAYS AGO");
        assert_eq!(ago(5, 10), "JUST NOW");
    }

    /// The only test touching the file system, so setting HOME cannot race another test.
    #[test]
    fn slots_and_settings_save_list_and_delete_on_disk() {
        let tmp = std::env::temp_dir().join(format!("vg-test-{}", std::process::id()));
        std::env::set_var("HOME", &tmp);
        assert!(meta(2).is_none());
        let w = World::generate(77, WorldType::Flat, 64, 64);
        save(2, &w, &player(), 42).unwrap();
        assert_eq!(meta(2), Some(Meta { seed: 77, saved_at: 42, width: 64, depth: 64, kind: WorldType::Flat, mode: GameMode::Survival }));
        assert!(meta(1).is_none());
        assert!(same_blocks(&load(2).unwrap().0, &w));
        // Saving again replaces the file and leaves no temporary file behind.
        save(2, &w, &player(), 43).unwrap();
        assert_eq!(meta(2).unwrap().saved_at, 43);
        assert!(!platform::dir().join(file(2)).with_extension("tmp").exists());
        delete(2);
        assert!(meta(2).is_none());
        assert!(read_settings().is_none());
        write_settings("fov=90\n").unwrap();
        assert_eq!(read_settings().as_deref(), Some("fov=90\n"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
