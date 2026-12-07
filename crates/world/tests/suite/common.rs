//! Shared helpers: the sample world, ids, and a random action script.

use game_contracts::{EntityId, ItemId, RegionId};
use game_core::{Fixed, Money, Sim};
use game_world::WorldSetup;
use game_world::sim::sample_data;
use game_world::spawn::ENEMY_ID_BASE;
use game_world::trader::NPC_ID_BASE;
use game_world::{MarketRules, SpawnRules, WorldAction, WorldEventRecord, WorldRules, WorldState};

pub fn r(s: &str) -> RegionId {
    RegionId::new(s).unwrap()
}

pub fn e(n: u64) -> EntityId {
    EntityId(n)
}

pub fn it(s: &str) -> ItemId {
    ItemId::new(s).unwrap()
}

pub fn cents(n: i64) -> Money {
    Money::from_cents(n)
}

/// The sample map (ashford-millbrook 6, ashford-wolfwood 4, millbrook-wolfwood 3)
/// with default rules except that **no enemies spawn** (spawn chance 0), so unit
/// tests of travel and markets see only their own events. Spawning has its own
/// tests (`spawn.rs`) and runs in the replay and reference tests.
pub fn world() -> WorldState {
    world_with_market(&MarketRules::default())
}

/// The real default game: `Sim::new(7)`, enemies spawning.
pub fn sample_world() -> WorldState {
    <WorldState as Sim>::new(7, &WorldSetup::sample())
}

/// Spawn rules under which nothing ever spawns.
pub fn no_spawns() -> SpawnRules {
    SpawnRules { chance_per_danger: Fixed::ZERO, ..SpawnRules::default() }
}

/// The sample map with chosen market rules and no spawning (see [`world`]).
pub fn world_with_market(market: &MarketRules) -> WorldState {
    world_with(&WorldRules { market: market.clone(), spawn: no_spawns() })
}

/// The sample map with chosen rules, seed 7.
pub fn world_with(rules: &WorldRules) -> WorldState {
    WorldState::from_data_with(7, &sample_data(), rules).unwrap()
}

/// Play `script` on `Sim::new(seed)` the way a game does: step, then read (and
/// keep) that tick's events. Returns the final state and every event.
pub fn run_logged(seed: u64, script: &[Vec<WorldAction>]) -> (WorldState, Vec<WorldEventRecord>) {
    let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
    let mut log = Vec::new();
    for actions in script {
        log.extend_from_slice(w.step(actions));
    }
    (w, log)
}

/// Id of the `n`-th spawned enemy.
pub fn enemy(n: u64) -> EntityId {
    EntityId(ENEMY_ID_BASE + n)
}

pub fn spawn(n: u64, region: &str) -> WorldAction {
    WorldAction::Spawn { entity: e(n), region: r(region) }
}

pub fn travel(n: u64, to: &str) -> WorldAction {
    WorldAction::Travel { entity: e(n), to: r(to) }
}

pub fn deposit(n: u64, c: i64) -> WorldAction {
    WorldAction::Deposit { entity: e(n), cents: cents(c) }
}

pub fn grant(n: u64, item: &str, qty: u32) -> WorldAction {
    WorldAction::Grant { entity: e(n), item: it(item), qty }
}

pub fn list(n: u64, region: &str, item: &str, qty: u32, unit: i64) -> WorldAction {
    WorldAction::List { entity: e(n), region: r(region), item: it(item), qty, unit_cents: cents(unit) }
}

pub fn cancel(n: u64, listing: u64) -> WorldAction {
    WorldAction::Cancel { entity: e(n), listing }
}

pub fn buy(n: u64, listing: u64, qty: u32) -> WorldAction {
    WorldAction::Buy { entity: e(n), listing, qty }
}

pub fn sell(n: u64, region: &str, item: &str, qty: u32) -> WorldAction {
    WorldAction::SellToTrader { entity: e(n), region: r(region), item: it(item), qty }
}

/// `BuyFromTrader`.
pub fn buy_npc(n: u64, region: &str, item: &str, qty: u32) -> WorldAction {
    WorldAction::BuyFromTrader { entity: e(n), region: r(region), item: it(item), qty }
}

/// `BuyBack`.
pub fn buy_back(n: u64, buyback: u64, qty: u32) -> WorldAction {
    WorldAction::BuyBack { entity: e(n), buyback, qty }
}

/// `Despawn` of the `n`-th spawned enemy.
pub fn despawn(n: u64) -> WorldAction {
    WorldAction::Despawn { enemy: enemy(n) }
}

