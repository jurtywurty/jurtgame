//! Survival rules: how long blocks take to mine and what they drop, tools and their wear,
//! food, armour, fuel, smelting and crafting recipes, and the containers that hold items:
//! the player's inventory, chests and furnaces. Nothing here draws or touches the GPU.

use crate::items::{ArmorMaterial, ArmorPiece, Item, Material, Thing, ToolKind};
use crate::world::Block;
use std::sync::OnceLock;

pub const MAX_HEALTH: f32 = 20.0;
/// Inventory slots; the first `HOTBAR` are the hotbar.
pub const SLOTS: usize = 30;
pub const HOTBAR: usize = 6;
pub const CHEST_SLOTS: usize = 24;
/// Seconds a furnace takes for one item.
pub const SMELT_TIME: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum GameMode { Creative, Survival }

impl GameMode {
    pub fn name(self) -> &'static str {
        match self {
            GameMode::Creative => "CREATIVE",
            GameMode::Survival => "SURVIVAL",
        }
    }
    pub fn id(self) -> u8 {
        self as u8
    }
    pub fn from_id(id: u8) -> Option<GameMode> {
        [GameMode::Creative, GameMode::Survival].get(id as usize).copied()
    }
}

/// How hard monsters hit, and whether there are any.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Difficulty {
    /// No monsters, and health comes back by itself.
    Peaceful,
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 4] = [Difficulty::Peaceful, Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];

    pub fn name(self) -> &'static str {
        ["PEACEFUL", "EASY", "NORMAL", "HARD"][self as usize]
    }
    pub fn id(self) -> u8 {
        self as u8
    }
    pub fn from_id(id: u8) -> Option<Difficulty> {
        Difficulty::ALL.get(id as usize).copied()
    }
    /// For the server: a whole name, or its first letter.
    #[allow(dead_code)]
    pub fn parse(v: &str) -> Option<Difficulty> {
        Difficulty::ALL.into_iter().find(|d| d.name().eq_ignore_ascii_case(v) || v.len() == 1 && d.name().starts_with(&v.to_ascii_uppercase()))
    }
    pub fn next(self) -> Difficulty {
        Difficulty::ALL[(self as usize + 1) % 4]
    }
    /// Multiplies the damage monsters deal.
    pub fn damage(self) -> f32 {
        [0.0, 0.5, 1.0, 1.5][self as usize]
    }
}

/// Some number of one item. Tools and armour also carry how worn they are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stack {
    pub item: Item,
    pub count: u8,
    pub wear: u16,
}

impl Stack {
    pub fn new(item: Item, count: u8) -> Stack {
        Stack { item, count, wear: 0 }
    }
    pub fn one(item: Item) -> Stack {
        Stack::new(item, 1)
    }
}

pub type Slot = Option<Stack>;

/// Most items stack to 64; tools, armour, bows and stew do not stack.
pub fn max_stack(item: Item) -> u8 {
    match item {
        Item::Thing(
            Thing::Tool(..) | Thing::Armor(..) | Thing::Bow | Thing::MushroomStew | Thing::Bucket | Thing::WaterBucket | Thing::LavaBucket | Thing::Door | Thing::Boat,
        ) => 1,
        Item::Thing(Thing::Sign) => 16,
        Item::Tool(_) => 1,
        _ => 64,
    }
}

/// Uses before the item breaks, for things that wear out.
pub fn durability(item: Item) -> Option<u16> {
    match item {
        Item::Thing(Thing::Tool(_, m)) => Some(match m {
            Material::Wood => 60,
            Material::Stone => 132,
            Material::Iron => 251,
            Material::Gold => 33,
            Material::Diamond => 1562,
        }),
        Item::Thing(Thing::Armor(p, m)) => {
            let base = match m {
                ArmorMaterial::Leather => 5,
                ArmorMaterial::Iron => 15,
                ArmorMaterial::Gold => 7,
                ArmorMaterial::Diamond => 33,
            };
            let part = match p {
                ArmorPiece::Helmet => 11,
                ArmorPiece::Chestplate => 16,
                ArmorPiece::Leggings => 15,
                ArmorPiece::Boots => 13,
            };
            Some(base * part)
        }
        Item::Thing(Thing::Bow) => Some(385),
        _ => None,
    }
}

/// Wears a stack by one use. Returns false when it broke (and is gone).
pub fn wear(slot: &mut Slot) -> bool {
    let Some(s) = slot else { return true };
    let Some(max) = durability(s.item) else { return true };
    s.wear += 1;
    if s.wear >= max {
        *slot = None;
        crate::sound::emit(crate::sound::Sfx::ToolBreak, None);
        return false;
    }
    true
}

fn tier(m: Material) -> u8 {
    match m {
        Material::Wood | Material::Gold => 0,
        Material::Stone => 1,
        Material::Iron => 2,
        Material::Diamond => 3,
    }
}

fn speed(m: Material) -> f32 {
    match m {
        Material::Wood => 2.0,
        Material::Stone => 4.0,
        Material::Iron => 6.0,
        Material::Diamond => 8.0,
        Material::Gold => 12.0,
    }
}

pub fn tool_of(item: Option<Item>) -> Option<(ToolKind, Material)> {
    match item {
        Some(Item::Thing(Thing::Tool(k, m))) => Some((k, m)),
        _ => None,
    }
}

