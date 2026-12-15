//! Voxel world, terrain generation, player physics and block picking. No rendering here,
//! so it is testable.
//!
//! Blocks are stored in chunks of 16 x 16 columns, the full height of the world. Each chunk
//! sits behind an `Arc`, so mesh builders and the saver on other threads can hold chunks
//! while the game keeps editing: an edit then copies only the one chunk that is shared.

use crate::par;
use std::sync::Arc;

/// Height limit of every world.
pub const H: i32 = 128;
pub const CHUNK: i32 = 16;
pub const CHUNK_VOLUME: usize = (CHUNK * CHUNK * H) as usize;
/// Blocks of one chunk, each column bottom to top: index `(lz * 16 + lx) * H + y`.
pub type Chunk = [Block; CHUNK_VOLUME];
pub const HALF_WIDTH: f32 = 0.3;
pub const HEIGHT: f32 = 1.8;
pub const EYE: f32 = 1.62;

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Block {
    Air, Grass, Dirt, Stone, Wood, Leaves, Sand,
    Cobble, Planks, Bricks, Gravel, Sandstone, Snow, CoalOre, IronOre,
    Gold, Diamond, Obsidian, Bedrock, Clay,
    WhiteWool, RedWool, OrangeWool, YellowWool, LimeWool, BlueWool, PurpleWool, PinkWool, BlackWool,
    // Survival blocks, added after the original ones so old saves keep their ids.
    CraftingTable, Furnace, Chest, Glass, GoldOre, DiamondOre, Farmland,
    Sapling, WheatYoung, WheatGrowing, Wheat, RedFlower, YellowFlower, Mushroom,
    // Lighting, liquids and things fixed to other blocks. Variants that only differ in which
    // way they face (or how far a liquid has flowed) are blocks of their own, kept together
    // so their order can be computed. Sides are numbered -x, +x, -z, +z.
    Torch, TorchXn, TorchXp, TorchZn, TorchZp, Water, Water1, Water2, Water3, Water4, Water5, Water6, Water7, Lava, Lava1, Lava2, Lava3, Ladder, LadderXp, LadderZn, LadderZp, DoorB0, DoorB1, DoorB2, DoorB3, DoorB0O, DoorB1O, DoorB2O, DoorB3O, DoorT0, DoorT1, DoorT2, DoorT3, DoorT0O, DoorT1O, DoorT2O, DoorT3O, SignXn, SignXp, SignZn, SignZp, SignS0, SignS1, SignS2, SignS3,
}

/// Offsets to the four sides, numbered as in the block names: -x, +x, -z, +z.
pub const SIDES: [[i32; 3]; 4] = [[-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Liquid { Water, Lava }

impl Liquid {
    /// Weakest flowing level; flow stops after that.
    pub fn max_level(self) -> u8 {
        match self {
            Liquid::Water => 7,
            Liquid::Lava => 3,
        }
    }
    /// The block of this liquid at `level` (0 is a source).
    pub fn block(self, level: u8) -> Block {
        let base = match self {
            Liquid::Water => Block::Water,
            Liquid::Lava => Block::Lava,
        };
        Block::from_id(base.id() + level.min(self.max_level())).unwrap()
    }
}

/// Where the two halves of a door are, which side of the cell the closed panel is on and
/// whether it stands open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Door {
    pub top: bool,
    pub facing: usize,
    pub open: bool,
}

impl Door {
    pub fn block(self) -> Block {
        Block::from_id(Block::DoorB0.id() + self.facing as u8 + 4 * self.open as u8 + 8 * self.top as u8).unwrap()
    }
    /// The side of the cell the panel is on.
    pub fn side(self) -> usize {
        if self.open { [2, 3, 1, 0][self.facing] } else { self.facing }
    }
}

/// A sign on a wall (on side `s` of its cell) or on a post, facing side `s`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sign {
    Wall(usize),
    Post(usize),
}

impl Block {
    /// Number used in save files: 0 is air, the rest follow `ALL` (the declaration order).
    pub fn id(self) -> u8 {
        self as u8
    }

    pub fn from_id(id: u8) -> Option<Block> {
        if id == 0 { Some(Block::Air) } else { Block::ALL.get(id as usize - 1).copied() }
    }

    /// Every placeable block, in inventory order.
    pub const ALL: [Block; 87] = [
        Block::Grass, Block::Dirt, Block::Stone, Block::Wood, Block::Leaves, Block::Sand,
        Block::Cobble, Block::Planks, Block::Bricks, Block::Gravel, Block::Sandstone, Block::Snow,
        Block::CoalOre, Block::IronOre, Block::Gold, Block::Diamond, Block::Obsidian, Block::Bedrock,
        Block::Clay, Block::WhiteWool, Block::RedWool, Block::OrangeWool, Block::YellowWool,
        Block::LimeWool, Block::BlueWool, Block::PurpleWool, Block::PinkWool, Block::BlackWool,
        Block::CraftingTable, Block::Furnace, Block::Chest, Block::Glass, Block::GoldOre, Block::DiamondOre,
        Block::Farmland, Block::Sapling, Block::WheatYoung, Block::WheatGrowing, Block::Wheat,
        Block::RedFlower, Block::YellowFlower, Block::Mushroom,
        Block::Torch, Block::TorchXn, Block::TorchXp, Block::TorchZn, Block::TorchZp, Block::Water, Block::Water1, Block::Water2, Block::Water3, Block::Water4, Block::Water5, Block::Water6, Block::Water7, Block::Lava, Block::Lava1, Block::Lava2, Block::Lava3, Block::Ladder, Block::LadderXp, Block::LadderZn, Block::LadderZp, Block::DoorB0, Block::DoorB1, Block::DoorB2, Block::DoorB3, Block::DoorB0O, Block::DoorB1O, Block::DoorB2O, Block::DoorB3O, Block::DoorT0, Block::DoorT1, Block::DoorT2, Block::DoorT3, Block::DoorT0O, Block::DoorT1O, Block::DoorT2O, Block::DoorT3O, Block::SignXn, Block::SignXp, Block::SignZn, Block::SignZp, Block::SignS0, Block::SignS1, Block::SignS2, Block::SignS3,
    ];

    /// Small plants drawn as two crossed pictures. You walk through them, and they need
    /// soil under them.
    pub fn plant(self) -> bool {
        use Block::*;
        matches!(self, Sapling | WheatYoung | WheatGrowing | Wheat | RedFlower | YellowFlower | Mushroom)
    }

