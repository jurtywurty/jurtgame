//! What a hotbar slot can hold: a block to place, a creative tool that breaks blocks faster,
//! or (in survival) one of the `Thing`s: materials, food, tools, weapons and armour.

use crate::world::Block;
use std::sync::OnceLock;

/// What survival tools are made of, weakest to strongest (gold is fast but fragile).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Material { Wood, Stone, Iron, Gold, Diamond }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ToolKind { Pickaxe, Axe, Shovel, Sword, Hoe }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ArmorMaterial { Leather, Iron, Gold, Diamond }

/// Head, body, legs, feet: also the order of the armour slots.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ArmorPiece { Helmet, Chestplate, Leggings, Boots }

impl Material {
    pub const ALL: [Material; 5] = [Material::Wood, Material::Stone, Material::Iron, Material::Gold, Material::Diamond];
    pub fn name(self) -> &'static str {
        match self {
            Material::Wood => "Wooden",
            Material::Stone => "Stone",
            Material::Iron => "Iron",
            Material::Gold => "Golden",
            Material::Diamond => "Diamond",
        }
    }
}

impl ToolKind {
    pub const ALL: [ToolKind; 5] = [ToolKind::Pickaxe, ToolKind::Axe, ToolKind::Shovel, ToolKind::Sword, ToolKind::Hoe];
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::Pickaxe => "Pickaxe",
            ToolKind::Axe => "Axe",
            ToolKind::Shovel => "Shovel",
            ToolKind::Sword => "Sword",
            ToolKind::Hoe => "Hoe",
        }
    }
}

impl ArmorMaterial {
    pub const ALL: [ArmorMaterial; 4] = [ArmorMaterial::Leather, ArmorMaterial::Iron, ArmorMaterial::Gold, ArmorMaterial::Diamond];
    pub fn name(self) -> &'static str {
        match self {
            ArmorMaterial::Leather => "Leather",
            ArmorMaterial::Iron => "Iron",
            ArmorMaterial::Gold => "Golden",
            ArmorMaterial::Diamond => "Diamond",
        }
    }
}

impl ArmorPiece {
    pub const ALL: [ArmorPiece; 4] = [ArmorPiece::Helmet, ArmorPiece::Chestplate, ArmorPiece::Leggings, ArmorPiece::Boots];
    pub fn name(self) -> &'static str {
        match self {
            ArmorPiece::Helmet => "Helmet",
            ArmorPiece::Chestplate => "Chestplate",
            ArmorPiece::Leggings => "Leggings",
            ArmorPiece::Boots => "Boots",
        }
    }
}

/// Survival items that are not blocks.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Thing {
    Stick, Coal, IronIngot, GoldIngot, Diamond, Flint, Feather, String, Leather, Wheat, Seeds, Bowl,
    Bow, Arrow,
    Apple, Bread, RawPork, CookedPork, RawBeef, Steak, RawChicken, CookedChicken, MushroomStew,
    Tool(ToolKind, Material),
    Armor(ArmorPiece, ArmorMaterial),
    // Added later, so they come after the tools and armour in `all`.
    Bucket, WaterBucket, LavaBucket, Door, Sign, Boat,
}

/// Things added after tools and armour, listed after them to keep the older save ids.
const LATER: [Thing; 6] = [Thing::Bucket, Thing::WaterBucket, Thing::LavaBucket, Thing::Door, Thing::Sign, Thing::Boat];

const SIMPLE: [Thing; 23] = [
    Thing::Stick, Thing::Coal, Thing::IronIngot, Thing::GoldIngot, Thing::Diamond, Thing::Flint, Thing::Feather,
    Thing::String, Thing::Leather, Thing::Wheat, Thing::Seeds, Thing::Bowl, Thing::Bow, Thing::Arrow,
    Thing::Apple, Thing::Bread, Thing::RawPork, Thing::CookedPork, Thing::RawBeef, Thing::Steak,
    Thing::RawChicken, Thing::CookedChicken, Thing::MushroomStew,
];