/// Seconds-ish of mining effort; `None` cannot be broken.
pub fn hardness(b: Block) -> Option<f32> {
    use Block::*;
    Some(match b {
        Air | Bedrock => return None,
        _ if b.liquid().is_some() => return None,
        Sapling | WheatYoung | WheatGrowing | Wheat | RedFlower | YellowFlower | Mushroom => 0.0,
        _ if b.torch().is_some() => 0.0,
        _ if b.ladder().is_some() => 0.4,
        _ if b.sign().is_some() => 1.0,
        _ if b.door().is_some() => 3.0,
        Leaves | Snow => 0.2,
        Glass => 0.3,
        Grass | Farmland => 0.6,
        Dirt | Sand | Gravel | Clay => 0.5,
        Sandstone | WhiteWool | RedWool | OrangeWool | YellowWool | LimeWool | BlueWool | PurpleWool | PinkWool
        | BlackWool => 0.8,
        Stone => 1.5,
        Cobble | Bricks | Wood | Planks => 2.0,
        CraftingTable | Chest => 2.5,
        CoalOre | IronOre | GoldOre | DiamondOre | Gold => 3.0,
        Furnace => 3.5,
        Diamond => 5.0,
        Obsidian => 10.0,
        _ => 1.0,
    })
}

/// The tool that speeds a block up.
pub fn best_tool(b: Block) -> Option<ToolKind> {
    use Block::*;
    match b {
        Stone | Cobble | Bricks | Sandstone | Furnace | CoalOre | IronOre | GoldOre | DiamondOre | Gold | Diamond
        | Obsidian | Glass => Some(ToolKind::Pickaxe),
        Dirt | Grass | Sand | Gravel | Clay | Snow | Farmland => Some(ToolKind::Shovel),
        Wood | Planks | CraftingTable | Chest => Some(ToolKind::Axe),
        _ if b.door().is_some() || b.ladder().is_some() || b.sign().is_some() => Some(ToolKind::Axe),
        Leaves => Some(ToolKind::Sword),
        _ => None,
    }
}

/// A block that only drops something when mined with at least this pickaxe tier
/// (0 wood or gold, 1 stone, 2 iron, 3 diamond).
fn needs_pickaxe(b: Block) -> Option<u8> {
    use Block::*;
    match b {
        Stone | Cobble | Bricks | Sandstone | Furnace | CoalOre | Obsidian => Some(if b == Obsidian { 3 } else { 0 }),
        IronOre => Some(1),
        GoldOre | DiamondOre | Gold | Diamond => Some(2),
        _ => None,
    }
}

/// Whether mining with `held` gives the block's drops.
pub fn harvests(b: Block, held: Option<Item>) -> bool {
    match needs_pickaxe(b) {
        None => true,
        Some(t) => matches!(tool_of(held), Some((ToolKind::Pickaxe, m)) if tier(m) >= t),
    }
}

/// Seconds to mine a block while holding `held`, or `None` if it cannot be mined.
pub fn break_time(b: Block, held: Option<Item>) -> Option<f32> {
    let h = hardness(b)?;
    if h == 0.0 {
        return Some(0.0);
    }
    let fast = match (tool_of(held), best_tool(b)) {
        (Some((k, m)), Some(best)) if k == best => speed(m),
        (Some((ToolKind::Sword, _)), Some(ToolKind::Sword)) => 1.5,
        _ => 1.0,
    };
    Some(h * if harvests(b, held) { 1.5 } else { 5.0 } / fast)
}

/// What breaking `b` while holding `held` gives. `roll` returns random numbers in 0..1.
pub fn drops(b: Block, held: Option<Item>, roll: &mut dyn FnMut() -> f32) -> Vec<Stack> {
    use Block::*;
    if !harvests(b, held) || hardness(b).is_none() {
        return vec![];
    }
    let thing = |t: Thing, n: u8| Stack::new(Item::Thing(t), n);
    let block = |b: Block| Stack::one(Item::Block(b));
    match b {
        Grass => {
            let mut v = vec![block(Dirt)];
            if roll() < 0.1 {
                v.push(thing(Thing::Seeds, 1));
            }
            v
        }
        Stone => vec![block(Cobble)],
        CoalOre => vec![thing(Thing::Coal, 1)],
        DiamondOre => vec![thing(Thing::Diamond, 1)],
        Gravel => vec![if roll() < 0.15 { thing(Thing::Flint, 1) } else { block(Gravel) }],
        Leaves => {
            let mut v = vec![];
            if roll() < 0.07 {
                v.push(block(Sapling));
            }
            if roll() < 0.025 {
                v.push(thing(Thing::Apple, 1));
            }
            v
        }
        Glass => vec![],
        Farmland => vec![block(Dirt)],
        _ if b.torch().is_some() => vec![block(Torch)],
        _ if b.ladder().is_some() => vec![block(Ladder)],
        // A door drops from its bottom half only, so breaking it gives one back.
        _ if b.door().is_some() => if b.door().unwrap().top { vec![] } else { vec![thing(Thing::Door, 1)] },
        _ if b.sign().is_some() => vec![thing(Thing::Sign, 1)],
        _ if b.liquid().is_some() => vec![],
        Wheat => vec![thing(Thing::Wheat, 1), thing(Thing::Seeds, 1 + (roll() * 2.0) as u8)],
        WheatYoung | WheatGrowing => vec![thing(Thing::Seeds, 1)],
        other => vec![block(other)],
    }
}