    /// Offset of this block from `first` within a run of variants, if it is in the run.
    fn variant(self, first: Block, count: u8) -> Option<u8> {
        let i = self.id().wrapping_sub(first.id());
        (i < count).then_some(i)
    }

    pub fn liquid(self) -> Option<(Liquid, u8)> {
        if let Some(l) = self.variant(Block::Water, 8) {
            return Some((Liquid::Water, l));
        }
        self.variant(Block::Lava, 4).map(|l| (Liquid::Lava, l))
    }

    /// A torch: `None` standing on the floor, or the side of the wall it hangs on.
    pub fn torch(self) -> Option<Option<usize>> {
        self.variant(Block::Torch, 5).map(|i| if i == 0 { None } else { Some(i as usize - 1) })
    }

    /// A ladder and the side of its cell the wall it hangs on is.
    pub fn ladder(self) -> Option<usize> {
        self.variant(Block::Ladder, 4).map(|i| i as usize)
    }

    pub fn door(self) -> Option<Door> {
        self.variant(Block::DoorB0, 16).map(|i| Door { facing: (i % 4) as usize, open: i % 8 >= 4, top: i >= 8 })
    }

    pub fn sign(self) -> Option<Sign> {
        self.variant(Block::SignXn, 8).map(|i| if i < 4 { Sign::Wall(i as usize) } else { Sign::Post(i as usize - 4) })
    }

    /// Block light it gives off, 0 to 15.
    pub fn emits(self) -> u8 {
        if self.torch().is_some() {
            14
        } else if matches!(self.liquid(), Some((Liquid::Lava, _))) {
            15
        } else {
            0
        }
    }

    /// How much light is lost passing through, on top of one level per block. 15 stops it.
    pub fn light_cost(self) -> u8 {
        match self {
            Block::Leaves => 1,
            _ if self.liquid().is_some() => 2,
            _ if self.opaque() => 15,
            _ => 0,
        }
    }

    /// What can be bumped into, as min x, y, z and max x, y, z inside the cell.
    pub fn collision_box(self) -> Option<[f32; 6]> {
        if let Some(d) = self.door() {
            let t = 3.0 / 16.0;
            return Some(match d.side() {
                0 => [0.0, 0.0, 0.0, t, 1.0, 1.0],
                1 => [1.0 - t, 0.0, 0.0, 1.0, 1.0, 1.0],
                2 => [0.0, 0.0, 0.0, 1.0, 1.0, t],
                _ => [0.0, 0.0, 1.0 - t, 1.0, 1.0, 1.0],
            });
        }
        let passable = self == Block::Air
            || self.plant()
            || self.liquid().is_some()
            || self.torch().is_some()
            || self.ladder().is_some()
            || self.sign().is_some();
        (!passable).then_some([0.0, 0.0, 0.0, 1.0, 1.0, 1.0])
    }

    /// Stops the player and mobs.
    pub fn collides(self) -> bool {
        self.collision_box().is_some()
    }

    /// A whole solid cube.
    pub fn full(self) -> bool {
        self.collides() && self.door().is_none()
    }

    /// Hides the faces of blocks behind it. Plants, glass, doors and liquids let you see through.
    pub fn opaque(self) -> bool {
        self.full() && self != Block::Glass
    }

    /// Hangs on, or stands on, another block and falls off without it.
    pub fn attached(self) -> bool {
        self.plant() || self.torch().is_some() || self.ladder().is_some() || self.door().is_some() || self.sign().is_some()
    }

    /// Flowing liquid washes it away, and a placed block may take its place.
    pub fn replaceable(self) -> bool {
        self == Block::Air || self.plant() || self.torch().is_some() || self.liquid().is_some()
    }

    /// Shown in the creative list: one of each kind, not every way it can face.
    pub fn in_creative(self) -> bool {
        let variant = matches!(self.torch(), Some(Some(_)))
            || matches!(self.liquid(), Some((_, l)) if l > 0)
            || matches!(self.ladder(), Some(s) if s > 0)
            || self.door().is_some()
            || self.sign().is_some();
        !variant
    }

    /// The block whose textures this one uses.
    pub fn look(self) -> Block {
        if self.torch().is_some() {
            Block::Torch
        } else if let Some((l, _)) = self.liquid() {
            l.block(0)
        } else if self.ladder().is_some() {
            Block::Ladder
        } else if let Some(d) = self.door() {
            if d.top { Block::DoorT0 } else { Block::DoorB0 }
        } else if self.sign().is_some() {
            Block::SignXn
        } else {
            self
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Block::Air => "Air",
            Block::Grass => "Grass",
            Block::Dirt => "Dirt",
            Block::Stone => "Stone",
            Block::Wood => "Wood",
            Block::Leaves => "Leaves",
            Block::Sand => "Sand",
            Block::Cobble => "Cobblestone",
            Block::Planks => "Planks",
            Block::Bricks => "Bricks",
            Block::Gravel => "Gravel",
            Block::Sandstone => "Sandstone",
            Block::Snow => "Snow",
            Block::CoalOre => "Coal Ore",
            Block::IronOre => "Iron Ore",
            Block::Gold => "Gold Block",
            Block::Diamond => "Diamond Block",
            Block::Obsidian => "Obsidian",
            Block::Bedrock => "Bedrock",
            Block::Clay => "Clay",
            Block::WhiteWool => "White Wool",
            Block::RedWool => "Red Wool",
            Block::OrangeWool => "Orange Wool",
            Block::YellowWool => "Yellow Wool",
            Block::LimeWool => "Lime Wool",
            Block::BlueWool => "Blue Wool",
            Block::PurpleWool => "Purple Wool",
            Block::PinkWool => "Pink Wool",
            Block::BlackWool => "Black Wool",
            Block::CraftingTable => "Crafting Table",
            Block::Furnace => "Furnace",
            Block::Chest => "Chest",
            Block::Glass => "Glass",
            Block::GoldOre => "Gold Ore",
            Block::DiamondOre => "Diamond Ore",
            Block::Farmland => "Farmland",
            Block::Sapling => "Sapling",
            Block::WheatYoung => "Young Wheat",
            Block::WheatGrowing => "Growing Wheat",
            Block::Wheat => "Ripe Wheat",
            Block::RedFlower => "Red Flower",
            Block::YellowFlower => "Yellow Flower",
            Block::Mushroom => "Mushroom",
            _ if self.torch().is_some() => "Torch",
            _ if self.ladder().is_some() => "Ladder",
            _ if self.door().is_some() => "Door",
            _ if self.sign().is_some() => "Sign",
            _ => match self.liquid() {
                Some((Liquid::Water, _)) => "Water",
                _ => "Lava",
            },
        }
    }
}