impl Thing {
    /// Every thing in a fixed order: the save ids follow it, so only ever add to the end.
    pub fn all() -> &'static [Thing] {
        static ALL: OnceLock<Vec<Thing>> = OnceLock::new();
        ALL.get_or_init(|| {
            let mut v = SIMPLE.to_vec();
            for k in ToolKind::ALL {
                for m in Material::ALL {
                    v.push(Thing::Tool(k, m));
                }
            }
            for p in ArmorPiece::ALL {
                for m in ArmorMaterial::ALL {
                    v.push(Thing::Armor(p, m));
                }
            }
            v.extend(LATER);
            v
        })
    }

    pub fn index(self) -> usize {
        Thing::all().iter().position(|t| *t == self).expect("every thing is listed")
    }

    pub fn name(self) -> &'static str {
        static NAMES: OnceLock<Vec<String>> = OnceLock::new();
        let names = NAMES.get_or_init(|| {
            Thing::all()
                .iter()
                .map(|t| match t {
                    Thing::Tool(k, m) => format!("{} {}", m.name(), k.name()),
                    Thing::Armor(p, m) => format!("{} {}", m.name(), p.name()),
                    Thing::Stick => "Stick".into(),
                    Thing::Coal => "Coal".into(),
                    Thing::IronIngot => "Iron Ingot".into(),
                    Thing::GoldIngot => "Gold Ingot".into(),
                    Thing::Diamond => "Diamond".into(),
                    Thing::Flint => "Flint".into(),
                    Thing::Feather => "Feather".into(),
                    Thing::String => "String".into(),
                    Thing::Leather => "Leather".into(),
                    Thing::Wheat => "Wheat".into(),
                    Thing::Seeds => "Seeds".into(),
                    Thing::Bowl => "Bowl".into(),
                    Thing::Bow => "Bow".into(),
                    Thing::Arrow => "Arrow".into(),
                    Thing::Apple => "Apple".into(),
                    Thing::Bread => "Bread".into(),
                    Thing::RawPork => "Raw Pork".into(),
                    Thing::CookedPork => "Cooked Pork".into(),
                    Thing::RawBeef => "Raw Beef".into(),
                    Thing::Steak => "Steak".into(),
                    Thing::RawChicken => "Raw Chicken".into(),
                    Thing::CookedChicken => "Cooked Chicken".into(),
                    Thing::MushroomStew => "Mushroom Stew".into(),
                    Thing::Bucket => "Bucket".into(),
                    Thing::WaterBucket => "Water Bucket".into(),
                    Thing::LavaBucket => "Lava Bucket".into(),
                    Thing::Door => "Door".into(),
                    Thing::Sign => "Sign".into(),
                    Thing::Boat => "Boat".into(),
                })
                .collect()
        });
        &names[self.index()]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tool {
    Pickaxe,
    Axe,
    Shovel,
    Hammer,
    Drill,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::Pickaxe, Tool::Axe, Tool::Shovel, Tool::Hammer, Tool::Drill];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Pickaxe => "Pickaxe",
            Tool::Axe => "Axe",
            Tool::Shovel => "Shovel",
            Tool::Hammer => "Hammer",
            Tool::Drill => "Drill",
        }
    }

    /// Colour of the inventory and hotbar swatch.
    pub fn swatch(self) -> [f32; 3] {
        match self {
            Tool::Pickaxe => [0.55, 0.62, 0.7],
            Tool::Axe => [0.6, 0.4, 0.2],
            Tool::Shovel => [0.8, 0.7, 0.45],
            Tool::Hammer => [0.45, 0.45, 0.5],
            Tool::Drill => [0.95, 0.5, 0.1],
        }
    }

    /// True when this tool is the right one for the block.
    pub fn suits(self, block: Block) -> bool {
        use Block::*;
        match self {
            Tool::Pickaxe | Tool::Hammer => matches!(
                block,
                Stone | Cobble | Bricks | Sandstone | CoalOre | IronOre | Gold | Diamond | Obsidian | Furnace
                    | GoldOre | DiamondOre | Glass
            ),
            Tool::Axe => {
                block.attached()
                    || matches!(
                        block,
                        Wood | Planks | Leaves | WhiteWool | RedWool | OrangeWool | YellowWool | LimeWool | BlueWool
                            | PurpleWool | PinkWool | BlackWool | CraftingTable | Chest
                    )
            }
            Tool::Shovel => matches!(block, Dirt | Grass | Sand | Gravel | Snow | Clay | Farmland),
            Tool::Drill => true,
        }
    }

    /// Radius of the cube broken around the targeted block.
    pub fn radius(self) -> i32 {
        if self == Tool::Hammer { 1 } else { 0 }
    }
}

