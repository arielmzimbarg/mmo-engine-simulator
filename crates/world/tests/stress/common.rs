//! Shared stress helpers: time budgets, a random generator, worlds, and the
//! money/item bookkeeping used to check conservation at scale.

use game_contracts::{EntityId, ItemId, RegionId};
use game_core::{Fixed, Money, Sim};
use game_world::trader::is_npc;
use game_world::{WorldAction, WorldEvent, WorldSetup, WorldState};
use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::time::{Duration, Instant};

/// The wall clock, for measuring and for time budgets only. The simulation
/// never sees it (the determinism guard in clippy.toml bans it for that).
#[allow(clippy::disallowed_methods)]
pub fn now() -> Instant {
    Instant::now()
}

/// A test's time budget. Loops check `left()` and stop early, reporting how far
/// they got, so the whole stress run stays under its 10-minute cap.
pub struct Budget {
    start: Instant,
    limit: Duration,
}

impl Budget {
    /// `name` is for the reader of the test; the budget itself is `secs` seconds.
    pub fn secs(_name: &'static str, secs: u64) -> Budget {
        Budget { start: now(), limit: Duration::from_secs(secs) }
    }
    pub fn left(&self) -> bool {
        now().duration_since(self.start) < self.limit
    }
}

/// One measurement, printed so stress.sh can collect it: `METRIC test key value`.
pub fn metric(test: &str, key: &str, value: impl std::fmt::Display) {
    eprintln!("METRIC {test} {key} {value}");
}

/// xorshift64*: a test-only generator, independent of game-core's streams.
pub struct Gen(u64);