/// Width and depth of a new world. Every world is `H` blocks tall.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WorldSize { Small, Medium, Large }

impl WorldSize {
    pub const ALL: [WorldSize; 3] = [WorldSize::Small, WorldSize::Medium, WorldSize::Large];

    pub fn side(self) -> i32 {
        match self {
            WorldSize::Small => 256,
            WorldSize::Medium => 512,
            WorldSize::Large => 1024,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            WorldSize::Small => "SMALL",
            WorldSize::Medium => "MEDIUM",
            WorldSize::Large => "LARGE",
        }
    }
}

/// What the terrain generator builds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WorldType {
    /// Rolling hills and mountains from edge to edge.
    Inland,
    /// One big island in the middle, the land sloping down to a sandy sea floor at the edges.
    Island,
    /// Layers of islands floating over the void.
    Floating,
    /// Flat grass everywhere.
    Flat,
}

impl WorldType {
    pub const ALL: [WorldType; 4] = [WorldType::Inland, WorldType::Island, WorldType::Floating, WorldType::Flat];

    pub fn name(self) -> &'static str {
        match self {
            WorldType::Inland => "INLAND",
            WorldType::Island => "ISLAND",
            WorldType::Floating => "FLOATING",
            WorldType::Flat => "FLAT",
        }
    }

    pub fn id(self) -> u8 {
        WorldType::ALL.iter().position(|t| *t == self).unwrap() as u8
    }

    pub fn from_id(id: u8) -> Option<WorldType> {
        WorldType::ALL.get(id as usize).copied()
    }
}

/// Ground level of flat worlds.
const FLAT_TOP: i32 = 40;
/// Caves at or below this height are flooded with lava.
const LAVA_LEVEL: i32 = 10;
/// Snow covers ground this high or higher.
const SNOW_LINE: i32 = 78;
/// Highest ground; trees on top still fit under the height limit.
const MAX_GROUND: i32 = 100;
/// Middle heights of the floating island layers.
const SKY_LAYERS: [i32; 3] = [40, 68, 96];

/// Terrain character picked from the seed, so every world looks different.
#[derive(Clone, Copy, Debug)]
pub struct Gen {
    pub seed: u32,
    pub kind: WorldType,
    w: i32,
    d: i32,
    base: f32,
    hills: f32,
    scale: f32,
    detail: f32,
    mountains: f32,
    mountain_scale: f32,
    /// Chance threshold for a tree: higher means fewer trees.
    trees: f32,
    offset: [f32; 2],
}

impl Gen {
    pub fn new(seed: u32, kind: WorldType, w: i32, d: i32) -> Self {
        let r = |k: i32| hash(seed, k, 7919);
        Gen {
            seed,
            kind,
            w,
            d,
            base: 34.0 + r(0) * 8.0,
            hills: 10.0 + r(1) * 14.0,
            scale: 20.0 + r(2) * 20.0,
            detail: 2.0 + r(3) * 3.0,
            mountains: 20.0 + r(7) * 30.0,
            mountain_scale: 90.0 + r(8) * 60.0,
            trees: if kind == WorldType::Flat { 0.99 } else { 0.972 + r(4) * 0.02 },
            offset: [r(5) * 1000.0, r(6) * 1000.0],
        }
    }

    /// Ground below this is sand: beaches, dry lowlands and the island sea floor.
    fn shore(&self) -> i32 {
        self.base as i32 + 3
    }

    /// Water fills everything lower than this.
    pub fn sea(&self) -> i32 {
        self.shore() - 1
    }

    /// Hills with the odd mountain range.
    fn inland(&self, x: i32, z: i32) -> f32 {
        let (fx, fz) = (x as f32 + self.offset[0], z as f32 + self.offset[1]);
        let m = noise(self.seed ^ 0x9e37, fx / self.mountain_scale, fz / self.mountain_scale);
        let m = ((m - 0.5) * 2.0).max(0.0);
        self.base
            + noise(self.seed, fx / self.scale, fz / self.scale) * self.hills
            + noise(self.seed ^ 0x5bd1, fx / 8.0, fz / 8.0) * self.detail
            + m * m * self.mountains
    }

    /// Ground height of the column, for every type but floating.
    fn ground(&self, x: i32, z: i32) -> i32 {
        let h = match self.kind {
            WorldType::Flat => return FLAT_TOP,
            WorldType::Island => {
                let (fx, fz) = (x as f32 + self.offset[0], z as f32 + self.offset[1]);
                let dx = (x as f32 - self.w as f32 / 2.0) / (self.w as f32 / 2.0);
                let dz = (z as f32 - self.d as f32 / 2.0) / (self.d as f32 / 2.0);
                // A wobbly coastline instead of a perfect circle.
                let r = (dx * dx + dz * dz).sqrt() + (noise(self.seed ^ 0x1234, fx / 48.0, fz / 48.0) - 0.5) * 0.3;
                let land = 1.0 - smoothstep(0.45, 0.85, r);
                let sea_floor = self.base - 10.0;
                sea_floor + (self.inland(x, z) - sea_floor) * land
            }
            _ => self.inland(x, z),
        };
        (h as i32).clamp(3, MAX_GROUND)
    }

    /// Floating islands over this column: (bottom, top) of up to one island per layer.
    fn islands(&self, x: i32, z: i32) -> [Option<(i32, i32)>; 3] {
        let (fx, fz) = (x as f32 + self.offset[0], z as f32 + self.offset[1]);
        std::array::from_fn(|k| {
            let s = self.seed ^ (k as u32 + 1).wrapping_mul(0x51ed_27);
            let n = noise(s, fx / 28.0, fz / 28.0) * 0.75 + noise(s ^ 0xabc, fx / 9.0, fz / 9.0) * 0.25;
            let v = (n - 0.56) / 0.44;
            (v > 0.0).then(|| {
                let c = SKY_LAYERS[k];
                ((c - (v * 26.0) as i32).max(1), c + (v * 5.0) as i32)
            })
        })
    }