/// Seconds between blocks while the break button is held. Tapping always breaks at once.
pub fn break_interval(item: Item, block: Block) -> f32 {
    match item {
        Item::Block(_) => 0.35,
        Item::Tool(Tool::Drill) => 0.05,
        Item::Tool(Tool::Hammer) => 0.22,
        Item::Tool(t) => {
            if t.suits(block) { 0.12 } else { 0.28 }
        }
        Item::Thing(_) => 0.35,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Block(Block),
    Tool(Tool),
    Thing(Thing),
}

/// Held-item meshes: block ids first, then the creative tools, then the things.
pub const TOOL_MESH_BASE: usize = 100;
pub const THING_MESH_BASE: usize = 108;
const TOOL_SAVE_BASE: u8 = 100;
const THING_SAVE_BASE: u8 = 128;

impl Item {
    /// Number used in save files. Blocks keep their block id, so old saves still load.
    pub fn id(self) -> u8 {
        match self {
            Item::Block(b) => b.id(),
            Item::Tool(t) => TOOL_SAVE_BASE + Tool::ALL.iter().position(|x| *x == t).unwrap() as u8,
            Item::Thing(t) => THING_SAVE_BASE + t.index() as u8,
        }
    }

    pub fn from_id(id: u8) -> Option<Item> {
        if id >= THING_SAVE_BASE {
            Thing::all().get((id - THING_SAVE_BASE) as usize).map(|t| Item::Thing(*t))
        } else if id >= TOOL_SAVE_BASE {
            Tool::ALL.get((id - TOOL_SAVE_BASE) as usize).map(|t| Item::Tool(*t))
        } else {
            Block::from_id(id).map(Item::Block)
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Item::Block(b) => b.name(),
            Item::Tool(t) => t.name(),
            Item::Thing(t) => t.name(),
        }
    }

    /// Everything in the creative item list, in order: blocks, the creative tools, then
    /// things that place something.
    pub fn all() -> Vec<Item> {
        let things = [Thing::Door, Thing::Sign, Thing::Boat, Thing::Bucket, Thing::WaterBucket, Thing::LavaBucket];
        Block::ALL
            .iter()
            .filter(|b| b.in_creative())
            .map(|b| Item::Block(*b))
            .chain(Tool::ALL.iter().map(|t| Item::Tool(*t)))
            .chain(things.iter().map(|t| Item::Thing(*t)))
            .collect()
    }

    /// Index into the renderer's held-item meshes.
    pub fn mesh_index(self) -> usize {
        match self {
            Item::Block(b) => b.id() as usize,
            Item::Tool(t) => TOOL_MESH_BASE + Tool::ALL.iter().position(|x| *x == t).unwrap(),
            Item::Thing(t) => THING_MESH_BASE + t.index(),
        }
    }

    /// How many held meshes there are.
    pub fn mesh_count() -> usize {
        THING_MESH_BASE + Thing::all().len()
    }

    pub fn block(self) -> Option<Block> {
        match self {
            Item::Block(b) => Some(b),
            _ => None,
        }
    }

    pub fn tool(self) -> Option<Tool> {
        match self {
            Item::Tool(t) => Some(t),
            _ => None,
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_blocks_keep_their_old_ids() {
        for item in Item::all() {
            assert_eq!(Item::from_id(item.id()), Some(item));
        }
        assert_eq!(Item::Block(Block::Stone).id(), Block::Stone.id());
        assert_eq!(Item::from_id(99), None);
        assert_eq!(Item::from_id(105), None);
        for t in Thing::all() {
            assert_eq!(Item::from_id(Item::Thing(*t).id()), Some(Item::Thing(*t)));
        }
        assert!(THING_SAVE_BASE as usize + Thing::all().len() <= 255, "save ids must fit a byte, 0 stays free");
        assert_eq!(Item::Thing(Thing::Tool(ToolKind::Pickaxe, Material::Stone)).name(), "Stone Pickaxe");
        assert_eq!(Thing::Armor(ArmorPiece::Boots, ArmorMaterial::Leather).name(), "Leather Boots");
    }

    #[test]
    fn mesh_indices_are_unique_and_fit() {
        let mut seen = std::collections::HashSet::new();
        let mut items: Vec<Item> = Block::ALL.iter().map(|b| Item::Block(*b)).chain(Tool::ALL.iter().map(|t| Item::Tool(*t))).collect();
        items.extend(Thing::all().iter().map(|t| Item::Thing(*t)));
        for item in items {
            assert!(seen.insert(item.mesh_index()), "{item:?} shares a mesh");
            assert!(item.mesh_index() < Item::mesh_count());
        }
        assert!(Block::ALL.len() < TOOL_MESH_BASE && TOOL_MESH_BASE + Tool::ALL.len() <= THING_MESH_BASE);
    }

    #[test]
    fn right_tool_is_faster_and_drill_is_fastest() {
        let pick = Item::Tool(Tool::Pickaxe);
        assert!(break_interval(pick, Block::Stone) < break_interval(pick, Block::Wood));
        assert!(break_interval(pick, Block::Stone) < break_interval(Item::Block(Block::Grass), Block::Stone));
        // Bedrock can't be broken, so no tool needs to suit it.
        for b in Block::ALL.into_iter().filter(|b| *b != Block::Bedrock && b.liquid().is_none()) {
            assert!(break_interval(Item::Tool(Tool::Drill), b) <= break_interval(pick, b));
            // Every block has some tool that suits it, other than the drill.
            assert!(Tool::ALL.iter().any(|t| *t != Tool::Drill && t.suits(b)), "{b:?}");
        }
        assert_eq!(Tool::Hammer.radius(), 1);
    }
}
