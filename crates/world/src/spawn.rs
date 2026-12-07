//! Enemy spawning: regions spawn enemies from their own spawn lists, driven by
//! the region's danger level, drawing only from the `WORLD` random stream.
//!
//! # When
//!
//! Spawning is the last step of every tick (after arrivals and actions, see
//! [`crate::travel`]), so actions in the next tick see the new enemies.
//!
//! # What (rules, with the [`SpawnRules`](crate::state::SpawnRules) defaults)
//!
//! For each region, in ascending region id order, that has danger > 0 and a
//! non-empty spawn list:
//!
//! 1. **Cap.** If it already holds `danger * alive_per_danger` enemies (default
//!    1 per danger level: ashford 4, wolfwood 2), nothing happens and nothing is drawn.
//! 2. **Chance.** Draw `chance(danger * chance_per_danger)` (default 5% per danger
//!    level: ashford 20%, wolfwood 10%; capped at 100%). If it fails, nothing more
//!    happens for this region this tick.
//! 3. **Which enemy.** One weighted draw over the region's spawn list, in
//!    `regions.txt` order (`Rng::weighted`, chance = weight / sum of weights).
//!    Enemies are exclusive to the region that spawned them: each region picks
//!    only from its own list and a spawned enemy never leaves its region.
//! 4. **Level.** Draw a bonus uniform in `0..=floor(danger * level_bonus_per_danger)`
//!    (`Rng::range_inclusive`; drawn even when the range is `0..=0`). Level =
//!    the type's base level + bonus (default: bonus up to danger / 2, so ashford
//!    +0..=2, wolfwood +0..=1).
//! 5. **Drop rate.** `1 + bonus * drop_rate_per_level` (default +10% per bonus
//!    level). It multiplies the weight of every entry of the enemy's drop table
//!    ([`EnemyInstance::drop_table`]), so stronger enemies drop more often.
//!
//! The enemy gets id `ENEMY_ID_BASE + next_enemy` (ids never reused) and an
//! `EnemySpawned` event is logged. A region with danger 0 or an empty spawn
//! list never spawns (millbrook in the sample).
//!
//! Draws per region per tick: none when at the cap (or danger 0 / no spawns);
//! one when the chance fails; three when it spawns (chance, enemy, bonus). So
//! the stream's position depends only on the state, and replays reproduce it.
//!
//! # Removing enemies
//!
//! Enemies stay until the game sends `Despawn { enemy }` (e.g. when combat
//! defeats one), which frees room under the cap. Rejection: `UnknownEnemy`.
//!
//! # What the level means
//!
//! The world only records the level; it does not change stats. Applying it to
//! combat stats (e.g. the content front's `stats_for_level`) is up to combat.

use crate::state::{EnemyInstance, WorldEvent, WorldState};
use crate::travel::Rejection;
use game_contracts::{DropEntry, DropTable, EntityId, RegionId};
use game_core::fixed::SCALE;
use game_core::{Fixed, StreamId};

/// First spawned-enemy id (2^62). Enemies get `ENEMY_ID_BASE + n`.
pub const ENEMY_ID_BASE: u64 = 1 << 62;

/// Whether `id` is reserved for the world's own entities (spawned enemies from
/// [`ENEMY_ID_BASE`], NPC traders from [`crate::trader::NPC_ID_BASE`]).
/// `Spawn` refuses these ids.
pub fn is_reserved(id: EntityId) -> bool {
    id.0 >= ENEMY_ID_BASE
}

/// Whether `id` is in the spawned-enemy range (below the NPC trader range).
pub fn is_enemy(id: EntityId) -> bool {
    (ENEMY_ID_BASE..crate::trader::NPC_ID_BASE).contains(&id.0)
}

impl EnemyInstance {
    /// `base` (the enemy type's table from `drops.txt`) with every entry's
    /// weight multiplied by this enemy's drop rate, rounded to the nearest whole
    /// number (ties away from zero), at least 1 and at most `u32::MAX`.
    /// `nothing_weight`, rolls and quantities are unchanged. Roll the result as
    /// usual (e.g. `game_items::roll_loot`).
    pub fn drop_table(&self, base: &DropTable) -> DropTable {
        let scale = |w: u32| {
            let scaled = Fixed::from_int(i64::from(w)).checked_mul(self.drop_rate).map_or(i64::MAX, Fixed::round_to_int);
            u32::try_from(scaled.max(1)).unwrap_or(u32::MAX)
        };
        DropTable {
            id: base.id.clone(),
            rolls: base.rolls,
            nothing_weight: base.nothing_weight,
            entries: base.entries.iter().map(|e| DropEntry { weight: scale(e.weight), ..e.clone() }).collect(),
        }
    }
}

impl WorldState {
    /// Enemies alive in `region`, by ascending id.
    pub fn enemies_in<'a>(&'a self, region: &'a RegionId) -> impl Iterator<Item = (EntityId, &'a EnemyInstance)> + 'a {
        self.enemies.iter().filter(move |(_, e)| &e.region == region).map(|(id, e)| (*id, e))
    }

    /// The spawn step of a tick (see the module docs).
    pub(crate) fn spawn_enemies(&mut self) {
        let rules = self.spawn_rules.clone();
        let regions: Vec<_> = self.regions.keys().cloned().collect();
        for region in regions {
            let node = &self.regions[&region];
            if node.danger == 0 || node.spawns.is_empty() {
                continue;
            }
            let danger = node.danger;
            let cap = danger.saturating_mul(rules.alive_per_danger);
            let alive = self.enemies.values().filter(|e| e.region == region).count();
            if alive >= cap as usize {
                continue;
            }
            let danger_f = Fixed::from_int(i64::from(danger));
            let chance = danger_f.checked_mul(rules.chance_per_danger).expect("validated: <= 10");
            let weights: Vec<u32> = node.spawns.iter().map(|s| s.weight).collect();
            let max_bonus = danger_f.checked_mul(rules.level_bonus_per_danger).expect("validated: <= 100").raw() / SCALE;
            let rng = self.streams.get(StreamId::WORLD);
            if !rng.chance(chance) {
                continue;
            }
            let pick = rng.weighted(&weights).expect("spawn weights are >= 1");
            let bonus = rng.range_inclusive(0, max_bonus);
            let bonus = u32::try_from(bonus).expect("0..=100");

            let kind = self.regions[&region].spawns[pick].enemy.clone();
            let base = self.bestiary.get(&kind).expect("validated data: spawns name known enemies").level;
            let drop_rate = Fixed::ONE
                .checked_add(Fixed::from_int(i64::from(bonus)).checked_mul(rules.drop_rate_per_level).expect("<= 1000"))
                .expect("<= 1001");
            let id = EntityId(ENEMY_ID_BASE.checked_add(self.next_enemy).expect("enemy id overflow"));
            assert!(is_enemy(id), "enemy id range exhausted");
            self.next_enemy += 1;
            let level = base.saturating_add(bonus);
            let enemy = EnemyInstance { kind: kind.clone(), region: region.clone(), level, drop_rate, spawned: self.tick };
            self.enemies.insert(id, enemy);
            self.emit(WorldEvent::EnemySpawned { enemy: id, kind, region, level });
        }
    }

    /// `Despawn`: remove a spawned enemy. Rejection: `UnknownEnemy`.
    pub(crate) fn despawn(&mut self, enemy: EntityId) -> Result<(), Rejection> {
        let e = self.enemies.remove(&enemy).ok_or(Rejection::UnknownEnemy)?;
        self.emit(WorldEvent::EnemyDespawned { enemy, region: e.region });
        Ok(())
    }
}