    /// Fills one column of `H` blocks, bottom to top. `col` starts as air.
    fn column(&self, x: i32, z: i32, col: &mut [Block]) {
        if self.kind == WorldType::Floating {
            for (bottom, top) in self.islands(x, z).into_iter().flatten() {
                for y in bottom..=top {
                    col[y as usize] = if y == top { Block::Grass }
                        else if y >= top - 3 { Block::Dirt }
                        else { underground(self.seed, x, y, z) };
                }
            }
            return;
        }
        let top = self.ground(x, z);
        let sandy = self.kind != WorldType::Flat && top <= self.shore();
        for y in 0..=top {
            col[y as usize] = if y == 0 { Block::Bedrock }
                else if y < top - 3 { underground(self.seed, x, y, z) }
                else if sandy { Block::Sand }
                else if y < top { Block::Dirt }
                else if top >= SNOW_LINE { Block::Snow }
                else { Block::Grass };
        }
        if self.kind != WorldType::Flat {
            // Winding caves where two noise fields are both near their middle value.
            // Deep down, caves run into pools of lava.
            for y in 3..(top - 4).max(3) {
                if cave(self.seed, x, y, z) {
                    col[y as usize] = if y <= LAVA_LEVEL { Block::Lava } else { Block::Air };
                }
            }
            // Seas and lakes fill the low ground.
            if self.kind != WorldType::Flat {
                for y in top + 1..=self.sea() {
                    col[y as usize] = Block::Water;
                }
            }
        }
        // Flowers and mushrooms here and there on grass, away from trees.
        if col[top as usize] == Block::Grass && top + 1 < H && self.tree_at(x, z).is_none() {
            let h = hash(self.seed ^ 0x5eed, x, z);
            let plant = if h > 0.985 { Block::RedFlower } else if h > 0.97 { Block::YellowFlower } else if h < 0.004 { Block::Mushroom } else { Block::Air };
            col[(top + 1) as usize] = plant;
        }
    }

    /// The highest solid block of a freshly generated column and what it is.
    fn surface(&self, x: i32, z: i32) -> Option<(i32, Block)> {
        if self.kind == WorldType::Floating {
            return self.islands(x, z).into_iter().flatten().last().map(|(_, top)| (top, Block::Grass));
        }
        let top = self.ground(x, z);
        let block = if self.kind != WorldType::Flat && top <= self.shore() { Block::Sand }
            else if top >= SNOW_LINE { Block::Snow }
            else { Block::Grass };
        Some((top, block))
    }

    /// Lowest trunk block of the tree growing at this column, if one does.
    fn tree_at(&self, x: i32, z: i32) -> Option<i32> {
        if x < 2 || z < 2 || x >= self.w - 2 || z >= self.d - 2 {
            return None;
        }
        let (top, block) = self.surface(x, z)?;
        (block == Block::Grass && hash(self.seed, x + 1000, z - 1000) > self.trees).then_some(top + 1)
    }

    /// Builds one chunk. Chunks do not depend on each other, so they are built in parallel.
    fn chunk(&self, cx: i32, cz: i32) -> Chunk {
        let mut c = [Block::Air; CHUNK_VOLUME];
        for lz in 0..CHUNK {
            for lx in 0..CHUNK {
                let at = column_index(lx, lz);
                self.column(cx * CHUNK + lx, cz * CHUNK + lz, &mut c[at..at + H as usize]);
            }
        }
        // Trees reaching into this chunk, visited in the same global order from every chunk,
        // so where two trees overlap each chunk agrees on which one wins.
        for x in cx * CHUNK - 2..(cx + 1) * CHUNK + 2 {
            for z in cz * CHUNK - 2..(cz + 1) * CHUNK + 2 {
                if let Some(y) = self.tree_at(x, z) {
                    tree(&mut c, x - cx * CHUNK, y, z - cz * CHUNK);
                }
            }
        }
        c
    }
}

/// Stamps a tree into a chunk, at chunk-local coordinates; parts outside are skipped.
fn tree(c: &mut Chunk, x: i32, y: i32, z: i32) {
    let mut set = |x: i32, y: i32, z: i32, b: Block| {
        if (0..CHUNK).contains(&x) && (0..CHUNK).contains(&z) && (0..H).contains(&y) {
            c[column_index(x, z) + y as usize] = b;
        }
    };
    for dx in -2i32..=2 {
        for dz in -2i32..=2 {
            for dy in 3..=5 {
                let r: i32 = if dy == 5 { 1 } else { 2 };
                if dx.abs() <= r && dz.abs() <= r {
                    set(x + dx, y + dy, z + dz, Block::Leaves);
                }
            }
        }
    }
    for dy in 0..5 {
        set(x, y + dy, z, Block::Wood);
    }
}

pub fn column_index(lx: i32, lz: i32) -> usize {
    ((lz * CHUNK + lx) * H) as usize
}

#[derive(Clone)]
pub struct World {
    w: i32,
    d: i32,
    chunks: Vec<Arc<Chunk>>,
    pub gen: Gen,
    /// Cells changed since this was last emptied, so flowing liquids can react.
    pub changes: Vec<[i32; 3]>,
    /// Which world this is (copies share it), and how often each chunk was edited, so a
    /// save can reuse the compressed chunks that did not change.
    id: u64,
    edits: Vec<u32>,
}

/// A new number for every world made or loaded.
fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

pub struct Hit {
    pub block: [i32; 3],
    /// The empty cell in front of the face that was hit.
    pub before: [i32; 3],
}

/// One chunk and the four it touches, for building its mesh on another thread.
pub struct Hood {
    pub cx: i32,
    pub cz: i32,
    centre: Arc<Chunk>,
    /// -x, +x, -z, +z; `None` past the world edge.
    sides: [Option<Arc<Chunk>>; 4],
    /// Diagonal neighbours -x-z, +x-z, -x+z, +x+z, for smooth lighting at chunk corners.
    corners: [Option<Arc<Chunk>>; 4],
}

impl Hood {
    /// Block at chunk-local coordinates anywhere in the 3 x 3 chunks around the middle one.
    pub fn get_far(&self, lx: i32, y: i32, lz: i32) -> Block {
        if !(0..H).contains(&y) {
            return Block::Air;
        }
        let (sx, sz) = (lx.div_euclid(CHUNK), lz.div_euclid(CHUNK));
        let chunk = match (sx, sz) {
            (0, 0) => Some(&self.centre),
            (-1, 0) => self.sides[0].as_ref(),
            (1, 0) => self.sides[1].as_ref(),
            (0, -1) => self.sides[2].as_ref(),
            (0, 1) => self.sides[3].as_ref(),
            (-1, -1) => self.corners[0].as_ref(),
            (1, -1) => self.corners[1].as_ref(),
            (-1, 1) => self.corners[2].as_ref(),
            (1, 1) => self.corners[3].as_ref(),
            _ => None,
        };
        chunk.map_or(Block::Air, |c| c[column_index(lx.rem_euclid(CHUNK), lz.rem_euclid(CHUNK)) + y as usize])
    }

