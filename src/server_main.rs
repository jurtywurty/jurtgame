//! `jurtgame-server`: the server program, apart from the game. It is built from the same
//! source files as the game (the rules of the world, creatures and saving are the same
//! code) but never opens a window or plays a sound.
#![allow(dead_code, unused_imports)]

#[path = "conn.rs"]
mod conn;
#[path = "crypto.rs"]
mod crypto;
#[path = "fx.rs"]
mod fx;
#[path = "gameplay.rs"]
mod gameplay;
#[path = "items.rs"]
mod items;
#[path = "light.rs"]
mod light;
#[path = "liquid.rs"]
mod liquid;
#[path = "mesher.rs"]
mod mesher;
#[path = "mobs.rs"]
mod mobs;
#[path = "net.rs"]
mod net;
#[path = "par.rs"]
mod par;
#[path = "platform.rs"]
mod platform;
#[path = "rainbow.rs"]
mod rainbow;
#[path = "render.rs"]
mod render;
#[path = "save.rs"]
mod save;
#[path = "server.rs"]
mod server;
#[path = "shared.rs"]
mod shared;
#[path = "skin.rs"]
mod skin;
#[path = "sky.rs"]
mod sky;
#[path = "sound.rs"]
mod sound;
#[path = "survival.rs"]
mod survival;
#[path = "textures.rs"]
mod textures;
#[path = "webserve.rs"]
mod webserve;
#[path = "world.rs"]
mod world;

pub use shared::{break_cube, edit, fill, rebuild, rgb, spawn_point, NoRemesh, Remesh, DEFAULT_HOTBAR, FACES, MAX_QUADS, VERSION};

// The game's screens (inventory, crafting, the death screen) draw with these. A server
// has no screen, so it never calls them.
use macroquad::prelude::{Rect, Texture2D};
pub fn label(_: &str, _: f32, _: f32, _: f32, _: f32) {}
pub fn velvet_button(_: Rect, _: &str) {}
pub fn menu_rows(_: usize, _: f32) -> Vec<Rect> {
    vec![]
}
pub fn draw_item(_: &Texture2D, _: items::Item, _: Rect) {}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    server::run_dedicated(&args);
}