impl Gen {
    pub fn new(seed: u64) -> Gen {
        Gen(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    pub fn chance(&mut self, per_100: u64) -> bool {
        self.below(100) < per_100
    }
    /// A u32 that is often an edge value.
    pub fn qty(&mut self) -> u32 {
        match self.below(10) {
            0 => 0,
            1 => u32::MAX,
            2 => u32::MAX - self.below(3) as u32,
            3..=6 => 1 + self.below(5) as u32,
            _ => self.next() as u32,
        }
    }
    /// Cents that are often an edge value.
    pub fn cents(&mut self) -> i64 {
        match self.below(10) {
            0 => 0,
            1 => i64::MAX,
            2 => i64::MIN,
            3 => -1 - self.below(100) as i64,
            4..=7 => 1 + self.below(500) as i64,
            _ => self.next() as i64,
        }
    }
}

pub const REGIONS: [&str; 4] = ["ashford", "millbrook", "wolfwood", "nowhere"];
pub const ITEMS: [&str; 9] = [
    "wolf_pelt",
    "iron_ingot",
    "health_potion",
    "healing_herb",
    "iron_ore",
    "iron_sword",
    "leather_armor",
    "pickaxe",
    "unobtainium",
];

pub fn r(s: &str) -> RegionId {
    RegionId::new(s).unwrap()
}
pub fn it(s: &str) -> ItemId {
    ItemId::new(s).unwrap()
}

pub fn sample(seed: u64) -> WorldState {
    <WorldState as Sim>::new(seed, &WorldSetup::sample())
}

/// A busy, mostly valid tick for `players` players: travel, money, items, the
/// auction house, traders and buybacks, despawns. `t` is the tick number.
pub fn busy_tick(g: &mut Gen, players: u64, t: u64, lists: &mut u64, sells: &mut u64, actions: usize) -> Vec<WorldAction> {
    let mut out = Vec::with_capacity(actions);
    for _ in 0..actions {
        let p = EntityId(1 + g.below(players));
        let home = r(REGIONS[(p.0 % 3) as usize]);
        let region = if g.chance(90) { home.clone() } else { r(REGIONS[g.below(4) as usize]) };
        let item = it(ITEMS[g.below(5) as usize]);
        let qty = 1 + g.below(4) as u32;
        let a = match g.below(20) {
            0 => WorldAction::Travel { entity: p, to: if g.chance(50) { home } else { r(REGIONS[g.below(3) as usize]) } },
            1 | 2 => WorldAction::Deposit { entity: p, cents: Money::from_cents(1 + g.below(2_000) as i64) },
            3 | 4 => WorldAction::Grant { entity: p, item, qty },
            5..=8 => {
                *lists += 1;
                WorldAction::List { entity: p, region, item, qty, unit_cents: Money::from_cents(2 + g.below(300) as i64) }
            }
            9 => WorldAction::Cancel { entity: p, listing: 1 + g.below(*lists / 2 + 2) },
            10..=13 => WorldAction::Buy { entity: p, listing: 1 + g.below(*lists / 2 + 2), qty },
            14 => {
                *sells += 1;
                WorldAction::SellToTrader { entity: p, region, item, qty }
            }
            15 | 16 => WorldAction::BuyFromTrader { entity: p, region, item, qty },
            17 => WorldAction::BuyBack { entity: p, buyback: 1 + g.below(*sells / 4 + 2), qty },
            _ => WorldAction::Despawn { enemy: EntityId(game_world::spawn::ENEMY_ID_BASE + g.below(t / 4 + 5)) },
        };
        out.push(a);
    }
    out
}

/// Spawn actions for players `1..=n`, each in its home region.
pub fn spawn_players(n: u64) -> Vec<WorldAction> {
    (1..=n).map(|p| WorldAction::Spawn { entity: EntityId(p), region: r(REGIONS[(p % 3) as usize]) }).collect()
}

/// Money and items that entered or left the world, from accepted actions and
/// the trade events (i128, so the books themselves can't overflow).
#[derive(Default)]
pub struct Books {
    pub money: i128,
    pub items: BTreeMap<ItemId, i128>,
}

impl Books {
    pub fn action_accepted(&mut self, a: &WorldAction) {
        match a {
            WorldAction::Deposit { cents, .. } => self.money += i128::from(cents.cents()),
            WorldAction::Grant { item, qty, .. } => *self.items.entry(item.clone()).or_default() += i128::from(*qty),
            _ => {}
        }
    }
    pub fn events(&mut self, w: &WorldState) {
        for ev in w.events() {
            if let WorldEvent::Trade { buyer, seller, item, qty, unit_cents, tax_cents, .. } = &ev.event {
                let total = i128::from(unit_cents.cents()) * i128::from(*qty);
                if is_npc(*buyer) {
                    self.money += total;
                    *self.items.entry(item.clone()).or_default() -= i128::from(*qty);
                }
                if is_npc(*seller) {
                    self.money -= total - i128::from(tax_cents.cents());
                    *self.items.entry(item.clone()).or_default() += i128::from(*qty);
                }
            }
        }
    }
    /// Panics with a message if the world's money or items don't match the books,
    /// or a wallet is negative, or a count is 0.
    pub fn check(&mut self, w: &WorldState, at: &str) {
        let money: i128 = w.entities.values().map(|e| i128::from(e.wallet.cents())).sum::<i128>()
            + w.regions.values().map(|n| i128::from(n.treasury.cents())).sum::<i128>();
        assert_eq!(money, self.money, "{at}: money not conserved");
        assert!(w.entities.values().all(|e| e.wallet >= Money::ZERO), "{at}: negative wallet");
        let mut items: BTreeMap<ItemId, i128> = BTreeMap::new();
        for e in w.entities.values() {
            for (i, q) in &e.items {
                assert!(*q >= 1, "{at}: zero count stored");
                *items.entry(i.clone()).or_default() += i128::from(*q);
            }
        }
        for l in w.listings.values() {
            assert!(l.qty >= 1, "{at}: empty listing");
            *items.entry(l.item.clone()).or_default() += i128::from(l.qty);
        }
        self.items.retain(|_, q| *q != 0);
        assert_eq!(items, self.items, "{at}: items not conserved");
    }
}

/// Run `f`, turning a panic into `Err(message)`. The panic hook is silenced
/// only while `f` runs (so fuzzing doesn't print thousands of panics) and is
/// restored before returning, so a failing assertion in the test itself still
/// prints its message. (Restoring it from a guard's `Drop` while the test
/// panics would abort the process: `set_hook` panics on a panicking thread.)
pub fn no_panic<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    let old = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    panic::set_hook(old);
    result.map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "non-string panic".into())
    })
}

/// A rate as Fixed from parts per 10 000.
pub fn rate(raw: i64) -> Fixed {
    Fixed::from_raw(raw)
}
