//! Enemies and their drop tables.
//!
//! Enemy `enemy_<i>` gets a random level in `1..=MAX_LEVEL`; all its stats are
//! then a pure function of the level ([`stats_for_level`]). It drops from its
//! own table `loot_<i>`.

use crate::{draw, pick_distinct};
use game_contracts::{DropEntry, DropTable, DropTableId, Enemy, EnemyId, Item, StatBlock};
use game_core::{Fixed, Rng};

/// Highest generated enemy level.
pub const MAX_LEVEL: u32 = 10;

/// Stats and xp for a level `l` (integer rule):
///
/// | stat | rule |
/// |---|---|
/// | max_hp | 10 + 8·l |
/// | attack | 2 + 2·l |
/// | defense | l |
/// | speed | 8 + l / 2 (integer division) |
/// | crit_chance | 0.03 + 0.01·l (raw 300 + 100·l) |
/// | xp | 5·l² |
pub fn stats_for_level(l: u32) -> (StatBlock, u32) {
    let stats = StatBlock {
        max_hp: 10 + 8 * l,
        attack: 2 + 2 * l,
        defense: l,
        speed: 8 + l / 2,
        crit_chance: Fixed::from_raw(300 + 100 * i64::from(l)),
    };
    (stats, 5 * l * l)
}

/// Drop table id of enemy number `i`.
pub fn loot_id(i: usize) -> DropTableId {
    DropTableId::new(&format!("loot_{i}")).expect("valid slug")
}

/// `n` enemies, `enemy_0..enemy_{n-1}`.
pub fn enemies(rng: &mut Rng, n: u32) -> Vec<Enemy> {
    (0..n as usize)
        .map(|i| {
            let level = draw(rng, 1, MAX_LEVEL);
            let (stats, xp) = stats_for_level(level);
            Enemy {
                id: EnemyId::new(&format!("enemy_{i}")).expect("valid slug"),
                name: format!("Enemy {i}"),
                level,
                stats,
                xp,
                drops: loot_id(i),
            }
        })
        .collect()
}

/// One table per enemy: `1 + level / 5` rolls, 1..=3 distinct items from
/// `items` (in list order), weight 1..=20, quantity 1..=1+level/4.
pub fn drop_tables(rng: &mut Rng, enemies: &[Enemy], items: &[Item]) -> Vec<DropTable> {
    enemies
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let k = draw(rng, 1, 3) as usize;
            let entries = pick_distinct(rng, items.len(), k)
                .into_iter()
                .map(|j| {
                    let min_qty = 1;
                    DropEntry { item: items[j].id.clone(), weight: draw(rng, 1, 20), min_qty, max_qty: min_qty + e.level / 4 }
                })
                .collect();
            DropTable { id: loot_id(i), rolls: 1 + e.level / 5, nothing_weight: draw(rng, 0, 30), entries }
        })
        .collect()
}
