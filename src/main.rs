#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod controls;
mod fx;
mod gameplay;
mod hand;
mod cheats;
mod items;
mod light;
mod liquid;
mod mesher;
mod mobs;
mod conn;
mod net;
mod online;
mod par;
mod platform;
mod prof;
mod rainbow;
mod render;
mod save;
mod settings;
mod shared;
mod share;
mod sound;
mod skin;
mod sky;
mod survival;
mod textures;
mod icons;
mod touch;
mod world;
// The server program's own parts, here so their tests run with the game's.
#[cfg(test)]
mod crypto;
#[cfg(test)]
mod server;
#[cfg(test)]
mod webserve;

use std::sync::Arc;
use macroquad::prelude::*;
use icons::Icon;
// Shared with the server program, which is built from the same files.
pub use shared::{break_cube, edit, fill, rebuild, rgb, spawn_point, NoRemesh, Remesh, DEFAULT_HOTBAR, FACES, MAX_QUADS, VERSION};
use render::{MeshData, Renderer, Scene, Vert, LIT};
use hand::{Hand, Swing};
use cheats::Cheats;
use gameplay::{Game, Screen};
use items::{Item, Tool};
use survival::{GameMode, SurvivalSave};
// These shadow macroquad's own 2D calls so that rainbow mode reaches every bit of UI.
use rainbow::{draw_line, draw_rectangle, draw_rectangle_lines, draw_text};
use settings::{Bridge, FpsLimit, Settings};
use world::{Block, World, WorldType, CHUNK, EYE, H};

/// Desktop and browser builds, which have a mouse and keyboard to listen to. Whether the
/// touch controls show is another matter, see `settings::TouchMode`.
const PC: bool = !cfg!(target_os = "android");
/// Phones and browsers close the game their own way.
const HAS_QUIT: bool = !cfg!(any(target_os = "android", target_arch = "wasm32"));
/// Radians the camera turns per pixel of mouse movement.
const MOUSE_SENS: f32 = 0.0025;
const INV_COLS: usize = 12;


struct Buttons {
    slots: [Rect; 6],
    /// With touch controls, the button after the hotbar that opens the inventory.
    more: Rect,
    pause: Rect,
}

fn layout(touching: bool) -> Buttons {
    let (sw, sh) = (screen_width(), screen_height());
    let cells = if touching { 7.0 } else { 6.0 };
    // Shrink on squarer screens so the bar leaves room beside it. On screens too narrow for
    // that the touch controls move above it, and it never gets a zero or negative size.
    let slot = (sh * 0.11).min(((sw - sh * 0.95) / cells).max(sw * 0.9 / cells)).max(1.0);
    let left = (sw - slot * cells) / 2.0;
    Buttons {
        slots: std::array::from_fn(|i| Rect::new(left + i as f32 * slot, sh - slot - 8.0, slot, slot)),
        more: if touching { Rect::new(left + 6.0 * slot, sh - slot - 8.0, slot, slot) } else { Rect::default() },
        pause: Rect::new(sw - sh * 0.34, sh * 0.03, sh * 0.3, sh * 0.1),
    }
}

/// The hotbar as a whole, which the touch controls keep clear of.
fn hotbar_area(ui: &Buttons) -> Rect {
    ui.slots[0].combine_with(if ui.more.w > 0.0 { ui.more } else { ui.slots[5] })
}

/// The touch controls' camera button, left of CHAT's place.
fn view_button(ui: &Buttons) -> Rect {
    let chat = chat_button(ui);
    Rect::new(chat.x - ui.pause.w * 0.75, chat.y, chat.w, chat.h)
}

/// Where the camera is and which way it faces: the player's eyes, or (1) behind them or
/// (2) facing them, pulled in from walls.
fn camera_at(world: &World, head: Vec3, facing: Vec3, camera: u8) -> (Vec3, Vec3) {
    if camera == 0 {
        return (head, facing);
    }
    let away = if camera == 1 { -facing } else { facing };
    let mut far = 0.0f32;
    while far < 4.0 {
        let p = head + away * (far + 0.3);
        if world.solid(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32) {
            break;
        }
        far += 0.1;
    }
    (head + away * far, -away)
}

/// The direction from the camera through a point of the screen.
fn ray_through(p: Vec2, mvp: Mat4, eye: Vec3, screen: Vec2) -> Vec3 {
    let at = mvp.inverse().project_point3(vec3(p.x / screen.x * 2.0 - 1.0, 1.0 - p.y / screen.y * 2.0, 0.5));
    (at - eye).normalize_or_zero()
}

/// A round touch button.
fn touch_button(r: Rect, icon: Icon, lit: bool) {
    let c = r.center();
    draw_circle(c.x, c.y, r.w / 2.0, if lit { Color::new(1.0, 0.45, 0.8, 0.55) } else { Color::new(0.0, 0.0, 0.0, 0.35) });
    draw_circle_lines(c.x, c.y, r.w / 2.0, 2.0, Color::new(1.0, 1.0, 1.0, 0.5));
    icons::draw(icon, c, r.h * 0.26);
}

/// One of the small touch buttons along the top, or the one after the hotbar.
fn icon_button(r: Rect, icon: Icon) {
    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.45));
    icons::draw(icon, r.center(), r.h * 0.34);
}

/// Closes the inventory: a cross for fingers, the word for the mouse.
fn close_button(r: Rect, touching: bool) {
    if touching {
        icon_button(r, Icon::Close);
    } else {
        button(r, "CLOSE");
    }
}

/// The CHAT button of online games on phones, left of PAUSE.
fn chat_button(ui: &Buttons) -> Rect {
    Rect::new(ui.pause.x - ui.pause.w * 0.75, ui.pause.y, ui.pause.w * 0.65, ui.pause.h)
}

/// One cell per block in `Block::ALL`, laid out as a grid in the middle of the screen.
fn inventory_cells() -> Vec<Rect> {
    let (sw, sh) = (screen_width(), screen_height());
    let n = Item::all().len();
    let rows = n.div_ceil(INV_COLS) as f32;
    let cell = (sh * 0.72 / rows).min(sw * 0.94 / INV_COLS as f32);
    let left = (sw - cell * INV_COLS as f32) / 2.0;
    (0..n)
        .map(|i| Rect::new(left + (i % INV_COLS) as f32 * cell, sh * 0.15 + (i / INV_COLS) as f32 * cell, cell, cell))
        .collect()
}

/// Sleeps until `deadline` (in `get_time` seconds) and returns when this frame counts as started.
/// The last millisecond is spun, because sleeps overshoot, badly so on Windows.
fn wait_until(deadline: f64) -> f64 {
    // A browser draws when it is ready and cannot be made to wait or hurry.
    if cfg!(target_arch = "wasm32") {
        return get_time();
    }
    loop {
        let left = deadline - get_time();
        if left <= 0.0 {
            break;
        }
        if left > 0.002 {
            std::thread::sleep(std::time::Duration::from_secs_f64(left - 0.001));
        } else {
            std::hint::spin_loop();
        }
    }
    // A slow frame resets the schedule instead of rushing to catch up.
    let now = get_time();
    if now - deadline > 0.05 { now } else { deadline }
}

/// PC: lock and hide the cursor while playing, free it for menus.
fn set_grab(grabbed: &mut bool, want: bool) {
    if *grabbed != want {
        *grabbed = want;
        set_cursor_grab(want);
        show_mouse(!want);
    }
}

fn button(r: Rect, label: &str) {
    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.45));
    let size = (screen_height() * 0.04) as u16;
    let m = measure_text(label, None, size, 1.0);
    draw_text(label, r.x + (r.w - m.width) / 2.0, r.y + r.h / 2.0 + m.height / 2.0, size as f32, WHITE);
}

/// W above A S D, and a space bar under them, with `top_left` as the corner and `key` the size
/// of one key. Held keys light up.
fn draw_keys(held: [bool; 5], top_left: Vec2, key: f32) {
    let gap = key * 0.12;
    let step = key + gap;
    let cells = [
        ("W", Rect::new(top_left.x + step, top_left.y, key, key)),
        ("A", Rect::new(top_left.x, top_left.y + step, key, key)),
        ("S", Rect::new(top_left.x + step, top_left.y + step, key, key)),
        ("D", Rect::new(top_left.x + step * 2.0, top_left.y + step, key, key)),
        ("SPACE", Rect::new(top_left.x, top_left.y + step * 2.0, step * 2.0 + key, key * 0.6)),
    ];
    for ((name, r), on) in cells.into_iter().zip(held) {
        let (fill, text) = if on { (Color::new(1.0, 1.0, 1.0, 0.85), BLACK) } else { (Color::new(0.0, 0.0, 0.0, 0.45), WHITE) };
        draw_rectangle(r.x, r.y, r.w, r.h, fill);
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, Color::new(1.0, 1.0, 1.0, 0.6));
        let Some(size) = fit_text(r.h * 0.55, measure_text(name, None, (r.h * 0.55).clamp(0.0, 512.0) as u16, 1.0).width, r.w * 0.85) else {
            continue;
        };
        let m = measure_text(name, None, size as u16, 1.0);
        draw_text(name, r.x + (r.w - m.width) / 2.0, r.y + (r.h + m.offset_y) / 2.0, size, text);
    }
}

/// Font size that makes text `width` wide at `size` fit into `max_w`: never larger than
/// `size`, and `None` when nothing sensible fits. Without this a squeezed layout could ask
/// for an infinite size, which macroquad renders as a 65535 px glyph of several gigabytes.
fn fit_text(size: f32, width: f32, max_w: f32) -> Option<f32> {
    if !(size >= 1.0 && max_w >= 1.0 && width.is_finite()) {
        return None;
    }
    let fitted = if width > max_w { size * max_w / width } else { size };
    (fitted >= 1.0).then_some(fitted.min(size))
}

/// Text centred on `cx`, shrunk if needed to fit `max_w`, with a shadow so it reads on any sky.
fn label(text: &str, cx: f32, baseline: f32, size: f32, max_w: f32) {
    let Some(size) = fit_text(size, measure_text(text, None, size.clamp(0.0, 512.0) as u16, 1.0).width, max_w) else {
        return;
    };
    let m = measure_text(text, None, size as u16, 1.0);
    let x = cx - m.width / 2.0;
    draw_text(text, x + 2.0, baseline + 2.0, size, Color::new(0.0, 0.0, 0.0, 0.8));
    draw_text(text, x, baseline, size, WHITE);
}

impl Remesh for Renderer {
    fn remesh(&mut self, chunks: &[usize]) {
        self.rebuild(chunks);
    }
}

/// An item's icon in `r`: a block's texture as a square in the middle, a tool's colour
/// filling it. Icons show the real look of the item, so they skip rainbow mode.
fn draw_item(icons: &Texture2D, item: Item, r: Rect) {
    match item {
        _ => {
            let side = r.w.min(r.h).max(1.0);
            let [x, y, w, h] = textures::item_icon(item).unwrap_or_default();
            let params = DrawTextureParams { dest_size: Some(vec2(side, side)), source: Some(Rect::new(x, y, w, h)), ..Default::default() };
            draw_texture_ex(icons, r.x + (r.w - side) / 2.0, r.y + (r.h - side) / 2.0, WHITE, params);
        }
    }
}

/// Adds a shaded box to a mesh.
fn push_box(m: &mut MeshData, lo: [f32; 3], hi: [f32; 3], rgb: [f32; 3]) {
    for (_, light, corners) in FACES.iter() {
        let start = m.vertices.len() as u16;
        for p in corners {
            m.vertices.push(Vert {
                pos: [lo[0] + p[0] * (hi[0] - lo[0]), lo[1] + p[1] * (hi[1] - lo[1]), lo[2] + p[2] * (hi[2] - lo[2])],
                colour: [(rgb[0] * light * 255.0) as u8, (rgb[1] * light * 255.0) as u8, (rgb[2] * light * 255.0) as u8, LIT],
                uv: textures::WHITE_UV,
                info: render::FLAT,
                light: crate::render::BRIGHT,
            });
        }
        m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
    }
}

/// A tool built from a few boxes, about two units tall and centred on its middle.
fn tool_mesh(tool: Tool) -> MeshData {
    const STICK: [f32; 3] = [0.45, 0.3, 0.15];
    const METAL: [f32; 3] = [0.78, 0.8, 0.85];
    const DARK: [f32; 3] = [0.38, 0.4, 0.45];
    let mut m = MeshData::default();
    match tool {
        Tool::Pickaxe => {
            push_box(&mut m, [-0.07, -0.8, -0.07], [0.07, 0.7, 0.07], STICK);
            push_box(&mut m, [-0.6, 0.5, -0.1], [0.6, 0.75, 0.1], METAL);
            push_box(&mut m, [-0.75, 0.3, -0.08], [-0.5, 0.55, 0.08], DARK);
            push_box(&mut m, [0.5, 0.3, -0.08], [0.75, 0.55, 0.08], DARK);
        }
        Tool::Axe => {
            push_box(&mut m, [-0.07, -0.8, -0.07], [0.07, 0.8, 0.07], STICK);
            push_box(&mut m, [0.05, 0.3, -0.06], [0.55, 0.8, 0.06], METAL);
            push_box(&mut m, [0.5, 0.2, -0.05], [0.72, 0.9, 0.05], DARK);
        }
        Tool::Shovel => {
            push_box(&mut m, [-0.07, -0.8, -0.07], [0.07, 0.55, 0.07], STICK);
            push_box(&mut m, [-0.2, 0.4, -0.12], [0.2, 0.65, 0.12], DARK);
            push_box(&mut m, [-0.28, 0.6, -0.05], [0.28, 1.1, 0.05], METAL);
        }
        Tool::Hammer => {
            push_box(&mut m, [-0.07, -0.8, -0.07], [0.07, 0.7, 0.07], STICK);
            push_box(&mut m, [-0.45, 0.4, -0.28], [0.45, 0.95, 0.28], DARK);
            push_box(&mut m, [-0.55, 0.45, -0.22], [-0.4, 0.9, 0.22], METAL);
            push_box(&mut m, [0.4, 0.45, -0.22], [0.55, 0.9, 0.22], METAL);
        }
        Tool::Drill => {
            push_box(&mut m, [-0.09, -0.85, -0.09], [0.09, -0.15, 0.09], DARK);
            push_box(&mut m, [-0.22, -0.2, -0.22], [0.22, 0.65, 0.22], [0.95, 0.5, 0.1]);
            push_box(&mut m, [-0.24, 0.15, -0.24], [0.24, 0.3, 0.24], DARK);
            push_box(&mut m, [-0.08, 0.65, -0.08], [0.08, 1.2, 0.08], METAL);
        }
    }
    m
}

/// A flat picture of an item, seen from both sides, about two units across.
fn card_mesh(item: Item) -> MeshData {
    let mut m = MeshData::default();
    let k = 240u8;
    let corners = [[-0.7, -0.7], [0.7, -0.7], [0.7, 0.7], [-0.7, 0.7]];
    let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    for order in [[0, 1, 2, 0, 2, 3], [0, 2, 1, 0, 3, 2]] {
        let start = m.vertices.len() as u16;
        for (c, uv) in corners.iter().zip(uvs) {
            m.vertices.push(Vert {
                pos: [c[0], c[1], 0.0],
                colour: [k, k, k, LIT],
                uv: textures::item_uv(item, uv[0], uv[1]),
                info: render::FLAT,
                light: crate::render::BRIGHT,
            });
        }
        m.indices.extend(order.map(|i| start + i));
    }
    m
}

/// The mesh of everything that can be held, indexed by `Item::mesh_index`: a small centred
/// cube per block (a flat picture for plants), the creative tools built from boxes, and a
/// flat picture for every survival item.
fn held_meshes() -> Vec<MeshData> {
    let cube = |block: Block| {
        let mut m = MeshData::default();
        for (face, (_, light, corners)) in FACES.iter().enumerate() {
            let start = m.vertices.len() as u16;
            let k = (light * 255.0) as u8;
            for p in corners {
                m.vertices.push(Vert {
                    pos: [p[0] - 0.5, p[1] - 0.5, p[2] - 0.5],
                    colour: [k, k, k, LIT],
                    uv: textures::uv(block, face, *p),
                    info: render::FLAT,
                    light: crate::render::BRIGHT,
                });
            }
            m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
        }
        m
    };
    // Unused indices get a stand-in so that no buffer is empty.
    let mut all: Vec<MeshData> = (0..Item::mesh_count()).map(|_| cube(Block::ALL[0])).collect();
    for b in Block::ALL {
        let flat = b.plant() || b.torch().is_some() || b.ladder().is_some();
        all[Item::Block(b).mesh_index()] = if flat { card_mesh(Item::Block(b)) } else { cube(b) };
    }
    for t in Tool::ALL {
        all[Item::Tool(t).mesh_index()] = tool_mesh(t);
    }
    for t in items::Thing::all() {
        all[Item::Thing(*t).mesh_index()] = card_mesh(Item::Thing(*t));
    }
    all
}

#[derive(PartialEq)]
enum Mode { Menu, Play }

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Main,
    /// Name, server address and passwords, for joining.
    Multiplayer,
    /// Connecting to a server and receiving its world.
    Joining,
    Worlds,
    Settings,
    /// Size and type picker for a new world in this slot.
    NewWorld(usize),
    /// World files found in Downloads, to import one.
    Import,
    /// The player's skin: look at it, import another, remove it.
    Skin,
    /// Skin pictures found in Downloads, to import one.
    SkinImport,
}

/// A random seed, different on every launch and every New World.
fn new_seed() -> u32 {
    macroquad::rand::srand((macroquad::miniquad::date::now() * 1000.0) as u64);
    macroquad::rand::rand()
}

/// "SMALL", "MEDIUM", "LARGE", or the size in blocks for other worlds (the original 96).
fn size_name(width: i32, depth: i32) -> String {
    match world::WorldSize::ALL.iter().find(|s| s.side() == width && width == depth) {
        Some(s) => s.name().to_string(),
        None => format!("{width}x{depth}"),
    }
}

