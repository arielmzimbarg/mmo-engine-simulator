//! Helpers shared by the combat tests.

use game_combat::Fighter;
use game_contracts::{EntityId, StatBlock};
use game_core::Fixed;

pub fn stats(max_hp: u32, attack: u32, defense: u32, speed: u32, crit_raw: i64) -> StatBlock {
    StatBlock { max_hp, attack, defense, speed, crit_chance: Fixed::from_raw(crit_raw) }
}

pub fn fighter(id: u64, s: &StatBlock) -> Fighter {
    Fighter::new(EntityId(id), s)
}