/// Tiny test-only generator (xorshift64*), independent of game-core's streams.
pub struct Gen(u64);

impl Gen {
    pub fn new(seed: u64) -> Gen {
        Gen(seed | 1)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n
    }
}

/// `ticks` lists of 0..=3 random actions over entities 1..=6 and the three sample
/// regions plus an unknown one, so many actions are invalid on purpose.
pub fn script(seed: u64, ticks: usize) -> Vec<Vec<WorldAction>> {
    const REGIONS: [&str; 4] = ["ashford", "millbrook", "wolfwood", "nowhere"];
    let mut g = Gen::new(seed);
    (0..ticks)
        .map(|_| {
            (0..g.below(4))
                .map(|_| {
                    let ent = 1 + g.below(6);
                    let reg = REGIONS[g.below(4) as usize];
                    if g.below(4) == 0 { spawn(ent, reg) } else { travel(ent, reg) }
                })
                .collect()
        })
        .collect()
}

/// Like [`script`] but with every action kind, weighted towards the auction
/// house (`SellToTrader` is 1 in 26 actions, so items don't all go to the NPCs;
/// `Despawn` 2 in 26, so regions keep spawning; `BuyFromTrader` and `BuyBack`
/// 2 in 26 each): 0..=4
/// actions per tick over entities 1..=6, the sample regions and items plus an
/// unknown one of each, and quantities and prices that are sometimes 0 or too
/// large. Entity `n` starts in region `n % 3` (its home) and mostly lists there
/// and travels back there, so most listings are valid while wandering entities
/// still hit `WrongRegion`. Listing ids are picked among the ids likely handed out
/// so far (or not yet). Many actions are invalid on purpose; enough are valid that trades
/// happen in every region.
pub fn market_script(seed: u64, ticks: usize) -> Vec<Vec<WorldAction>> {
    const REGIONS: [&str; 4] = ["ashford", "millbrook", "wolfwood", "nowhere"];
    const ITEMS: [&str; 6] = ["wolf_pelt", "iron_ingot", "health_potion", "healing_herb", "iron_ore", "unobtainium"];
    let mut g = Gen::new(seed);
    let mut lists = 0u64;
    let (mut sells, mut last_seller) = (0u64, 1u64);
    let mut out = Vec::with_capacity(ticks);
    for t in 0..ticks {
        let mut acts = Vec::new();
        if t == 0 {
            for n in 1..=6 {
                acts.push(spawn(n, REGIONS[(n % 3) as usize]));
            }
        }
        for _ in 0..g.below(5) {
            let ent = 1 + g.below(6);
            let home = REGIONS[(ent % 3) as usize];
            let reg = if g.below(4) == 0 { REGIONS[g.below(4) as usize] } else { home };
            let item = ITEMS[g.below(6) as usize];
            let qty = g.below(6) as u32; // 0..=5
            // About a fifth of the list actions are accepted; the +3 also yields
            // ids that were never handed out.
            let listing = 1 + g.below(lists / 5 + 3);
            let a = match g.below(26) {
                // Now and then a reserved NPC trader id, which must be refused.
                0 => spawn(if g.below(8) == 0 { NPC_ID_BASE + g.below(3) } else { ent }, reg),
                1 => travel(ent, if g.below(2) == 0 { home } else { REGIONS[g.below(4) as usize] }),
                2..=4 => deposit(ent, g.below(600) as i64 - 100),
                5..=7 => grant(ent, item, qty),
                8..=11 => {
                    lists += 1;
                    // Sometimes below the minimum price (2 cents in ashford and millbrook, 1 in wolfwood).
                    list(ent, reg, item, qty, g.below(400) as i64 - 20)
                }
                12 => cancel(ent, listing),
                13 => {
                    sells += 1;
                    last_seller = ent;
                    sell(ent, reg, item, qty)
                }
                // Enemy ids near the ones spawned so far (about one per 10 ticks
                // early on): some alive, some gone, some never spawned.
                14 | 15 => despawn(g.below(t as u64 / 8 + 3)),
                16 | 17 => buy_npc(ent, reg, item, qty),
                // About 1 in 7 sales to traders is accepted: pick one of the last
                // few ids (recent ones are still inside short windows), half the
                // time by the player who tried the latest sale.
                18 | 19 => {
                    let who = if g.below(2) == 0 { last_seller } else { ent };
                    buy_back(who, (sells / 7 + 1).saturating_sub(g.below(3)).max(1), qty)
                }
                _ => buy(ent, listing, qty),
            };
            acts.push(a);
        }
        out.push(acts);
    }
    out
}
