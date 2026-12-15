//! What the game and the server program (`jurtgame-server`) both need from the top of the
//! program, which each builds its own copy of.

use crate::items::{Item, Tool};
use crate::light;
use crate::world::{Block, World, CHUNK, H};

/// Shown on the main menu and in the debug overlay; set in Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const DEFAULT_HOTBAR: [Item; 6] = [
    Item::Block(Block::Grass),
    Item::Block(Block::Dirt),
    Item::Block(Block::Stone),
    Item::Block(Block::Wood),
    Item::Tool(Tool::Pickaxe),
    Item::Tool(Tool::Drill),
];

/// Whatever draws the chunks again after blocks change: the renderer, or nothing at all on
/// a server, which runs the same game rules without a screen.
pub trait Remesh {
    fn remesh(&mut self, chunks: &[usize]);
}


/// For a server: blocks change, nothing is drawn.
pub struct NoRemesh;

impl Remesh for NoRemesh {
    fn remesh(&mut self, _: &[usize]) {}
}

/// Standing room on the ground nearest the middle of the world, searched in growing squares.
pub fn spawn_point(world: &World) -> [f32; 3] {
    let (cx, cz) = (world.width() / 2, world.depth() / 2);
    for r in 0..world.width().max(world.depth()) / 2 {
        for dx in -r..=r {
            for dz in -r..=r {
                if dx.abs() != r && dz.abs() != r {
                    continue;
                }
                let (x, z) = (cx + dx, cz + dz);
                let top = world.height(x, z);
                if top >= 0 && top + 3 < H && world.get(x, top, z) != Block::Leaves && world.get(x, top, z).liquid().is_none() {
                    return [x as f32 + 0.5, top as f32 + 1.5, z as f32 + 0.5];
                }
            }
        }
    }
    [cx as f32 + 0.5, H as f32 * 0.5, cz as f32 + 0.5]
}


/// Keeps vertex numbers within u16 range.
pub const MAX_QUADS: usize = 16_000;

/// Faces in order -x, +x, +y, -y, -z, +z: neighbour offset, light level, corners.
pub const FACES: [([i32; 3], f32, [[f32; 3]; 4]); 6] = [
    ([-1, 0, 0], 0.7, [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]]),
    ([1, 0, 0], 0.7, [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]]),
    ([0, 1, 0], 1.0, [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]]),
    ([0, -1, 0], 0.5, [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]]),
    ([0, 0, -1], 0.85, [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]]),
    ([0, 0, 1], 0.85, [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]]),
];


/// Remeshes every chunk touched by the given cells, plus the ones their light reaches, on
/// the worker threads; see `Renderer::rebuild`.
pub fn rebuild(world: &World, renderer: &mut dyn Remesh, cells: &[[i32; 3]]) {
    let mut dirty = std::collections::BTreeSet::new();
    for [x, _, z] in cells {
        // Light reaches 15 blocks, so chunks that close may look different too.
        let r = light::MAX as i32;
        for dx in [-r, 0, r] {
            for dz in [-r, 0, r] {
                if let Some(i) = world.chunk_index((x + dx).div_euclid(CHUNK), (z + dz).div_euclid(CHUNK)) {
                    dirty.insert(i);
                }
            }
        }
    }
    let dirty: Vec<usize> = dirty.into_iter().collect();
    renderer.remesh(&dirty);
}

/// Changes one block and rebuilds the affected chunk meshes. A block that would trap the
/// player inside it is refused.
pub fn edit(world: &mut World, renderer: &mut dyn Remesh, [x, y, z]: [i32; 3], new: Block, player: [f32; 3]) {
    let old = world.get(x, y, z);
    if !world.set(x, y, z, new) {
        return;
    }
    if new != Block::Air && world.collides(player) {
        world.set(x, y, z, old);
        return;
    }
    rebuild(world, renderer, &[[x, y, z]]);
}

