//! Sharing worlds: a world slot exported as one `.vgame` file, and such files imported
//! into a free slot.
//!
//! A `.vgame` file is the 8 bytes `JURTGAME`, a format version (1), then the world's save
//! file exactly as it is kept in its slot (see `save`), so everything about the world comes
//! along: blocks, player, inventory, chests, signs, boats. Plain save files (`.vgs`) are
//! accepted by import as well.

use crate::platform;
use crate::save::{self, Meta};

pub const EXTENSION: &str = "vgame";
const MAGIC: &[u8; 8] = b"JURTGAME";
const VERSION: u8 = 1;

/// Wraps a slot's save file for sharing.
pub fn wrap(save_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(save_bytes.len() + 9);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(save_bytes);
    out
}

/// The save file inside a `.vgame` file (or a bare save file), checked by reading the whole
/// world, so a broken or foreign file never lands in a slot.
pub fn unwrap(bytes: &[u8]) -> Result<(Vec<u8>, Meta), String> {
    let inner = match bytes.strip_prefix(MAGIC) {
        Some([VERSION, rest @ ..]) => rest,
        Some(_) => return Err("made by a newer jurtgame".into()),
        None => bytes,
    };
    let meta = save::decode(inner).map_err(|_| "not a jurtgame world".to_string())?.2;
    Ok((inner.to_vec(), meta))
}

/// A file name that says what the world is.
pub fn file_name(m: &Meta) -> String {
    format!("jurtgame-{}-{}-{}-{}.{EXTENSION}", m.mode.name(), crate::size_name(m.width, m.depth), m.kind.name(), m.seed).to_lowercase().replace(' ', "-")
}

/// Exports a slot. Returns where the file went, for the player to be told.
pub fn export(slot: usize) -> Result<String, String> {
    let bytes = save::raw(slot).ok_or("the world could not be read")?;
    let meta = save::meta(slot).ok_or("the world could not be read")?;
    platform::export_file(&file_name(&meta), &wrap(&bytes))
}

/// Imports a world into the first free slot, which is returned.
pub fn import(bytes: &[u8], slots: &[Option<Meta>]) -> Result<usize, String> {
    let free = slots.iter().position(|s| s.is_none()).ok_or("no free slot, delete a world first")?;
    let (inner, _) = unwrap(bytes)?;
    save::write_raw(free, &inner)?;
    Ok(free)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::Player;
    use crate::survival::{GameMode, SurvivalSave};
    use crate::world::{Block, World, WorldType};

    #[test]
    fn a_world_survives_the_round_trip_and_junk_is_refused() {
        let mut w = World::generate(9, WorldType::Island, 64, 64);
        w.set(5, 70, 5, Block::Gold);
        let p = Player { pos: [1.0, 80.0, 2.0], yaw: 0.0, pitch: 0.0, time: 0.3, hotbar: crate::DEFAULT_HOTBAR, selected: 2, survival: SurvivalSave::new(GameMode::Survival, [1.0, 80.0, 2.0]) };
        let file = wrap(&save::encode(&w, &p, 1234));
        let (inner, meta) = unwrap(&file).unwrap();
        assert_eq!((meta.seed, meta.kind, meta.mode, meta.saved_at), (9, WorldType::Island, GameMode::Survival, 1234));
        let (back, player, _) = save::decode(&inner).unwrap();
        assert_eq!(back.get(5, 70, 5), Block::Gold);
        assert_eq!(player.selected, 2);
        assert_eq!(file_name(&meta), "jurtgame-survival-64x64-island-9.vgame");
        // A bare save file is fine too; anything else is not.
        assert!(unwrap(&inner).is_ok());
        assert!(unwrap(b"JURTGAME\x01not a world").is_err());
        assert!(unwrap(b"hello").is_err());
        assert!(unwrap(b"JURTGAME\x09").unwrap_err().contains("newer"));
        // Cut short anywhere, it is refused.
        assert!(unwrap(&file[..file.len() / 2]).is_err());
        assert!(import(&file, &[Some(meta); 5]).unwrap_err().contains("no free slot"));
    }
}