/// Damage a hit with `held` does.
pub fn attack_damage(held: Option<Item>) -> f32 {
    let Some((k, m)) = tool_of(held) else { return 1.0 };
    let base = match m {
        Material::Wood | Material::Gold => 0.0,
        Material::Stone => 1.0,
        Material::Iron => 2.0,
        Material::Diamond => 3.0,
    };
    match k {
        ToolKind::Sword => 4.0 + base,
        ToolKind::Axe => 3.0 + base,
        ToolKind::Pickaxe => 2.0 + base,
        ToolKind::Shovel => 1.5 + base,
        ToolKind::Hoe => 1.0,
    }
}

/// Health a food gives back, and what is left in the hand after eating.
pub fn food(item: Item) -> Option<(f32, Option<Item>)> {
    let Item::Thing(t) = item else { return None };
    let heal = match t {
        Thing::Apple => 4.0,
        Thing::Bread => 5.0,
        Thing::RawPork | Thing::RawBeef => 3.0,
        Thing::RawChicken => 2.0,
        Thing::CookedPork | Thing::Steak => 8.0,
        Thing::CookedChicken => 6.0,
        Thing::MushroomStew => return Some((10.0, Some(Item::Thing(Thing::Bowl)))),
        _ => return None,
    };
    Some((heal, None))
}

/// Armour points of one piece; 20 points would stop 80% of damage.
pub fn armor_points(item: Item) -> f32 {
    let Item::Thing(Thing::Armor(p, m)) = item else { return 0.0 };
    let row = match m {
        ArmorMaterial::Leather => [1.0, 3.0, 2.0, 1.0],
        ArmorMaterial::Gold => [2.0, 5.0, 3.0, 1.0],
        ArmorMaterial::Iron => [2.0, 6.0, 5.0, 2.0],
        ArmorMaterial::Diamond => [3.0, 8.0, 6.0, 3.0],
    };
    row[ArmorPiece::ALL.iter().position(|x| *x == p).unwrap()]
}

pub fn armor_piece(item: Item) -> Option<ArmorPiece> {
    match item {
        Item::Thing(Thing::Armor(p, _)) => Some(p),
        _ => None,
    }
}

/// Damage left after armour worth `points`.
pub fn absorb(damage: f32, points: f32) -> f32 {
    damage * (1.0 - (points * 0.04).min(0.8))
}

/// Health lost falling `blocks` far.
pub fn fall_damage(blocks: f32) -> f32 {
    (blocks - 3.0).floor().max(0.0)
}

/// Seconds one of this item burns in a furnace.
pub fn fuel_time(item: Item) -> Option<f32> {
    match item {
        Item::Thing(Thing::Coal) => Some(64.0),
        Item::Block(Block::Wood | Block::Planks | Block::CraftingTable | Block::Chest) => Some(12.0),
        Item::Thing(Thing::Stick | Thing::Bowl) | Item::Block(Block::Sapling) => Some(4.0),
        Item::Thing(Thing::Tool(_, Material::Wood)) => Some(8.0),
        Item::Thing(Thing::LavaBucket) => Some(100.0),
        Item::Block(Block::Ladder) => Some(4.0),
        Item::Thing(Thing::Door | Thing::Sign | Thing::Boat) => Some(10.0),
        _ => None,
    }
}

/// What a furnace turns this item into.
pub fn smelt(item: Item) -> Option<Item> {
    use Block::*;
    Some(match item {
        Item::Block(IronOre) => Item::Thing(Thing::IronIngot),
        Item::Block(GoldOre) => Item::Thing(Thing::GoldIngot),
        Item::Block(Sand) => Item::Block(Glass),
        Item::Block(Cobble) => Item::Block(Stone),
        Item::Block(Clay) => Item::Block(Bricks),
        Item::Block(Wood) => Item::Thing(Thing::Coal),
        Item::Thing(Thing::RawPork) => Item::Thing(Thing::CookedPork),
        Item::Thing(Thing::RawBeef) => Item::Thing(Thing::Steak),
        Item::Thing(Thing::RawChicken) => Item::Thing(Thing::CookedChicken),
        _ => return None,
    })
}

pub struct Recipe {
    pub out: Item,
    pub count: u8,
    pub needs: Vec<(Item, u8)>,
    /// Only at a crafting table.
    pub table: bool,
}

