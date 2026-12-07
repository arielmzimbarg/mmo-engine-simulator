//! Options chosen when the world is built: [`WorldRules`] = market rules +
//! spawn rules. Pass them to [`WorldState::from_data_with`], or as part of a
//! [`crate::sim::WorldSetup`] to `Sim::new` and core's replay `record`/`verify`.
//!
//! The rules become part of the state (`market_access`, the regions' NPC rates,
//! `spawn_rules`), so checksums and snapshots cover them, and they are part of
//! the `rules` fingerprint a replay records ([`crate::sim::rules_hash`]).
//!
//! [`WorldState::from_data_with`] also checks the data the world relies on
//! ([`SetupError::InvalidData`]), so a hand-built or generated `DataSet` that
//! breaks those rules is refused when the world is built instead of causing a
//! panic or a wrong result in the middle of a game.

use crate::market::MarketRules;
use crate::state::{SpawnRules, WorldState};
use game_contracts::RegionId;
use game_contracts::dataset::DataSet;
use game_core::{Fixed, canon_struct};

canon_struct! {
    /// Every option of a world. A `canon_struct`: its canonical encoding goes
    /// into the `rules` fingerprint of replays ([`crate::sim::rules_hash`]), and it has a
    /// one-line text form a game can log next to its replays.
    #[derive(Clone, PartialEq, Eq, Debug, Default)]
    pub struct WorldRules {
        pub market: MarketRules,
        pub spawn: SpawnRules,
    }
}

impl Default for SpawnRules {
    /// Defaults (danger 0..=10):
    /// - `alive_per_danger` 1: a region holds at most `danger` enemies;
    /// - `chance_per_danger` 0.05: 5% per danger level per tick (danger 4: 20%);
    /// - `level_bonus_per_danger` 0.5: bonus `0..=danger/2` (danger 4: +0..=2);
    /// - `drop_rate_per_level` 0.1: +10% drop weight per bonus level.
    fn default() -> Self {
        SpawnRules {
            alive_per_danger: 1,
            chance_per_danger: Fixed::from_raw(500),
            level_bonus_per_danger: Fixed::from_raw(5_000),
            drop_rate_per_level: Fixed::from_raw(1_000),
        }
    }
}

/// Why a world could not be built from a data set and rules.
/// (Called `RulesError` before it also covered the data.)
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SetupError {
    /// An NPC buy rate outside 0..=1 (`region` is `None` for the default rate).
    NpcRateOutOfRange { region: Option<RegionId>, rate: Fixed },
    /// A per-region rate for a region that is not on the map.
    UnknownRegion(RegionId),
    /// A [`SpawnRules`] field outside its range (named by `field`).
    SpawnRuleOutOfRange { field: &'static str },
    /// The data breaks a rule the world relies on (see [`validate_data`]);
    /// `what` names the record and the rule.
    InvalidData { what: String },
}

/// Check what the world relies on in `data`. The contracts loader already
/// enforces all of this for files it loads; this catches a `DataSet` built in
/// code. Checked in region id order:
/// - every link goes to a region on the map, with `travel_ticks >= 1` (a trip of
///   0 ticks would never arrive);
/// - `tax_rate` is in 0..=1 (the minimum-price rule assumes it);
/// - `danger` is at most 10 (the spawn arithmetic assumes it);
/// - every spawn names an enemy in `enemies.txt`, with weight >= 1;
/// - then, in region id order, no `prices.txt` entry has `floor_cents` above
///   `base_cents` (a trader's offer is capped at its `base_cents` selling price,
///   so the floor could not hold).
pub fn validate_data(data: &DataSet) -> Result<(), SetupError> {
    let bad = |what: String| Err(SetupError::InvalidData { what });
    for (id, r) in &data.regions.records {
        for l in &r.links {
            if !data.regions.records.contains_key(&l.to) {
                return bad(format!("region `{id}`: link to unknown region `{}`", l.to));
            }
            if l.travel_ticks == 0 {
                return bad(format!("region `{id}`: link to `{}` has travel_ticks 0", l.to));
            }
        }
        if !(Fixed::ZERO..=Fixed::ONE).contains(&r.tax_rate) {
            return bad(format!("region `{id}`: tax_rate {} is outside 0..=1", r.tax_rate));
        }
        if r.danger > 10 {
            return bad(format!("region `{id}`: danger {} is above 10", r.danger));
        }
        for s in &r.spawns {
            if !data.enemies.records.contains_key(&s.enemy) {
                return bad(format!("region `{id}`: spawn of unknown enemy `{}`", s.enemy));
            }
            if s.weight == 0 {
                return bad(format!("region `{id}`: spawn `{}` has weight 0", s.enemy));
            }
        }
    }
    for (id, record) in &data.prices.records {
        for p in &record.prices {
            if p.floor_cents > p.base_cents {
                return bad(format!(
                    "prices `{id}`: `{}` floor_cents {} is above base_cents {}",
                    p.item,
                    p.floor_cents.cents(),
                    p.base_cents.cents()
                ));
            }
        }
    }
    Ok(())
}

impl SpawnRules {
    /// Check every field is in its documented range.
    pub(crate) fn validate(&self) -> Result<(), SetupError> {
        let in_range = |v: Fixed, hi: i64| (Fixed::ZERO..=Fixed::from_int(hi)).contains(&v);
        let checks = [
            ("alive_per_danger", self.alive_per_danger <= 100),
            ("chance_per_danger", in_range(self.chance_per_danger, 1)),
            ("level_bonus_per_danger", in_range(self.level_bonus_per_danger, 10)),
            ("drop_rate_per_level", in_range(self.drop_rate_per_level, 10)),
        ];
        match checks.iter().find(|(_, ok)| !ok) {
            Some((field, _)) => Err(SetupError::SpawnRuleOutOfRange { field }),
            None => Ok(()),
        }
    }
}

impl WorldState {
    /// A fresh world at tick 0 over a loaded data set, with the default rules.
    pub fn from_data(seed: u64, data: &DataSet) -> WorldState {
        WorldState::from_data_with(seed, data, &WorldRules::default()).expect("the default rules are valid")
    }
}
