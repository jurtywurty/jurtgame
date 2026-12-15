//! Block textures, drawn in code: a 16 x 16 pixel tile for the side, top and bottom of every
//! block, packed into one atlas image. Each tile starts from the block's colour in `rgb` and
//! adds a simple pattern (grains, bricks, rings, ore spots...) so blocks are easy to tell
//! apart. All noise repeats every 16 pixels, so neighbouring blocks join without seams.

use crate::items::{ArmorMaterial, ArmorPiece, Item, Material, Thing, Tool, ToolKind};
use crate::world::Block;

/// Pixels per tile side.
pub const TILE: usize = 16;
const COLS: usize = 16;
const ROWS: usize = 16;
/// Tiles of item icons start here, one per `Thing`, after the block tiles; the creative
/// tools follow the things.
const ITEM_BASE: usize = 152;
pub const ATLAS_W: usize = TILE * COLS;
pub const ATLAS_H: usize = TILE * ROWS;

/// Tile kinds: side, top, bottom.
const SIDE: usize = 0;
const TOP: usize = 1;
const BOTTOM: usize = 2;

/// The plain white tile (air's), for things that are coloured only by their vertices.
pub const WHITE_UV: [f32; 2] = [(TILE as f32 / 2.0) / ATLAS_W as f32, (TILE as f32 / 2.0) / ATLAS_H as f32];

/// Which tile kind a face uses. Faces are -x, +x, +y, -y, -z, +z, as in `FACES`.
fn kind(face: usize) -> usize {
    match face {
        2 => TOP,
        3 => BOTTOM,
        _ => SIDE,
    }
}

/// Blocks with tiles of their own: air and every block that is its own `look`. Blocks that
/// only face another way share the tiles of their look.
fn slot(block: Block) -> usize {
    static SLOTS: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
    let slots = SLOTS.get_or_init(|| {
        let mut next = 1;
        let mut v = vec![0; Block::ALL.len() + 1];
        for b in Block::ALL {
            if b.look() == b {
                v[b.id() as usize] = next;
                next += 1;
            }
        }
        for b in Block::ALL {
            v[b.id() as usize] = v[b.look().id() as usize];
        }
        v
    });
    slots[block.id() as usize]
}

fn tile(block: Block, kind: usize) -> usize {
    slot(block) * 3 + kind
}

/// Top-left pixel of a block's tile in the atlas.
fn origin(block: Block, kind: usize) -> (usize, usize) {
    let t = tile(block, kind);
    ((t % COLS) * TILE, (t / COLS) * TILE)
}

/// Texture coordinate of a cube corner (`p` is 0 or 1 on each axis) on the given face.
/// Side textures stand upright: the top of the image is the top of the block.
pub fn uv(block: Block, face: usize, p: [f32; 3]) -> [f32; 2] {
    let (u, v) = match face {
        0 | 1 => (p[2], 1.0 - p[1]),
        4 | 5 => (p[0], 1.0 - p[1]),
        _ => (p[0], p[2]),
    };
    let (x, y) = origin(block, kind(face));
    // Stay a hair inside the tile so a neighbouring tile never bleeds in at the edges.
    let e = 0.02;
    let span = TILE as f32 - 2.0 * e;
    [(x as f32 + e + u * span) / ATLAS_W as f32, (y as f32 + e + v * span) / ATLAS_H as f32]
}

/// Where a block's side tile sits in the atlas, in pixels: x, y, width, height.
pub fn icon(block: Block) -> [f32; 4] {
    let (x, y) = origin(block, SIDE);
    [x as f32, y as f32, TILE as f32, TILE as f32]
}

fn thing_origin(t: Thing) -> (usize, usize) {
    let i = ITEM_BASE + t.index();
    ((i % COLS) * TILE, (i / COLS) * TILE)
}

fn tool_origin(t: Tool) -> (usize, usize) {
    let i = ITEM_BASE + Thing::all().len() + Tool::ALL.iter().position(|x| *x == t).unwrap();
    ((i % COLS) * TILE, (i / COLS) * TILE)
}

/// The picture of any item in the atlas, in pixels.
pub fn item_icon(item: Item) -> Option<[f32; 4]> {
    let (x, y) = match item {
        Item::Block(b) => return Some(icon(b)),
        Item::Thing(t) => thing_origin(t),
        Item::Tool(t) => tool_origin(t),
    };
    Some([x as f32, y as f32, TILE as f32, TILE as f32])
}

/// Texture coordinate `u`, `v` (0..1) inside an item's picture.
pub fn item_uv(item: Item, u: f32, v: f32) -> [f32; 2] {
    let [x, y, w, h] = item_icon(item).unwrap_or([TILE as f32 / 2.0, TILE as f32 / 2.0, 0.0, 0.0]);
    let e = 0.02;
    [(x + e + u * (w - 2.0 * e).max(0.0)) / ATLAS_W as f32, (y + e + v * (h - 2.0 * e).max(0.0)) / ATLAS_H as f32]
}