/// Every recipe, in the order the crafting list shows them.
pub fn recipes() -> &'static [Recipe] {
    static ALL: OnceLock<Vec<Recipe>> = OnceLock::new();
    ALL.get_or_init(|| {
        use Block::*;
        let b = Item::Block;
        let t = Item::Thing;
        let r = |out: Item, count: u8, needs: &[(Item, u8)], table: bool| Recipe { out, count, needs: needs.to_vec(), table };
        let mut v = vec![
            r(b(Planks), 4, &[(b(Wood), 1)], false),
            r(t(Thing::Stick), 4, &[(b(Planks), 2)], false),
            r(b(CraftingTable), 1, &[(b(Planks), 4)], false),
            r(b(Furnace), 1, &[(b(Cobble), 8)], true),
            r(b(Chest), 1, &[(b(Planks), 8)], true),
        ];
        let heads = [
            (Material::Wood, b(Planks)),
            (Material::Stone, b(Cobble)),
            (Material::Iron, t(Thing::IronIngot)),
            (Material::Gold, t(Thing::GoldIngot)),
            (Material::Diamond, t(Thing::Diamond)),
        ];
        for (m, head) in heads {
            for (k, n, sticks) in [
                (ToolKind::Pickaxe, 3, 2),
                (ToolKind::Axe, 3, 2),
                (ToolKind::Shovel, 1, 2),
                (ToolKind::Sword, 2, 1),
                (ToolKind::Hoe, 2, 2),
            ] {
                v.push(r(t(Thing::Tool(k, m)), 1, &[(head, n), (t(Thing::Stick), sticks)], true));
            }
        }
        let plates = [
            (ArmorMaterial::Leather, t(Thing::Leather)),
            (ArmorMaterial::Iron, t(Thing::IronIngot)),
            (ArmorMaterial::Gold, t(Thing::GoldIngot)),
            (ArmorMaterial::Diamond, t(Thing::Diamond)),
        ];
        for (m, plate) in plates {
            for (p, n) in [(ArmorPiece::Helmet, 5), (ArmorPiece::Chestplate, 8), (ArmorPiece::Leggings, 7), (ArmorPiece::Boots, 4)] {
                v.push(r(t(Thing::Armor(p, m)), 1, &[(plate, n)], true));
            }
        }
        v.extend([
            r(t(Thing::Bow), 1, &[(t(Thing::Stick), 3), (t(Thing::String), 3)], true),
            r(t(Thing::Arrow), 4, &[(t(Thing::Flint), 1), (t(Thing::Stick), 1), (t(Thing::Feather), 1)], true),
            r(t(Thing::Bread), 1, &[(t(Thing::Wheat), 3)], true),
            r(t(Thing::Bowl), 4, &[(b(Planks), 3)], true),
            r(t(Thing::MushroomStew), 1, &[(t(Thing::Bowl), 1), (b(Mushroom), 2)], false),
            r(b(WhiteWool), 1, &[(t(Thing::String), 4)], false),
            r(b(Sandstone), 1, &[(b(Sand), 4)], false),
            r(b(Gold), 1, &[(t(Thing::GoldIngot), 9)], true),
            r(t(Thing::GoldIngot), 9, &[(b(Gold), 1)], false),
            r(b(Diamond), 1, &[(t(Thing::Diamond), 9)], true),
            r(t(Thing::Diamond), 9, &[(b(Diamond), 1)], false),
            r(b(Torch), 4, &[(t(Thing::Coal), 1), (t(Thing::Stick), 1)], false),
            r(b(Ladder), 3, &[(t(Thing::Stick), 7)], true),
            r(t(Thing::Door), 1, &[(b(Planks), 6)], true),
            r(t(Thing::Sign), 3, &[(b(Planks), 6), (t(Thing::Stick), 1)], true),
            r(t(Thing::Boat), 1, &[(b(Planks), 5)], true),
            r(t(Thing::Bucket), 1, &[(t(Thing::IronIngot), 3)], true),
        ]);
        v
    })
}

/// The player's items: 30 slots (the first six are the hotbar) and four armour slots.
#[derive(Clone, PartialEq, Debug)]
pub struct Inventory {
    pub slots: [Slot; SLOTS],
    pub armor: [Slot; 4],
}

impl Default for Inventory {
    fn default() -> Self {
        Inventory { slots: [None; SLOTS], armor: [None; 4] }
    }
}

/// Puts as much of `stack` as fits into `slots`, topping up matching stacks first.
/// Returns what did not fit.
pub fn add_to(slots: &mut [Slot], mut stack: Stack) -> Option<Stack> {
    let max = max_stack(stack.item);
    for s in slots.iter_mut().flatten() {
        if s.item == stack.item && s.count < max && durability(s.item).is_none() {
            let n = (max - s.count).min(stack.count);
            s.count += n;
            stack.count -= n;
            if stack.count == 0 {
                return None;
            }
        }
    }
    for s in slots.iter_mut() {
        if s.is_none() {
            let n = max.min(stack.count);
            *s = Some(Stack { count: n, ..stack });
            stack.count -= n;
            if stack.count == 0 {
                return None;
            }
        }
    }
    Some(stack)
}

impl Inventory {
    /// Returns what did not fit.
    pub fn add(&mut self, stack: Stack) -> Option<Stack> {
        add_to(&mut self.slots, stack)
    }

    pub fn count(&self, item: Item) -> u32 {
        self.slots.iter().flatten().filter(|s| s.item == item).map(|s| s.count as u32).sum()
    }

    /// Takes `n` of an item, from the back so the hotbar keeps its stacks. False (and
    /// nothing taken) if there are not enough.
    pub fn remove(&mut self, item: Item, n: u32) -> bool {
        if self.count(item) < n {
            return false;
        }
        let mut left = n;
        for s in self.slots.iter_mut().rev() {
            if let Some(st) = s {
                if st.item == item && left > 0 {
                    let take = (st.count as u32).min(left);
                    st.count -= take as u8;
                    left -= take;
                    if st.count == 0 {
                        *s = None;
                    }
                }
            }
        }
        true
    }

    pub fn can_craft(&self, r: &Recipe) -> bool {
        r.needs.iter().all(|(item, n)| self.count(*item) >= *n as u32)
    }

    /// Crafts a recipe once. False (and nothing changed) without the ingredients or room.
    pub fn craft(&mut self, r: &Recipe) -> bool {
        if !self.can_craft(r) {
            return false;
        }
        let mut next = self.clone();
        for (item, n) in &r.needs {
            next.remove(*item, *n as u32);
        }
        if next.add(Stack::new(r.out, r.count)).is_some() {
            return false;
        }
        *self = next;
        true
    }