    /// Block at chunk-local coordinates; one step past the chunk on any side is allowed.
    pub fn get(&self, lx: i32, y: i32, lz: i32) -> Block {
        if !(0..H).contains(&y) {
            return Block::Air;
        }
        let wrap = |v: i32| v.rem_euclid(CHUNK);
        let (chunk, lx, lz) = match (lx, lz) {
            (-1 | CHUNK, -1 | CHUNK) => {
                let i = (lx == CHUNK) as usize + 2 * (lz == CHUNK) as usize;
                (&self.corners[i], wrap(lx), wrap(lz))
            }
            (-1, _) => (&self.sides[0], CHUNK - 1, lz),
            (CHUNK, _) => (&self.sides[1], 0, lz),
            (_, -1) => (&self.sides[2], lx, CHUNK - 1),
            (_, CHUNK) => (&self.sides[3], lx, 0),
            _ => return self.centre[column_index(lx, lz) + y as usize],
        };
        chunk.as_ref().map_or(Block::Air, |c| c[column_index(lx, lz) + y as usize])
    }
}

fn hash(seed: u32, x: i32, z: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393)
        ^ (z as u32).wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(2_654_435_761);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}

fn hash3(seed: u32, x: i32, y: i32, z: i32) -> f32 {
    let mut n = seed.wrapping_mul(2_654_435_761)
        ^ (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(2_246_822_519)
        ^ (z as u32).wrapping_mul(668_265_263);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}

/// Smooth 3D value noise in 0..=1.
fn noise3(seed: u32, x: f32, y: f32, z: f32) -> f32 {
    let (xi, yi, zi) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty, tz) = (s(x - xi as f32), s(y - yi as f32), s(z - zi as f32));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let at = |dx, dy, dz| hash3(seed, xi + dx, yi + dy, zi + dz);
    let plane = |dy| lerp(lerp(at(0, dy, 0), at(1, dy, 0), tx), lerp(at(0, dy, 1), at(1, dy, 1), tx), tz);
    lerp(plane(0), plane(1), ty)
}

/// Whether this underground cell is part of a cave tunnel.
fn cave(seed: u32, x: i32, y: i32, z: i32) -> bool {
    let p = (x as f32 / 18.0, y as f32 / 11.0, z as f32 / 18.0);
    let a = noise3(seed ^ 0xca1e, p.0, p.1, p.2);
    if (a - 0.5).abs() > 0.045 {
        return false;
    }
    let b = noise3(seed ^ 0xbeef, p.0, p.1, p.2);
    (b - 0.5).abs() < 0.045
}

/// What fills the deep underground at this spot: mostly stone with ore and gravel pockets.
fn underground(seed: u32, x: i32, y: i32, z: i32) -> Block {
    let h = hash3(seed, x, y, z);
    if h < 0.0012 && y < 16 {
        Block::DiamondOre
    } else if h < 0.0035 && y < 32 {
        Block::GoldOre
    } else if h > 0.978 {
        Block::CoalOre
    } else if h < 0.012 && y < 40 {
        Block::IronOre
    } else if h < 0.03 {
        Block::Gravel
    } else {
        Block::Stone
    }
}

fn smoothstep(lo: f32, hi: f32, v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Smoothed value noise in 0..=1.
fn noise(seed: u32, x: f32, z: f32) -> f32 {
    let (xi, zi) = (x.floor() as i32, z.floor() as i32);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, tz) = (smooth(x - xi as f32), smooth(z - zi as f32));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    lerp(
        lerp(hash(seed, xi, zi), hash(seed, xi + 1, zi), tx),
        lerp(hash(seed, xi, zi + 1), hash(seed, xi + 1, zi + 1), tx),
        tz,
    )
}

impl World {
    /// An all-air world. Width and depth are rounded up to whole chunks.
    pub fn empty(w: i32, d: i32) -> Self {
        let (w, d) = (round_up(w), round_up(d));
        let air = Arc::new([Block::Air; CHUNK_VOLUME]);
        let n = ((w / CHUNK) * (d / CHUNK)) as usize;
        World { w, d, chunks: vec![air; n], gen: Gen::new(0, WorldType::Flat, w, d), changes: vec![], id: next_id(), edits: vec![0; n] }
    }

    /// Builds a new world, every chunk on its own thread.
    pub fn generate(seed: u32, kind: WorldType, w: i32, d: i32) -> Self {
        let (w, d) = (round_up(w), round_up(d));
        let gen = Gen::new(seed, kind, w, d);
        let cw = w / CHUNK;
        let chunks = par::map(((w / CHUNK) * (d / CHUNK)) as usize, |i| Arc::new(gen.chunk(i as i32 % cw, i as i32 / cw)));
        let edits = vec![0; chunks.len()];
        World { w, d, chunks, gen, changes: vec![], id: next_id(), edits }
    }

    /// A world from saved chunks, in `chunk_index` order.
    pub fn from_chunks(gen: Gen, w: i32, d: i32, chunks: Vec<Arc<Chunk>>) -> Self {
        assert_eq!(chunks.len(), ((w / CHUNK) * (d / CHUNK)) as usize);
        let edits = vec![0; chunks.len()];
        World { w, d, chunks, gen, changes: vec![], id: next_id(), edits }
    }

    /// Which world this is; copies of a world share it.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// How many times each chunk was edited since the world was made or loaded.
    pub fn edits(&self) -> &[u32] {
        &self.edits
    }

    pub fn width(&self) -> i32 {
        self.w
    }

    pub fn depth(&self) -> i32 {
        self.d
    }

    /// Chunks along x and along z.
    pub fn chunks_wide(&self) -> (i32, i32) {
        (self.w / CHUNK, self.d / CHUNK)
    }

    pub fn chunks(&self) -> &[Arc<Chunk>] {
        &self.chunks
    }

    pub fn chunk_index(&self, cx: i32, cz: i32) -> Option<usize> {
        let (cw, cd) = self.chunks_wide();
        ((0..cw).contains(&cx) && (0..cd).contains(&cz)).then(|| (cz * cw + cx) as usize)
    }