/// How far around the middle of the world the main menu shows.
const MENU_RADIUS: f32 = 112.0;

/// Chunks whose middle is within `radius` blocks of `centre` (x, z), with their distance.
fn chunks_near(world: &World, centre: Vec2, radius: f32) -> Vec<(f32, usize)> {
    let (cw, cd) = world.chunks_wide();
    let r = (radius / CHUNK as f32).ceil() as i32 + 1;
    let (ccx, ccz) = ((centre.x / CHUNK as f32).floor() as i32, (centre.y / CHUNK as f32).floor() as i32);
    let mut out = vec![];
    for cz in (ccz - r).max(0)..=(ccz + r).min(cd - 1) {
        for cx in (ccx - r).max(0)..=(ccx + r).min(cw - 1) {
            let mid = vec2((cx * CHUNK + CHUNK / 2) as f32, (cz * CHUNK + CHUNK / 2) as f32);
            let far = (mid - centre).length();
            if far <= radius {
                out.push((far, (cz * cw + cx) as usize));
            }
        }
    }
    out
}

/// Rows of the new world screen: game mode, size, type, create, back.
fn new_world_rows() -> Vec<Rect> {
    let rows = menu_rows(6, 0.2);
    vec![rows[0], rows[1], rows[2], rows[3], rows[5]]
}

/// The MULTIPLAYER screen: name, address, your password, the server's password, join, back
/// and skin. On a server's own web page the address is fixed and there is no way back, so
/// those two are nowhere.
fn multiplayer_rows(locked: bool) -> Vec<Rect> {
    if !locked {
        let mut r = menu_rows(6, 0.2);
        let [skin, back] = halves(r[5]);
        r[5] = back;
        r.push(skin);
        return r;
    }
    let r = menu_rows(5, 0.3);
    let nowhere = Rect::new(-1.0, -1.0, 0.0, 0.0);
    vec![r[0], nowhere, r[1], r[2], r[3], nowhere, r[4]]
}

/// A row split into two buttons.
fn halves(r: Rect) -> [Rect; 2] {
    let w = r.w * 0.49;
    [Rect::new(r.x, r.y, w, r.h), Rect::new(r.x + r.w - w, r.y, w, r.h)]
}

/// The SKIN screen's buttons: import, arm width, remove, back. Without an imported skin
/// (`own` false) there are only the first and last, each a whole row.
fn skin_buttons(own: bool) -> [Rect; 4] {
    let r = menu_rows(6, 0.2);
    if !own {
        let nowhere = Rect::new(-1.0, -1.0, 0.0, 0.0);
        return [r[4], nowhere, nowhere, r[5]];
    }
    let ([a, b], [c, d]) = (halves(r[4]), halves(r[5]));
    [a, b, c, d]
}

/// A skin's front or back, as a flat picture: centred on `x`, from `top`, `px` screen
/// pixels to one of the skin's.
fn draw_skin(picture: &Texture2D, slim: bool, x: f32, top: f32, px: f32, back: bool) {
    let arm: usize = if slim { 3 } else { 4 };
    let a = arm as f32;
    // Where each part goes: the box's picture and the layer over it, its size, and its
    // place for a front view (the player's right is on the left).
    let (right_arm, left_arm, right_leg, left_leg) = (-4.0 - a, 4.0, -4.0, 0.0);
    let parts = [
        ((0, 0), (32, 0), (8, 8, 8), -4.0, 0.0),
        ((16, 16), (16, 32), (8, 12, 4), -4.0, 8.0),
        ((40, 16), (40, 32), (arm, 12, 4), right_arm, 8.0),
        ((32, 48), (48, 48), (arm, 12, 4), left_arm, 8.0),
        ((0, 16), (0, 32), (4, 12, 4), right_leg, 20.0),
        ((16, 48), (0, 48), (4, 12, 4), left_leg, 20.0),
    ];
    for (base, over, (w, h, d), at_x, at_y) in parts {
        // From behind, left and right change places.
        let at_x = if back { -at_x - w as f32 } else { at_x };
        for ((u, v), out) in [(base, 0.0), (over, 0.35)] {
            let (sx, sy, sw, sh) = skin::faces(u, v, w, h, d)[if back { 0 } else { 1 }];
            let params = DrawTextureParams {
                source: Some(Rect::new(sx as f32, sy as f32, sw as f32, sh as f32)),
                dest_size: Some(vec2((w as f32 + 2.0 * out) * px, (h as f32 + 2.0 * out) * px)),
                ..Default::default()
            };
            draw_texture_ex(picture, x + (at_x - out) * px, top + (at_y - out) * px, WHITE, params);
        }
    }
}

/// The skin pictures in Downloads, newest first.
fn skins_in_downloads() -> Vec<std::path::PathBuf> {
    platform::import_candidates("png").into_iter().filter(|p| skin::looks_like_skin(p)).collect()
}

/// Keeps a newly chosen skin (or none) and says how it went.
fn use_skin(skin: Result<Option<skin::Skin>, String>, mine: &mut Option<Arc<skin::Skin>>) -> (String, f32) {
    match skin {
        Ok(new) => {
            let kept = skin::Skin::store(new.as_ref());
            let text = if new.is_some() { "SKIN CHANGED" } else { "SKIN REMOVED" };
            *mine = new.map(Arc::new);
            match kept {
                Ok(()) => (text.into(), 2.5),
                Err(e) => (format!("{text}, BUT NOT SAVED: {e}").to_uppercase(), 4.0),
            }
        }
        Err(e) => (format!("CANT USE THAT SKIN: {e}").to_uppercase(), 4.0),
    }
}

/// The server a browser game's page came from, if a server served it: the game then offers
/// that server only, with no main menu.
fn server_page() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    return conn::server_page();
    #[cfg(not(target_arch = "wasm32"))]
    None
}

/// Cheats tabs on offer: the game mode, and in survival besides it only the looks of the held item and the HUD.
fn cheats_tabs(survival: bool, online: bool) -> Vec<usize> {
    // Online the server decides the game mode.
    let mut tabs = if online { vec![] } else { vec![cheats::MODE_TAB] };
    tabs.extend(if survival { vec![2, 5] } else { (0..cheats::MODE_TAB).collect() });
    tabs
}

/// What the main menu shows while a world is being made or read in the background.
struct Opening {
    slot: usize,
    created: bool,
    task: platform::Task<Result<(World, save::Player), String>>,
}

/// Menu buttons: a column of `n` wide rectangles.
fn menu_rows(n: usize, top: f32) -> Vec<Rect> {
    let (sw, sh) = (screen_width(), screen_height());
    (0..n).map(|i| Rect::new(sw / 2.0 - sh * 0.4, sh * (top + i as f32 * 0.115), sh * 0.8, sh * 0.095)).collect()
}

fn velvet_button(r: Rect, text: &str) {
    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.36, 0.04, 0.27, 0.9));
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 3.0, Color::new(1.0, 0.45, 0.8, 0.95));
    label(text, r.x + r.w / 2.0, r.y + r.h * 0.66, r.h * 0.5, r.w * 0.92);
}

/// Whether a typed character means deleting: how Android's keyboard says it. Elsewhere
/// the Backspace key is read, and any such character is not a second one.
fn deletes(c: char) -> bool {
    cfg!(target_os = "android") && c == '\u{8}'
}

/// On Android the keyboard lies over the lower part of the game, so what is being typed
/// is shown again along the top.
fn typing_bar(name: &str, text: &str) {
    if !cfg!(target_os = "android") {
        return;
    }
    let (sw, sh) = (screen_width(), screen_height());
    let cursor = if (get_time() * 2.0) as i64 % 2 == 0 { "_" } else { " " };
    draw_rectangle(0.0, 0.0, sw, sh * 0.11, Color::new(0.08, 0.02, 0.1, 0.95));
    label(&format!("{name}: {text}{cursor}"), sw / 2.0, sh * 0.075, sh * 0.06, sw * 0.95);
}

/// Deep wine-to-indigo wash over whatever is behind the menu.
fn velvet_backdrop() {
    let (sw, sh) = (screen_width(), screen_height());
    const BANDS: usize = 24;
    for i in 0..BANDS {
        let t = i as f32 / (BANDS - 1) as f32;
        let c = Color::new(0.34 - 0.24 * t, 0.02, 0.2 + 0.05 * t, 0.66);
        // Whole-pixel edges that meet exactly, so translucent bands never overlap into lines.
        let (top, bottom) = ((sh * i as f32 / BANDS as f32).round(), (sh * (i + 1) as f32 / BANDS as f32).round());
        draw_rectangle(0.0, top, sw, bottom - top, c);
    }
}

/// `n` tab buttons across the top of a tabbed screen.
fn tab_rects(n: usize) -> Vec<Rect> {
    let (sw, sh) = (screen_width(), screen_height());
    let total = (sh * 1.5).min(sw * 0.96);
    let gap = (sh * 0.015).min(total * 0.02);
    let w = ((total - gap * (n as f32 - 1.0)) / n as f32).max(1.0);
    (0..n).map(|i| Rect::new((sw - total) / 2.0 + i as f32 * (w + gap), sh * 0.06, w, sh * 0.095)).collect()
}

fn draw_tabs(names: &[&str], active: usize) {
    for (i, (r, name)) in tab_rects(names.len()).iter().zip(names).enumerate() {
        if i == active {
            draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.75, 0.15, 0.55, 0.95));
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 4.0, WHITE);
            label(name, r.x + r.w / 2.0, r.y + r.h * 0.66, r.h * 0.46, r.w * 0.9);
        } else {
            velvet_button(*r, name);
        }
    }
}

fn settings_rows(settings: &Settings) -> Vec<Rect> {
    let n = settings.rows().len();
    if n <= 6 {
        return menu_rows(n, 0.22);
    }
    // Long tabs are packed tighter, like the cheats menu.
    let (sw, sh) = (screen_width(), screen_height());
    let pitch = 0.78 / n as f32;
    (0..n).map(|i| Rect::new(sw / 2.0 - sh * 0.4, sh * (0.19 + i as f32 * pitch), sh * 0.8, sh * pitch * 0.84)).collect()
}

/// Handles a tap on the settings screen. Returns true when BACK was tapped.
fn settings_tap(settings: &mut Settings, p: Vec2) -> bool {
    if let Some(tab) = tab_rects(settings::TABS.len()).iter().position(|r| r.contains(p)) {
        settings.tab = tab;
        return false;
    }
    if let Some(row) = settings_rows(settings).iter().position(|r| r.contains(p)) {
        let closed = settings.tap(row);
        settings::set_vsync(settings.vsync);
        return closed;
    }
    false
}

fn draw_settings(settings: &Settings) {
    draw_tabs(&settings::TABS, settings.tab);
    for (r, text) in settings_rows(settings).iter().zip(settings.rows()) {
        velvet_button(*r, &text);
    }
}

fn cheats_rows(cheats: &Cheats) -> Vec<Rect> {
    // Up to seven rows, packed a little tighter than the other menus.
    let (sw, sh) = (screen_width(), screen_height());
    let n = cheats.rows(false, false).len();
    let pitch = (0.78 / n as f32).min(0.115);
    (0..n).map(|i| Rect::new(sw / 2.0 - sh * 0.4, sh * (0.19 + i as f32 * pitch), sh * 0.8, sh * pitch * 0.82)).collect()
}

/// Handles a tap on the cheats screen. Returns what the main loop has to do about it.
fn cheats_tap(cheats: &mut Cheats, p: Vec2, survival: bool, online: bool) -> cheats::Action {
    let tabs = cheats_tabs(survival, online);
    if let Some(tab) = tab_rects(tabs.len()).iter().position(|r| r.contains(p)) {
        cheats.tab = tabs[tab];
        return cheats::Action::None;
    }
    match cheats_rows(cheats).iter().position(|r| r.contains(p)) {
        Some(row) => cheats.tap(row),
        None => cheats::Action::None,
    }
}

fn draw_cheats(cheats: &Cheats, rainbow: bool, survival: bool, online: bool) {
    let tabs = cheats_tabs(survival, online);
    let names: Vec<&str> = tabs.iter().map(|t| cheats::TABS[*t]).collect();
    draw_tabs(&names, tabs.iter().position(|t| *t == cheats.tab).unwrap_or(0));
    for (r, text) in cheats_rows(cheats).iter().zip(cheats.rows(rainbow, survival)) {
        velvet_button(*r, &text);
    }
}

/// The lava source of the "build" scene, its height above the ground.
const LAVA_STEP: [i32; 3] = [54, 2, 47];

/// The "build" dev scene (see `JURTGAME_SCENE`), on flat ground at height `g`.
fn demo_build(w: &mut World, g: i32, save: &mut SurvivalSave) {
    let mut set = |x: i32, y: i32, z: i32, b: Block| {
        w.set(x, y, z, b);
    };
    // A pool with a boat on it, and a little lava.
    for x in 53..58 {
        for z in 57..62 {
            set(x, g - 1, z, Block::Water);
            set(x, g, z, Block::Water);
        }
    }
    for x in 58..61 {
        for z in 49..52 {
            set(x, g, z, Block::Lava);
        }
    }
    // A stone hut with a plank roof, a door facing the pool and a torch inside.
    for x in 60..66 {
        for z in 55..61 {
            for y in g + 1..g + 4 {
                let wall = x == 60 || x == 65 || z == 55 || z == 60;
                set(x, y, z, if wall { Block::Bricks } else { Block::Air });
            }
            set(x, g + 4, z, Block::Planks);
        }
    }
    set(60, g + 1, 58, world::Door { top: false, facing: 0, open: true }.block());
    set(60, g + 2, 58, world::Door { top: true, facing: 0, open: true }.block());
    set(64, g + 2, 57, Block::TorchXp);
    // Torches outside, a ladder up the hut and a sign beside the door.
    set(58, g + 1, 54, Block::Torch);
    set(57, g + 1, 63, Block::Torch);
    for y in g + 1..g + 5 {
        set(62, y, 54, Block::LadderZp);
    }
    set(59, g + 2, 56, Block::SignXp);
    // A lava source on a stone step; the scene starts it flowing (see LAVA_STEP).
    set(54, g + 1, 47, Block::Stone);
    set(LAVA_STEP[0], g + LAVA_STEP[1], LAVA_STEP[2], Block::Lava);
    w.changes.clear();
    save.signs.push(([59, g + 2, 56], ["WELCOME".into(), "TO THE".into(), "JURT HUT".into(), String::new()]));
    save.boats.push(([55.5, g as f32 + 0.85, 59.5], 0.3));
}

/// What is written on the signs nearby, drawn over the world where each board is, when
/// it faces the camera and nothing is in the way.
fn draw_sign_text(world: &World, game: &Game, mvp: Mat4, eye: Vec3, screen: Vec2) {
    let project = |p: Vec3| {
        let c = mvp * p.extend(1.0);
        (c.w > 0.05).then(|| vec2((c.x / c.w + 1.0) / 2.0 * screen.x, (1.0 - c.y / c.w) / 2.0 * screen.y))
    };
    for (cell, lines) in &game.signs {
        if lines.iter().all(|l| l.is_empty()) {
            continue;
        }
        let b = world.get(cell[0], cell[1], cell[2]);
        let Some((centre, normal)) = gameplay::sign_face(b, *cell) else { continue };
        let to_eye = eye - centre;
        let dist = to_eye.length();
        if dist > 14.0 || to_eye.dot(normal) <= 0.0 {
            continue;
        }
        // Hidden behind something: the first block on the way must be the sign itself.
        let dir = -to_eye / dist;
        if let Some(h) = world.raycast(eye.to_array(), dir.to_array(), dist + 0.3) {
            if h.block != *cell {
                continue;
            }
        }
        let right = Vec3::Y.cross(normal).normalize_or_zero();
        let front = centre + normal * 0.06;
        for (i, line) in lines.iter().enumerate() {
            let y = 0.17 - i as f32 * 0.115;
            let (Some(l), Some(r), Some(below)) = (
                project(front + right * -0.45 + Vec3::Y * y),
                project(front + right * 0.45 + Vec3::Y * y),
                project(front + Vec3::Y * (y - 0.1)),
            ) else {
                continue;
            };
            let mid = (l + r) / 2.0;
            let size = (below - mid).length() * 1.25;
            if line.is_empty() || !(1.5..400.0).contains(&size) {
                continue;
            }
            let m = measure_text(line, None, size as u16, 1.0);
            let width = (r - l).length();
            let size = if m.width > width { size * width / m.width } else { size };
            let m = measure_text(line, None, size as u16, 1.0);
            macroquad::prelude::draw_text(line, mid.x - m.width / 2.0, mid.y + size * 0.3, size, Color::new(0.12, 0.08, 0.04, 1.0));
        }
    }
}

/// Bars for the last frames: green is under 20 ms, yellow under 34 ms, red slower.
fn draw_frame_graph(ms: &[f32]) {
    let sh = screen_height();
    let (x, y, w, h) = (sh * 0.05, sh * 0.76, sh * 0.6, sh * 0.15);
    draw_rectangle(x, y, w, h, Color::new(0.0, 0.0, 0.0, 0.55));
    let bar = w / ms.len() as f32;
    for (i, v) in ms.iter().enumerate() {
        let t = (v / 50.0).clamp(0.0, 1.0);
        let c = if *v < 20.0 { GREEN } else if *v < 34.0 { YELLOW } else { RED };
        macroquad::prelude::draw_rectangle(x + i as f32 * bar, y + h * (1.0 - t), bar.max(1.0), h * t, c);
    }
    for (line, text) in [(16.7, "60"), (33.3, "30")] {
        let ly = y + h * (1.0 - line / 50.0);
        draw_line(x, ly, x + w, ly, 1.0, Color::new(1.0, 1.0, 1.0, 0.6));
        draw_text(text, x + w + 4.0, ly + 4.0, sh * 0.03, WHITE);
    }
}

