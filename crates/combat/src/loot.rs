//! Loot: every enemy **defeated** in a fight rolls its drop table, on the
//! game's **LOOT** stream (`StreamId::LOOT`), when the fight is handed back
//! ([`Fight::finish`]).
//!
//! - **Who drops.** Enemies defeated during the fight, whatever the outcome (a
//!   won fight, a draw, the players fleeing or falling): their items fall where
//!   the fight took place, and who picks them up is the caller's business. An
//!   enemy that fled drops nothing. Enemies that died before the rest of their
//!   side fled still drop. An enemy still standing at the end drops nothing, and
//!   players never drop.
//! - **Order.** In the order the enemies were defeated (their `Defeated`
//!   events). Each one rolls its whole table before the next.
//! - **The roll** ([`roll_drop_table`]) is the one defined for drop tables in
//!   `docs/contracts.md` and implemented by `game_items::roll_drops`, draw
//!   for draw. The table is rolled `rolls` times. Each roll is one weighted draw over
//!   `[entry 0, .., entry n-1, nothing]` (`Rng::weighted`, no draw if every
//!   weight is 0); if an entry is picked, one more draw gives the quantity,
//!   uniform in `min_qty..=max_qty` (`Rng::range_inclusive`, drawn even when
//!   `min_qty == max_qty`). The same item may come out more than once (no
//!   merging).
//! - **Where the tables come from.** A fighter carries the *id* of its table
//!   ([`Fighter::drop_table`](crate::Fighter), set by `Fighter::from_enemy`
//!   from the contract `Enemy::drops`), which is part of the fight state. The
//!   tables themselves are looked up when rolling, e.g. in
//!   `DataSet::drops.records`. An enemy without a table (`None`) drops nothing.
//!
//! The fight never holds a copy of the LOOT stream: it rolls on the game's
//! stream directly, once, at the end. So nothing else drawing from LOOT while
//! a fight is on (the world, another fight) can make draws repeat.
//!
//! Combat does not depend on `game-items` (see `PROPOSAL-core.md`); that
//! `roll_drop_table` matches `game_items::roll_drops` draw for draw was checked
//! against it outside the repository.

use crate::state::{CombatEvent, Fight};
use game_contracts::{DropTable, DropTableId, EntityId, GameEvent, ItemId, RegionId};
use game_core::Rng;
use std::collections::BTreeMap;

/// What one defeated enemy dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnemyDrops {
    pub enemy: EntityId,
    /// Its drop table (`None`: it has none and drops nothing).
    pub table: Option<DropTableId>,
    /// One `(item, qty)` per roll that dropped something, in roll order
    /// (`qty >= 1`; the same item may appear more than once).
    pub items: Vec<(ItemId, u32)>,
}

impl EnemyDrops {
    /// The contract `ItemDropped` events for these drops, which fell in
    /// `region` (combat does not know where the fight took place).
    pub fn item_dropped_events(&self, region: &RegionId) -> Vec<GameEvent> {
        self.items
            .iter()
            .map(|(item, qty)| GameEvent::ItemDropped {
                region: region.clone(),
                source: self.enemy,
                item: item.clone(),
                qty: *qty,
            })
            .collect()
    }
}

/// Roll `table` with `rng` (the LOOT stream). See the module docs.
pub fn roll_drop_table(table: &DropTable, rng: &mut Rng) -> Vec<(ItemId, u32)> {
    let mut weights: Vec<u32> = table.entries.iter().map(|e| e.weight).collect();
    weights.push(table.nothing_weight);
    let mut out = Vec::new();
    for _ in 0..table.rolls {
        let Some(i) = rng.weighted(&weights) else {
            continue;
        };
        let Some(entry) = table.entries.get(i) else {
            continue; // the last index is "nothing"
        };
        let qty = rng.range_inclusive(i64::from(entry.min_qty), i64::from(entry.max_qty));
        out.push((entry.item.clone(), u32::try_from(qty).expect("qty within min_qty..=max_qty")));
    }
    out
}

impl Fight {
    /// The enemies defeated in this fight, in the order they fell.
    pub fn defeated_enemies(&self) -> Vec<EntityId> {
        self.events
            .iter()
            .filter_map(|e| match e {
                CombatEvent::Defeated { entity, .. } if self.enemies.iter().any(|f| f.id == *entity) => Some(*entity),
                _ => None,
            })
            .collect()
    }

    /// Panics unless every defeated enemy's drop table is in `tables`.
    pub(crate) fn check_drop_tables(&self, tables: &BTreeMap<DropTableId, DropTable>) {
        for id in self.defeated_enemies() {
            let enemy = self.fighter(id).expect("a defeated enemy is in the fight");
            if let Some(table) = &enemy.drop_table {
                assert!(tables.contains_key(table), "drop table `{table}` of enemy {} not found", id.0);
            }
        }
    }

    /// Roll the drop table of every defeated enemy, in defeat order, on `loot`
    /// (the game's LOOT stream). [`Fight::finish`] does this for you; call it
    /// yourself only for a fight you did not begin from a `Streams`, and only
    /// once per fight.
    ///
    /// Panics if the fight is not over, or a defeated enemy's table is not in
    /// `tables` (checked before any draw).
    pub fn roll_drops(&self, loot: &mut Rng, tables: &BTreeMap<DropTableId, DropTable>) -> Vec<EnemyDrops> {
        assert!(self.is_over(), "roll the drops when the fight is over");
        self.check_drop_tables(tables);
        self.defeated_enemies()
            .into_iter()
            .map(|enemy| {
                let table = self.fighter(enemy).expect("in the fight").drop_table.clone();
                let items = match &table {
                    Some(id) => roll_drop_table(&tables[id], loot),
                    None => Vec::new(),
                };
                EnemyDrops { enemy, table, items }
            })
            .collect()
    }
}