    /// The chunk at `cx, cz` and its four neighbours, cheap to send to another thread.
    pub fn hood(&self, cx: i32, cz: i32) -> Hood {
        let at = |x, z| self.chunk_index(x, z).map(|i| self.chunks[i].clone());
        Hood {
            cx,
            cz,
            centre: at(cx, cz).expect("chunk inside the world"),
            sides: [at(cx - 1, cz), at(cx + 1, cz), at(cx, cz - 1), at(cx, cz + 1)],
            corners: [at(cx - 1, cz - 1), at(cx + 1, cz - 1), at(cx - 1, cz + 1), at(cx + 1, cz + 1)],
        }
    }

    /// Highest solid block in the column, or -1 for an empty column.
    pub fn height(&self, x: i32, z: i32) -> i32 {
        (0..H).rev().find(|&y| self.get(x, y, z) != Block::Air).unwrap_or(-1)
    }

    /// Blocks that are not air, for the debug overlay. Counted on all cores.
    pub fn solid_count(&self) -> usize {
        par::map(self.chunks.len(), |i| self.chunks[i].iter().filter(|b| **b != Block::Air).count()).into_iter().sum()
    }

    fn inside(&self, x: i32, y: i32, z: i32) -> bool {
        (0..self.w).contains(&x) && (0..H).contains(&y) && (0..self.d).contains(&z)
    }

    /// Chunk number and position inside it of a cell known to be inside the world.
    fn locate(&self, x: i32, y: i32, z: i32) -> (usize, usize) {
        let chunk = ((z / CHUNK) * (self.w / CHUNK) + x / CHUNK) as usize;
        (chunk, column_index(x % CHUNK, z % CHUNK) + y as usize)
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> Block {
        if !self.inside(x, y, z) {
            return Block::Air;
        }
        let (c, i) = self.locate(x, y, z);
        self.chunks[c][i]
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, b: Block) -> bool {
        if !self.inside(x, y, z) {
            return false;
        }
        let (c, i) = self.locate(x, y, z);
        if self.chunks[c][i] != b {
            Arc::make_mut(&mut self.chunks[c])[i] = b;
            self.edits[c] = self.edits[c].wrapping_add(1);
            self.changes.push([x, y, z]);
        }
        true
    }

    /// Solid for collision. The world edges and floor act as walls.
    pub fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        if x < 0 || x >= self.w || z < 0 || z >= self.d || y < 0 {
            return true;
        }
        self.get(x, y, z).collides()
    }

    /// Does a player standing at `p` (feet centre) overlap a solid block?
    pub fn collides(&self, p: [f32; 3]) -> bool {
        self.box_blocked([p[0] - HALF_WIDTH, p[1], p[2] - HALF_WIDTH], [p[0] + HALF_WIDTH, p[1] + HEIGHT, p[2] + HALF_WIDTH])
    }

