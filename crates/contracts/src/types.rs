//! Contract data types, version 0. Units are in the field names and docs.
//!
//! Conventions: counts and stat points are `u32`; money is [`Money`] (cents);
//! probabilities and rates are [`Fixed`] fractions in 0..=1; durations are ticks.

use crate::ids::{CharacterId, DropTableId, EnemyId, EntityId, ItemId, RecipeId, RegionId};
use game_core::{Fixed, Money};

/// Combat stats shared by characters and enemies.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StatBlock {
    /// Maximum hit points (points, >= 1).
    pub max_hp: u32,
    /// Attack (points).
    pub attack: u32,
    /// Defense (points).
    pub defense: u32,
    /// Speed; higher acts first (points, >= 1).
    pub speed: u32,
    /// Chance of a critical hit per attack (fraction 0..=1).
    pub crit_chance: Fixed,
}

/// A playable character archetype: starting stats for a new character. File: `characters.txt`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Character {
    pub id: CharacterId,
    /// Display name.
    pub name: String,
    pub stats: StatBlock,
    /// Carry capacity (grams).
    pub carry_g: u32,
    /// Starting money (cents, >= 0).
    pub start_cents: Money,
}

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum ItemKind {
    Weapon,
    Armor,
    Consumable,
    Material,
    Tool,
}

/// Anything that can sit in an inventory. File: `items.txt`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Item {
    pub id: ItemId,
    pub name: String,
    pub kind: ItemKind,
    /// Most units in one inventory slot (count, >= 1).
    pub stack_max: u32,
    /// Weight of one unit (grams).
    pub weight_g: u32,
    /// Reference value of one unit (cents, >= 0). Not a market price.
    pub value_cents: Money,
    /// Attack added while equipped (points, may be negative).
    pub attack_bonus: i32,
    /// Defense added while equipped (points, may be negative).
    pub defense_bonus: i32,
    /// Hit points restored when consumed (points; 0 unless kind = consumable).
    pub heal_hp: u32,
}

/// An enemy type. File: `enemies.txt`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Enemy {
    pub id: EnemyId,
    pub name: String,
    /// Level (>= 1).
    pub level: u32,
    pub stats: StatBlock,
    /// Experience granted when defeated (points).
    pub xp: u32,
    /// Drop table rolled when defeated.
    pub drops: DropTableId,
}

/// One line of a drop table.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DropEntry {
    pub item: ItemId,
    /// Relative weight (>= 1). Chance = weight / (sum of weights + nothing_weight).
    pub weight: u32,
    /// Quantity dropped, uniform in min_qty..=max_qty (count, 1 <= min <= max).
    pub min_qty: u32,
    pub max_qty: u32,
}

/// What an enemy drops. File: `drops.txt`.
/// Rolled `rolls` times; each roll picks one entry or nothing, by weight.
/// Entry order is significant (it maps the random draw to an entry).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DropTable {
    pub id: DropTableId,
    /// Independent rolls (count, >= 1).
    pub rolls: u32,
    /// Relative weight of dropping nothing on a roll.
    pub nothing_weight: u32,
    /// At least one entry; no item twice.
    pub entries: Vec<DropEntry>,
}

/// An item and a quantity.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ingredient {
    pub item: ItemId,
    /// Count (>= 1).
    pub qty: u32,
}

/// A crafting recipe. File: `recipes.txt`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Recipe {
    pub id: RecipeId,
    /// What one craft produces.
    pub output: Ingredient,
    /// Time for one craft (ticks, >= 1).
    pub ticks: u32,
    /// Consumed per craft: at least one; no item twice; never the output item.
    pub inputs: Vec<Ingredient>,
}

/// A travel connection. Links are two-way: both regions must list each other
/// with the same travel time.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RegionLink {
    pub to: RegionId,
    /// Travel time (ticks, >= 1).
    pub travel_ticks: u32,
}

/// An enemy that can appear in a region.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Spawn {
    pub enemy: EnemyId,
    /// Relative weight (>= 1).
    pub weight: u32,
}

/// A place on the map. File: `regions.txt`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Region {
    pub id: RegionId,
    pub name: String,
    /// Tax on each trade's value, paid by the seller (fraction 0..=1).
    pub tax_rate: Fixed,
    /// Danger level (0..=10).
    pub danger: u32,
    /// Travel links; no region twice, never itself.
    pub links: Vec<RegionLink>,
    /// Enemy spawns; no enemy twice. Empty = safe region.
    pub spawns: Vec<Spawn>,
}

/// NPC price band for one item in one region.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PriceEntry {
    pub item: ItemId,
    /// Reference price of one unit (cents).
    pub base_cents: Money,
    /// NPCs never buy below this (cents, >= 0).
    pub floor_cents: Money,
    /// NPCs never sell above this (cents). floor <= base <= ceiling.
    pub ceiling_cents: Money,
}

/// NPC price bands for one region. File: `prices.txt`; record id = region id.
/// The player-driven market sets actual prices; these bound NPC traders.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RegionPrices {
    pub region: RegionId,
    /// At least one; no item twice.
    pub prices: Vec<PriceEntry>,
}

/// Something that happened in the simulation, for logs, clients and tests.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GameEvent {
    /// An entity finished travelling between linked regions.
    Moved { entity: EntityId, from: RegionId, to: RegionId },
    /// Damage dealt (hit points, after defense).
    Damage { attacker: EntityId, target: EntityId, amount: u32, crit: bool },
    /// An entity reached 0 hit points.
    Defeated { entity: EntityId, by: EntityId },
    /// Items dropped into a region (qty >= 1), e.g. loot from `source`.
    ItemDropped { region: RegionId, source: EntityId, item: ItemId, qty: u32 },
    /// A craft finished; `qty` output items were created (>= 1).
    ItemCrafted { crafter: EntityId, recipe: RecipeId, qty: u32 },
    /// A completed trade. Buyer pays unit_cents * qty; seller receives that minus tax_cents.
    Trade {
        region: RegionId,
        seller: EntityId,
        buyer: EntityId,
        item: ItemId,
        qty: u32,
        unit_cents: Money,
        tax_cents: Money,
    },
}

/// One line of an event log (`events.txt`): the event and the tick it happened in.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EventRecord {
    pub tick: u64,
    pub event: GameEvent,
}