/// The whole atlas as RGBA bytes, `ATLAS_W` x `ATLAS_H`.
pub fn atlas() -> Vec<u8> {
    let mut img = vec![0u8; ATLAS_W * ATLAS_H * 4];
    // Air's tiles stay white: plain vertex colours use them.
    for b in std::iter::once(Block::Air).chain(Block::ALL).filter(|b| b.look() == *b) {
        for k in [SIDE, TOP, BOTTOM] {
            let (ox, oy) = origin(b, k);
            for y in 0..TILE {
                for x in 0..TILE {
                    let c = pixel_rgba(b, k, x as i32, y as i32);
                    let at = ((oy + y) * ATLAS_W + ox + x) * 4;
                    for i in 0..4 {
                        img[at + i] = (c[i].clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                }
            }
        }
    }
    for t in Thing::all() {
        let (ox, oy) = thing_origin(*t);
        for y in 0..TILE {
            for x in 0..TILE {
                let at = ((oy + y) * ATLAS_W + ox + x) * 4;
                if let Some(c) = item_pixel(*t, x as i32, y as i32) {
                    for i in 0..3 {
                        img[at + i] = (c[i].clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                    img[at + 3] = 255;
                }
            }
        }
    }
    for t in Tool::ALL {
        let (ox, oy) = tool_origin(t);
        for y in 0..TILE {
            for x in 0..TILE {
                let at = ((oy + y) * ATLAS_W + ox + x) * 4;
                if let Some(c) = outlined(|x, y| creative_shape(t, x, y), x as i32, y as i32) {
                    for i in 0..3 {
                        img[at + i] = (c[i].clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                    img[at + 3] = 255;
                }
            }
        }
    }
    img
}

/// The creative tools: heads in their own colours on dark velvet handles, with a glint, so
/// they never pass for the survival tools.
fn creative_shape(t: Tool, x: i32, y: i32) -> Option<[f32; 3]> {
    if !(0..TILE as i32).contains(&x) || !(0..TILE as i32).contains(&y) {
        return None;
    }
    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
    let seg = |a: (f32, f32), b: (f32, f32), w: f32| seg_dist(fx, fy, a, b) <= w;
    let near = |cx: f32, cy: f32, r: f32| (fx - cx).powi(2) + (fy - cy).powi(2) <= r * r;
    let head = t.swatch();
    let lit = |c: [f32; 3]| c.map(|v| v * (1.15 - (fx + fy) / 32.0 * 0.35));
    let handle = [0.42, 0.1, 0.34];
    let glint = (x == 10 && y == 3) || (x == 11 && y == 4);
    let h = |end: (f32, f32)| seg((3.0, 13.0), end, 0.9);
    let on_head = match t {
        Tool::Pickaxe => seg((5.5, 3.0), (13.0, 10.5), 1.2) && (fx - 13.0).powi(2) + (fy - 3.0).powi(2) < 60.0,
        Tool::Axe => near(9.0, 4.5, 3.8) && fx + fy < 15.5 && fx > 5.0,
        Tool::Shovel => near(11.5, 4.5, 3.2),
        Tool::Hammer => seg((7.0, 2.5), (13.5, 9.0), 2.2),
        Tool::Drill => {
            // A cone pointing up and right, striped like a drill bit.
            let d = seg_dist(fx, fy, (7.0, 9.0), (13.5, 2.5));
            let along = ((fx - 7.0) + (9.0 - fy)) / 13.0;
            d <= 2.6 * (1.0 - along).max(0.0) + 0.4
        }
    };
    if on_head {
        if glint {
            return Some([1.0, 1.0, 1.0]);
        }
        let stripe = t == Tool::Drill && (x + y) % 3 == 0;
        return Some(lit(if stripe { head.map(|v| v * 0.6) } else { head }));
    }
    let end = match t {
        Tool::Drill => (7.0, 9.0),
        Tool::Hammer => (10.0, 6.0),
        Tool::Shovel => (10.0, 6.0),
        _ => (11.0, 5.0),
    };
    if t == Tool::Drill {
        // A chunky motor body instead of a stick handle.
        return (seg((3.0, 13.0), end, 2.0)).then(|| lit([0.35, 0.35, 0.4]));
    }
    h(end).then(|| lit(handle))
}

/// Block pixels with transparency: plants and glass have see-through parts.
fn pixel_rgba(b: Block, k: usize, x: i32, y: i32) -> [f32; 4] {
    if b.plant() {
        return match plant_pixel(b, x, y) {
            Some(c) => [c[0], c[1], c[2], 1.0],
            None => [0.0, 0.0, 0.0, 0.0],
        };
    }
    match b {
        Block::Torch => {
            // A stick with a flame on top, on a clear background.
            let stick = (7..9).contains(&x) && (6..16).contains(&y);
            let flame = (6..10).contains(&x) && (2..6).contains(&y) && !((x == 6 || x == 9) && y == 2);
            return if flame {
                let hot = (7..9).contains(&x) && y >= 4;
                if hot { [1.0, 1.0, 0.75, 1.0] } else { [1.0, 0.72, 0.15, 1.0] }
            } else if stick {
                [0.45 + 0.08 * (x == 7) as i32 as f32, 0.32, 0.16, 1.0]
            } else {
                [0.0; 4]
            };
        }
        Block::Water => {
            // See-through blue with lighter ripples.
            let ripple = ((x as f32 * 0.8 + y as f32 * 0.4).sin() + (y as f32 * 1.1 - x as f32 * 0.3).sin()) * 0.5;
            let l = 0.9 + ripple * 0.1 + grain(77, x, y) * 0.06;
            return [0.17 * l, 0.36 * l, 0.86 * l, 0.72];
        }
        Block::Ladder => {
            let rail = (2..4).contains(&x) || (12..14).contains(&x);
            let rung = y % 4 == 1 && (3..13).contains(&x);
            return if rail || rung { [0.55 + grain(91, x, y) * 0.1, 0.4, 0.21, 1.0] } else { [0.0; 4] };
        }
        Block::DoorT0 if (4..12).contains(&x) && (3..12).contains(&y) && x != 7 && x != 8 && y != 7 => {
            return [0.0; 4];
        }
        _ => {}
    }
    if b == Block::Glass {
        let edge = x == 0 || y == 0 || x == 15 || y == 15;
        let glint = (x - y == 5 && (3..8).contains(&x)) || (x - y == 2 && (9..12).contains(&x));
        return if edge {
            [0.82, 0.92, 0.96, 1.0]
        } else if glint {
            [0.96, 0.99, 1.0, 1.0]
        } else {
            [0.0, 0.0, 0.0, 0.0]
        };
    }
    let c = pixel(b, k, x, y);
    [c[0], c[1], c[2], 1.0]
}

/// Plants, on a clear background; `None` is see-through. y runs down from the top.
fn plant_pixel(b: Block, x: i32, y: i32) -> Option<[f32; 3]> {
    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
    let near = |cx: f32, cy: f32, r: f32| (fx - cx).powi(2) + (fy - cy).powi(2) <= r * r;
    let g = grain(b.id() as u32 * 31, x, y);
    let green = [0.3 + g * 0.1, 0.62 + g * 0.12, 0.22];
    match b {
        Block::Sapling => {
            if (7..9).contains(&x) && y >= 9 {
                Some([0.42, 0.3, 0.16])
            } else if near(8.0, 7.0, 4.6) && g > 0.15 {
                Some([green[0] * 0.8, green[1] * 0.85, green[2]])
            } else {
                None
            }
        }
        Block::WheatYoung | Block::WheatGrowing | Block::Wheat => {
            let (top, colour) = match b {
                Block::WheatYoung => (11, green),
                Block::WheatGrowing => (6, [0.55, 0.68, 0.22]),
                _ => (3, [0.84, 0.72, 0.3]),
            };
            let stalk = [1, 4, 7, 10, 13].iter().any(|s| x == s + (y / 6) % 2) && y >= top;
            let head = b == Block::Wheat && y < 8 && [1, 4, 7, 10, 13].iter().any(|s| x == s + 1 && y % 2 == 0) && y >= top;
            (stalk || head).then(|| if head { [0.9, 0.78, 0.36] } else { colour }.map(|v| v * (0.9 + g * 0.2)))
        }
        Block::RedFlower | Block::YellowFlower => {
            let petal = if b == Block::RedFlower { [0.86, 0.14, 0.12] } else { [0.96, 0.84, 0.12] };
            let r = if b == Block::RedFlower { 3.2 } else { 2.6 };
            if near(8.0, 6.0, 1.1) {
                Some(if b == Block::RedFlower { [0.95, 0.85, 0.2] } else { [0.85, 0.55, 0.1] })
            } else if near(8.0, 6.0, r) {
                Some(petal.map(|v| v * (0.85 + g * 0.2)))
            } else if x == 8 && y >= 8 || (y == 12 && (9..11).contains(&x)) {
                Some([0.26, 0.55, 0.2])
            } else {
                None
            }
        }
        Block::Mushroom => {
            let cap = (fx - 8.0).powi(2) / 25.0 + (fy - 10.0).powi(2) / 10.0 <= 1.0 && y <= 10;
            if cap {
                let spot = near(6.0, 8.0, 1.0) || near(10.5, 8.5, 0.9);
                Some(if spot { [0.85, 0.78, 0.66] } else { [0.6 + g * 0.08, 0.42, 0.3] })
            } else if (7..10).contains(&x) && y > 10 {
                Some([0.86, 0.82, 0.72])
            } else {
                None
            }
        }
        _ => None,
    }
}

fn mat_rgb(m: Material) -> [f32; 3] {
    match m {
        Material::Wood => [0.62, 0.46, 0.25],
        Material::Stone => [0.56, 0.56, 0.58],
        Material::Iron => [0.88, 0.88, 0.9],
        Material::Gold => [0.98, 0.84, 0.26],
        Material::Diamond => [0.4, 0.92, 0.9],
    }
}

fn armor_rgb(m: ArmorMaterial) -> [f32; 3] {
    match m {
        ArmorMaterial::Leather => [0.6, 0.36, 0.2],
        ArmorMaterial::Iron => [0.86, 0.86, 0.88],
        ArmorMaterial::Gold => [0.98, 0.84, 0.26],
        ArmorMaterial::Diamond => [0.4, 0.92, 0.9],
    }
}

/// Distance from a pixel centre to a line segment.
fn seg_dist(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    ((x - a.0 - dx * t).powi(2) + (y - a.1 - dy * t).powi(2)).sqrt()
}

/// The shape of an item icon without its outline: colour where it is, `None` elsewhere.
fn item_shape(t: Thing, x: i32, y: i32) -> Option<[f32; 3]> {
    if !(0..TILE as i32).contains(&x) || !(0..TILE as i32).contains(&y) {
        return None;
    }
    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
    let seg = |a: (f32, f32), b: (f32, f32), w: f32| seg_dist(fx, fy, a, b) <= w;
    let near = |cx: f32, cy: f32, r: f32| (fx - cx).powi(2) + (fy - cy).powi(2) <= r * r;
    let oval = |cx: f32, cy: f32, rx: f32, ry: f32| (fx - cx).powi(2) / (rx * rx) + (fy - cy).powi(2) / (ry * ry) <= 1.0;
    let g = grain(t.index() as u32 * 97 + 5, x, y);
    let shade = |c: [f32; 3], k: f32| c.map(|v| v * k);
    // Light from the top left.
    let lit = |c: [f32; 3]| shade(c, 1.12 - (fx + fy) / 32.0 * 0.3 + g * 0.06);
    let stick = [0.5, 0.34, 0.17];
    match t {
        Thing::Stick => seg((3.5, 12.5), (12.5, 3.5), 1.0).then(|| lit(stick)),
        Thing::Coal => near(8.0, 8.5, 5.2).then(|| shade([0.16, 0.16, 0.18], 0.8 + g * 0.6)),
        Thing::IronIngot | Thing::GoldIngot => {
            let c = if t == Thing::IronIngot { [0.86, 0.86, 0.88] } else { [0.98, 0.82, 0.24] };
            let inset = (11 - y).max(0) as f32 * 0.5;
            ((6..12).contains(&y) && fx >= 2.0 + inset && fx <= 14.0 - inset).then(|| if y < 8 { shade(c, 1.15) } else { lit(c) })
        }
        Thing::Diamond => ((fx - 8.0).abs() + (fy - 8.0).abs() <= 6.5).then(|| {
            if fx + fy < 15.0 { [0.75, 1.0, 0.98] } else { shade([0.3, 0.85, 0.82], 0.9 + g * 0.2) }
        }),
        Thing::Flint => ((fx - 8.0).abs() * 1.4 + (fy - 9.0).abs() <= 6.0).then(|| shade([0.3, 0.3, 0.32], 0.8 + g * 0.5)),
        Thing::Feather => {
            if seg((4.0, 13.0), (12.0, 3.0), 0.5) {
                Some([0.7, 0.7, 0.72])
            } else {
                (seg((4.5, 12.0), (11.5, 3.5), 2.2) && fx + fy > 8.0).then(|| shade([0.97, 0.97, 0.98], 0.92 + g * 0.08))
            }
        }
        Thing::String => ((fy - (8.0 + 3.0 * (fx * 0.75).sin())).abs() < 0.9 && (2..14).contains(&x)).then(|| [0.9, 0.9, 0.9]),
        Thing::Leather => (oval(8.0, 8.0, 6.0, 5.0) && !near(2.5, 8.0, 1.5) && !near(13.5, 8.0, 1.5)).then(|| lit([0.6, 0.36, 0.2])),
        Thing::Wheat => [(4.0, 3.0), (8.0, 2.0), (12.0, 3.0)]
            .iter()
            .any(|top| seg((8.0, 14.0), *top, 0.7) || (seg((8.0, 14.0), *top, 1.4) && fy < 7.0))
            .then(|| lit([0.86, 0.72, 0.3])),
        Thing::Seeds => [(5.0, 6.0), (9.0, 5.0), (11.0, 9.0), (6.0, 10.0), (8.5, 12.0)]
            .iter()
            .any(|c| near(c.0, c.1, 1.3))
            .then(|| [0.45, 0.6, 0.25]),
        Thing::Bowl => (near(8.0, 6.0, 6.5) && fy >= 7.0).then(|| if y == 7 { [0.7, 0.52, 0.3] } else { lit([0.55, 0.38, 0.2]) }),
        Thing::MushroomStew => {
            if near(8.0, 6.0, 6.5) && fy >= 7.0 {
                Some(lit([0.55, 0.38, 0.2]))
            } else {
                oval(8.0, 7.0, 6.0, 1.6).then(|| shade([0.66, 0.46, 0.32], 0.9 + g * 0.2))
            }
        }
        Thing::Bow => {
            let d = ((fx - 15.0).powi(2) + (fy - 15.0).powi(2)).sqrt();
            if (d - 11.5).abs() < 1.0 && fx < 15.0 && fy < 15.0 {
                Some(lit([0.55, 0.36, 0.18]))
            } else {
                seg((4.0, 14.0), (14.0, 4.0), 0.45).then(|| [0.92, 0.92, 0.92])
            }
        }
        Thing::Arrow => {
            if near(12.0, 4.0, 1.8) {
                Some([0.55, 0.55, 0.58])
            } else if seg((2.0, 11.0), (5.0, 14.0), 0.9) {
                Some([0.95, 0.95, 0.95])
            } else {
                seg((3.0, 13.0), (12.0, 4.0), 0.6).then(|| stick)
            }
        }
        Thing::Apple => {
            if seg((8.0, 4.5), (9.0, 2.0), 0.6) {
                Some([0.4, 0.26, 0.12])
            } else if near(10.5, 3.0, 1.4) {
                Some([0.3, 0.62, 0.2])
            } else {
                near(8.0, 9.5, 5.2).then(|| if near(6.0, 7.5, 1.3) { [1.0, 0.7, 0.7] } else { lit([0.85, 0.12, 0.1]) })
            }
        }
        Thing::Bread => oval(8.0, 9.0, 6.5, 3.8).then(|| {
            let score = fy < 8.5 && (x == 5 || x == 8 || x == 11);
            if score { [0.9, 0.78, 0.5] } else { lit([0.76, 0.52, 0.24]) }
        }),
        Thing::RawPork | Thing::CookedPork => oval(8.0, 8.5, 6.0, 4.5).then(|| {
            let fat = fy > 11.0;
            match (t == Thing::RawPork, fat) {
                (true, false) => lit([0.95, 0.6, 0.62]),
                (true, true) => [0.98, 0.88, 0.86],
                (false, false) => lit([0.72, 0.46, 0.26]),
                (false, true) => [0.85, 0.66, 0.42],
            }
        }),
        Thing::RawBeef | Thing::Steak => (oval(8.0, 8.0, 6.5, 5.0) && !near(14.0, 4.0, 3.0)).then(|| {
            let fat = !oval(8.0, 8.0, 5.3, 3.8);
            match (t == Thing::RawBeef, fat) {
                (true, false) => lit([0.78, 0.18, 0.18]),
                (true, true) => [0.96, 0.9, 0.88],
                (false, false) => lit([0.46, 0.26, 0.13]),
                (false, true) => [0.7, 0.52, 0.3],
            }
        }),
        Thing::RawChicken | Thing::CookedChicken => {
            if seg((6.0, 10.0), (3.0, 13.0), 0.9) || near(2.8, 13.2, 1.2) {
                Some([0.96, 0.94, 0.9])
            } else {
                oval(9.5, 7.0, 4.8, 4.2).then(|| lit(if t == Thing::RawChicken { [0.96, 0.78, 0.72] } else { [0.82, 0.58, 0.28] }))
            }
        }
        Thing::Tool(kind, m) => {
            let c = mat_rgb(m);
            let handle = |end: (f32, f32)| seg((3.0, 13.0), end, 0.8);
            match kind {
                ToolKind::Pickaxe => {
                    if seg((5.5, 3.0), (13.0, 10.5), 1.1) && (fx - 13.0).powi(2) + (fy - 3.0).powi(2) < 60.0 {
                        Some(lit(c))
                    } else {
                        handle((11.0, 5.0)).then(|| lit(stick))
                    }
                }
                ToolKind::Axe => {
                    if near(9.0, 4.5, 3.6) && fx + fy < 15.5 && fx > 5.0 {
                        Some(lit(c))
                    } else {
                        handle((12.0, 4.0)).then(|| lit(stick))
                    }
                }
                ToolKind::Shovel => {
                    if near(11.5, 4.5, 3.0) {
                        Some(lit(c))
                    } else {
                        handle((10.0, 6.0)).then(|| lit(stick))
                    }
                }
                ToolKind::Sword => {
                    if seg((5.5, 10.5), (13.5, 2.5), 1.2) {
                        Some(if fx + fy < 15.6 { shade(c, 1.2) } else { lit(c) })
                    } else if seg((3.5, 8.5), (7.5, 12.5), 0.9) {
                        Some([0.3, 0.22, 0.12])
                    } else {
                        seg((2.5, 13.5), (5.0, 11.0), 0.8).then(|| stick)
                    }
                }
                ToolKind::Hoe => {
                    if seg((8.0, 3.0), (13.0, 3.0), 1.0) || seg((12.5, 3.0), (12.5, 6.0), 1.0) {
                        Some(lit(c))
                    } else {
                        handle((10.0, 4.0)).then(|| lit(stick))
                    }
                }
            }
        }
        Thing::Bucket | Thing::WaterBucket | Thing::LavaBucket => {
            let body = (3..13).contains(&x) && (5..14).contains(&y) && fx >= 3.0 + (fy - 5.0) * 0.15 && fx <= 13.0 - (fy - 5.0) * 0.15;
            let rim = y == 4 && (2..14).contains(&x);
            let handle = ((fy - 4.0).powi(2) / 9.0 + (fx - 8.0).powi(2) / 36.0 - 1.0).abs() < 0.2 && fy < 4.0;
            if rim || handle {
                Some([0.62, 0.62, 0.66])
            } else if body {
                let inside = y <= 6 && (4..12).contains(&x);
                Some(match (t, inside) {
                    (Thing::WaterBucket, true) => [0.2, 0.4, 0.95],
                    (Thing::LavaBucket, true) => [1.0, 0.45 + g * 0.3, 0.05],
                    _ => lit([0.78, 0.78, 0.82]),
                })
            } else {
                None
            }
        }
        Thing::Door => {
            let on = (4..12).contains(&x) && (1..15).contains(&y);
            on.then(|| {
                let window = (6..10).contains(&x) && (3..7).contains(&y);
                let knob = x == 10 && y == 9;
                if window { [0.75, 0.88, 0.95] } else if knob { [0.9, 0.8, 0.3] } else { lit([0.62, 0.45, 0.24]) }
            })
        }
        Thing::Sign => {
            if (2..14).contains(&x) && (2..10).contains(&y) {
                Some(if y % 3 == 0 && (4..12).contains(&x) { [0.35, 0.25, 0.12] } else { lit([0.78, 0.62, 0.38]) })
            } else {
                ((7..9).contains(&x) && (10..15).contains(&y)).then(|| [0.45, 0.32, 0.17])
            }
        }
        Thing::Boat => {
            let hull = (5..11).contains(&y) && fx >= 1.0 + (fy - 5.0) * 0.6 && fx <= 15.0 - (fy - 5.0) * 0.6;
            hull.then(|| if y == 5 { [0.5, 0.36, 0.2] } else { lit([0.7, 0.52, 0.3]) })
        }
        Thing::Armor(piece, m) => {
            let c = armor_rgb(m);
            let on = match piece {
                ArmorPiece::Helmet => (3..13).contains(&x) && (4..11).contains(&y) && !((5..11).contains(&x) && y >= 8),
                ArmorPiece::Chestplate => {
                    let body = (4..12).contains(&x) && (3..14).contains(&y);
                    let arms = (1..15).contains(&x) && (3..8).contains(&y);
                    (body || arms) && !((6..10).contains(&x) && y < 5)
                }
                ArmorPiece::Leggings => {
                    ((3..13).contains(&x) && (2..6).contains(&y)) || (((3..7).contains(&x) || (9..13).contains(&x)) && (6..15).contains(&y))
                }
                ArmorPiece::Boots => {
                    ((2..6).contains(&x) && (6..13).contains(&y)) || ((2..8).contains(&x) && (11..14).contains(&y))
                        || ((10..14).contains(&x) && (6..13).contains(&y)) || ((10..16).contains(&x) && (11..14).contains(&y))
                }
            };
            on.then(|| lit(c))
        }
    }
}

/// An item icon with a dark outline so it reads on any background.
fn item_pixel(t: Thing, x: i32, y: i32) -> Option<[f32; 3]> {
    outlined(|x, y| item_shape(t, x, y), x, y)
}

fn outlined(shape: impl Fn(i32, i32) -> Option<[f32; 3]>, x: i32, y: i32) -> Option<[f32; 3]> {
    let c = shape(x, y)?;
    let edge = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| shape(x + dx, y + dy).is_none());
    Some(if edge { c.map(|v| v * 0.55) } else { c })
}

fn hash(seed: u32, x: i32, y: i32) -> f32 {
    let mut n = seed.wrapping_mul(2_654_435_761) ^ (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}

/// Per-pixel noise that repeats every tile.
fn grain(seed: u32, x: i32, y: i32) -> f32 {
    hash(seed, x.rem_euclid(TILE as i32), y.rem_euclid(TILE as i32))
}

/// Smooth noise in 0..1 with blobs about `cell` pixels wide, repeating every tile.
fn blobs(seed: u32, x: i32, y: i32, cell: i32) -> f32 {
    let n = TILE as i32 / cell;
    let at = |gx: i32, gy: i32| hash(seed, gx.rem_euclid(n), gy.rem_euclid(n));
    let (fx, fy) = (x as f32 / cell as f32, y as f32 / cell as f32);
    let (gx, gy) = (fx.floor() as i32, fy.floor() as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (s(fx - gx as f32), s(fy - gy as f32));
    let top = at(gx, gy) + (at(gx + 1, gy) - at(gx, gy)) * tx;
    let bottom = at(gx, gy + 1) + (at(gx + 1, gy + 1) - at(gx, gy + 1)) * tx;
    top + (bottom - top) * ty
}

fn shade(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| v * k)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn rgb(b: Block, face: usize) -> [f32; 3] {
    let (r, g, bl) = crate::rgb(b, face);
    [r as f32 / 255.0, g as f32 / 255.0, bl as f32 / 255.0]
}

/// Grey stone with soft darker patches; also the ground of the ores.
fn stone(seed: u32, x: i32, y: i32) -> [f32; 3] {
    let c = rgb(Block::Stone, 0);
    let patch = if blobs(seed, x, y, 4) < 0.3 { 0.86 } else { 1.0 };
    shade(c, patch * (0.93 + grain(seed + 1, x, y) * 0.14))
}

/// Ore spots on stone: a few clusters with a light edge on top.
fn ore(b: Block, seed: u32, x: i32, y: i32) -> [f32; 3] {
    let spot = |x: i32, y: i32| blobs(seed + 9, x, y, 4) > 0.6 && grain(seed + 3, x, y) > 0.25;
    if spot(x, y) {
        let lit = if !spot(x, y - 1) { 1.25 } else if !spot(x, y + 1) { 0.8 } else { 1.0 };
        shade(rgb(b, 0), lit * (0.92 + grain(seed + 4, x, y) * 0.16))
    } else {
        stone(seed, x, y)
    }
}

/// Mortar lines between irregular stones (cells around a few random points).
fn cobble(seed: u32, x: i32, y: i32) -> [f32; 3] {
    let t = TILE as f32;
    let points: Vec<[f32; 2]> = (0..7).map(|i| [hash(seed, i, 1) * t, hash(seed, i, 2) * t]).collect();
    let (mut d1, mut d2, mut nearest) = (f32::MAX, f32::MAX, 0);
    for (i, p) in points.iter().enumerate() {
        // Distance on a torus, so stones continue across the tile edge.
        let dx = ((x as f32 + 0.5 - p[0]).abs()).min(t - (x as f32 + 0.5 - p[0]).abs());
        let dy = ((y as f32 + 0.5 - p[1]).abs()).min(t - (y as f32 + 0.5 - p[1]).abs());
        let d = (dx * dx + dy * dy).sqrt();
        if d < d1 {
            (d2, d1, nearest) = (d1, d, i);
        } else if d < d2 {
            d2 = d;
        }
    }
    let c = rgb(Block::Cobble, 0);
    if d2 - d1 < 1.1 {
        shade(c, 0.55)
    } else {
        shade(c, 0.85 + hash(seed + 5, nearest as i32, 0) * 0.35 + (grain(seed + 6, x, y) - 0.5) * 0.1)
    }
}

fn pixel(b: Block, k: usize, x: i32, y: i32) -> [f32; 3] {
    use Block::*;
    let seed = b.id() as u32 * 7919 + k as u32 * 104_729;
    let g = |s: u32| grain(seed + s, x, y);
    let face = match k {
        TOP => 2,
        BOTTOM => 3,
        _ => 0,
    };
    let c = rgb(b, face);
    match b {
        Air => [1.0, 1.0, 1.0],
        Stone => stone(seed, x, y),
        CoalOre | IronOre => ore(b, seed, x, y),
        Grass if k == TOP => shade(c, if g(2) > 0.86 { 1.18 } else { 0.88 + g(1) * 0.24 }),
        Grass if k == SIDE => {
            // Dirt with a ragged strip of grass hanging over the top edge.
            let edge = 3 + (grain(seed + 8, x, 0) > 0.55) as i32 + (grain(seed + 9, x, 0) > 0.8) as i32;
            if y < edge {
                shade(rgb(Grass, 2), if y == edge - 1 { 0.8 } else { 0.88 + g(1) * 0.24 })
            } else {
                pixel(Dirt, SIDE, x, y)
            }
        }
        Grass | Dirt => {
            let c = rgb(Dirt, 0);
            let seed = Dirt.id() as u32 * 7919;
            let speck = grain(seed + 2, x, y);
            shade(c, if speck > 0.9 { 0.74 } else if speck < 0.06 { 1.16 } else { 0.89 + grain(seed + 1, x, y) * 0.22 })
        }
        Wood if k == SIDE => {
            // Bark: dark vertical furrows.
            let column = grain(seed + 1, x, 0);
            let furrow = grain(seed + 2, x, y / 4) > 0.78;
            shade(c, (0.84 + column * 0.24) * if furrow { 0.75 } else { 1.0 })
        }
        Wood => {
            // Cut log end: growth rings inside a ring of bark.
            let d = ((x as f32 - 7.5).abs()).max((y as f32 - 7.5).abs());
            if d > 6.5 {
                shade(rgb(Wood, 0), 0.9 + g(1) * 0.15)
            } else {
                shade(c, if (d as i32) % 3 == 1 { 0.82 } else { 0.96 + g(1) * 0.08 })
            }
        }
        Leaves => {
            let n = g(2);
            shade(c, if n > 0.88 { 0.55 } else if n < 0.07 { 1.25 } else { 0.78 + blobs(seed, x, y, 4) * 0.3 + g(1) * 0.12 })
        }
        Sand => shade(c, if g(2) > 0.92 { 0.86 } else { 0.95 + g(1) * 0.1 }),
        Cobble => cobble(seed, x, y),
        Planks => {
            // Boards four pixels tall with a dark gap under each and staggered joints.
            let row = y / 4;
            if y % 4 == 3 || x == (row * 5 + 3).rem_euclid(TILE as i32) {
                shade(c, 0.68)
            } else {
                shade(c, 0.9 + grain(seed + 1, x / 3, y) * 0.16 + hash(seed + 2, row, 0) * 0.06)
            }
        }
        Bricks => {
            let row = y / 4;
            let bx = (x + if row % 2 == 1 { 4 } else { 0 }).rem_euclid(TILE as i32);
            if y % 4 == 3 || bx % 8 == 7 {
                [0.74, 0.72, 0.68]
            } else {
                shade(c, 0.88 + hash(seed + 1, bx / 8, row) * 0.18 + (g(2) - 0.5) * 0.1)
            }
        }
        Gravel => {
            let pebble = grain(seed + 1, x / 2 * 2 + y / 2 % 2, y / 2);
            shade(c, [0.62, 0.82, 1.0, 1.16][(pebble * 3.99) as usize] * (0.95 + g(2) * 0.1))
        }
        Sandstone if k == SIDE => {
            // Layers: a light cap and darker bands lower down.
            let band = if y < 3 { 1.08 } else if y % 5 == 4 { 0.86 } else { 1.0 };
            shade(c, band * (0.96 + g(1) * 0.08))
        }
        Sandstone => shade(c, if x == 0 || y == 0 || x == 15 || y == 15 { 0.88 } else { 0.97 + g(1) * 0.06 }),
        Snow => {
            let k = 0.94 + g(1) * 0.06;
            [c[0] * k * 0.98, c[1] * k * 0.99, c[2] * k]
        }
        Gold | Diamond => {
            // A bevelled metal block with a little shine.
            let edge = if x == 0 || y == 0 {
                1.22
            } else if x == 15 || y == 15 {
                0.68
            } else if x == 1 || y == 1 || x == 14 || y == 14 {
                0.92
            } else {
                1.0
            };
            let shine = (x - y).abs() <= 1 && (3..7).contains(&x);
            shade(c, if shine { 1.3 } else { edge * (0.95 + g(1) * 0.1) })
        }
        Obsidian => {
            let streak = g(2) > 0.9 || (blobs(seed, x, y, 4) > 0.7 && g(3) > 0.5);
            if streak {
                mix(c, [0.42, 0.3, 0.62], 0.6)
            } else {
                shade(c, 0.8 + blobs(seed + 1, x, y, 8) * 0.5)
            }
        }
        Bedrock => shade(c, [0.45, 0.75, 1.0, 1.45][(grain(seed + 1, x / 2, y / 2) * 3.99) as usize]),
        Clay => shade(c, if g(2) > 0.95 { 0.9 } else { 0.96 + blobs(seed, x, y, 8) * 0.06 + g(1) * 0.03 }),
        GoldOre | DiamondOre => ore(b, seed, x, y),
        Lava => {
            // Bright molten blobs moving through darker crust.
            let blob = blobs(seed + 3, x, y, 5);
            let hot = (blob - 0.35).max(0.0) * 1.6;
            [1.0, (0.3 + hot * 0.65 + g(1) * 0.08).min(1.0), (0.04 + hot * 0.25).min(1.0)]
        }
        DoorB0 | DoorT0 => {
            // Planks in a frame; the bottom half has a handle.
            let frame = x <= 1 || x >= 14 || y <= 1 && b == DoorT0 || y >= 14 && b == DoorB0;
            let knob = b == DoorB0 && (11..13).contains(&x) && (1..3).contains(&y);
            if knob {
                [0.85, 0.75, 0.3]
            } else if frame {
                shade(rgb(Planks, 0), 0.7)
            } else {
                shade(rgb(Planks, 0), 0.9 + grain(seed + 1, x / 4, y) * 0.16 - if x % 4 == 0 { 0.12 } else { 0.0 })
            }
        }
        SignXn => {
            let edge = x == 0 || x == 15 || y == 0 || y == 15;
            shade(rgb(Planks, 0), if edge { 0.75 } else { 1.05 + grain(seed + 1, x, y / 3) * 0.1 })
        }
        Farmland if k == TOP => {
            // Dark, damp soil in furrows.
            let furrow = y % 4 == 0;
            shade(c, if furrow { 0.7 } else { 0.9 + g(1) * 0.2 })
        }
        // Dirt with a band of dark, damp soil at the top.
        Farmland => shade(pixel(Dirt, SIDE, x, y), if y < 3 { 0.72 } else { 1.0 }),
        CraftingTable if k == TOP => {
            // A work surface with a grid scored into it.
            if x % 5 == 0 || y % 5 == 0 { shade(c, 0.72) } else { shade(c, 0.95 + g(1) * 0.1) }
        }
        CraftingTable if k == SIDE => {
            // Planks below, and tools hanging on the upper half.
            if y < 8 && ((x - 4).abs() <= 1 && y > 1 || (x - 11).abs() <= 0 && y > 1 || (y == 2 && (9..14).contains(&x))) {
                [0.35, 0.35, 0.38]
            } else {
                pixel(Planks, SIDE, x, y)
            }
        }
        CraftingTable => pixel(Planks, SIDE, x, y),
        Furnace if k == SIDE => {
            // Cobblestone with a dark mouth and a warm glow at its bottom.
            if (4..12).contains(&x) && (7..14).contains(&y) {
                if y >= 12 { [0.7, 0.34, 0.08] } else { [0.1, 0.09, 0.09] }
            } else {
                cobble(seed, x, y)
            }
        }
        Furnace => stone(seed, x, y),
        Chest => {
            let frame = x == 0 || x == 15 || y == 0 || y == 15;
            let lid = k == SIDE && y == 5;
            let latch = k == SIDE && (7..9).contains(&x) && (4..8).contains(&y);
            if latch {
                [0.85, 0.82, 0.7]
            } else if frame || lid {
                shade(c, 0.6)
            } else {
                shade(c, 0.88 + grain(seed + 1, x / 4, y) * 0.16)
            }
        }
        Glass | Sapling | WheatYoung | WheatGrowing | Wheat | RedFlower | YellowFlower | Mushroom => c,
        WhiteWool | RedWool | OrangeWool | YellowWool | LimeWool | BlueWool | PurpleWool | PinkWool | BlackWool => {
            // Knitted: two crossing diagonal stitch lines.
            let stitch = if (x + y) % 4 == 0 { 0.9 } else if (x - y).rem_euclid(4) == 0 { 0.95 } else { 1.0 };
            let lift = if b == BlackWool { 1.6 } else { 1.0 };
            shade(c, stitch * lift * (0.95 + g(1) * 0.1))
        }
        // Torches, water and ladders are drawn with transparency in `pixel_rgba`; other
        // variants use the tiles of their look.
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile_pixels(img: &[u8], b: Block, k: usize) -> Vec<u8> {
        let (ox, oy) = origin(b, k);
        (0..TILE).flat_map(|y| (0..TILE * 4).map(move |i| img[((oy + y) * ATLAS_W + ox) * 4 + i])).collect()
    }

    #[test]
    fn every_block_has_its_own_texture_and_all_fit() {
        // Blocks that only face another way share their look's tiles.
        let own: Vec<Block> = Block::ALL.into_iter().filter(|b| b.look() == *b).collect();
        assert!(Block::ALL.iter().all(|b| slot(*b) == slot(b.look())));
        assert!((own.len() + 1) * 3 <= ITEM_BASE);
        let img = atlas();
        assert_eq!(img.len(), ATLAS_W * ATLAS_H * 4);
        let sides: Vec<_> = own.iter().map(|b| tile_pixels(&img, *b, SIDE)).collect();
        for i in 0..sides.len() {
            for j in i + 1..sides.len() {
                let diff: u32 = sides[i].iter().zip(&sides[j]).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs()).sum();
                assert!(diff > 2000, "{:?} and {:?} look the same", own[i], own[j]);
            }
        }
        // Air's tiles are pure white, for untextured meshes.
        assert!(tile_pixels(&img, Block::Air, SIDE).iter().all(|v| *v == 255));
        assert_eq!(atlas(), img, "the atlas is the same every time");
    }

    #[test]
    fn textures_have_detail_but_keep_their_colour() {
        let img = atlas();
        // Plants and glass are mostly see-through; they are checked in their own test.
        // Torches, ladders and water are see-through too, and the top half of a door has a
        // window.
        let clear = |b: Block| b.plant() || matches!(b, Block::Glass | Block::Torch | Block::Ladder | Block::Water | Block::DoorT0);
        for b in Block::ALL.into_iter().filter(|b| b.look() == *b && !clear(*b)) {
            let px = tile_pixels(&img, b, TOP);
            let lum: Vec<u32> = px.chunks(4).map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32).collect();
            let (lo, hi) = (*lum.iter().min().unwrap(), *lum.iter().max().unwrap());
            assert!(hi > lo + 20, "{b:?} has no pattern");
            let avg: [u32; 3] = [0, 1, 2].map(|i| px.chunks(4).map(|p| p[i] as u32).sum::<u32>() / (TILE * TILE) as u32);
            // Ores are stone with spots, so they keep stone's colour.
            let like = if matches!(b, Block::CoalOre | Block::IronOre | Block::GoldOre | Block::DiamondOre) { Block::Stone } else { b };
            let (r, g, bl) = crate::rgb(like, 2);
            let off = (avg[0] as i32 - r as i32).abs() + (avg[1] as i32 - g as i32).abs() + (avg[2] as i32 - bl as i32).abs();
            assert!(off < 90, "{b:?} drifted from its colour: {avg:?} vs {:?}", (r, g, bl));
        }
    }

    #[test]
    fn plants_glass_and_items_have_see_through_backgrounds() {
        let img = atlas();
        let alpha = |px: &[u8]| px.chunks(4).filter(|p| p[3] == 0).count();
        for b in Block::ALL.into_iter().filter(|b| b.plant() || matches!(b, Block::Glass | Block::Torch | Block::Ladder)) {
            let px = tile_pixels(&img, b, SIDE);
            let clear = alpha(&px);
            assert!(clear > 60 && clear < 250, "{b:?}: {clear} clear pixels");
        }
        for b in [Block::Stone, Block::Leaves, Block::Furnace] {
            assert_eq!(alpha(&tile_pixels(&img, b, SIDE)), 0, "{b:?} is solid");
        }
        // Water is see-through all over.
        assert!(tile_pixels(&img, Block::Water, TOP).chunks(4).all(|p| p[3] > 100 && p[3] < 255));
        // Every item has a picture, and no two look alike: creative tools too.
        let mut seen = std::collections::HashSet::new();
        let items = Thing::all().iter().map(|t| Item::Thing(*t)).chain(Tool::ALL.map(Item::Tool));
        for t in items {
            let [x, y, _, _] = item_icon(t).unwrap();
            let px: Vec<u8> = (0..TILE).flat_map(|r| (0..TILE * 4).map(move |i| (r, i))).map(|(r, i)| img[((y as usize + r) * ATLAS_W + x as usize) * 4 + i]).collect();
            let drawn = px.chunks(4).filter(|p| p[3] == 255).count();
            assert!(drawn > 12 && drawn < 250, "{t:?} has {drawn} pixels");
            assert!(seen.insert(px), "{t:?} looks like another item");
        }
        assert!(ITEM_BASE + Thing::all().len() + Tool::ALL.len() <= COLS * ROWS);
    }

    /// Writes the atlas for a look: `ATLAS_OUT=/path/atlas.rgba cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn dump_atlas() {
        if let Ok(path) = std::env::var("ATLAS_OUT") {
            std::fs::write(path, atlas()).unwrap();
        }
    }

    #[test]
    fn coordinates_stay_inside_their_tile() {
        for b in Block::ALL {
            for face in 0..6 {
                let (ox, oy) = origin(b, kind(face));
                for p in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0], [1.0, 0.0, 0.0]] {
                    let [u, v] = uv(b, face, p);
                    let (x, y) = (u * ATLAS_W as f32, v * ATLAS_H as f32);
                    assert!(x > ox as f32 && x < (ox + TILE) as f32 && y > oy as f32 && y < (oy + TILE) as f32);
                }
            }
        }
        // The top row of a side texture is the top of the block.
        let (_, oy) = origin(Block::Grass, SIDE);
        assert!(uv(Block::Grass, 0, [0.0, 1.0, 0.0])[1] * (ATLAS_H as f32) < oy as f32 + 0.5);
    }

    #[test]
    fn every_item_icon_has_something_to_see() {
        let img = atlas();
        let mut blank = vec![];
        for item in crate::items::Item::all().into_iter().chain(crate::items::Thing::all().iter().map(|t| crate::items::Item::Thing(*t))) {
            let [x, y, w, h] = item_icon(item).unwrap();
            let seen = (y as usize..(y + h) as usize).any(|py| (x as usize..(x + w) as usize).any(|px| img[(py * ATLAS_W + px) * 4 + 3] > 0));
            if !seen {
                blank.push(item);
            }
        }
        assert!(blank.is_empty(), "blank icons: {blank:?}");
    }
}