/// Puts `block` into every empty cell of the list, then rebuilds the touched chunks.
pub fn fill(world: &mut World, renderer: &mut dyn Remesh, cells: &[[i32; 3]], block: Block) {
    let placed: Vec<[i32; 3]> =
        cells.iter().copied().filter(|c| world.get(c[0], c[1], c[2]) == Block::Air && world.set(c[0], c[1], c[2], block)).collect();
    rebuild(world, renderer, &placed);
}

/// Breaks a cube of blocks of the given radius around `centre`. Bedrock stays.
pub fn break_cube(world: &mut World, renderer: &mut dyn Remesh, centre: [i32; 3], radius: i32) {
    let mut cells = vec![];
    for dx in -radius..=radius {
        for dy in -radius..=radius {
            for dz in -radius..=radius {
                let c = [centre[0] + dx, centre[1] + dy, centre[2] + dz];
                let b = world.get(c[0], c[1], c[2]);
                if b != Block::Air && b != Block::Bedrock && world.set(c[0], c[1], c[2], Block::Air) {
                    cells.push(c);
                }
            }
        }
    }
    rebuild(world, renderer, &cells);
}


pub fn rgb(b: Block, face: usize) -> (u8, u8, u8) {
    use Block::*;
    match (b, face) {
        (Grass, 2) => (95, 170, 60),
        (Grass | Dirt, _) => (134, 96, 67),
        (Stone, _) => (128, 128, 132),
        (Wood, 2 | 3) => (168, 136, 84),
        (Wood, _) => (110, 84, 48),
        (Leaves, _) => (56, 120, 44),
        (Sand, _) => (218, 206, 150),
        (Cobble, _) => (98, 98, 102),
        (Planks, _) => (178, 142, 88),
        (Bricks, _) => (150, 82, 68),
        (Gravel, _) => (138, 132, 128),
        (Sandstone, _) => (200, 184, 128),
        (Snow, _) => (242, 246, 250),
        (CoalOre, _) => (58, 58, 62),
        (IronOre, _) => (166, 132, 108),
        (Gold, _) => (244, 202, 58),
        (Diamond, _) => (94, 216, 212),
        (Obsidian, _) => (26, 18, 44),
        (Bedrock, _) => (54, 54, 56),
        (Clay, _) => (158, 166, 184),
        (WhiteWool, _) => (232, 232, 232),
        (RedWool, _) => (176, 46, 38),
        (OrangeWool, _) => (216, 126, 44),
        (YellowWool, _) => (230, 200, 50),
        (LimeWool, _) => (126, 200, 24),
        (BlueWool, _) => (50, 62, 170),
        (PurpleWool, _) => (130, 50, 170),
        (PinkWool, _) => (240, 140, 170),
        (BlackWool, _) => (28, 28, 32),
        (CraftingTable, 2) => (160, 120, 72),
        (CraftingTable, _) => (150, 110, 64),
        (Furnace, 2 | 3) => (120, 120, 124),
        (Furnace, _) => (104, 104, 108),
        (Chest, _) => (164, 116, 56),
        (Glass, _) => (210, 236, 244),
        (GoldOre, _) => (238, 200, 64),
        (DiamondOre, _) => (110, 226, 222),
        (Farmland, 2) => (96, 64, 40),
        (Farmland, _) => (134, 96, 67),
        (Sapling, _) => (70, 140, 50),
        (WheatYoung, _) => (90, 170, 60),
        (WheatGrowing, _) => (150, 180, 60),
        (Wheat, _) => (214, 186, 80),
        (RedFlower, _) => (210, 40, 40),
        (YellowFlower, _) => (240, 214, 40),
        (Mushroom, _) => (150, 110, 80),
        (Air, _) => (0, 0, 0),
        _ if b.torch().is_some() => (250, 200, 90),
        _ if b.ladder().is_some() => (140, 102, 54),
        _ if b.door().is_some() => (160, 116, 62),
        _ if b.sign().is_some() => (190, 150, 92),
        _ => match b.liquid() {
            Some((crate::world::Liquid::Water, _)) => (44, 92, 220),
            _ => (240, 110, 20),
        },
    }
}