    pub fn armor_points(&self) -> f32 {
        self.armor.iter().flatten().map(|s| armor_points(s.item)).sum()
    }

    /// Everything, emptying the inventory (for dropping on death).
    pub fn take_all(&mut self) -> Vec<Stack> {
        let all = self.slots.iter_mut().chain(self.armor.iter_mut()).filter_map(|s| s.take()).collect();
        all
    }
}

/// Clicking a slot while carrying `carried` (or nothing). `half` (right click) picks up
/// half a stack, or puts down a single item.
pub fn click(slot: &mut Slot, carried: &mut Slot, half: bool) {
    match (slot.as_mut(), carried.as_mut()) {
        (None, None) => {}
        (Some(s), None) => {
            if half && s.count > 1 {
                let take = s.count.div_ceil(2);
                s.count -= take;
                *carried = Some(Stack { count: take, ..*s });
            } else {
                *carried = slot.take();
            }
        }
        (None, Some(c)) => {
            if half && c.count > 1 {
                c.count -= 1;
                *slot = Some(Stack { count: 1, ..*c });
            } else {
                *slot = carried.take();
            }
        }
        (Some(s), Some(c)) => {
            let max = max_stack(s.item);
            if s.item == c.item && durability(s.item).is_none() && s.count < max {
                let n = if half { 1 } else { (max - s.count).min(c.count) };
                s.count += n;
                c.count -= n;
                if c.count == 0 {
                    *carried = None;
                }
            } else {
                std::mem::swap(slot, carried);
            }
        }
    }
}

/// A furnace: something to smelt, fuel, and the result.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Furnace {
    pub input: Slot,
    pub fuel: Slot,
    pub output: Slot,
    /// Seconds of fire left, and how long the current fuel lasts in all.
    pub burn: f32,
    pub burn_max: f32,
    /// Seconds spent on the current item.
    pub cook: f32,
}

impl Furnace {
    fn result(&self) -> Option<Item> {
        let out = smelt(self.input?.item)?;
        match self.output {
            None => Some(out),
            Some(o) if o.item == out && o.count < max_stack(out) => Some(out),
            _ => None,
        }
    }

    pub fn burning(&self) -> bool {
        self.burn > 0.0
    }

    pub fn tick(&mut self, dt: f32) {
        let mut dt = dt;
        // Big steps (a long frame) are taken in pieces so nothing is skipped.
        while dt > 0.0 {
            let step = dt.min(0.5);
            dt -= step;
            let result = self.result();
            if self.burn <= 0.0 && result.is_some() {
                if let Some(time) = self.fuel.and_then(|f| fuel_time(f.item)) {
                    let f = self.fuel.as_mut().unwrap();
                    let lava = f.item == Item::Thing(Thing::LavaBucket);
                    f.count -= 1;
                    if f.count == 0 {
                        // A lava bucket leaves the empty bucket behind.
                        self.fuel = lava.then(|| Stack::one(Item::Thing(Thing::Bucket)));
                    }
                    self.burn = time;
                    self.burn_max = time;
                }
            }
            if self.burn > 0.0 {
                self.burn = (self.burn - step).max(0.0);
                if let Some(out) = result {
                    self.cook += step;
                    if self.cook >= SMELT_TIME {
                        self.cook = 0.0;
                        let i = self.input.as_mut().unwrap();
                        i.count -= 1;
                        if i.count == 0 {
                            self.input = None;
                        }
                        match &mut self.output {
                            Some(o) => o.count += 1,
                            None => self.output = Some(Stack::one(out)),
                        }
                    }
                } else {
                    self.cook = 0.0;
                }
            } else {
                self.cook = (self.cook - step * 2.0).max(0.0);
            }
        }
    }

    pub fn take_all(&mut self) -> Vec<Stack> {
        [self.input.take(), self.fuel.take(), self.output.take()].into_iter().flatten().collect()
    }
}

/// The survival side of a saved world. Creative worlds keep only their mode, spawn and
/// animals.
#[derive(Clone, PartialEq, Debug)]
pub struct SurvivalSave {
    pub mode: GameMode,
    pub health: f32,
    pub spawn: [f32; 3],
    pub inv: Inventory,
    pub chests: Vec<([i32; 3], Vec<Slot>)>,
    pub furnaces: Vec<([i32; 3], Furnace)>,
    /// Saplings and wheat that are still growing.
    pub crops: Vec<[i32; 3]>,
    pub animals: Vec<(crate::mobs::Kind, [f32; 3], f32, f32)>,
    /// The four lines written on each sign.
    pub signs: Vec<([i32; 3], [String; 4])>,
    /// Boats: position and facing.
    pub boats: Vec<([f32; 3], f32)>,
    pub difficulty: Difficulty,
    /// Dying leaves the inventory as it is.
    pub keep_inventory: bool,
}

/// Longest line on a sign.
pub const SIGN_LINE: usize = 15;

