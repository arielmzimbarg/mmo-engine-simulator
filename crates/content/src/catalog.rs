//! Fixed records every generated set shares: a small item list and one
//! character archetype. No randomness here.

use game_contracts::{Character, CharacterId, Item, ItemId, ItemKind, StatBlock};
use game_core::{Fixed, Money};

/// (id, name, kind, stack_max, weight_g, value_cents, attack_bonus, defense_bonus, heal_hp)
type ItemRow = (&'static str, &'static str, ItemKind, u32, u32, i64, i32, i32, u32);

const ITEMS: [ItemRow; 4] = [
    ("healing_herb", "Healing Herb", ItemKind::Consumable, 20, 50, 40, 0, 0, 15),
    ("iron_ore", "Iron Ore", ItemKind::Material, 50, 1000, 20, 0, 0, 0),
    ("leather_cap", "Leather Cap", ItemKind::Armor, 1, 600, 300, 0, 2, 0),
    ("short_sword", "Short Sword", ItemKind::Weapon, 1, 2500, 600, 4, 0, 0),
];

/// The fixed item list, in id order.
pub fn items() -> Vec<Item> {
    ITEMS
        .iter()
        .map(|&(id, name, kind, stack_max, weight_g, value, attack_bonus, defense_bonus, heal_hp)| Item {
            id: ItemId::new(id).expect("static id"),
            name: name.to_string(),
            kind,
            stack_max,
            weight_g,
            value_cents: Money::from_cents(value),
            attack_bonus,
            defense_bonus,
            heal_hp,
        })
        .collect()
}

/// One starting archetype.
pub fn characters() -> Vec<Character> {
    vec![Character {
        id: CharacterId::new("adventurer").expect("static id"),
        name: "Adventurer".to_string(),
        stats: StatBlock { max_hp: 100, attack: 10, defense: 5, speed: 10, crit_chance: Fixed::from_raw(500) },
        carry_g: 40_000,
        start_cents: Money::from_cents(10_000),
    }]
}