const SPLASHES: [&str; 32] = [
    "Now with 100% more cubes!", "Held blocks float!", "Made in Rust!", "Velvet smooth!",
    "Mind the gap!", "Bridge responsibly!", "Scaffold is cheating!", "Don't look down!",
    "Touch grass!", "Zero textures!", "Procedurally generated!", "Cube-tastic!",
    "Sunsets included!", "Now with fog!", "Cheats included!", "It's a feature!",
    "Random seed inside!", "Gold is shiny!", "Press jump!", "Hand-placed pixels!",
    "Powered by macroquad!", "Also try noclip!", "Day and night!", "Built block by block!",
    "Pocket sized!", "Saves your world!", "Fly, you fools!", "Swing it!",
    "Pixels not included!", "Edge of the world ahead!", "Wear a helmet!", "Hello, world!",
];

fn pick_splash() -> &'static str {
    SPLASHES[macroquad::rand::gen_range(0, SPLASHES.len())]
}

fn now_secs() -> u64 {
    macroquad::miniquad::date::now() as u64
}

fn refresh_slots() -> [Option<save::Meta>; save::SLOTS] {
    std::array::from_fn(save::meta)
}

/// Each world slot is a wide button with a small delete button at its right end.
/// Each world slot's open, export and delete buttons.
fn slot_rects() -> Vec<(Rect, Rect, Rect)> {
    menu_rows(save::SLOTS, 0.2)
        .into_iter()
        .map(|r| {
            (
                Rect::new(r.x, r.y, r.w * 0.6, r.h),
                Rect::new(r.x + r.w * 0.62, r.y, r.w * 0.2, r.h),
                Rect::new(r.x + r.w * 0.84, r.y, r.w * 0.16, r.h),
            )
        })
        .collect()
}

/// The world list's bottom row: import and back.
fn worlds_footer() -> (Rect, Rect) {
    let r = menu_rows(6, 0.2)[5];
    (Rect::new(r.x, r.y, r.w * 0.49, r.h), Rect::new(r.x + r.w * 0.51, r.y, r.w * 0.49, r.h))
}

/// How many world files the import list shows (the newest).
const IMPORT_ROWS: usize = 5;

fn danger_button(r: Rect, text: &str) {
    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.5, 0.05, 0.08, 0.92));
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 3.0, Color::new(1.0, 0.5, 0.45, 0.95));
    label(text, r.x + r.w / 2.0, r.y + r.h * 0.66, r.h * 0.5, r.w * 0.92);
}

/// Yellow text under the right end of the title, gently pulsing but never tilted.
fn draw_splash(text: &str, right: f32, y: f32, base: f32) {
    let size = base * (1.0 + 0.06 * (get_time() as f32 * 4.0).sin());
    let width = measure_text(text, None, size.clamp(0.0, 512.0) as u16, 1.0).width;
    let Some(size) = fit_text(size, width, screen_width() * 0.45) else {
        return;
    };
    let x = right - measure_text(text, None, size as u16, 1.0).width;
    draw_text(text, x + 3.0, y + 3.0, size, Color::new(0.25, 0.2, 0.0, 1.0));
    draw_text(text, x, y, size, Color::new(1.0, 0.92, 0.1, 1.0));
}

/// A short message that fades after a moment, such as "SAVED".
fn draw_toast(toast: &mut (String, f32)) {
    if toast.1 <= 0.0 {
        return;
    }
    toast.1 -= get_frame_time();
    let (sw, sh) = (screen_width(), screen_height());
    let w = measure_text(&toast.0, None, (sh * 0.04) as u16, 1.0).width.min(sw * 0.8) + sh * 0.06;
    draw_rectangle(sw / 2.0 - w / 2.0, sh * 0.14, w, sh * 0.075, Color::new(0.1, 0.0, 0.1, 0.85));
    label(&toast.0, sw / 2.0, sh * 0.195, sh * 0.04, sw * 0.8);
}

fn conf() -> Conf {
    let mut conf = Conf { window_title: "jurtgame".into(), fullscreen: cfg!(target_os = "android"), ..Default::default() };
    // Linux: a native Wayland window where there is one. Through XWayland (and bridges like
    // xwayland-satellite on niri) the mouse lock does not hold; Wayland's own pointer lock
    // does. X11 is the fallback, or forced with JURTGAME_X11=1.
    conf.platform.linux_backend = if std::env::var_os("JURTGAME_X11").is_some() {
        miniquad::conf::LinuxBackend::X11Only
    } else {
        miniquad::conf::LinuxBackend::WaylandWithX11Fallback
    };
    conf
}

#[cfg(test)]
mod tests {
    use super::fit_text;

    #[test]
    fn text_only_ever_shrinks_to_fit() {
        assert_eq!(fit_text(40.0, 100.0, 200.0), Some(40.0));
        assert_eq!(fit_text(40.0, 200.0, 100.0), Some(20.0));
        // A squeezed layout: negative or zero sizes and widths draw nothing, never huge text.
        for (size, width, max_w) in [(-10.0, 0.0, -20.0), (0.0, 0.0, 50.0), (30.0, 0.0, -5.0), (30.0, 900.0, 0.5), (f32::NAN, 1.0, 1.0)] {
            assert_eq!(fit_text(size, width, max_w), None, "{size} {width} {max_w}");
        }
        assert_eq!(fit_text(30.0, 0.0, 5.0), Some(30.0));
    }
}

fn main() {
    macroquad::Window::from_config(conf(), amain());
}