impl SurvivalSave {
    pub fn new(mode: GameMode, spawn: [f32; 3]) -> SurvivalSave {
        SurvivalSave {
            mode,
            health: MAX_HEALTH,
            spawn,
            inv: Inventory::default(),
            chests: vec![],
            furnaces: vec![],
            crops: vec![],
            animals: vec![],
            signs: vec![],
            boats: vec![],
            difficulty: Difficulty::Normal,
            keep_inventory: false,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut o = vec![self.mode.id()];
        let f = |o: &mut Vec<u8>, v: f32| o.extend_from_slice(&v.to_le_bytes());
        let n = |o: &mut Vec<u8>, v: usize| o.extend_from_slice(&(v as u32).to_le_bytes());
        let cell = |o: &mut Vec<u8>, c: [i32; 3]| c.iter().for_each(|v| o.extend_from_slice(&v.to_le_bytes()));
        let slot = |o: &mut Vec<u8>, s: &Slot| match s {
            Some(s) => {
                o.extend([s.item.id(), s.count]);
                o.extend_from_slice(&s.wear.to_le_bytes());
            }
            None => o.extend([0, 0, 0, 0]),
        };
        f(&mut o, self.health);
        self.spawn.iter().for_each(|v| f(&mut o, *v));
        for s in self.inv.slots.iter().chain(&self.inv.armor) {
            slot(&mut o, s);
        }
        n(&mut o, self.chests.len());
        for (c, slots) in &self.chests {
            cell(&mut o, *c);
            n(&mut o, slots.len());
            slots.iter().for_each(|s| slot(&mut o, s));
        }
        n(&mut o, self.furnaces.len());
        for (c, fu) in &self.furnaces {
            cell(&mut o, *c);
            for s in [&fu.input, &fu.fuel, &fu.output] {
                slot(&mut o, s);
            }
            for v in [fu.burn, fu.burn_max, fu.cook] {
                f(&mut o, v);
            }
        }
        n(&mut o, self.crops.len());
        self.crops.iter().for_each(|c| cell(&mut o, *c));
        n(&mut o, self.animals.len());
        for (kind, pos, yaw, health) in &self.animals {
            o.push(kind.id());
            for v in pos.iter().chain([yaw, health]) {
                f(&mut o, *v);
            }
        }
        // Added later: older saves end before this.
        n(&mut o, self.signs.len());
        for (c, lines) in &self.signs {
            cell(&mut o, *c);
            for l in lines {
                let b: Vec<u8> = l.bytes().filter(|b| b.is_ascii_graphic() || *b == b' ').take(SIGN_LINE).collect();
                o.push(b.len() as u8);
                o.extend(b);
            }
        }
        n(&mut o, self.boats.len());
        for (pos, yaw) in &self.boats {
            for v in pos.iter().chain([yaw]) {
                f(&mut o, *v);
            }
        }
        // Only written when changed, so that other worlds still open in older versions.
        if (self.difficulty, self.keep_inventory) != (Difficulty::Normal, false) {
            o.push(self.difficulty.id());
            o.push(self.keep_inventory as u8);
        }
        o
    }

    pub fn decode(bytes: &[u8]) -> Result<SurvivalSave, String> {
        let mut r = Reader { bytes, at: 0 };
        let mode = GameMode::from_id(r.u8()?).ok_or("unknown game mode")?;
        let health = r.f32()?;
        let spawn = [r.f32()?, r.f32()?, r.f32()?];
        let mut inv = Inventory::default();
        for s in inv.slots.iter_mut().chain(inv.armor.iter_mut()) {
            *s = r.slot()?;
        }
        let mut chests = vec![];
        for _ in 0..r.count(1 << 16)? {
            let c = r.cell()?;
            let slots = (0..r.count(CHEST_SLOTS)?).map(|_| r.slot()).collect::<Result<Vec<_>, _>>()?;
            chests.push((c, slots));
        }
        let mut furnaces = vec![];
        for _ in 0..r.count(1 << 16)? {
            let c = r.cell()?;
            let (input, fuel, output) = (r.slot()?, r.slot()?, r.slot()?);
            let (burn, burn_max, cook) = (r.f32()?, r.f32()?, r.f32()?);
            furnaces.push((c, Furnace { input, fuel, output, burn, burn_max, cook }));
        }
        let crops = (0..r.count(1 << 20)?).map(|_| r.cell()).collect::<Result<Vec<_>, _>>()?;
        let mut animals = vec![];
        for _ in 0..r.count(1 << 16)? {
            let kind = crate::mobs::Kind::from_id(r.u8()?).ok_or("unknown animal")?;
            let pos = [r.f32()?, r.f32()?, r.f32()?];
            animals.push((kind, pos, r.f32()?, r.f32()?));
        }
        let (mut signs, mut boats) = (vec![], vec![]);
        if r.at < bytes.len() {
            for _ in 0..r.count(1 << 16)? {
                let c = r.cell()?;
                let mut lines: [String; 4] = Default::default();
                for l in &mut lines {
                    let len = r.u8()? as usize;
                    if len > SIGN_LINE {
                        return Err("sign line too long".into());
                    }
                    *l = String::from_utf8(r.take(len)?.to_vec()).map_err(|_| "bad sign text")?;
                }
                signs.push((c, lines));
            }
            for _ in 0..r.count(1 << 12)? {
                let pos = [r.f32()?, r.f32()?, r.f32()?];
                boats.push((pos, r.f32()?));
            }
        }
        let (mut difficulty, mut keep_inventory) = (Difficulty::Normal, false);
        if r.at < bytes.len() {
            difficulty = Difficulty::from_id(r.u8()?).ok_or("unknown difficulty")?;
            keep_inventory = r.u8()? != 0;
        }
        if r.at != bytes.len() {
            return Err("extra survival data".into());
        }
        Ok(SurvivalSave { mode, health, spawn, inv, chests, furnaces, crops, animals, signs, boats, difficulty, keep_inventory })
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self.bytes.get(self.at..self.at + n).ok_or("survival data ends early")?;
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn f32(&mut self) -> Result<f32, String> {
        let v = f32::from_le_bytes(self.take(4)?.try_into().unwrap());
        if v.is_finite() { Ok(v) } else { Err("bad number in survival data".into()) }
    }
    fn count(&mut self, max: usize) -> Result<usize, String> {
        let v = u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize;
        if v <= max { Ok(v) } else { Err("bad count in survival data".into()) }
    }
    fn cell(&mut self) -> Result<[i32; 3], String> {
        let mut c = [0; 3];
        for v in &mut c {
            *v = i32::from_le_bytes(self.take(4)?.try_into().unwrap());
        }
        Ok(c)
    }
    fn slot(&mut self) -> Result<Slot, String> {
        let b = self.take(4)?;
        let (id, count, wear) = (b[0], b[1], u16::from_le_bytes([b[2], b[3]]));
        if count == 0 {
            return Ok(None);
        }
        let item = Item::from_id(id).ok_or("unknown item")?;
        Ok(Some(Stack { item, count, wear }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(k: ToolKind, m: Material) -> Option<Item> {
        Some(Item::Thing(Thing::Tool(k, m)))
    }

    #[test]
    fn mining_needs_the_right_pickaxe() {
        let always = &mut || 0.5;
        assert!(drops(Block::Stone, None, always).is_empty(), "stone by hand gives nothing");
        assert_eq!(drops(Block::Stone, tool(ToolKind::Pickaxe, Material::Wood), always), vec![Stack::one(Item::Block(Block::Cobble))]);
        assert!(drops(Block::IronOre, tool(ToolKind::Pickaxe, Material::Wood), always).is_empty());
        assert_eq!(drops(Block::IronOre, tool(ToolKind::Pickaxe, Material::Stone), always).len(), 1);
        assert!(drops(Block::DiamondOre, tool(ToolKind::Pickaxe, Material::Stone), always).is_empty());
        assert_eq!(drops(Block::DiamondOre, tool(ToolKind::Pickaxe, Material::Iron), always), vec![Stack::one(Item::Thing(Thing::Diamond))]);
        assert_eq!(drops(Block::Dirt, None, always), vec![Stack::one(Item::Block(Block::Dirt))]);
        assert!(break_time(Block::Bedrock, tool(ToolKind::Pickaxe, Material::Diamond)).is_none());
        // Better tools are faster; the right tool beats the hand.
        let stone = |held| break_time(Block::Stone, held).unwrap();
        assert!(stone(tool(ToolKind::Pickaxe, Material::Diamond)) < stone(tool(ToolKind::Pickaxe, Material::Wood)));
        assert!(stone(tool(ToolKind::Pickaxe, Material::Wood)) < stone(None));
        assert!(break_time(Block::Wood, tool(ToolKind::Axe, Material::Stone)).unwrap() < break_time(Block::Wood, None).unwrap());
        assert_eq!(break_time(Block::RedFlower, None), Some(0.0));
        // Every block either has a hardness or is bedrock / air.
        for b in Block::ALL {
            assert!(hardness(b).is_some() || b == Block::Bedrock || b.liquid().is_some(), "{b:?}");
        }
    }

    #[test]
    fn inventory_stacks_crafts_and_refuses_without_ingredients() {
        let mut inv = Inventory::default();
        assert!(inv.add(Stack::new(Item::Block(Block::Wood), 70)).is_none());
        assert_eq!(inv.slots[0].unwrap().count, 64);
        assert_eq!(inv.slots[1].unwrap().count, 6);
        let planks = recipes().iter().find(|r| r.out == Item::Block(Block::Planks)).unwrap();
        assert!(inv.craft(planks));
        assert_eq!(inv.count(Item::Block(Block::Planks)), 4);
        assert_eq!(inv.count(Item::Block(Block::Wood)), 69);
        let pick = recipes().iter().find(|r| r.out == Item::Thing(Thing::Tool(ToolKind::Pickaxe, Material::Wood))).unwrap();
        assert!(!inv.craft(pick), "no sticks yet");
        assert_eq!(inv.count(Item::Block(Block::Planks)), 4, "nothing taken");
        let sticks = recipes().iter().find(|r| r.out == Item::Thing(Thing::Stick)).unwrap();
        assert!(inv.craft(sticks));
        assert!(inv.craft(planks));
        assert!(inv.craft(pick));
        assert_eq!(inv.count(Item::Thing(Thing::Tool(ToolKind::Pickaxe, Material::Wood))), 1);
        assert!(inv.remove(Item::Block(Block::Wood), 68));
        assert!(!inv.remove(Item::Block(Block::Wood), 1));
        // Tools never stack.
        assert!(inv.add(Stack::one(Item::Thing(Thing::Tool(ToolKind::Pickaxe, Material::Wood)))).is_none());
        assert_eq!(inv.slots.iter().flatten().filter(|s| matches!(s.item, Item::Thing(Thing::Tool(..)))).count(), 2);
    }

    #[test]
    fn a_full_inventory_keeps_the_rest() {
        let mut inv = Inventory::default();
        for _ in 0..SLOTS {
            assert!(inv.add(Stack::one(Item::Thing(Thing::Bow))).is_none());
        }
        assert_eq!(inv.add(Stack::new(Item::Block(Block::Dirt), 3)), Some(Stack::new(Item::Block(Block::Dirt), 3)));
    }

    #[test]
    fn clicking_slots_moves_merges_splits_and_swaps() {
        let dirt = |n| Some(Stack::new(Item::Block(Block::Dirt), n));
        let (mut a, mut carried) = (dirt(10), None);
        click(&mut a, &mut carried, true);
        assert_eq!((a, carried), (dirt(5), dirt(5)));
        let mut b = dirt(62);
        click(&mut b, &mut carried, false);
        assert_eq!((b, carried), (dirt(64), dirt(3)));
        let mut empty = None;
        click(&mut empty, &mut carried, true);
        assert_eq!((empty, carried), (dirt(1), dirt(2)));
        let mut sand = Some(Stack::one(Item::Block(Block::Sand)));
        click(&mut sand, &mut carried, false);
        assert_eq!((sand, carried), (dirt(2), Some(Stack::one(Item::Block(Block::Sand)))));
    }

    #[test]
    fn furnaces_burn_fuel_and_smelt() {
        let mut f = Furnace { input: Some(Stack::new(Item::Block(Block::IronOre), 3)), fuel: Some(Stack::one(Item::Thing(Thing::Coal))), ..Default::default() };
        f.tick(SMELT_TIME * 3.0 + 1.0);
        assert_eq!(f.output, Some(Stack::new(Item::Thing(Thing::IronIngot), 3)));
        assert!(f.input.is_none() && f.fuel.is_none() && f.burning());
        // Without fuel nothing happens.
        let mut cold = Furnace { input: Some(Stack::one(Item::Thing(Thing::RawPork))), ..Default::default() };
        cold.tick(100.0);
        assert!(cold.output.is_none());
        // Something that cannot be smelted does not waste fuel.
        let mut wrong = Furnace { input: Some(Stack::one(Item::Block(Block::Dirt))), fuel: Some(Stack::one(Item::Thing(Thing::Coal))), ..Default::default() };
        wrong.tick(5.0);
        assert!(wrong.fuel.is_some() && !wrong.burning());
    }

    #[test]
    fn tools_wear_out_and_armour_helps() {
        let mut s = Some(Stack::one(Item::Thing(Thing::Tool(ToolKind::Pickaxe, Material::Gold))));
        for _ in 0..32 {
            assert!(wear(&mut s));
        }
        assert!(!wear(&mut s) && s.is_none());
        let full: f32 = ArmorPiece::ALL.iter().map(|p| armor_points(Item::Thing(Thing::Armor(*p, ArmorMaterial::Diamond)))).sum();
        assert_eq!(full, 20.0);
        assert!((absorb(10.0, full) - 2.0).abs() < 1e-4);
        assert_eq!(fall_damage(3.5), 0.0);
        assert_eq!(fall_damage(10.0), 7.0);
        assert!(attack_damage(tool(ToolKind::Sword, Material::Diamond)) > attack_damage(None));
    }

    #[test]
    fn survival_saves_round_trip_and_refuse_damage() {
        let mut save = SurvivalSave::new(GameMode::Survival, [1.5, 40.0, 2.5]);
        save.health = 13.0;
        save.inv.add(Stack::new(Item::Block(Block::Cobble), 40));
        save.inv.slots[7] = Some(Stack { item: Item::Thing(Thing::Tool(ToolKind::Axe, Material::Iron)), count: 1, wear: 17 });
        save.inv.armor[1] = Some(Stack::one(Item::Thing(Thing::Armor(ArmorPiece::Chestplate, ArmorMaterial::Leather))));
        let mut chest = vec![None; CHEST_SLOTS];
        chest[3] = Some(Stack::new(Item::Thing(Thing::Apple), 5));
        save.chests.push(([4, 5, 6], chest));
        save.furnaces.push(([7, 8, 9], Furnace { input: Some(Stack::new(Item::Block(Block::Sand), 3)), burn: 3.5, burn_max: 12.0, cook: 1.0, ..Default::default() }));
        save.crops.push([1, 2, 3]);
        save.animals.push((crate::mobs::Kind::Cow, [10.0, 20.0, 30.0], 1.0, 7.0));
        let bytes = save.encode();
        assert_eq!(SurvivalSave::decode(&bytes).unwrap(), save);
        for cut in [0, 1, 10, bytes.len() - 1] {
            assert!(SurvivalSave::decode(&bytes[..cut]).is_err(), "cut at {cut}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(SurvivalSave::decode(&longer).is_err());
        let mut bad = bytes;
        bad[0] = 9;
        assert!(SurvivalSave::decode(&bad).is_err());
    }

    #[test]
    fn every_recipe_makes_something_from_real_items() {
        for r in recipes() {
            assert!(r.count > 0 && !r.needs.is_empty());
            assert!(r.needs.iter().all(|(i, n)| *n > 0 && *i != r.out));
        }
        // Every tool and armour piece can be crafted.
        for t in Thing::all() {
            if matches!(t, Thing::Tool(..) | Thing::Armor(..)) {
                assert!(recipes().iter().any(|r| r.out == Item::Thing(*t)), "{t:?}");
            }
        }
    }
}