    /// Does the box from `lo` to `hi` overlap anything solid? Doors count only as far as
    /// their panel reaches; the world edges and floor are walls.
    pub fn box_blocked(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        let first = |v: f32| v.floor() as i32;
        let last = |v: f32| (v - 1e-4).floor() as i32;
        for x in first(lo[0])..=last(hi[0]) {
            for y in first(lo[1])..=last(hi[1]) {
                for z in first(lo[2])..=last(hi[2]) {
                    let b = if x < 0 || x >= self.w || z < 0 || z >= self.d || y < 0 {
                        Some([0.0, 0.0, 0.0, 1.0, 1.0, 1.0])
                    } else {
                        self.get(x, y, z).collision_box()
                    };
                    let Some(b) = b else { continue };
                    let c = [x as f32, y as f32, z as f32];
                    if (0..3).all(|i| lo[i] < c[i] + b[i + 3] && hi[i] > c[i] + b[i] + 1e-4) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Moves one axis at a time in small steps. Returns true if something blocked it.
    pub fn slide(&self, p: &mut [f32; 3], axis: usize, delta: f32) -> bool {
        let steps = (delta.abs() / 0.05).ceil() as i32;
        for _ in 0..steps {
            let mut next = *p;
            next[axis] += delta / steps as f32;
            if self.collides(next) {
                return true;
            }
            *p = next;
        }
        false
    }

    fn has_support(&self, c: [i32; 3]) -> bool {
        const N: [[i32; 3]; 6] = [[-1, 0, 0], [1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, -1], [0, 0, 1]];
        N.iter().any(|n| self.get(c[0] + n[0], c[1] + n[1], c[2] + n[2]).collides())
    }

    /// An empty cell the player is not standing in.
    fn placeable(&self, c: [i32; 3], feet: [f32; 3]) -> bool {
        if !self.inside(c[0], c[1], c[2]) || !self.get(c[0], c[1], c[2]).replaceable() {
            return false;
        }
        let overlaps = |i: usize, half: f32, len: f32| {
            let lo = if i == 1 { feet[1] } else { feet[i] - half };
            let hi = if i == 1 { feet[1] + len } else { feet[i] + half };
            lo < (c[i] + 1) as f32 - 1e-4 && hi > c[i] as f32 + 1e-4
        };
        !(overlaps(0, HALF_WIDTH, 0.0) && overlaps(1, 0.0, HEIGHT) && overlaps(2, HALF_WIDTH, 0.0))
    }

    /// Where a block goes when the ray hits nothing ("bridging").
    ///
    /// 1. The first empty cell along the ray that touches a solid block.
    /// 2. Otherwise the cell one step ahead of the feet, one level down, so walking along an
    ///    edge and tapping place extends a bridge.
    /// 3. With `free` set, a cell floating three blocks ahead, supported or not.
    pub fn bridge_cell(
        &self,
        origin: [f32; 3],
        dir: [f32; 3],
        feet: [f32; 3],
        facing: [f32; 2],
        free: bool,
    ) -> Option<[i32; 3]> {
        let along = |t: f32| [0usize, 1, 2].map(|i| (origin[i] + dir[i] * t).floor() as i32);
        let mut t = 0.4;
        while t <= 4.5 {
            let c = along(t);
            if self.placeable(c, feet) && self.has_support(c) {
                return Some(c);
            }
            t += 0.05;
        }
        let (sx, sz) = if facing[0].abs() >= facing[1].abs() {
            (if facing[0] >= 0.0 { 1 } else { -1 }, 0)
        } else {
            (0, if facing[1] >= 0.0 { 1 } else { -1 })
        };
        let c = [feet[0].floor() as i32 + sx, (feet[1] + 0.02).floor() as i32 - 1, feet[2].floor() as i32 + sz];
        if self.placeable(c, feet) && self.has_support(c) {
            return Some(c);
        }
        if free {
            let c = along(3.0);
            if self.placeable(c, feet) {
                return Some(c);
            }
        }
        None
    }

    /// The first block along a ray, looking through liquids (Amanatides & Woo).
    pub fn raycast(&self, origin: [f32; 3], dir: [f32; 3], reach: f32) -> Option<Hit> {
        self.ray(origin, dir, reach, false)
    }

    /// Like `raycast`, but liquids stop it too (for buckets and boats).
    pub fn raycast_liquids(&self, origin: [f32; 3], dir: [f32; 3], reach: f32) -> Option<Hit> {
        self.ray(origin, dir, reach, true)
    }

    fn ray(&self, origin: [f32; 3], dir: [f32; 3], reach: f32, liquids: bool) -> Option<Hit> {
        let mut cell = origin.map(|v| v.floor() as i32);
        let mut step = [0; 3];
        let mut t_max = [f32::INFINITY; 3];
        let mut t_delta = [f32::INFINITY; 3];
        for i in 0..3 {
            if dir[i] != 0.0 {
                step[i] = if dir[i] > 0.0 { 1 } else { -1 };
                let edge = cell[i] as f32 + if dir[i] > 0.0 { 1.0 } else { 0.0 };
                t_max[i] = (edge - origin[i]) / dir[i];
                t_delta[i] = (1.0 / dir[i]).abs();
            }
        }
        loop {
            let i = (0..3).min_by(|&a, &b| t_max[a].total_cmp(&t_max[b]))?;
            if t_max[i] > reach {
                return None;
            }
            let before = cell;
            cell[i] += step[i];
            t_max[i] += t_delta[i];
            let b = self.get(cell[0], cell[1], cell[2]);
            if b != Block::Air && (liquids || b.liquid().is_none()) {
                return Some(Hit { block: cell, before });
            }
        }
    }
}


/// Sizes are whole chunks.
fn round_up(v: i32) -> i32 {
    (v.max(CHUNK) + CHUNK - 1) / CHUNK * CHUNK
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: i32 = 64;
    const D: i32 = 64;

    fn floor() -> World {
        let mut w = World::empty(W, D);
        for x in 0..W {
            for z in 0..D {
                w.set(x, 0, z, Block::Stone);
            }
        }
        w
    }

    #[test]
    fn falling_stops_on_the_floor() {
        let w = floor();
        let mut p = [5.5, 8.0, 5.5];
        assert!(w.slide(&mut p, 1, -20.0));
        assert!(p[1] >= 1.0 && p[1] < 1.06);
    }

    #[test]
    fn walls_block_movement() {
        let mut w = floor();
        w.set(7, 1, 5, Block::Stone);
        let mut p = [5.5, 1.0, 5.5];
        assert!(w.slide(&mut p, 0, 5.0));
        assert!(p[0] + HALF_WIDTH <= 7.001);
    }

    #[test]
    fn ray_hits_the_top_face() {
        let w = floor();
        let h = w.raycast([5.5, 3.0, 5.5], [0.0, -1.0, 0.0], 5.0).unwrap();
        assert_eq!(h.block, [5, 0, 5]);
        assert_eq!(h.before, [5, 1, 5]);
        assert!(w.raycast([5.5, 3.0, 5.5], [0.0, 1.0, 0.0], 5.0).is_none());
    }

    #[test]
    fn bridging_extends_an_edge() {
        let mut w = World::empty(W, D);
        w.set(10, 0, 10, Block::Stone);
        let feet = [10.5, 1.0, 10.5];
        let eye = [10.5, 1.0 + EYE, 10.5];
        // Looking straight ahead over the void: step in front of the feet, one level down.
        let c = w.bridge_cell(eye, [1.0, 0.0, 0.0], feet, [1.0, 0.0], false);
        assert_eq!(c, Some([11, 0, 10]));
        // Looking forward and down at the edge gives the same cell.
        let c = w.bridge_cell(eye, [0.6, -0.8, 0.0], feet, [1.0, 0.0], false);
        assert_eq!(c, Some([11, 0, 10]));
    }

    #[test]
    fn bridging_does_not_fill_open_ground() {
        let w = floor();
        let feet = [5.5, 1.0, 5.5];
        let eye = [5.5, 1.0 + EYE, 5.5];
        assert_eq!(w.bridge_cell(eye, [1.0, 0.0, 0.0], feet, [1.0, 0.0], false), None);
        // Free mode places in mid air instead.
        let c = w.bridge_cell(eye, [1.0, 0.0, 0.0], feet, [1.0, 0.0], true).unwrap();
        assert_eq!(c, [8, 2, 5]);
    }

    #[test]
    fn bridging_never_traps_the_player() {
        let mut w = World::empty(W, D);
        w.set(10, 0, 10, Block::Stone);
        let feet = [10.5, 1.0, 10.5];
        // Straight down at your own feet: the only candidates overlap the player or are solid.
        let c = w.bridge_cell([10.5, 2.62, 10.5], [0.0, -1.0, 0.0], feet, [1.0, 0.0], false);
        assert_ne!(c, Some([10, 1, 10]));
    }

    #[test]
    fn block_ids_round_trip() {
        assert_eq!(Block::from_id(Block::Air.id()), Some(Block::Air));
        for b in Block::ALL {
            assert_eq!(Block::from_id(b.id()), Some(b));
        }
        assert_eq!(Block::from_id(Block::ALL.len() as u8 + 1), None);
        assert_eq!(Block::from_id(255), None);
        for t in WorldType::ALL {
            assert_eq!(WorldType::from_id(t.id()), Some(t));
        }
    }

    #[test]
    fn seeds_make_different_but_repeatable_worlds() {
        let gen = |seed| World::generate(seed, WorldType::Inland, 128, 128);
        let (a, b, again) = (gen(1), gen(2), gen(1));
        let column = |w: &World| (0..128).step_by(5).map(|x| w.height(x, 40)).collect::<Vec<_>>();
        assert_eq!(column(&a), column(&again));
        assert_ne!(column(&a), column(&b));
    }

    #[test]
    fn every_type_stays_under_the_height_limit_and_has_somewhere_to_stand() {
        for kind in WorldType::ALL {
            for seed in [0, 1, 99, 4_000_000_000, 123_456_789] {
                let w = World::generate(seed, kind, 96, 96);
                let mut ground = 0;
                for x in (0..96).step_by(3) {
                    for z in (0..96).step_by(3) {
                        let h = w.height(x, z);
                        assert!(h < H - 1, "{kind:?} seed {seed} reaches the roof at {x},{z}");
                        ground += (h >= 0) as i32;
                    }
                }
                assert!(ground > 0, "{kind:?} seed {seed} is empty");
                if kind != WorldType::Floating {
                    assert!((0..96).all(|x| (0..96).all(|z| w.get(x, 0, z) == Block::Bedrock)));
                }
            }
        }
    }

    #[test]
    fn sizes_are_whole_chunks_and_islands_slope_to_the_edges() {
        for s in WorldSize::ALL {
            assert_eq!(s.side() % CHUNK, 0);
        }
        let w = World::generate(5, WorldType::Island, 256, 256);
        assert_eq!((w.width(), w.depth(), w.chunks_wide()), (256, 256, (16, 16)));
        let edge = (0..256).map(|i| w.height(i, 0)).max().unwrap();
        let middle = (100..156).map(|i| w.height(i, 128)).max().unwrap();
        assert!(middle > edge + 10, "island middle {middle} should rise above its edge {edge}");
        // The shore is sand, under the sea.
        let ground = (0..H).rev().find(|y| w.get(0, *y, 0) != Block::Air && w.get(0, *y, 0).liquid().is_none()).unwrap();
        assert_eq!(w.get(0, ground, 0), Block::Sand);
        assert_eq!(w.get(0, edge, 0), Block::Water);
    }

    #[test]
    fn trees_crossing_chunk_borders_match_on_both_sides() {
        // A world generated in parallel chunks equals one stamped tree by tree in one go.
        let w = World::generate(11, WorldType::Inland, 64, 64);
        let g = w.gen;
        let mut whole = World::empty(64, 64);
        for x in 0..64 {
            for z in 0..64 {
                let mut col = [Block::Air; H as usize];
                g.column(x, z, &mut col);
                for (y, b) in col.iter().enumerate() {
                    whole.set(x, y as i32, z, *b);
                }
            }
        }
        let mut trees = 0;
        for x in 0..64 {
            for z in 0..64 {
                if let Some(y) = g.tree_at(x, z) {
                    trees += 1;
                    for dx in -2i32..=2 {
                        for dz in -2i32..=2 {
                            for dy in 3..=5 {
                                let r: i32 = if dy == 5 { 1 } else { 2 };
                                if dx.abs() <= r && dz.abs() <= r {
                                    whole.set(x + dx, y + dy, z + dz, Block::Leaves);
                                }
                            }
                        }
                    }
                    for dy in 0..5 {
                        whole.set(x, y + dy, z, Block::Wood);
                    }
                }
            }
        }
        assert!(trees > 0);
        for x in 0..64 {
            for z in 0..64 {
                for y in 0..H {
                    assert_eq!(w.get(x, y, z), whole.get(x, y, z), "at {x},{y},{z}");
                }
            }
        }
    }

    #[test]
    fn edits_leave_shared_copies_alone() {
        let mut w = World::empty(32, 32);
        let copy = w.clone();
        assert!(w.set(20, 5, 3, Block::Stone));
        assert_eq!(w.get(20, 5, 3), Block::Stone);
        assert_eq!(copy.get(20, 5, 3), Block::Air);
        assert!(!w.set(32, 5, 3, Block::Stone) && !w.set(3, H, 3, Block::Stone));
        // The block just past chunk 0's +x edge is seen from chunk 0 and from its owner.
        w.set(CHUNK, 7, 3, Block::Dirt);
        assert_eq!(w.hood(0, 0).get(CHUNK, 7, 3), Block::Dirt);
        assert_eq!(w.hood(1, 0).get(0, 7, 3), Block::Dirt);
        assert_eq!(w.hood(1, 0).get(4, 5, 3), Block::Stone);
        assert_eq!(w.hood(0, 0).get(-1, 5, 3), Block::Air);
        // Diagonal neighbours, for smooth lighting at chunk corners.
        w.set(CHUNK, 9, CHUNK, Block::Sand);
        assert_eq!(w.hood(0, 0).get(CHUNK, 9, CHUNK), Block::Sand);
        assert_eq!(w.hood(1, 1).get(0, 9, 0), Block::Sand);
        w.set(CHUNK - 1, 9, CHUNK, Block::Gravel);
        assert_eq!(w.hood(1, 0).get(-1, 9, CHUNK), Block::Gravel);
    }

    #[test]
    fn terrain_has_bedrock_and_every_block_is_named() {
        assert_eq!(Block::ALL.len(), 87);
        assert!(!Block::ALL.contains(&Block::Air));
        let mut names: Vec<_> = Block::ALL.iter().map(|b| b.name()).collect();
        names.sort();
        names.dedup();
        // The variants of a torch, door, sign, ladder or liquid share one name.
        assert_eq!(names.len(), 48);
        // Ids follow the list, so saves stay readable.
        for (i, b) in Block::ALL.iter().enumerate() {
            assert_eq!(b.id() as usize, i + 1);
            assert_eq!(Block::from_id(b.id()), Some(*b));
        }
    }

    #[test]
    fn new_worlds_have_caves_ores_and_plants() {
        let w = World::generate(77, WorldType::Inland, 128, 128);
        let (mut air_below, mut gold, mut diamond, mut plants) = (0, 0, 0, 0);
        for x in 0..128 {
            for z in 0..128 {
                let top = w.height(x, z);
                for y in 1..top.max(1) {
                    match w.get(x, y, z) {
                        Block::Air => air_below += 1,
                        Block::GoldOre => gold += 1,
                        Block::DiamondOre => diamond += 1,
                        _ => {}
                    }
                }
                if w.get(x, top, z).plant() {
                    plants += 1;
                }
            }
        }
        assert!(air_below > 2000, "caves: {air_below}");
        assert!(gold > 5 && diamond > 0, "gold {gold} diamond {diamond}");
        assert!(plants > 50, "plants: {plants}");
    }

    #[test]
    fn plants_do_not_block_and_glass_is_see_through() {
        assert!(Block::Stone.collides() && Block::Stone.opaque());
        assert!(!Block::RedFlower.collides() && Block::RedFlower.plant());
        assert!(Block::Glass.collides() && !Block::Glass.opaque());
        let mut w = World::empty(32, 32);
        w.set(5, 0, 5, Block::Stone);
        w.set(5, 1, 5, Block::Wheat);
        assert!(!w.collides([5.5, 1.0, 5.5]));
    }
}