async fn amain() {
    // A browser's console would only say "panic" without the message.
    #[cfg(target_arch = "wasm32")]
    std::panic::set_hook(Box::new(|info| {
        macroquad::miniquad::error!("jurtgame crashed: {}", info);
    }));
    simulate_mouse_with_touch(false);
    let mut seed = new_seed();
    // A small world for the main menu to orbit; playing loads or makes a real one.
    let mut world = World::generate(seed, WorldType::Inland, 96, 96);
    let mut renderer = Renderer::new(world.chunks().len());
    let mut shot_frames = 0u32;
    let mut settings = save::read_settings().map(|t| Settings::from_text(&t)).unwrap_or_default();
    if settings.player_name.is_empty() {
        settings.player_name = format!("Player{}", new_seed() % 1000);
    }
    // What is in the settings file, so it is only written when something changed.
    let mut saved_settings = settings.to_text();
    let mut cheats = Cheats::default();
    // Last 120 frame times for the debug overlay, and a once-a-second solid block count.
    let mut frame_ms = [0.0f32; 120];
    let mut frame_n = 0usize;
    let mut solid = (0usize, -10.0f64);
    let mut mode = Mode::Menu;
    let server_page = server_page();
    let locked = server_page.is_some();
    // Where leaving a world goes.
    let home = if locked { Page::Multiplayer } else { Page::Main };
    let mut page = home;
    // Off-screen image used when the world is drawn below screen resolution.
    let mut target: Option<RenderTarget> = None;
    settings::set_vsync(settings.vsync);
    let mut sounds = sound::Player::start();
    // When the last frame was let through by the FPS limit.
    let mut last_tick = get_time();

    let mut pos = spawn_point(&world);
    let (mut yaw, mut pitch, mut fall) = (0.0f32, -0.3f32, 0.0f32);
    let mut on_ground = false;
    // For footsteps and splashes: distance moved since the last sound, and whether the
    // player was in a liquid last frame.
    let mut stride = 0.0f32;
    let mut was_wet = false;
    // Whether jump was held last frame, so air jumps need a fresh press.
    let mut was_jump = false;
    let mut hotbar = DEFAULT_HOTBAR;
    let mut selected = 0;
    // The floating block in your hand, and the block it showed last frame.
    let mut hand = Hand::default();
    let mut last_held = Some(hotbar[selected]);
    // Game mode, and in survival everything the player owns and what lives around them.
    let mut game = Game::from_save(&SurvivalSave::new(GameMode::Creative, pos), 1);
    // The game mode picked for the next new world.
    let mut new_mode = GameMode::Survival;
    // Spin angle of the held item, and the waits between repeats while a button is held.
    let mut spin = 0.0f32;
    let (mut brk_cd, mut place_cd) = (0.0f32, 0.0f32);
    renderer.set_held_meshes(&held_meshes());
    // The block textures again, for item icons in the hotbar and the item list.
    let icons = Texture2D::from_rgba8(textures::ATLAS_W as u16, textures::ATLAS_H as u16, &textures::atlas());
    icons.set_filter(FilterMode::Nearest);
    let mut inventory_open = false;
    let mut touch = touch::State::default();
    // Whether the touch controls are showing, and what their changing button does.
    let mut touching = cfg!(target_os = "android");
    let mut context: Option<touch::Context> = None;
    // Times of recent break and place clicks, for the CPS counter.
    let mut clicks: [std::collections::VecDeque<f64>; 2] = Default::default();
    // PC mouse: whether the cursor is locked, and where it was last frame.
    let mut grabbed = false;
    // The browser held the mouse last frame (always true outside a browser).
    let mut was_locked = false;
    let mut last_mouse: Vec2 = mouse_position().into();
    // Binding a control is waiting for the click that started it to end.
    let mut capture_armed = false;
    // The on-screen keyboard is up for writing a sign (phones).
    let mut keyboard = false;
    // FPS averaged over half a second so the number is readable.
    let (mut frames, mut since, mut fps) = (0u32, 0.0f32, 0u32);

    // Saving: which slot is being played, the list shown in the menu, and messages.
    let mut slot: Option<usize> = None;
    let mut slots_meta = refresh_slots();
    let mut confirm_delete: Option<usize> = None;
    // World files in Downloads, while the import list is open.
    let mut import_list: Vec<std::path::PathBuf> = vec![];
    let mut menu_frames = 0u32;
    let mut toast: (String, f32) = (String::new(), 0.0);
    let mut paused = false;
    let mut autosave = 0.0f32;
    // A save being written on another thread, and a world being made or read in.
    let mut saving: Option<platform::Task<Result<(), String>>> = None;
    let mut opening: Option<Opening> = None;
    let mut splash = pick_splash();
    let mut prof = prof::Prof::new();
    // The soak test: seconds left, and its own clock for the autopilot.
    let mut soak: Option<(f32, f32)> = None;
    // Online play: the server being played on, the field being typed into on the
    // MULTIPLAYER screen, the player's password for their name and the server's own
    // password (neither is ever saved), and what joining is doing.
    let mut online: Option<online::Online> = None;
    let mut field: Option<usize> = None;
    // The player's skin, its picture for the SKIN screen (with the key it was made from),
    // the screen that one goes back to, and the files listed to choose from.
    let mut my_skin = skin::Skin::load();
    // What is worn without one, and the name its shirt colour was picked for.
    let mut plain_skin = (String::new(), Arc::new(skin::Skin::plain(online::colour_of(""))));
    let mut skin_picture: Option<(u64, Texture2D)> = None;
    let mut skin_back = home;
    let mut skin_list: Vec<std::path::PathBuf> = vec![];
    // How far the player has walked, for the swing of their model's legs, and where they
    // were last frame.
    let (mut walked, mut walked_from) = (0.0f32, Vec2::ZERO);
    let mut name_password = String::new();
    let mut server_password = String::new();
    let mut joining_status: (String, Option<f32>) = (String::new(), None);
    if let Some(host) = &server_page {
        settings.server_address = host.clone();
    }

    macro_rules! player {
        () => {
            save::Player { pos, yaw, pitch, time: settings.time, hotbar, selected, survival: game.to_save() }
        };
    }
    // Reports a finished background save. With `wait`, blocks until it is done.
    macro_rules! finish_save {
        ($wait:expr) => {
            if saving.as_mut().map_or(false, |t| $wait || t.is_finished()) {
                match saving.take().unwrap().join() {
                    Some(Ok(())) => toast = ("SAVED".to_string(), 1.5),
                    Some(Err(e)) => {
                        eprintln!("save failed: {e}");
                        toast = ("SAVE FAILED".to_string(), 3.0);
                    }
                    None => toast = ("SAVE FAILED".to_string(), 3.0),
                }
            }
        };
    }
    // Waits for a save in progress, for exporting or importing (which say how they went).
    macro_rules! wait_for_save {
        () => {
            if let Some(t) = saving.take() {
                let _ = t.join();
            }
        };
    }
    // Saves on another thread. The world copy is cheap: chunks are shared until edited.
    macro_rules! save_now {
        () => {
            if let Some(s) = slot {
                finish_save!(true);
                let (copy, p, at) = (world.clone(), player!(), now_secs());
                saving = Some(platform::Task::spawn(move || save::save(s, &copy, &p, at)));
                autosave = 0.0;
            }
        };
    }
    // Makes `$w` the world being played, in slot `$s` (`None`: not saved here, as online),
    // with the player as in `$p`.
    macro_rules! enter_world {
        ($s:expr, $w:expr, $p:expr) => {{
            let loaded: save::Player = $p;
            world = $w;
            seed = world.gen.seed;
            game = Game::from_save(&loaded.survival, seed as u64 ^ now_secs());
            if game.survival() {
                // Cheats stay out of survival; the HUD extras and the held item's looks stay.
                cheats.survival_reset();
            }
            renderer.reset(world.chunks().len());
            world.changes.clear();
            (pos, yaw, pitch) = (loaded.pos, loaded.yaw, loaded.pitch);
            (settings.time, hotbar, selected) = (loaded.time, loaded.hotbar, loaded.selected);
            fall = 0.0;
            on_ground = false;
            hand = Hand::default();
            last_held = None;
            slot = $s;
            (paused, inventory_open, cheats.open, settings.open) = (false, false, false, false);
            mode = Mode::Play;
            touch = touch::State::default();
            autosave = 0.0;
        }};
    }

    loop {
        if settings.to_text() != saved_settings {
            saved_settings = settings.to_text();
            if let Err(e) = save::write_settings(&saved_settings) {
                eprintln!("could not save settings: {e}");
            }
        }
        finish_save!(false);
        rainbow::set(settings.rainbow);
        // Smooth lighting is baked into the chunk meshes, so they are made again.
        if settings.fx.smooth != mesher::SMOOTH.load(std::sync::atomic::Ordering::Relaxed) {
            mesher::SMOOTH.store(settings.fx.smooth, std::sync::atomic::Ordering::Relaxed);
            renderer.remesh_all();
        }
        // Binding a control: wait for the click that chose the row to end, then take the
        // next key or button. Escape gives up. Nothing else sees the input meanwhile.
        let swallow = settings.capture.is_some();
        if let Some(a) = settings.capture {
            if !capture_armed {
                capture_armed = !controls::anything_down();
            } else if is_key_pressed(KeyCode::Escape) {
                settings.capture = None;
            } else if let Some(b) = controls::any_pressed() {
                settings.binds.set(a, b);
                settings.capture = None;
            }
        } else {
            capture_armed = false;
        }
        // Everything holds still while a menu is open.
        let editing = game.sign_edit.is_some();
        let chatting = online.as_ref().is_some_and(|o| o.typing.is_some());
        let frozen = paused || settings.open || cheats.open || inventory_open || game.dead || editing || chatting;
        let dt = if frozen { 0.0 } else { get_frame_time().min(0.05) * cheats.time_scale() };
        // A finger brings the touch controls up; the mouse or a key puts them away, on
        // machines that have them.
        touching = match settings.touch {
            settings::TouchMode::On => true,
            settings::TouchMode::Off if PC => false,
            _ => {
                if !touches().is_empty() {
                    true
                } else if PC && (get_last_key_pressed().is_some() || is_mouse_button_pressed(MouseButton::Left) || is_mouse_button_pressed(MouseButton::Right)) {
                    false
                } else {
                    touching
                }
            }
        };
        let ui = layout(touching);
        // The name online if there is a server, so the others see the same shirt.
        let name = online.as_ref().map_or(&settings.player_name, |o| &o.name);
        if plain_skin.0 != *name {
            plain_skin = (name.clone(), Arc::new(skin::Skin::plain(online::colour_of(name))));
        }
        if mode != Mode::Play {
            set_grab(&mut grabbed, false);
        }

        if mode == Mode::Menu {
            let (sw, sh) = (screen_width(), screen_height());
            let screen = vec2(sw, sh);
            let mut tap = touches().iter().find(|t| t.phase == TouchPhase::Started).map(|t| t.position);
            if is_mouse_button_pressed(MouseButton::Left) {
                tap = Some(mouse_position().into());
            }
            // Dev hook for testing menus without a mouse: JURTGAME_TAPS="frame:x:y,..." taps at
            // (x, y), fractions of the screen, on those menu frames.
            menu_frames += 1;
            // Dev hook for testing online play without typing: JURTGAME_JOIN=address joins
            // that server at once, as JURTGAME_NAME; JURTGAME_CHAT says something once in.
            if menu_frames == 2 && online.is_none() {
                if let Ok(address) = std::env::var("JURTGAME_JOIN") {
                    if let Some(n) = std::env::var("JURTGAME_NAME").ok().filter(|n| net::valid_name(n)) {
                        settings.player_name = n;
                    }
                    online = Some(online::Online::connect(&settings.player_name, &address, "", &std::env::var("JURTGAME_PASSWORD").unwrap_or_default()));
                    page = Page::Joining;
                }
            }
            if let Ok(taps) = std::env::var("JURTGAME_TAPS") {
                for t in taps.split(',') {
                    let v: Vec<f32> = t.split(':').filter_map(|n| n.parse().ok()).collect();
                    if v.len() == 3 && v[0] as u32 == menu_frames {
                        tap = Some(vec2(v[1] * sw, v[2] * sh));
                    }
                }
            }
            // Menus wait while a world is being made or read in, or a control is bound.
            let tap = if opening.is_some() || swallow { None } else { tap };
            if tap.is_some() {
                sound::emit(sound::Sfx::Click, None);
            }
            // A world file dropped on the window or chosen in the browser's picker.
            let mut incoming: Vec<Vec<u8>> = get_dropped_files()
                .into_iter()
                .filter_map(|f| f.bytes.or_else(|| f.path.and_then(|p| std::fs::read(p).ok())))
                .collect();
            incoming.extend(platform::take_picked());
            for bytes in incoming {
                if skin::png_size(&bytes).is_some() {
                    toast = use_skin(skin::Skin::from_png(&bytes).map(Some), &mut my_skin);
                    continue;
                }
                wait_for_save!();
                toast = match share::import(&bytes, &slots_meta) {
                    Ok(slot) => (format!("IMPORTED INTO SLOT {}", slot + 1), 3.0),
                    Err(e) => (format!("CANT IMPORT: {e}").to_uppercase(), 4.0),
                };
                slots_meta = refresh_slots();
                if page == Page::Import {
                    page = Page::Worlds;
                }
            }
            if opening.as_mut().map_or(false, |o| o.task.is_finished()) {
                let o = opening.take().unwrap();
                match o.task.join() {
                    Some(Ok((w, pl))) => {
                        enter_world!(Some(o.slot), w, pl);
                        if o.created {
                            save_now!();
                        }
                    }
                    Some(Err(e)) => toast = (format!("CANT LOAD: {e}").to_uppercase(), 3.0),
                    None => toast = ("SOMETHING WENT WRONG".to_string(), 3.0),
                }
            }
            // Typing into a field of the MULTIPLAYER screen; Tab moves on, Enter joins.
            let mut join_now = false;
            match field.filter(|_| page == Page::Multiplayer) {
                Some(f) => {
                    let text = match f {
                        0 => &mut settings.player_name,
                        1 => &mut settings.server_address,
                        2 => &mut name_password,
                        _ => &mut server_password,
                    };
                    let max = [net::NAME_MAX, 64, 64, 32][f];
                    while let Some(c) = get_char_pressed() {
                        if deletes(c) {
                            text.pop();
                            continue;
                        }
                        let ok = if f == 0 { c.is_ascii_alphanumeric() || c == '_' } else { c.is_ascii_graphic() };
                        if ok && text.len() < max {
                            text.push(c);
                        }
                    }
                    if is_key_pressed(KeyCode::Backspace) {
                        text.pop();
                    }
                    if is_key_pressed(KeyCode::Tab) {
                        field = Some((f + 1) % 4);
                        if locked && field == Some(1) {
                            field = Some(2);
                        }
                    }
                    if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                        field = None;
                        join_now = f > 0;
                    }
                    if is_key_pressed(KeyCode::Escape) {
                        field = None;
                    }
                    if field.is_none() && keyboard {
                        keyboard = false;
                        macroquad::miniquad::window::show_keyboard(false);
                    }
                }
                None => {
                    while get_char_pressed().is_some() {}
                    if keyboard {
                        keyboard = false;
                        macroquad::miniquad::window::show_keyboard(false);
                    }
                }
            }
            // Joining: connecting, then the world arriving.
            if page == Page::Joining {
                let step = match &mut online {
                    Some(o) => o.joining(),
                    None => online::Joining::Failed("NOT CONNECTED".into()),
                };
                match step {
                    online::Joining::Wait(text, progress) => joining_status = (text, progress),
                    online::Joining::Ready(b) => {
                        let (w, pl) = *b;
                        // Nothing is saved here: the server keeps the world and the player.
                        enter_world!(None, w, pl);
                        if let Some(o) = &mut online {
                            o.enter(&mut game, my_skin.as_deref());
                        }
                        page = Page::Multiplayer;
                    }
                    online::Joining::Failed(why) => {
                        online = None;
                        toast = (why, 5.0);
                        page = Page::Multiplayer;
                    }
                }
            }
            let hit = |r: &Rect| tap.map_or(false, |p| r.contains(p));
            let rows = menu_rows(if HAS_QUIT { 5 } else { 4 }, 0.33);
            match page {
                Page::Main => {
                    if hit(&rows[0]) {
                        page = Page::Worlds;
                        slots_meta = refresh_slots();
                        confirm_delete = None;
                    } else if hit(&rows[1]) {
                        page = Page::Multiplayer;
                        field = None;
                    } else if hit(&rows[2]) {
                        page = Page::Skin;
                        skin_back = Page::Main;
                    } else if hit(&rows[3]) {
                        page = Page::Settings;
                    } else if rows.len() > 4 && hit(&rows[4]) {
                        finish_save!(true);
                        macroquad::miniquad::window::order_quit();
                    }
                }
                Page::Worlds => {
                    if let Some(p) = tap {
                        let mut handled = false;
                        let (import, back) = worlds_footer();
                        if back.contains(p) {
                            page = Page::Main;
                            handled = true;
                        } else if import.contains(p) {
                            handled = true;
                            if cfg!(target_arch = "wasm32") {
                                platform::pick_file();
                            } else {
                                import_list = platform::import_candidates(share::EXTENSION);
                                page = Page::Import;
                            }
                        }
                        for (i, (open, export, delete)) in slot_rects().iter().enumerate() {
                            if handled {
                                break;
                            }
                            if slots_meta[i].is_some() && export.contains(p) {
                                // The newest save of this slot may still be on its way.
                                wait_for_save!();
                                toast = match share::export(i) {
                                    Ok(to) => {
                                        // The folder and file name; the full path would be too long to read.
                                        let parts: Vec<&str> = to.rsplitn(3, ['/', '\\']).collect();
                                        let short = if parts.len() >= 2 { format!("{}/{}", parts[1], parts[0]) } else { to.clone() };
                                        (format!("EXPORTED TO {short}"), 5.0)
                                    }
                                    Err(e) => (format!("CANT EXPORT: {e}").to_uppercase(), 4.0),
                                };
                                handled = true;
                            } else if slots_meta[i].is_some() && delete.contains(p) {
                                // Needs two taps so a slip never costs a world.
                                if confirm_delete == Some(i) {
                                    save::delete(i);
                                    slots_meta = refresh_slots();
                                    confirm_delete = None;
                                } else {
                                    confirm_delete = Some(i);
                                }
                                handled = true;
                            } else if open.contains(p) || (slots_meta[i].is_none() && (export.contains(p) || delete.contains(p))) {
                                confirm_delete = None;
                                handled = true;
                                if slots_meta[i].is_some() {
                                    // A save of this slot may still be on its way to disk.
                                    finish_save!(true);
                                    let task = platform::Task::spawn(move || save::load(i).map(|(w, p, _)| (w, p)));
                                    opening = Some(Opening { slot: i, created: false, task });
                                } else {
                                    page = Page::NewWorld(i);
                                }
                            }
                        }
                        if !handled {
                            confirm_delete = None;
                        }
                    }
                }
                Page::Import => {
                    if let Some(p) = tap {
                        let rows = menu_rows(6, 0.2);
                        if rows[5].contains(p) {
                            page = Page::Worlds;
                        }
                        for (r, path) in rows.iter().zip(import_list.iter().take(IMPORT_ROWS)) {
                            if r.contains(p) {
                                wait_for_save!();
                                toast = match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| share::import(&b, &slots_meta)) {
                                    Ok(slot) => (format!("IMPORTED INTO SLOT {}", slot + 1), 3.0),
                                    Err(e) => (format!("CANT IMPORT: {e}").to_uppercase(), 4.0),
                                };
                                slots_meta = refresh_slots();
                                page = Page::Worlds;
                            }
                        }
                    }
                }
                Page::Settings => {
                    if let Some(p) = tap {
                        if settings_tap(&mut settings, p) {
                            page = Page::Main;
                        }
                    }
                }
                Page::NewWorld(i) => {
                    let r = new_world_rows();
                    if hit(&r[0]) {
                        new_mode = if new_mode == GameMode::Survival { GameMode::Creative } else { GameMode::Survival };
                    } else if hit(&r[1]) {
                        let all = world::WorldSize::ALL;
                        let at = all.iter().position(|s| *s == settings.world_size).unwrap_or(0);
                        settings.world_size = all[(at + 1) % all.len()];
                    } else if hit(&r[2]) {
                        let all = WorldType::ALL;
                        let at = all.iter().position(|t| *t == settings.world_type).unwrap_or(0);
                        settings.world_type = all[(at + 1) % all.len()];
                    } else if hit(&r[3]) {
                        let (kind, side, seed, mode) = (settings.world_type, settings.world_size.side(), new_seed(), new_mode);
                        let task = platform::Task::spawn(move || {
                            let w = World::generate(seed, kind, side, side);
                            let spawn = spawn_point(&w);
                            let mut survival = SurvivalSave::new(mode, spawn);
                            // Animals are already grazing when the world opens.
                            let mut animals = mobs::Mobs::new(seed as u64 | 1);
                            animals.populate(&w, Vec3::from(spawn));
                            survival.animals = mobs::saved_animals(&animals);
                            let hotbar = DEFAULT_HOTBAR;
                            let pl = save::Player { pos: spawn, yaw: 0.0, pitch: -0.3, time: 0.4, hotbar, selected: 0, survival };
                            // Compresses the chunks now, while the menu says the world is
                            // being made, so the first save is quick. (In a browser saving
                            // cannot happen in the background.)
                            let _ = save::encode(&w, &pl, 0);
                            Ok((w, pl))
                        });
                        opening = Some(Opening { slot: i, created: true, task });
                        page = Page::Worlds;
                    } else if hit(&r[4]) {
                        page = Page::Worlds;
                    }
                }
                Page::Multiplayer => {
                    let r = multiplayer_rows(locked);
                    if let Some(p) = tap {
                        field = (0..4).find(|i| r[*i].contains(p));
                        // Asked for on every tap: the keyboard may have been closed with Back.
                        if field.is_some() {
                            keyboard = true;
                            macroquad::miniquad::window::show_keyboard(true);
                        }
                        if r[4].contains(p) {
                            join_now = true;
                        } else if r[5].contains(p) {
                            page = Page::Main;
                        } else if r[6].contains(p) {
                            page = Page::Skin;
                            skin_back = Page::Multiplayer;
                        }
                    }
                    if join_now {
                        if !net::valid_name(&settings.player_name) {
                            toast = ("NAMES ARE 1 TO 16 LETTERS, DIGITS OR _".into(), 4.0);
                        } else if settings.server_address.trim().is_empty() {
                            toast = ("TYPE THE SERVER'S ADDRESS FIRST".into(), 3.0);
                            field = Some(1);
                        } else {
                            online = Some(online::Online::connect(&settings.player_name, &settings.server_address, &server_password, &name_password));
                            joining_status = (String::new(), None);
                            page = Page::Joining;
                        }
                    }
                }
                Page::Skin => {
                    let [import, model, remove, back] = skin_buttons(my_skin.is_some());
                    if hit(&import) {
                        if cfg!(target_arch = "wasm32") {
                            platform::pick_file();
                        } else {
                            // On Android this shows the system's prompt the first time.
                            platform::downloads_permission(true);
                            skin_list = skins_in_downloads();
                            page = Page::SkinImport;
                        }
                    } else if let Some(s) = my_skin.clone().filter(|_| hit(&model)) {
                        toast = use_skin(Ok(Some(s.with_slim(!s.slim))), &mut my_skin);
                    } else if my_skin.is_some() && hit(&remove) {
                        toast = use_skin(Ok(None), &mut my_skin);
                    } else if hit(&back) {
                        page = skin_back;
                    }
                }
                Page::SkinImport => {
                    // The answer to the prompt comes while this screen is up: look again.
                    if cfg!(target_os = "android") && skin_list.is_empty() && menu_frames % 30 == 0 && platform::downloads_permission(false) {
                        skin_list = skins_in_downloads();
                    }
                    let rows = menu_rows(6, 0.2);
                    if hit(&rows[5]) {
                        page = Page::Skin;
                    }
                    if let Some((_, path)) = rows.iter().zip(skin_list.iter().take(IMPORT_ROWS)).find(|(r, _)| hit(r)) {
                        let read = std::fs::read(path).map_err(|e| e.to_string());
                        toast = use_skin(read.and_then(|b| skin::Skin::from_png(&b)).map(Some), &mut my_skin);
                        page = Page::Skin;
                    }
                }
                Page::Joining => {
                    if hit(&menu_rows(6, 0.2)[5]) {
                        online = None;
                        page = Page::Multiplayer;
                    }
                }
            }
            // Background: the middle of the world seen from a slow orbit.
            let t = get_time() as f32 * 0.07;
            let mid = vec2(world.width() as f32 / 2.0, world.depth() as f32 / 2.0);
            let centre = vec3(mid.x, world.height(mid.x as i32, mid.y as i32).max(30) as f32, mid.y);
            let eye = centre + vec3(t.cos() * 46.0, 24.0, t.sin() * 46.0);
            let look = (centre - eye).normalize();
            let mvp = render::view_matrix(eye, look, screen, 220.0, 70.0);
            let sky = sky::at(settings.time);
            let scene = Scene {
                light: sky.light,
                outline: None,
                sun: None,
                moon: None,
                held: None,
                arm: None,
                props: vec![],
                fog: [0.0, 1.0, 0.0],
                fx: settings.fx,
                eye,
                far_mvp: render::view_matrix(eye, look, screen, 2000.0, 70.0),
                sun_dir: sky.sun,
                time: (get_time() % 3600.0) as f32,
                here: [1.0, 0.0],
                under: None,
                fullbright: false,
            };
            renderer.stream(&world, mid, MENU_RADIUS);
            let all: Vec<usize> = chunks_near(&world, mid, MENU_RADIUS).into_iter().map(|c| c.1).collect();
            let post_pass = if settings.fx.post() && screen.x >= 2.0 && screen.y >= 2.0 {
                renderer.post_pass((screen.x as u32, screen.y as u32))
            } else {
                None
            };
            renderer.draw(post_pass, &all, mvp, sky.colour, &scene);
            if post_pass.is_some() {
                renderer.composite(&scene);
            }
            // For checking how the world looks without a person at the screen:
            // JURTGAME_SHOT=file.png saves the title screen's world (without the menu) once it
            // has loaded, then quits. JURTGAME_TIME=0.3 sets the time of day for it.
            if let (Ok(path), None) = (std::env::var("JURTGAME_SHOT"), std::env::var_os("JURTGAME_JOIN")) {
                if let Some(t) = std::env::var("JURTGAME_TIME").ok().and_then(|t| t.parse().ok()) {
                    settings.time = t;
                }
                // JURTGAME_SCENE=survival (or inventory, table, furnace, chest, dead) shows a
                // small survival world instead, with creatures in view.
                #[allow(unused_assignments)]
                if let Ok(name) = std::env::var("JURTGAME_SCENE") {
                    if name == "soak" {
                        // JURTGAME_SOAK seconds (default 60) of autopilot on a large world, in
                        // slot 6, then the timing summary. Use with JURTGAME_PROFILE=1.
                        let secs = std::env::var("JURTGAME_SOAK").ok().and_then(|s| s.parse().ok()).unwrap_or(60.0);
                        let w = World::generate(seed, WorldType::Inland, 1024, 1024);
                        let spawn = spawn_point(&w);
                        let mut hb = DEFAULT_HOTBAR;
                        hb[3] = Item::Block(Block::Water);
                        hb[0] = Item::Block(Block::Torch);
                        hb[4] = Item::Block(Block::Lava);
                        hb[5] = Item::Tool(Tool::Hammer);
                        let pl = save::Player { pos: spawn, yaw: 0.0, pitch: -0.5, time: 0.45, hotbar: hb, selected: 0, survival: SurvivalSave::new(GameMode::Creative, spawn) };
                        enter_world!(Some(save::SLOTS - 1), w, pl);
                        soak = Some((secs, 0.0));
                        next_frame().await;
                        continue;
                    }
                    let mut w = World::generate(seed, WorldType::Flat, 128, 128);
                    // The lowest of a few columns: a tree on one of them is not the ground.
                    let ground = (0..16).map(|i| w.height(i * 8 + 1, 3)).min().unwrap();
                    for x in 40..88 {
                        for z in 40..88 {
                            for y in ground + 1..H {
                                w.set(x, y, z, Block::Air);
                            }
                        }
                    }
                    let spawn = [50.5, ground as f32 + 1.0, 52.5];
                    // "build": water, lava, a hut with a door, torches, a ladder, a sign and
                    // a boat, for looking at light and liquids.
                    let mut build = SurvivalSave::new(GameMode::Survival, spawn);
                    let built = matches!(name.as_str(), "build" | "swim" | "boat" | "hut" | "lava");
                    if built {
                        demo_build(&mut w, ground, &mut build);
                    }
                    let pl = save::Player { pos: spawn, yaw: 0.6, pitch: -0.25, time: settings.time, hotbar: DEFAULT_HOTBAR, selected: 1, survival: build };
                    enter_world!(Some(0), w, pl);
                    slot = None;
                    if built {
                        // Entering a world settles its liquids; this one flows down its step.
                        world.changes.push([LAVA_STEP[0], ground + LAVA_STEP[1], LAVA_STEP[2]]);
                    }
                    if !built {
                        game.demo(&name, &world, pos, yaw);
                    }
                    // "swim" is under the pool's water; "lava" looks at lava flowing down a
                    // step; "controls" opens that settings
                    // tab; "creative" shows the creative item list.
                    match name.as_str() {
                        "swim" => (pos, pitch) = ([54.5, ground as f32 - 0.9, 58.5], 0.1),
                        "boat" => (pos, yaw, pitch) = ([52.5, ground as f32 + 1.0, 56.5], 0.785, -0.45),
                        "hut" => (pos, yaw, pitch) = ([64.3, ground as f32 + 1.0, 59.3], 3.6, -0.15),
                        "lava" => (pos, yaw, pitch) = ([58.5, ground as f32 + 2.0, 52.5], -2.2, -0.35),
                        "controls" => (settings.open, settings.tab) = (true, settings::CONTROLS_TAB),
                        "creative" => {
                            game.mode = GameMode::Creative;
                            game.mobs.list.clear();
                        }
                        _ => {}
                    }
                    inventory_open = game.screen.is_some() || name == "creative";
                    shot_frames = 0;
                    next_frame().await;
                    continue;
                }
                shot_frames += 1;
                let frames = std::env::var("JURTGAME_FRAMES").ok().and_then(|f| f.parse().ok()).unwrap_or(300);
                // With JURTGAME_TAPS the shot shows the menu too, taken once it is drawn.
                if shot_frames == frames && std::env::var_os("JURTGAME_TAPS").is_none() {
                    get_screen_data().export_png(&path);
                    std::process::exit(0);
                }
            }
            set_default_camera();
            velvet_backdrop();
            settings.rules = None;
            match page {
                Page::Main => {
                    label("jurtgame", sw / 2.0, sh * 0.2, sh * 0.11, sw * 0.9);
                    let title_w = measure_text("jurtgame", None, (sh * 0.11) as u16, 1.0).width.min(sw * 0.9);
                    draw_splash(splash, sw / 2.0 + title_w / 2.0, sh * 0.26, sh * 0.045);
                    label(&format!("v{VERSION}"), sw - sh * 0.13, sh * 0.975, sh * 0.04, sh * 0.24);
                    label("made by jurtling", sw / 2.0, sh * 0.925, sh * 0.04, sh * 0.8);
                    label("original by velvet", sw / 2.0, sh * 0.975, sh * 0.035, sh * 0.8);
                    let names = ["PLAY", "MULTIPLAYER", "SKIN", "SETTINGS", "QUIT"];
                    for (r, name) in rows.iter().zip(names) {
                        velvet_button(*r, name);
                    }
                }
                Page::Worlds => {
                    label("WORLDS", sw / 2.0, sh * 0.15, sh * 0.09, sw * 0.9);
                    for (i, (open, export, delete)) in slot_rects().iter().enumerate() {
                        match slots_meta[i] {
                            Some(m) => {
                                let what = format!("{} {} {}", m.mode.name(), size_name(m.width, m.depth), m.kind.name());
                                // Two lines, so the text stays readable beside EXPORT and X.
                                velvet_button(*open, "");
                                let r = *open;
                                label(&format!("SLOT {} - {}", i + 1, save::ago(now_secs(), m.saved_at)), r.x + r.w / 2.0, r.y + r.h * 0.45, r.h * 0.42, r.w * 0.92);
                                label(&what, r.x + r.w / 2.0, r.y + r.h * 0.84, r.h * 0.34, r.w * 0.92);
                                velvet_button(*export, "EXPORT");
                                danger_button(*delete, if confirm_delete == Some(i) { "SURE?" } else { "X" });
                            }
                            None => {
                                let all = slot_rects();
                                let r = Rect::new(open.x, open.y, all[i].2.x + all[i].2.w - open.x, open.h);
                                velvet_button(r, &format!("SLOT {}: EMPTY - TAP TO CREATE", i + 1));
                            }
                        }
                    }
                    let (import, back) = worlds_footer();
                    velvet_button(import, "IMPORT");
                    velvet_button(back, "BACK");
                    if PC {
                        label("or drop a .vgame file on this window", sw / 2.0, sh * 0.985, sh * 0.03, sw * 0.9);
                    }
                }
                Page::Settings => draw_settings(&settings),
                Page::Import => {
                    label("IMPORT A WORLD", sw / 2.0, sh * 0.15, sh * 0.09, sw * 0.9);
                    let rows = menu_rows(6, 0.2);
                    let from = platform::downloads().display().to_string();
                    if import_list.is_empty() {
                        label(&format!("no .vgame files in {from}"), sw / 2.0, sh * 0.4, sh * 0.04, sw * 0.9);
                        if PC {
                            label("you can also drop one on this window", sw / 2.0, sh * 0.47, sh * 0.04, sw * 0.9);
                        }
                    } else {
                        label(&format!("newest in {from}"), sw / 2.0, sh * 0.19, sh * 0.03, sw * 0.9);
                    }
                    for (r, path) in rows.iter().zip(import_list.iter().take(IMPORT_ROWS)) {
                        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        velvet_button(*r, &name);
                    }
                    velvet_button(rows[5], "BACK");
                }
                Page::NewWorld(i) => {
                    label(&format!("NEW WORLD - SLOT {}", i + 1), sw / 2.0, sh * 0.15, sh * 0.09, sw * 0.9);
                    let r = new_world_rows();
                    let size = settings.world_size;
                    velvet_button(r[0], &format!("MODE: {}", new_mode.name()));
                    velvet_button(r[1], &format!("SIZE: {} ({}x{})", size.name(), size.side(), size.side()));
                    velvet_button(r[2], &format!("TYPE: {}", settings.world_type.name()));
                    velvet_button(r[3], "CREATE WORLD");
                    velvet_button(r[4], "BACK");
                }
                Page::Multiplayer => {
                    label("MULTIPLAYER", sw / 2.0, sh * 0.15, sh * 0.09, sw * 0.9);
                    let r = multiplayer_rows(locked);
                    if let Some(host) = &server_page {
                        label(&format!("SERVER: {host}"), sw / 2.0, sh * 0.235, sh * 0.042, sw * 0.9);
                    }
                    let blink = if (get_time() * 2.0) as i64 % 2 == 0 { "_" } else { " " };
                    let (mine, theirs) = ("*".repeat(name_password.len()), "*".repeat(server_password.len()));
                    let values = [settings.player_name.as_str(), settings.server_address.as_str(), mine.as_str(), theirs.as_str()];
                    for (i, name) in ["NAME", "SERVER ADDRESS", "YOUR PASSWORD", "SERVER PASSWORD"].iter().enumerate() {
                        if r[i].w == 0.0 {
                            continue;
                        }
                        let typing = field == Some(i);
                        let shown = if values[i].is_empty() && !typing {
                            if i >= 2 { "(NONE)" } else { "(TAP TO TYPE)" }
                        } else {
                            values[i]
                        };
                        velvet_button(r[i], &format!("{name}: {shown}{}", if typing { blink } else { "" }));
                        if typing {
                            draw_rectangle_lines(r[i].x - 3.0, r[i].y - 3.0, r[i].w + 6.0, r[i].h + 6.0, 3.0, WHITE);
                        }
                    }
                    velvet_button(r[4], "JOIN");
                    velvet_button(r[6], "SKIN");
                    if !locked {
                        velvet_button(r[5], "BACK");
                        label("ADDRESSES LOOK LIKE 192.168.1.20 OR play.example.com:27615", sw / 2.0, sh * 0.915, sh * 0.032, sw * 0.95);
                    }
                    label("YOUR PASSWORD LOCKS YOUR NAME ON THAT SERVER: THE FIRST TIME SETS IT", sw / 2.0, sh * 0.96, sh * 0.032, sw * 0.95);
                    if let Some(f) = field {
                        typing_bar(["NAME", "SERVER ADDRESS", "YOUR PASSWORD", "SERVER PASSWORD"][f], values[f]);
                    }
                }
                Page::Skin => {
                    label("SKIN", sw / 2.0, sh * 0.13, sh * 0.09, sw * 0.9);
                    let px = sh * 0.44 / 32.0;
                    let worn = my_skin.as_ref().unwrap_or(&plain_skin.1);
                    if skin_picture.as_ref().map(|p| p.0) != Some(worn.key) {
                        let t = Texture2D::from_rgba8(skin::SIZE as u16, skin::SIZE as u16, &worn.rgba);
                        t.set_filter(FilterMode::Nearest);
                        skin_picture = Some((worn.key, t));
                    }
                    let t = &skin_picture.as_ref().unwrap().1;
                    draw_skin(t, worn.slim, sw / 2.0 - sh * 0.18, sh * 0.19, px, false);
                    draw_skin(t, worn.slim, sw / 2.0 + sh * 0.18, sh * 0.19, px, true);
                    let [import, model, remove, back] = skin_buttons(my_skin.is_some());
                    velvet_button(import, "IMPORT");
                    velvet_button(back, "BACK");
                    if let Some(s) = &my_skin {
                        velvet_button(model, if s.slim { "ARMS: SLIM" } else { "ARMS: WIDE" });
                        velvet_button(remove, "REMOVE");
                    }
                    let hint = if PC { "takes standard 64 x 64 or 64 x 32 skins; you can also drop one on this window" } else { "takes standard 64 x 64 or 64 x 32 skins" };
                    label(hint, sw / 2.0, sh * 0.925, sh * 0.032, sw * 0.95);
                }
                Page::SkinImport => {
                    label("IMPORT A SKIN", sw / 2.0, sh * 0.15, sh * 0.09, sw * 0.9);
                    let rows = menu_rows(6, 0.2);
                    let from = platform::downloads().display().to_string();
                    if skin_list.is_empty() {
                        label(&format!("no skin pictures (.png, 64 x 64 or 64 x 32) in {from}"), sw / 2.0, sh * 0.4, sh * 0.035, sw * 0.95);
                        if !platform::downloads_permission(false) {
                            label("jurtgame needs your permission to see them: tap BACK, then IMPORT to be asked", sw / 2.0, sh * 0.47, sh * 0.035, sw * 0.95);
                            label("if Android no longer asks, allow photos and files in its app settings", sw / 2.0, sh * 0.53, sh * 0.035, sw * 0.95);
                        }
                    } else {
                        label(&format!("newest in {from}"), sw / 2.0, sh * 0.19, sh * 0.03, sw * 0.9);
                    }
                    for (r, path) in rows.iter().zip(skin_list.iter().take(IMPORT_ROWS)) {
                        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        velvet_button(*r, &name);
                    }
                    velvet_button(rows[5], "BACK");
                }
                Page::Joining => {
                    label("JOINING", sw / 2.0, sh * 0.2, sh * 0.09, sw * 0.9);
                    label(&joining_status.0, sw / 2.0, sh * 0.42, sh * 0.05, sw * 0.9);
                    if let Some(p) = joining_status.1 {
                        let bar = Rect::new(sw / 2.0 - sh * 0.4, sh * 0.5, sh * 0.8, sh * 0.04);
                        draw_rectangle(bar.x, bar.y, bar.w, bar.h, Color::new(0.0, 0.0, 0.0, 0.5));
                        draw_rectangle(bar.x, bar.y, bar.w * p.clamp(0.0, 1.0), bar.h, Color::new(1.0, 0.45, 0.8, 0.95));
                        draw_rectangle_lines(bar.x, bar.y, bar.w, bar.h, 2.0, WHITE);
                    }
                    velvet_button(menu_rows(6, 0.2)[5], "CANCEL");
                }
            }
            if let Some(o) = &opening {
                draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.7));
                let text = if o.created { "GENERATING WORLD..." } else { "LOADING WORLD..." };
                label(text, sw / 2.0, sh * 0.5, sh * 0.08, sw * 0.9);
            }
            draw_toast(&mut toast);
            if let (Ok(path), Some(_)) = (std::env::var("JURTGAME_SHOT"), std::env::var_os("JURTGAME_TAPS")) {
                if std::env::var("JURTGAME_FRAMES").ok().and_then(|f| f.parse().ok()) == Some(menu_frames) {
                    get_screen_data().export_png(&path);
                    std::process::exit(0);
                }
            }
            sounds.play_queued(Vec3::splat(1e9), settings.volume);
            next_frame().await;
            continue;
        }

        prof.begin();
        // Browsers let go of the mouse on Escape without telling the game, so losing it
        // pauses. If a lock request was refused (it needs a click), the next click asks again.
        let locked = platform::pointer_locked();
        if grabbed && was_locked && !locked {
            paused = true;
            set_grab(&mut grabbed, false);
        } else if grabbed && !locked && is_mouse_button_pressed(MouseButton::Left) {
            set_cursor_grab(true);
        }
        was_locked = locked;
        // Online: what the server sent since the last frame.
        let mut ended = None;
        if let Some(o) = &mut online {
            for e in o.poll(&mut world, &mut renderer, &mut game, Vec3::from(pos)) {
                match e {
                    online::Event::Teleport(p) => {
                        pos = p.to_array();
                        (fall, on_ground) = (0.0, false);
                        game.riding = None;
                    }
                    online::Event::Mode(m) => {
                        game.mode = m;
                        if game.survival() {
                            cheats.survival_reset();
                        }
                        game.dead = false;
                        toast = (format!("{} MODE", m.name()), 2.5);
                    }
                    online::Event::Ended(why) => ended = Some(why),
                }
            }
            if let Some(t) = o.time.take() {
                settings.time = t;
            }
            if shot_frames == 120 {
                if let Ok(text) = std::env::var("JURTGAME_CHAT") {
                    o.send_chat(&text);
                }
            }
        }
        if let Some(why) = ended {
            online = None;
            (paused, inventory_open, cheats.open, settings.open) = (false, false, false, false);
            game.sign_edit = None;
            mode = Mode::Menu;
            page = Page::Multiplayer;
            toast = (why, 6.0);
            next_frame().await;
            continue;
        }
        let cells = inventory_cells();
        if slot.is_some() {
            autosave += dt;
            let every = if soak.is_some() { 6.0 } else { 30.0 };
            if autosave >= every {
                save_now!();
            }
        }
        prof.mark("save");
        let mut walk = Vec2::ZERO;
        let (mut jump, mut brk, mut place) = (false, false, false);
        let (mut brk_down, mut place_down) = (false, false);

        // The mouse only steers when the cursor was already locked as this frame began.
        let mouse_look = grabbed;
        let input = controls::Input { mouse: grabbed && !swallow };
        let binds = settings.binds;
        // A bound action, unless the keys are busy elsewhere (binding, writing a sign).
        let keys_free = !swallow && !editing && !chatting;
        let down = |a: controls::Action| keys_free && binds.down(a, &input);
        let pressed = |a: controls::Action| keys_free && binds.pressed(a, &input);
        let mut events = touches();
        if swallow {
            events.clear();
        }
        // Writing on a sign: typed letters go on it, Enter moves down a line.
        if editing {
            if !keyboard {
                keyboard = true;
                macroquad::miniquad::window::show_keyboard(true);
            }
            while let Some(c) = get_char_pressed() {
                if deletes(c) {
                    game.type_sign(None, false, true);
                } else {
                    game.type_sign(Some(c), false, false);
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                game.type_sign(None, false, true);
            }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                game.type_sign(None, true, false);
            }
            if is_key_pressed(KeyCode::Escape) {
                game.sign_edit = None;
            }
            let mut taps: Vec<Vec2> = events.iter().filter(|t| t.phase == TouchPhase::Started).map(|t| t.position).collect();
            if PC && is_mouse_button_pressed(MouseButton::Left) {
                taps.push(mouse_position().into());
            }
            let (lines, done) = Game::sign_editor_rects();
            for p in taps {
                if done.contains(p) {
                    game.sign_edit = None;
                } else {
                    macroquad::miniquad::window::show_keyboard(true);
                    if let (Some(i), Some(e)) = (lines.iter().position(|r| r.contains(p)), &mut game.sign_edit) {
                        e.1 = i;
                    }
                }
            }
            events.clear();
        } else if let Some(o) = online.as_mut().filter(|o| o.typing.is_some()) {
            // Chat: typed letters go on the line, Enter sends it, Escape gives up.
            if !keyboard {
                keyboard = true;
                macroquad::miniquad::window::show_keyboard(true);
            }
            if events.iter().any(|t| t.phase == TouchPhase::Started) {
                macroquad::miniquad::window::show_keyboard(true);
            }
            let line = o.typing.as_mut().unwrap();
            while let Some(c) = get_char_pressed() {
                if deletes(c) {
                    line.pop();
                } else if (c.is_ascii_graphic() || c == ' ') && line.len() < net::CHAT_MAX {
                    line.push(c);
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                line.pop();
            }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                let line = o.typing.take().unwrap_or_default();
                o.send_chat(&line);
            } else if is_key_pressed(KeyCode::Escape) {
                o.typing = None;
            }
            events.clear();
        } else {
            // Letters typed while playing are not kept for the next sign.
            while get_char_pressed().is_some() {}
            if keyboard {
                keyboard = false;
                macroquad::miniquad::window::show_keyboard(false);
            }
        }
        // PC: while a menu is open the cursor is free, and a left click taps the menu like a finger.
        let menu_open = paused || settings.open || cheats.open || inventory_open || game.dead;
        if PC && !grabbed && menu_open && is_mouse_button_pressed(MouseButton::Left) {
            events.push(Touch { id: u64::MAX, phase: TouchPhase::Started, position: mouse_position().into() });
        }
        // With the touch controls switched on, the mouse works them as one finger, for
        // touchscreens that only pretend to be a mouse.
        if PC && !menu_open && settings.touch == settings::TouchMode::On && touches().is_empty() && !swallow && !editing && !chatting {
            let phase = if is_mouse_button_pressed(MouseButton::Left) {
                Some(TouchPhase::Started)
            } else if is_mouse_button_released(MouseButton::Left) {
                Some(TouchPhase::Ended)
            } else {
                is_mouse_button_down(MouseButton::Left).then_some(TouchPhase::Moved)
            };
            if let Some(phase) = phase {
                events.push(Touch { id: u64::MAX - 1, phase, position: mouse_position().into() });
            }
        }

        // Fingers that no menu or button at the top takes, for the touch controls.
        settings.rules = online.is_none().then(|| (game.difficulty, game.keep_inventory));
        let mut fingers = vec![];
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        use controls::Action as A;
        let look_now = vec3(yaw.cos() * pitch.cos(), pitch.sin(), yaw.sin() * pitch.cos());
        for t in events {
            let p = t.position;
            let began = t.phase == TouchPhase::Started;
            if game.dead {
                if began {
                    let [again, quit] = gameplay::death_buttons();
                    if again.contains(p) || quit.contains(p) {
                        pos = game.respawn();
                        (fall, on_ground) = (0.0, false);
                        for _ in 0..400 {
                            if !world.collides(pos) {
                                break;
                            }
                            pos[1] += 0.5;
                        }
                    }
                    if quit.contains(p) {
                        save_now!();
                        mode = Mode::Menu;
                        page = home;
                        if let Some(mut o) = online.take() {
                            o.leave(Some(player!()));
                            page = Page::Multiplayer;
                        }
                        splash = pick_splash();
                    }
                }
                continue;
            }
            // Menus over the game click when tapped (item screens click in their own code).
            if began && (paused || settings.open || cheats.open || inventory_open && !game.survival() || ui.pause.contains(p)) {
                sound::emit(sound::Sfx::Click, None);
            }
            // Phones: the CHAT button beside PAUSE opens the chat.
            if began && touching && !paused && !settings.open && !inventory_open && !cheats.open && chat_button(&ui).contains(p) {
                if let Some(o) = &mut online {
                    o.typing = Some(String::new());
                    break;
                }
            }
            if began && touching && !paused && !settings.open && !inventory_open && !cheats.open && view_button(&ui).contains(p) {
                settings.camera = (settings.camera + 1) % 3;
                continue;
            }
            if began && !paused && !settings.open && !inventory_open && !cheats.open && ui.pause.contains(p) {
                paused = true;
                touch.release();
                save_now!();
                break;
            }
            if paused {
                if began {
                    if let Some(row) = menu_rows(6, 0.2).iter().position(|r| r.contains(p)) {
                        match row {
                            0 => paused = false,
                            1 => (paused, inventory_open) = (false, true),
                            2 => {
                                (paused, cheats.open) = (false, true);
                                if !cheats_tabs(game.survival(), online.is_some()).contains(&cheats.tab) {
                                    cheats.tab = 2;
                                }
                            }
                            3 => (paused, settings.open) = (false, true),
                            4 if online.is_some() => {
                                paused = false;
                                if let Some(o) = &mut online {
                                    o.typing = Some(String::new());
                                }
                            }
                            4 => save_now!(),
                            _ => {
                                save_now!();
                                paused = false;
                                mode = Mode::Menu;
                                page = home;
                                if let Some(mut o) = online.take() {
                                    o.leave(Some(player!()));
                                    page = Page::Multiplayer;
                                }
                                splash = pick_splash();
                            }
                        }
                    }
                }
                continue;
            }
            if cheats.open {
                if began {
                    match cheats_tap(&mut cheats, p, game.survival(), online.is_some()) {
                        cheats::Action::ToggleMode => {
                            game.set_mode(if game.survival() { GameMode::Creative } else { GameMode::Survival });
                            if game.survival() {
                                cheats.survival_reset();
                            }
                            toast = (format!("{} MODE", game.mode.name()), 2.5);
                        }
                        cheats::Action::NextTime => settings.skip_time = true,
                        cheats::Action::Platform => {
                            let block = hotbar[selected].block().unwrap_or(Block::Planks);
                            let (cx, cy, cz) = (pos[0].floor() as i32, pos[1].floor() as i32 - 1, pos[2].floor() as i32);
                            let cells: Vec<[i32; 3]> =
                                (-3..=3).flat_map(|dx| (-3..=3).map(move |dz| [cx + dx, cy, cz + dz])).collect();
                            fill(&mut world, &mut renderer, &cells, block);
                        }
                        cheats::Action::Tower => {
                            let block = hotbar[selected].block().unwrap_or(Block::Planks);
                            let (cx, cy, cz) = (pos[0].floor() as i32, pos[1].floor() as i32 - 1, pos[2].floor() as i32);
                            if cy + 12 < H {
                                let cells: Vec<[i32; 3]> = (0..=10).map(|dy| [cx, cy + dy, cz]).collect();
                                fill(&mut world, &mut renderer, &cells, block);
                                pos[1] += 10.0;
                                fall = 0.0;
                            }
                        }
                        cheats::Action::Clear => {
                            let centre = [pos[0].floor() as i32, pos[1].floor() as i32 + 1, pos[2].floor() as i32];
                            break_cube(&mut world, &mut renderer, centre, 4);
                        }
                        cheats::Action::Rainbow => settings.rainbow = !settings.rainbow,
                        cheats::Action::TpSpawn => {
                            pos = spawn_point(&world);
                            fall = 0.0;
                        }
                        cheats::Action::TpSky => {
                            pos[1] = (pos[1] + 20.0).min(H as f32 + 50.0);
                            fall = 0.0;
                        }
                        _ => {}
                    }
                }
                continue;
            }
            if settings.open {
                let closed = began && settings_tap(&mut settings, p);
                if let Some((difficulty, keep)) = settings.rules {
                    game.set_difficulty(difficulty);
                    game.keep_inventory = keep;
                }
                if closed {
                    settings.open = false;
                }
                continue;
            }
            if inventory_open && game.survival() {
                if began && game.ui_tap(p, false, shift, ui.pause, pos, look_now) {
                    inventory_open = false;
                }
                continue;
            }
            if inventory_open {
                // Tap a hotbar slot to choose it, then a block to put in that slot.
                if began {
                    if ui.pause.contains(p) {
                        inventory_open = false;
                    } else if let Some(i) = ui.slots.iter().position(|r| r.contains(p)) {
                        selected = i;
                    } else if let Some(i) = cells.iter().position(|r| r.contains(p)) {
                        hotbar[selected] = Item::all()[i];
                    }
                }
                continue;
            }
            fingers.push(t);
        }

        // Touch: a joystick, buttons, and the world itself to look, tap and hold.
        let mut wishes = touch::Wishes::default();
        if touching && !(paused || settings.open || cheats.open || inventory_open || game.dead || editing || chatting) {
            let at = touch::layout(screen_width(), screen_height(), hotbar_area(&ui), settings.left_handed);
            let mut slot_rects = ui.slots.to_vec();
            slot_rects.push(ui.more);
            wishes = touch.frame(&fingers, &at, &slot_rects, screen_height(), get_time(), context.is_some(), cheats.fly);
            walk = wishes.walk;
            yaw += wishes.look.x * 3.5 * settings.sens;
            pitch -= wishes.look.y * 3.0 * settings.sens;
            jump |= wishes.jump;
            if wishes.double_jump && !game.survival() {
                cheats.fly = !cheats.fly;
            }
            match wishes.slot_tapped {
                // Tapping the slot you already hold, or the button after the last one,
                // opens the inventory.
                Some(i) if i == 6 || i == selected => {
                    inventory_open = true;
                    touch.release();
                }
                Some(i) => selected = i,
                None => {}
            }
            if let Some(i) = wishes.slot_held.filter(|i| *i < 6 && game.survival()) {
                let eye = vec3(pos[0], pos[1] + EYE, pos[2]);
                game.throw(i, false, eye, look_now);
            }
        } else {
            touch.release();
        }

        // Keyboard and mouse, as bound in the CONTROLS settings tab.
        let key = |a: controls::Action| down(a) as i32 as f32;
        walk += vec2(key(A::Right) - key(A::Left), key(A::Forward) - key(A::Back));
        walk = walk.clamp_length_max(1.0);
        yaw += (key(A::LookRight) - key(A::LookLeft)) * 2.0 * dt;
        pitch += (key(A::LookUp) - key(A::LookDown)) * 2.0 * dt;
        // PC: the mouse turns the camera.
        let mouse: Vec2 = mouse_position().into();
        if mouse_look {
            let d = mouse - last_mouse;
            yaw += d.x * MOUSE_SENS * settings.sens;
            pitch -= d.y * MOUSE_SENS * settings.sens;
        }
        last_mouse = mouse;
        pitch = pitch.clamp(-1.55, 1.55);
        jump |= down(A::Jump);
        // GET OUT on the changing button is a press of SNEAK.
        let sneak = down(A::Sneak) || wishes.sneak || (wishes.action && context == Some(touch::Context::GetOut));
        brk |= pressed(A::Break);
        place |= pressed(A::Use);
        brk_down |= down(A::Break);
        place_down |= down(A::Use);
        for (i, a) in [A::Slot1, A::Slot2, A::Slot3, A::Slot4, A::Slot5, A::Slot6].into_iter().enumerate() {
            if pressed(a) {
                selected = i;
            }
        }
        if PC && inventory_open && game.survival() && is_mouse_button_pressed(MouseButton::Right) {
            game.ui_tap(mouse_position().into(), true, shift, Rect::default(), pos, look_now);
        }
        if PC && inventory_open && game.survival() {
            game.cursor = mouse_position().into();
        }
        // The mouse wheel walks along the hotbar.
        let wheel = mouse_wheel().1;
        if wheel != 0.0 && !frozen {
            selected = (selected as i32 - wheel.signum() as i32).rem_euclid(6) as usize;
        }
        if pressed(A::Inventory) && !game.dead {
            inventory_open = !inventory_open;
        }
        // Drop throws the held item away; with Ctrl, the whole stack.
        if pressed(A::Drop) && game.survival() && !frozen {
            let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            let eye = vec3(pos[0], pos[1] + EYE, pos[2]);
            game.throw(selected, ctrl, eye, look_now);
        }
        for (a, step) in [(A::PrevItem, -1), (A::NextItem, 1)] {
            if pressed(a) && !game.survival() {
                let all = Item::all();
                let at = all.iter().position(|b| *b == hotbar[selected]).unwrap_or(0) as i32;
                hotbar[selected] = all[(at + step).rem_euclid(all.len() as i32) as usize];
            }
        }

        // Soak test autopilot: fly in a slow circle over the world, breaking and placing
        // blocks and pouring water as it goes, saving often. Ends with a timing summary.
        if let Some((left, clock)) = &mut soak {
            *left -= get_frame_time();
            *clock += get_frame_time();
            let t = *clock;
            walk = vec2(0.0, 1.0);
            yaw += 0.12 * get_frame_time();
            pitch = -0.55;
            cheats.fly = true;
            // Skim a few blocks over the ground so there is always something in reach.
            let ground = world.height(pos[0] as i32, pos[2] as i32) as f32;
            jump = pos[1] < ground + 3.0;
            if pos[1] > ground + 4.5 {
                pos[1] -= 3.0 * get_frame_time();
            }
            let tick = |every: f32, at: f32| ((t - at) / every).floor() != ((t - at - get_frame_time()) / every).floor();
            if tick(0.35, 0.0) {
                selected = if tick(2.0, 0.0) { 5 } else { 1 };
                brk = true;
            }
            if tick(0.35, 0.17) {
                // Torches mostly, water now and then, and a hammer blow (a 3x3x3 hole).
                selected = if tick(3.0, 0.0) { 3 } else if tick(5.0, 0.1) { 4 } else { 0 };
                place = true;
            }
            if *left <= 0.0 {
                println!("{}", prof.summary());
                std::process::exit(0);
            }
        }

        // What the player is pressing, before auto walk or bunny hop add to it. On Android the
        // stick's direction lights the keys up the same way.
        let held_keys = [walk.y > 0.3, walk.x < -0.3, walk.y < -0.3, walk.x > 0.3, jump];

        // Escape always closes an open menu; the pause control (Escape unless rebound)
        // pauses.
        let escape = keys_free && is_key_pressed(KeyCode::Escape);
        if escape && (inventory_open || cheats.open || settings.open) {
            (inventory_open, cheats.open, settings.open) = (false, false, false);
        } else if escape && paused {
            paused = false;
        } else if pressed(A::Pause) {
            paused = !paused;
            if paused {
                save_now!();
            }
        }
        if pressed(A::Cheats) {
            cheats.open = !cheats.open;
        }
        // Cheats are creative only.
        let creative = !game.survival();
        if pressed(A::Fly) && creative {
            cheats.fly = !cheats.fly;
        }
        if pressed(A::Noclip) && creative {
            cheats.noclip = !cheats.noclip;
        }
        if pressed(A::Rainbow) {
            settings.rainbow = !settings.rainbow;
        }
        if pressed(A::Scaffold) && creative {
            cheats.scaffold = !cheats.scaffold;
        }
        if cheats.open && !cheats_tabs(game.survival(), online.is_some()).contains(&cheats.tab) {
            cheats.tab = 2;
        }
        // Survival item screens open and close with the inventory flag.
        if game.survival() {
            if !inventory_open && game.screen.is_some() {
                game.close_screen(pos);
            } else if inventory_open && game.screen.is_none() {
                game.open(Screen::Inventory);
            }
        }

        if pressed(A::Settings) {
            settings.open = !settings.open;
        }
        if let (true, Some(o)) = (pressed(A::Chat) && !frozen, online.as_mut()) {
            o.typing = Some(String::new());
            // The key that opened it is not the first letter.
            while get_char_pressed().is_some() {}
        }
        if pressed(A::Debug) {
            settings.debug = !settings.debug;
        }
        let chatting = online.as_ref().is_some_and(|o| o.typing.is_some());
        set_grab(&mut grabbed, PC && !touching && mode == Mode::Play && !(paused || settings.open || cheats.open || inventory_open || game.dead || game.sign_edit.is_some() || chatting));

        prof.mark("input");
        // Time of day
        if let Some(len) = settings.day.seconds() {
            settings.time = (settings.time + dt / len).rem_euclid(1.0);
        }
        if settings.skip_time {
            settings.skip_time = false;
            settings.time = sky::next_phase(settings.time);
        }
        let sky = sky::at(settings.time);

        // Physics
        let forward = vec2(yaw.cos(), yaw.sin());
        let right = vec2(-forward.y, forward.x);
        if cheats.auto_walk && walk.length() < 0.1 {
            walk = vec2(0.0, 1.0);
        }
        if cheats.bunny && on_ground && walk.length() > 0.1 {
            jump = true;
        }
        let speed = 4.5 * cheats.speed();
        // Boats move first, so the rider sits where the boat is now.
        let steer = if game.riding.is_some() { (forward * walk.y + right * walk.x).clamp_length_max(1.0) } else { Vec2::ZERO };
        if !frozen {
            game.move_boats(&world, dt, steer);
        }
        if game.riding.is_some() && sneak {
            if let Some(p) = game.dismount(&world) {
                pos = p;
                fall = 0.0;
            }
        }
        // Water, lava and ladders: falls there do not hurt.
        let mut soft = false;
        if let Some(seat) = game.seat() {
            pos = seat;
            fall = 0.0;
            on_ground = false;
            soft = true;
        } else if cheats.noclip {
            // Fly along the look direction, ignoring blocks. Jump rises.
            let dir = vec3(forward.x * pitch.cos(), pitch.sin(), forward.y * pitch.cos()) * walk.y
                + vec3(right.x, 0.0, right.y) * walk.x
                + vec3(0.0, jump as i32 as f32, 0.0);
            let moved = Vec3::from(pos) + dir * speed * dt;
            pos = [
                moved.x.clamp(0.5, world.width() as f32 - 0.5),
                moved.y.clamp(1.0, H as f32 + 60.0),
                moved.z.clamp(0.5, world.depth() as f32 - 0.5),
            ];
            fall = 0.0;
            on_ground = false;
        } else {
            // Leaving noclip inside blocks: climb out instead of getting stuck.
            for _ in 0..400 {
                if !world.collides(pos) {
                    break;
                }
                pos[1] += 0.25;
            }
            if cheats.fly {
                // Like noclip, but solid: slide along blocks instead of passing through them.
                let dir = vec3(forward.x * pitch.cos(), pitch.sin(), forward.y * pitch.cos()) * walk.y
                    + vec3(right.x, 0.0, right.y) * walk.x
                    + vec3(0.0, jump as i32 as f32, 0.0);
                let step = dir * speed * dt;
                world.slide(&mut pos, 0, step.x);
                world.slide(&mut pos, 2, step.z);
                world.slide(&mut pos, 1, step.y);
                pos[1] = pos[1].min(H as f32 + 60.0);
                fall = 0.0;
                on_ground = false;
            } else {
                let at = |dy: f32| world.get(pos[0].floor() as i32, (pos[1] + dy).floor() as i32, pos[2].floor() as i32);
                let liquid = at(0.1).liquid().or(at(0.9).liquid());
                let deep = at(0.9).liquid().is_some();
                let climbing = at(0.1).ladder().is_some() || at(0.9).ladder().is_some();
                soft = liquid.is_some() || climbing;
                let slow = match liquid {
                    Some((world::Liquid::Lava, _)) => 0.35,
                    Some(_) => 0.6,
                    None if sneak && on_ground => 0.35,
                    None => 1.0,
                };
                let step = ((forward * walk.y + right * walk.x) * speed * slow + game.push) * dt;
                // Sneaking on the ground never walks off an edge.
                let guard = sneak && on_ground && liquid.is_none();
                let mut blocked_side = false;
                let start = pos;
                for (axis, d) in [(0, step.x), (2, step.y)] {
                    let before = pos;
                    blocked_side |= world.slide(&mut pos, axis, d);
                    if guard && !world.collides([pos[0], pos[1] - 0.6, pos[2]]) {
                        pos = before;
                    }
                }
                if liquid.is_some() {
                    // Swimming: slow sinking, jump swims up, and climbs out at an edge.
                    fall = (fall - 10.0 * cheats.gravity() * dt).max(-3.0);
                    if jump {
                        fall = if blocked_side { 6.0 } else if deep { 3.0 } else { fall.max(2.0) };
                    }
                } else if climbing {
                    if jump || walk.y > 0.1 || blocked_side && walk.length() > 0.1 {
                        fall = 3.0;
                    } else if sneak {
                        fall = 0.0;
                    } else {
                        fall = (fall - 25.0 * dt).max(-2.5);
                    }
                } else {
                    if jump && (on_ground || (cheats.air_jump && !was_jump)) {
                        fall = 8.0 * cheats.jump();
                    }
                    fall = (fall - 25.0 * cheats.gravity() * dt).max(-30.0);
                }
                let (was_ground, speed_down) = (on_ground, -fall);
                let blocked = world.slide(&mut pos, 1, fall * dt);
                on_ground = blocked && fall < 0.0;
                if blocked {
                    fall = 0.0;
                }
                if !frozen {
                    let feet = world.get(pos[0].floor() as i32, (pos[1] - 0.2).floor() as i32, pos[2].floor() as i32);
                    let me = Some(Vec3::from(pos));
                    if on_ground && !was_ground && speed_down > 7.0 && liquid.is_none() {
                        sound::emit(sound::Sfx::Land, None);
                        if let Some(m) = sound::Material::of(feet) {
                            sound::emit(sound::Sfx::Step(m), me);
                        }
                        stride = 0.0;
                    }
                    if liquid.is_some() && !was_wet && speed_down > 4.0 {
                        sound::emit(sound::Sfx::Splash, me);
                    }
                    // Footsteps on the ground and on ladders, strokes when swimming.
                    let flat = vec2(pos[0] - start[0], pos[2] - start[2]).length();
                    let (moved, every) = match () {
                        _ if liquid.is_some() => (flat + (pos[1] - start[1]).abs() * 0.5, 2.4),
                        _ if climbing && !on_ground => ((pos[1] - start[1]).abs(), 1.0),
                        _ if on_ground => (flat, if sneak { 1.2 } else { 1.9 }),
                        _ => (0.0, 1.0),
                    };
                    stride += moved;
                    if stride >= every {
                        stride = 0.0;
                        if liquid.is_some() {
                            sound::emit(sound::Sfx::Swim, me);
                        } else if climbing && !on_ground {
                            sound::emit(sound::Sfx::Step(sound::Material::Wood), me);
                        } else if let Some(m) = sound::Material::of(feet) {
                            sound::emit(sound::Sfx::Step(m), me);
                        }
                    }
                }
                was_wet = liquid.is_some();
            }
        }
        // Teleports and the like are no walk.
        let at = vec2(pos[0], pos[2]);
        let step = (at - walked_from).length();
        if step < 2.0 {
            walked += step;
        }
        walked_from = at;
        if pressed(controls::Action::View) {
            settings.camera = (settings.camera + 1) % 3;
        }

        was_jump = jump;
        if !frozen {
            game.track_fall(pos[1], on_ground, cheats.fly || cheats.noclip || soft);
            prof.mark("physics");
            // Online, the server runs the water, the lava and the crops.
            if online.is_none() {
                game.flow(&mut world, &mut renderer, dt);
            }
            prof.mark("flow");
            // Lava nearby pops now and then: a few random cells around the player each frame
            // (about 360 a second), so a bigger pool pops more often.
            let tries = (dt * 360.0 + macroquad::rand::gen_range(0.0, 1.0)) as usize;
            for _ in 0..tries {
                let r = |n: i32| macroquad::rand::gen_range(-n, n + 1);
                let c = [pos[0].floor() as i32 + r(10), pos[1].floor() as i32 + r(5), pos[2].floor() as i32 + r(10)];
                if matches!(world.get(c[0], c[1], c[2]).liquid(), Some((world::Liquid::Lava, _))) && world.get(c[0], c[1] + 1, c[2]) == Block::Air {
                    sound::emit(sound::Sfx::LavaPop, Some(vec3(c[0] as f32 + 0.5, c[1] as f32 + 1.0, c[2] as f32 + 0.5)));
                }
            }
        }

        // Floating worlds have nothing under the islands: reaching the bottom of the void
        // puts you back at spawn, or in survival, ends you.
        if world.gen.kind == WorldType::Floating && pos[1] < 0.5 {
            if game.survival() {
                game.die(pos);
                fall = 0.0;
            } else {
                pos = spawn_point(&world);
                fall = 0.0;
            }
        }

        // Scaffold: keep a block under the feet, and one a little way ahead.
        if cheats.scaffold {
            let ahead = (forward * walk.y + right * walk.x).normalize_or_zero() * 0.5;
            for off in [vec2(0.0, 0.0), ahead] {
                let cell = cheats::scaffold_cell([pos[0] + off.x, pos[1], pos[2] + off.y]);
                if cell[1] >= 1 && world.get(cell[0], cell[1], cell[2]) == Block::Air {
                    if let Some(b) = hotbar[selected].block() {
                        edit(&mut world, &mut renderer, cell, b, pos);
                    }
                }
            }
        }

        // What the crosshair points at, and where a block would go if it points at nothing.
        let eye = vec3(pos[0], pos[1] + EYE, pos[2]);
        let look = vec3(forward.x * pitch.cos(), pitch.sin(), forward.y * pitch.cos());
        // A finger on the world aims at what is under it, not at the crosshair.
        let look = match wishes.tap.or(wishes.hold) {
            Some(p) => {
                let screen = vec2(screen_width(), screen_height());
                let (from, along) = camera_at(&world, eye, look, if game.dead { 0 } else { settings.camera });
                let mvp = render::view_matrix(from, along, screen, settings.view + 40.0, settings.fov);
                let ray = ray_through(p, mvp, from, screen);
                // Seen from outside, reach is still from the player's own eyes.
                let far = (from - eye).length() + 8.0;
                let spot = world.raycast(from.to_array(), ray.to_array(), far).map_or(from + ray * far, |h| {
                    let block = vec3(h.block[0] as f32, h.block[1] as f32, h.block[2] as f32);
                    let near = |i: usize| ((block[i] - from[i]) / ray[i]).min((block[i] + 1.0 - from[i]) / ray[i]);
                    let entry = (0..3).filter(|i| ray[*i].abs() > 1e-6).map(near).fold(0.0f32, f32::max);
                    from + ray * (entry + 0.01)
                });
                if settings.camera == 0 {
                    ray
                } else {
                    (spot - eye).normalize_or_zero()
                }
            }
            None => look,
        };
        let reach = if game.survival() { gameplay::REACH } else { cheats.reach() };
        let hit = world.raycast(eye.to_array(), look.to_array(), reach);
        let bridge_cell = if hit.is_none() && settings.bridge != Bridge::Off {
            let facing = [forward.x, forward.y];
            world.bridge_cell(eye.to_array(), look.to_array(), pos, facing, settings.bridge == Bridge::Free)
        } else {
            None
        };

        // Break and place. A tap acts at once and the hand swings even when nothing is there;
        // holding repeats, and the right tool repeats faster.
        let item = hotbar[selected];
        let held = if game.survival() { game.held(selected) } else { Some(item) };
        // An animal or monster in front of the block under the crosshair is hit instead.
        let block_dist = hit.as_ref().map(|h| (vec3(h.block[0] as f32, h.block[1] as f32, h.block[2] as f32) + Vec3::splat(0.5) - eye).length() - 0.5);
        let mob_hit = game.mobs.ray(eye, look, reach).filter(|(_, t)| block_dist.map_or(true, |d| *t < d));
        // Online, other players can be hit too, if nothing is in front of them.
        let player_hit = online
            .as_ref()
            .and_then(|o| o.player_ray(eye, look, reach.min(gameplay::REACH)))
            .filter(|(_, t)| block_dist.map_or(true, |d| *t < d) && mob_hit.map_or(true, |(_, m)| *t < m));
        let boat_hit = game
            .boat_ray(eye, look, reach)
            .filter(|(_, t)| block_dist.map_or(true, |d| *t < d) && mob_hit.map_or(true, |(_, m)| *t < m))
            .filter(|(i, _)| game.riding != Some(*i));
        // What the changing button does next frame.
        let crosshair = wishes.tap.or(wishes.hold).is_none();
        if touching && crosshair {
            use items::Thing;
            let aimed = hit.as_ref().map(|h| world.get(h.block[0], h.block[1], h.block[2]));
            context = if game.riding.is_some() {
                Some(touch::Context::GetOut)
            } else if mob_hit.is_some() || player_hit.is_some() {
                Some(touch::Context::Attack)
            } else if boat_hit.is_some() {
                Some(touch::Context::Board)
            } else if aimed.is_some_and(|b| b.door().is_some()) {
                Some(touch::Context::Door)
            } else if game.survival() && matches!(aimed, Some(Block::Chest | Block::Furnace | Block::CraftingTable)) {
                Some(touch::Context::Use)
            } else {
                match held {
                    Some(Item::Thing(Thing::Bow)) => Some(touch::Context::Shoot),
                    Some(it) if game.survival() && survival::food(it).is_some() => Some(touch::Context::Eat),
                    Some(Item::Block(_) | Item::Thing(Thing::Door | Thing::Sign)) if hit.is_some() || bridge_cell.is_some() => Some(touch::Context::Place),
                    Some(Item::Thing(Thing::Bucket | Thing::WaterBucket | Thing::LavaBucket | Thing::Boat)) => Some(touch::Context::Use),
                    Some(Item::Thing(Thing::Armor(..))) if game.survival() => Some(touch::Context::Use),
                    Some(Item::Thing(Thing::Seeds | Thing::Tool(items::ToolKind::Hoe, _))) if game.survival() && hit.is_some() => Some(touch::Context::Use),
                    _ => None,
                }
            };
        } else if !touching {
            context = None;
        }
        // Pick block: the targeted block's item into the hand.
        if pressed(A::Pick) && !frozen {
            if let Some(h) = &hit {
                let b = world.get(h.block[0], h.block[1], h.block[2]);
                let it = if b.door().is_some() {
                    Item::Thing(items::Thing::Door)
                } else if b.sign().is_some() {
                    Item::Thing(items::Thing::Sign)
                } else {
                    Item::Block(b.look())
                };
                if game.survival() {
                    if let Some(i) = (0..6).find(|i| game.inv.slots[*i].map_or(false, |s| s.item == it)) {
                        selected = i;
                    }
                } else if Item::all().contains(&it) {
                    hotbar[selected] = it;
                }
            }
        }
        brk_cd = (brk_cd - dt).max(0.0);
        place_cd = (place_cd - dt).max(0.0);
        // What the touch controls asked of the world.
        let at_creature = mob_hit.is_some() || player_hit.is_some();
        if wishes.tap.is_some() {
            if at_creature {
                brk = true;
            } else {
                place = true;
            }
        }
        if wishes.hold.is_some() {
            brk_down = true;
            brk |= wishes.hold_began;
        }
        if wishes.action {
            match context {
                Some(touch::Context::Attack) => brk = true,
                Some(touch::Context::GetOut) | None => {}
                Some(_) => place = true,
            }
        }

        // Every fresh press counts as a click: mouse, key or the touch buttons.
        let now = get_time();
        for (times, pressed) in clicks.iter_mut().zip([brk, place]) {
            if pressed {
                times.push_back(now);
            }
            while times.front().map_or(false, |t| now - t > 1.0) {
                times.pop_front();
            }
        }
        let brk_now = brk || (brk_down && brk_cd <= 0.0);
        let place_now = place || (cheats.auto_place && place_down && place_cd <= 0.0);
        if let (true, Some((i, _))) = (brk && !frozen, boat_hit) {
            hand.swing(Swing::Break);
            game.hit_boat(i);
            game.mining = None;
        } else if let (true, Some((i, _))) = (place && !frozen, boat_hit) {
            hand.swing(Swing::Place);
            game.riding = Some(i);
            let how = if touching { "TAP THE EXIT BUTTON TO LEAVE".to_string() } else { binds.get(A::Sneak).label().to_string() };
            toast = (if touching { how } else { format!("{how} TO GET OUT") }, 2.5);
        } else if let (true, Some((id, _)), Some(o)) = (brk && !frozen, player_hit, &online) {
            hand.swing(Swing::Break);
            sound::emit(sound::Sfx::Swing, None);
            o.hit_player(id, if game.survival() { survival::attack_damage(held) } else { 0.0 });
            game.mining = None;
        } else if let (true, Some((i, _))) = (brk && !frozen, mob_hit) {
            hand.swing(Swing::Break);
            game.attack(i, selected, eye);
            game.mining = None;
        } else if game.survival() {
            if brk_down && !frozen {
                if !hand.is_swinging() {
                    hand.swing(Swing::Break);
                }
                match &hit {
                    Some(h) => {
                        game.mine(&mut world, &mut renderer, h.block, selected, dt, pos);
                    }
                    None => game.mining = None,
                }
            } else {
                game.mining = None;
                if brk && !frozen {
                    hand.swing(Swing::Break);
                }
            }
            if place && !frozen {
                hand.swing(Swing::Place);
                game.use_item(&mut world, &mut renderer, hit.as_ref(), bridge_cell, pos, eye, look, selected);
                if game.screen.is_some() {
                    inventory_open = true;
                }
            }
        } else if brk_now {
            if brk || !hand.is_swinging() {
                hand.swing(Swing::Break);
            }
            brk_cd = 0.1;
            if let Some(h) = &hit {
                let target = world.get(h.block[0], h.block[1], h.block[2]);
                if target != Block::Bedrock {
                    let radius = cheats.big_break().max(item.tool().map_or(0, |t| t.radius()));
                    if radius == 0 {
                        game.break_block(&mut world, &mut renderer, h.block, None, pos);
                    } else {
                        break_cube(&mut world, &mut renderer, h.block, radius);
                    }
                    brk_cd = items::break_interval(item, target) * cheats.break_wait();
                }
            }
        } else if place_now {
            if place || !hand.is_swinging() {
                hand.swing(Swing::Place);
            }
            place_cd = 0.18;
            // Doors open and close; tools do not place anything, but the hand still moves.
            if !(place && game.interact(&mut world, &mut renderer, hit.as_ref())) {
                game.place(&mut world, &mut renderer, hit.as_ref(), bridge_cell, pos, eye, look, selected, item);
            }
        }
        if held != last_held {
            last_held = held;
            hand.swap();
        }
        // Creatures, furnaces and crops.
        let furnace_dt = if paused || settings.open || cheats.open || game.dead { 0.0 } else { get_frame_time().min(0.05) };
        game.update(&world, pos, dt, furnace_dt, sky.sun.y < -0.05, sky.sun.y > 0.15, &|c| renderer.light_at(c[0], c[1], c[2]));
        if let Some(o) = &mut online {
            let state = net::State {
                pos: Vec3::from(pos),
                yaw,
                pitch,
                stride: walked,
                held: held.filter(|_| !game.dead),
                hurt: game.hurt > 0.0,
                dead: game.dead,
                boat: game.riding.and_then(|i| game.boats.get(i)).map(|b| (b.id, b.pos, b.yaw)),
            };
            let (hb, sel) = (hotbar, selected);
            o.after(&mut world, &mut game, |g| save::Player { pos, yaw, pitch, time: 0.0, hotbar: hb, selected: sel, survival: g.to_save() }, state, dt);
        } else {
            game.grow(&mut world, &mut renderer, dt, pos);
        }
        if game.dead {
            inventory_open = false;
        }
        hand.update(dt, walk.length() > 0.1);
        spin = (spin + cheats.spin() * dt).rem_euclid(std::f32::consts::TAU);

        // World: every chunk within the view distance, nearest first. Chunks are not skipped
        // for being behind the camera: looking down from high up, those are still on screen.
        prof.mark("play");
        renderer.stream(&world, vec2(eye.x, eye.z), settings.view);
        prof.mark("stream");
        let mut visible = chunks_near(&world, vec2(eye.x, eye.z), settings.view);
        visible.sort_by(|a, b| a.0.total_cmp(&b.0));
        let visible: Vec<usize> = visible.into_iter().map(|v| v.1).collect();

        let screen = vec2(screen_width(), screen_height());
        let size = (screen * settings.scale).floor().max(vec2(1.0, 1.0));
        // Bloom, god rays and grading draw the world into their own texture.
        let post = settings.fx.post() && screen.x >= 2.0 && screen.y >= 2.0;
        if post || settings.scale >= 1.0 || screen.x < 2.0 || screen.y < 2.0 {
            target = None;
        } else if target.as_ref().map_or(true, |t| t.texture.size() != size) {
            let rt = render_target_ex(size.x as u32, size.y as u32, RenderTargetParams { depth: true, sample_count: 1 });
            rt.texture.set_filter(FilterMode::Nearest);
            target = Some(rt);
        }
        // The view from outside: behind the player or facing them, pulled in from walls.
        // Aiming, breaking and placing stay with the player's own eyes.
        let outside = settings.camera != 0 && !game.dead;
        // The camera goes by where the player faces, not where a finger is.
        let facing = vec3(forward.x * pitch.cos(), pitch.sin(), forward.y * pitch.cos());
        let (eye, look) = camera_at(&world, eye, facing, if outside { settings.camera } else { 0 });
        let mvp = render::view_matrix(eye, look, screen, settings.view + 40.0, settings.fov);

        // Sun and moon sit just beyond the furthest terrain but inside the far plane.
        let dist = settings.view + 25.0;
        let body = |dir: Vec3, half: f32| {
            let turn = Quat::from_rotation_arc(Vec3::Z, -dir);
            mvp * Mat4::from_scale_rotation_translation(Vec3::splat(half), turn, eye + dir * dist)
        };
        // The camera inside water or lava sees only a little way through it.
        let under = world.get(eye.x.floor() as i32, eye.y.floor() as i32, eye.z.floor() as i32).liquid().map(|l| l.0);
        let scene = Scene {
            light: if cheats.fullbright { [1.0, 1.0, 1.0, 1.0] } else { sky.light },
            outline: match (&hit, bridge_cell) {
                _ if outside && settings.camera == 2 => None,
                (Some(h), _) => Some((h.block, false)),
                (None, Some(c)) => Some((c, true)),
                _ => None,
            },
            sun: (sky.sun.y > -0.05).then(|| body(sky.sun, dist * 0.1)),
            moon: (sky.sun.y < 0.05).then(|| body(-sky.sun, dist * 0.075)),
            fog: match under {
                Some(world::Liquid::Water) => [0.5, 14.0, 1.0],
                Some(world::Liquid::Lava) => [0.0, 2.0, 1.0],
                None => [settings.view * 0.45, settings.view * 0.95, settings.fog as i32 as f32],
            },
            held: held.filter(|_| !inventory_open && !game.dead && !outside).map(|it| {
                let proj = Mat4::perspective_rh_gl(70f32.to_radians(), screen.x / screen.y.max(1.0), 0.05, 20.0);
                let tool = it.tool().is_some() || matches!(it, Item::Thing(items::Thing::Tool(..) | items::Thing::Bow));
                let style = hand::Style { spin, tool, size: cheats.item_size(), side: cheats.side() };
                (proj * hand.pose(&style), it.mesh_index())
            }),
            arm: (held.is_none() && !inventory_open && !game.dead && !outside).then(|| {
                let s = my_skin.as_ref().unwrap_or(&plain_skin.1).clone();
                let proj = Mat4::perspective_rh_gl(70f32.to_radians(), screen.x / screen.y.max(1.0), 0.05, 20.0);
                (proj * hand.arm_pose(cheats.side()), s)
            }),
            props: {
                let mut props = game.mobs.props(eye, settings.view, (get_time() % 3600.0) as f32);
                props.extend(game.boat_props(eye, settings.view));
                if let Some(o) = &online {
                    props.extend(o.props(eye));
                }
                if outside {
                    let boat = game.riding.is_some();
                    props.extend(mobs::person_props(Vec3::from(pos), yaw, pitch, walked, held, game.hurt > 0.0, boat, my_skin.as_ref().unwrap_or(&plain_skin.1)));
                }
                for p in &mut props {
                    let (s, b) = renderer.light_at(p.cell[0], p.cell[1], p.cell[2]);
                    p.light = [s as f32 / 15.0, b as f32 / 15.0];
                }
                props
            },
            fx: settings.fx,
            eye,
            far_mvp: render::view_matrix(eye, look, screen, 2000.0, settings.fov),
            sun_dir: sky.sun,
            time: (get_time() % 3600.0) as f32,
            here: {
                let (s, b) = renderer.light_at(eye.x.floor() as i32, eye.y.floor() as i32, eye.z.floor() as i32);
                [s as f32 / 15.0, b as f32 / 15.0]
            },
            under: under.map(|l| if l == world::Liquid::Water { [0.08, 0.2, 0.45] } else { [0.85, 0.3, 0.03] }),
            fullbright: cheats.fullbright,
        };
        let post_pass = if post { renderer.post_pass((size.x as u32, size.y as u32)) } else { None };
        let pass = post_pass.or(target.as_ref().map(|t| t.render_pass.raw_miniquad_id()));
        prof.mark("scene");
        renderer.draw(pass, &visible, mvp, sky.colour, &scene);
        prof.mark("draw");
        if post_pass.is_some() {
            renderer.composite(&scene);
        }
        set_default_camera();
        if let Some(t) = &target {
            let params = DrawTextureParams { dest_size: Some(screen), flip_y: true, ..Default::default() };
            draw_texture_ex(&t.texture, 0.0, 0.0, WHITE, params);
        }
        draw_sign_text(&world, &game, mvp, eye, screen);
        if let Some(o) = &online {
            o.draw_names(&world, mvp, eye, screen);
        }

        // HUD
        let (mx, my) = (screen_width() / 2.0, screen_height() / 2.0);
        // Facing the player there is nothing to aim at.
        if !(outside && settings.camera == 2) {
            draw_line(mx - 10.0, my, mx + 10.0, my, 2.0, WHITE);
            draw_line(mx, my - 10.0, mx, my + 10.0, 2.0, WHITE);
        }
        // The touch controls.
        if touching && !(inventory_open || game.dead || paused || settings.open || cheats.open) {
            let at = touch::layout(screen.x, screen.y, hotbar_area(&ui), settings.left_handed);
            let (centre, knob) = touch.stick(&at);
            draw_circle(centre.x, centre.y, at.radius, Color::new(0.0, 0.0, 0.0, 0.3));
            draw_circle_lines(centre.x, centre.y, at.radius, 2.0, Color::new(1.0, 1.0, 1.0, 0.5));
            draw_circle(knob.x, knob.y, at.radius * 0.45, Color::new(1.0, 1.0, 1.0, 0.55));
            let (up, down) = if cheats.fly { (Icon::FlyUp, Icon::FlyDown) } else { (Icon::Jump, Icon::Sneak) };
            touch_button(at.jump, up, wishes.jump);
            touch_button(at.sneak, down, wishes.sneak);
            if let Some(c) = context {
                touch_button(at.action, Icon::Do(c), wishes.action);
            }
            // Where a held finger is breaking.
            if let Some(p) = wishes.hold {
                draw_circle_lines(p.x, p.y, screen.y * 0.06, 3.0, Color::new(1.0, 1.0, 1.0, 0.8));
            }
        }
        // The list may have changed since the ray: the mob could have died from the hit.
        if let Some(m) = mob_hit.and_then(|(i, _)| game.mobs.list.get(i)) {
            let text = format!("{} {:.0}/{:.0}", m.kind.name(), m.health.max(0.0), m.kind.max_health());
            label(&text, mx, screen_height() * 0.09, screen_height() * 0.04, screen_width() * 0.4);
        } else if let Some(h) = &hit {
            let name = world.get(h.block[0], h.block[1], h.block[2]).name();
            label(name, mx, screen_height() * 0.09, screen_height() * 0.04, screen_width() * 0.4);
        }

        if inventory_open && game.survival() {
            game.draw_screen(&icons, (PC && !touching).then(|| mouse_position().into()));
            close_button(ui.pause, touching);
        } else if inventory_open {
            draw_rectangle(0.0, 0.0, screen.x, screen.y, Color::new(0.0, 0.0, 0.0, 0.62));
            label("ITEMS - TAP A SLOT, THEN AN ITEM", mx, screen_height() * 0.1, screen_height() * 0.045, screen_width() * 0.7);
            for (b, r) in Item::all().iter().zip(&cells) {
                let pad = r.w * 0.08;
                let chosen = *b == hotbar[selected];
                draw_rectangle(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 4.0, if chosen { WHITE } else { Color::new(0.0, 0.0, 0.0, 0.5) });
                draw_item(&icons, *b, Rect::new(r.x + pad * 1.5, r.y + pad * 1.5, r.w - pad * 3.0, r.h * 0.5));
                let text_colour = if chosen { BLACK } else { WHITE };
                let m = measure_text(b.name(), None, (r.h * 0.15).clamp(0.0, 512.0) as u16, 1.0);
                if let Some(size) = fit_text(r.h * 0.15, m.width, r.w - pad * 2.0) {
                    let m = measure_text(b.name(), None, size as u16, 1.0);
                    draw_text(b.name(), r.x + (r.w - m.width) / 2.0, r.y + r.h * 0.9, size, text_colour);
                }
            }
            close_button(ui.pause, touching);
        }

        if game.survival() && !(inventory_open || game.dead) {
            game.draw_hud(&ui.slots);
            for (i, r) in ui.slots.iter().enumerate() {
                let back = if i == selected { Color::new(1.0, 1.0, 1.0, 0.85) } else { Color::new(0.0, 0.0, 0.0, 0.4) };
                draw_rectangle(r.x, r.y, r.w, r.h, back);
                gameplay::draw_stack(&icons, game.inv.slots[i], *r);
            }
            if let Some(it) = held {
                label(it.name(), mx, game.hud_top(&ui.slots) - screen_height() * 0.015, screen_height() * 0.045, screen_width() * 0.5);
            }
        } else if !game.survival() {
            for (i, r) in ui.slots.iter().enumerate() {
                let pad = r.w * 0.12;
                let back = if i == selected { WHITE } else { Color::new(0.0, 0.0, 0.0, 0.4) };
                draw_rectangle(r.x, r.y, r.w, r.h, back);
                draw_item(&icons, hotbar[i], Rect::new(r.x + pad, r.y + pad, r.w - pad * 2.0, r.h - pad * 2.0));
            }
            label(hotbar[selected].name(), mx, ui.slots[0].y - screen_height() * 0.015, screen_height() * 0.05, screen_width() * 0.5);
        }

        if touching && !(inventory_open || game.dead) {
            icon_button(ui.more, Icon::Inventory);
        }

        frame_ms[frame_n % frame_ms.len()] = get_frame_time() * 1000.0;
        frame_n += 1;
        if settings.graph {
            let n = frame_n.min(frame_ms.len());
            let mut ordered: Vec<f32> = (frame_n - n..frame_n).map(|i| frame_ms[i % frame_ms.len()]).collect();
            ordered.resize(frame_ms.len(), 0.0);
            draw_frame_graph(&ordered);
        }
        if settings.debug {
            if get_time() - solid.1 > 1.0 {
                solid = (world.solid_count(), get_time());
            }
            let n = frame_n.min(frame_ms.len());
            let recent = &frame_ms[..n];
            let (avg, worst) = (recent.iter().sum::<f32>() / n as f32, recent.iter().cloned().fold(0.0, f32::max));
            let (calls, tris) = renderer.stats(&visible);
            let every: Vec<usize> = (0..world.chunks().len()).collect();
            let (all_calls, all_tris) = renderer.stats(&every);
            let facing = match (forward.x.abs() > forward.y.abs(), forward.x > 0.0, forward.y > 0.0) {
                (true, true, _) => "EAST +X",
                (true, false, _) => "WEST -X",
                (false, _, true) => "SOUTH +Z",
                _ => "NORTH -Z",
            };
            let looking = match &hit {
                Some(h) => {
                    let c = vec3(h.block[0] as f32 + 0.5, h.block[1] as f32 + 0.5, h.block[2] as f32 + 0.5);
                    format!("LOOKING AT {} {:?} AT {:.1}", world.get(h.block[0], h.block[1], h.block[2]).name(), h.block, (c - eye).length())
                }
                None => "LOOKING AT NOTHING".to_string(),
            };
            let cap = match settings.fps {
                FpsLimit::Thirty => "30",
                FpsLimit::Sixty => "60",
                FpsLimit::Unlimited => "NONE",
            };
            let cell = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
            let lines = [
                format!("jurtgame {} {}", VERSION, if cfg!(target_os = "android") { "ANDROID" } else { "DESKTOP" }),
                format!("FPS {fps}  FRAME {avg:.1} MS  WORST {worst:.1} MS  UP {:.0}S", get_time()),
                format!("POS {:.2} {:.2} {:.2}", pos[0], pos[1], pos[2]),
                format!("CELL {:?}  CHUNK {} {}", cell, cell[0].div_euclid(CHUNK), cell[2].div_euclid(CHUNK)),
                format!("YAW {:.0}  PITCH {:.0}  FACING {facing}", yaw.to_degrees().rem_euclid(360.0), pitch.to_degrees()),
                format!("FALL SPEED {fall:.1}  ON GROUND {on_ground}"),
                format!("SEED {seed}  GROUND {}", world.height(cell[0], cell[2])),
                looking,
                match hit.as_ref().map(|h| h.before).or(bridge_cell) {
                    Some(c) => format!("PLACE AT {c:?}"),
                    None => "PLACE AT NOWHERE".to_string(),
                },
                format!("IN HAND {}  MODE {}  HEALTH {:.1}", held.map_or("NOTHING", |h| h.name()), game.mode.name(), game.health),
                format!("MOBS {}  DROPS {}  ARROWS {}  CROPS {}", game.mobs.list.len(), game.mobs.drops.len(), game.mobs.arrows.len(), game.crops.len()),
                {
                    let (sky_l, block_l) = renderer.light_at(cell[0], cell[1], cell[2]);
                    format!("LIGHT SKY {sky_l} BLOCK {block_l}  BOATS {}  SIGNS {}  AIR {:.0}", game.boats.len(), game.signs.len(), game.air)
                },
                format!("TIME {}  SUN HEIGHT {:.2}", sky::clock(settings.time), sky.sun.y),
                format!("LIGHT {:.2} {:.2} {:.2}", sky.light[0], sky.light[1], sky.light[2]),
                format!("CHUNKS {}/{}/{}  CALLS {calls}  TRIS {tris}", visible.len(), renderer.loaded(), world.chunks().len()),
                format!("WORLD TRIS {all_tris}  CALLS {all_calls}  SOLID {}", solid.0),
                format!("SCREEN {}x{}  DRAWN {}x{}", screen.x, screen.y, size.x, size.y),
                format!("VIEW {}  FOG {}  CAP {cap}  VSYNC {}", settings.view as i32, settings.fog, settings.vsync),
                format!("HAND SWINGING {}", hand.is_swinging()),
                format!("SPEED {}X  GRAVITY {}%  JUMP {}X  FLY {}  NOCLIP {}", cheats.speed(), (cheats.gravity() * 100.0).round(), cheats.jump(), cheats.fly, cheats.noclip),
                format!("SCAFFOLD {}  REACH {}  BIG BREAK {}  FULLBRIGHT {}", cheats.scaffold, cheats.reach(), cheats.big_break(), cheats.fullbright),
                format!("BUNNY {}  AUTO PLACE {}  SPIN {}  FOV {}  RAINBOW {}", cheats.bunny, cheats.auto_place, cheats.spin(), settings.fov, settings.rainbow),
                format!("AIR JUMP {}  AUTO WALK {}  GAME SPEED {}X", cheats.air_jump, cheats.auto_walk, cheats.time_scale()),
                format!("TOUCHES {}", touches().len()),
            ];
            let line = screen.y * 0.036;
            let x = screen.y * 0.4;
            draw_rectangle(x - 6.0, screen.y * 0.02, screen.x * 0.5, line * lines.len() as f32 + 12.0, Color::new(0.0, 0.0, 0.0, 0.55));
            for (i, text) in lines.iter().enumerate() {
                draw_text(text, x, screen.y * 0.02 + line * (i as f32 + 0.85), screen.y * 0.03, Color::new(0.8, 1.0, 0.85, 1.0));
            }
        }

        frames += 1;
        since += get_frame_time();
        if since >= 0.5 {
            fps = (frames as f32 / since).round() as u32;
            (frames, since) = (0, 0.0);
        }
        let size = screen_height() * 0.05;
        // The clock starts after the FPS text, however many digits that has.
        let fps_text = format!("FPS: {fps}");
        draw_text(&fps_text, size, size * 1.5, size, WHITE);
        let after = size + measure_text(&fps_text, None, size as u16, 1.0).width + size * 0.8;
        draw_text(&sky::clock(settings.time), after, size * 1.5, size, WHITE);
        if cheats.cps {
            let text = format!("CPS: {} | {}", clicks[0].len(), clicks[1].len());
            draw_text(&text, size, size * 2.7, size * 0.8, WHITE);
        }
        if cheats.keys {
            draw_keys(held_keys, vec2(size, size * (if cheats.cps { 3.3 } else { 2.4 })), screen_height() * 0.06);
        }
        if touching && !inventory_open && !paused {
            icon_button(ui.pause, Icon::Pause);
            icon_button(view_button(&ui), Icon::View);
        }
        if paused {
            draw_rectangle(0.0, 0.0, screen.x, screen.y, Color::new(0.0, 0.0, 0.0, 0.62));
            label("PAUSED", mx, screen.y * 0.1, screen.y * 0.09, screen.x * 0.6);
            if let Some(s) = slot {
                label(&format!("SLOT {}  SEED {seed}", s + 1), mx, screen.y * 0.165, screen.y * 0.035, screen.x * 0.8);
            }
            let online_names = online.as_ref().map(|o| {
                let server = o.welcome.as_ref().map_or(String::new(), |w| w.server.to_uppercase());
                label(&format!("ONLINE: {server}"), mx, screen.y * 0.165, screen.y * 0.035, screen.x * 0.8);
                ["CHAT", "LEAVE SERVER"]
            });
            let [save_name, quit_name] = online_names.unwrap_or(["SAVE GAME", "SAVE AND QUIT TO MENU"]);
            let names = ["RESUME", if game.survival() { "INVENTORY" } else { "BLOCKS" }, "CHEATS", "SETTINGS", save_name, quit_name];
            for (r, name) in menu_rows(6, 0.2).iter().zip(names) {
                velvet_button(*r, name);
            }
        }
        if cheats.open {
            draw_rectangle(0.0, 0.0, screen.x, screen.y, Color::new(0.0, 0.0, 0.0, 0.6));
            draw_cheats(&cheats, settings.rainbow, game.survival(), online.is_some());
        }
        if settings.open {
            draw_rectangle(0.0, 0.0, screen.x, screen.y, Color::new(0.0, 0.0, 0.0, 0.6));
            draw_settings(&settings);
        }
        if game.dead {
            gameplay::draw_death(game.keep_inventory);
        }
        game.draw_sign_editor(get_time());
        if let Some(o) = &online {
            o.draw_chat(screen);
            if touching && !(paused || inventory_open || game.dead || settings.open || cheats.open) {
                icon_button(chat_button(&ui), Icon::Chat);
            }
        }
        if let Some((cell, line)) = game.sign_edit {
            let text = game.signs.get(&cell).map_or("", |t| t[line].as_str());
            typing_bar(&format!("LINE {}", line + 1), text);
        } else if let Some(t) = online.as_ref().and_then(|o| o.typing.as_deref()) {
            typing_bar("CHAT", t);
        }
        if let (Ok(path), true) = (std::env::var("JURTGAME_SHOT"), std::env::var_os("JURTGAME_SCENE").is_some() || online.is_some()) {
            shot_frames += 1;
            let frames = std::env::var("JURTGAME_FRAMES").ok().and_then(|f| f.parse().ok()).unwrap_or(240);
            if shot_frames == frames {
                get_screen_data().export_png(&path);
                std::process::exit(0);
            }
        }
        draw_toast(&mut toast);
        // Reapplied regularly because Android resets it when the app is resumed.
        if frames == 0 {
            settings::set_vsync(settings.vsync);
        }
        // FPS limit, timed on the clock so it holds with vsync off and on any refresh rate.
        // Unlimited with vsync off never waits.
        sounds.play_queued(vec3(pos[0], pos[1] + EYE, pos[2]), settings.volume);
        prof.mark("hud");
        if let Some(cap) = settings.fps.cap() {
            last_tick = wait_until(last_tick + 1.0 / cap);
        }
        next_frame().await;
        prof.mark("present");
    }
}
