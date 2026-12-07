//! Independent check: a naive step-by-step simulator (per-entity countdown,
//! links found by scanning the contract `Region` list, markets as flat lists,
//! money in i128 with explicit range checks, fees, minimum prices, NPC offers
//! and floors computed with plain integer arithmetic, spawning re-implemented
//! from the rules in the `spawn` docs on its own copy of the WORLD stream)
//! against `WorldState` over random action scripts, under default and custom rules.

use crate::common::{market_script, script};
use game_contracts::dataset::DataSet;
use game_contracts::{EnemyId, EntityId, Item, ItemId, ItemKind, Region, RegionId};
use game_core::fixed::SCALE;
use game_core::{Fixed, Rng, Sim, StreamId};
use game_world::WorldSetup;
use game_world::sim::sample_data;
use game_world::{MarketAccess, MarketRules, SpawnRules, WorldAction, WorldEvent, WorldRules, WorldState};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Debug)]
struct Naive {
    region: RegionId,
    /// (destination, ticks still to go)
    trip: Option<(RegionId, u32)>,
    wallet: i128,
    /// (item, count), count >= 1, any order.
    items: Vec<(ItemId, u64)>,
}

impl Naive {
    fn count(&self, item: &ItemId) -> u64 {
        self.items.iter().find(|(i, _)| i == item).map_or(0, |(_, q)| *q)
    }
    fn set(&mut self, item: &ItemId, qty: u64) {
        self.items.retain(|(i, _)| i != item);
        if qty > 0 {
            self.items.push((item.clone(), qty));
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
struct NaiveListing {
    id: u64,
    seller: EntityId,
    region: RegionId,
    item: ItemId,
    qty: u64,
    unit: i128,
}

#[derive(Clone, PartialEq, Debug)]
enum Ev {
    Moved(u64, EntityId, RegionId, RegionId),
    /// tick, region, seller, buyer, item, qty, unit, tax
    Trade(u64, RegionId, EntityId, EntityId, ItemId, u64, i128, i128),
    /// tick, enemy, kind, region, level
    Spawned(u64, EntityId, EnemyId, RegionId, u32),
    /// tick, enemy, region
    Despawned(u64, EntityId, RegionId),
}

/// A spawned enemy: (id, kind, region, level, drop rate raw, tick spawned).
type NaiveEnemy = (EntityId, EnemyId, RegionId, u32, i64, u64);

struct Reference {
    tick: u64,
    map: Vec<Region>,
    items: Vec<Item>,
    /// Travellers may trade (`MarketAccess::InRegion`).
    in_region: bool,
    /// NPC buy rate per region (raw 1/10 000).
    npc_rate: Vec<(RegionId, i128)>,
    ents: Vec<(EntityId, Naive)>,
    listings: Vec<NaiveListing>,
    listed: u64,
    /// (region, tax collected)
    treasury: Vec<(RegionId, i128)>,
    events: Vec<Ev>,
    data: DataSet,
    spawn: SpawnRules,
    /// Own copy of the WORLD stream, only used by the spawn step.
    rng: Rng,
    enemies: Vec<NaiveEnemy>,
    spawned: u64,
    buyback_ticks: u64,
    buybacks: Vec<NaiveBuyback>,
    buyback_ids: u64,
    /// Activity counters, so weak scripts can't pass silently.
    bought_back: u32,
    expired: u32,
    bought_from_traders: u32,
}

/// A sale to a trader the player can still buy back.
#[derive(Clone, PartialEq, Debug)]
struct NaiveBuyback {
    id: u64,
    player: EntityId,
    region: RegionId,
    item: ItemId,
    qty: u64,
    unit: i128,
    sold_tick: u64,
}

const MONEY_MAX: i128 = i64::MAX as i128;
const COUNT_MAX: u64 = u32::MAX as u64;
const NPC_FIRST: u64 = 1 << 63;
const ENEMY_FIRST: u64 = 1 << 62;

/// `x * raw / 10 000` rounded half up (x, raw >= 0).
fn times_rate(x: i128, raw: i128) -> i128 {
    let scale = i128::from(SCALE);
    (x * raw + scale / 2) / scale
}

impl Reference {
    fn ent(&mut self, id: &EntityId) -> Option<&mut Naive> {
        self.ents.iter_mut().find(|(i, _)| i == id).map(|(_, n)| n)
    }

    fn tax_raw(&self, region: &RegionId) -> i128 {
        i128::from(self.map.iter().find(|r| &r.id == region).unwrap().tax_rate.raw())
    }

    /// The fee on a sale of `total`: none at rate 0, else the rate share
    /// rounded, at least 1 cent.
    fn fee(&self, region: &RegionId, total: i128) -> i128 {
        let raw = self.tax_raw(region);
        if raw == 0 { 0 } else { times_rate(total, raw).max(1) }
    }

    /// Selling one unit at `unit` leaves the seller at least 1 cent.
    fn price_ok(&self, region: &RegionId, unit: i128) -> bool {
        unit - self.fee(region, unit) >= 1
    }

    fn can_trade(&self, n: &Naive) -> bool {
        self.in_region || n.trip.is_none()
    }

    /// The trader's id: NPC_FIRST + position of the region in id order.
    fn trader(&self, region: &RegionId) -> EntityId {
        let mut ids: Vec<&RegionId> = self.map.iter().map(|r| &r.id).collect();
        ids.sort();
        EntityId(NPC_FIRST + ids.iter().position(|r| *r == region).unwrap() as u64)
    }

    fn step(&mut self, actions: &[WorldAction]) {
        self.tick += 1;
        self.ents.sort_by_key(|(id, _)| *id);
        for (id, n) in self.ents.iter_mut() {
            if let Some((to, left)) = n.trip.as_mut() {
                *left -= 1;
                if *left == 0 {
                    let to = to.clone();
                    self.events.push(Ev::Moved(self.tick, *id, n.region.clone(), to.clone()));
                    n.region = to;
                    n.trip = None;
                }
            }
        }
        let tick = self.tick;
        let window = self.buyback_ticks;
        let before = self.buybacks.len();
        self.buybacks.retain(|b| tick < b.sold_tick + window);
        self.expired += (before - self.buybacks.len()) as u32;
        for a in actions {
            self.act(a);
        }
        self.spawn_step();
    }

    /// Spawning, straight from the rules in the `spawn` module docs.
    fn spawn_step(&mut self) {
        let mut regions: Vec<Region> = self.map.clone();
        regions.sort_by(|a, b| a.id.cmp(&b.id));
        for r in regions {
            if r.danger == 0 || r.spawns.is_empty() {
                continue;
            }
            let d = i64::from(r.danger);
            let cap = r.danger * self.spawn.alive_per_danger;
            let alive = self.enemies.iter().filter(|e| e.2 == r.id).count() as u32;
            if alive >= cap {
                continue;
            }
            // danger * chance: an integer times a Fixed is exact in raw units.
            if !self.rng.chance(Fixed::from_raw(d * self.spawn.chance_per_danger.raw())) {
                continue;
            }
            let weights: Vec<u32> = r.spawns.iter().map(|s| s.weight).collect();
            let pick = self.rng.weighted(&weights).unwrap();
            let max_bonus = d * self.spawn.level_bonus_per_danger.raw() / SCALE;
            let bonus = self.rng.range_inclusive(0, max_bonus) as u32;
            let kind = r.spawns[pick].enemy.clone();
            let level = self.data.enemies.records[&kind].level + bonus;
            let drop = SCALE + i64::from(bonus) * self.spawn.drop_rate_per_level.raw();
            let id = EntityId(ENEMY_FIRST + self.spawned);
            self.spawned += 1;
            self.enemies.push((id, kind.clone(), r.id.clone(), level, drop, self.tick));
            self.events.push(Ev::Spawned(self.tick, id, kind, r.id.clone(), level));
        }
    }

    /// The trader's offer: none without a trader (rate 0), else the rate share
    /// of the value, raised to the region's floor from prices.txt if below it.
    fn offer(&self, region: &RegionId, value: i128, item: &ItemId) -> i128 {
        let rate = self.npc_rate.iter().find(|(r, _)| r == region).unwrap().1;
        if rate == 0 {
            return 0;
        }
        let share = times_rate(value, rate);
        let floor = self.data.prices.records.get(region).and_then(|p| p.prices.iter().find(|e| &e.item == item));
        let offer = floor.map_or(share, |f| share.max(i128::from(f.floor_cents.cents())));
        // Never more than the trader sells it for.
        self.stock_price(region, item).map_or(offer, |p| offer.min(p))
    }

    /// What the trader sells `item` for: the region's prices.txt entry, if the
    /// item is a material or a consumable and the price leaves the trader 1 cent.
    fn stock_price(&self, region: &RegionId, item: &ItemId) -> Option<i128> {
        let entry = self.data.prices.records.get(region)?.prices.iter().find(|e| &e.item == item)?;
        let kind = self.data.items.records.get(item)?.kind;
        let basic = kind == ItemKind::Material || kind == ItemKind::Consumable;
        let price = i128::from(entry.base_cents.cents());
        (basic && self.price_ok(region, price)).then_some(price)
    }

    fn act(&mut self, a: &WorldAction) {
        match a {
            WorldAction::Spawn { entity, region } => {
                let exists = self.ents.iter().any(|(id, _)| id == entity);
                let known = self.map.iter().any(|r| &r.id == region);
                if !exists && known && entity.0 < ENEMY_FIRST {
                    let n = Naive { region: region.clone(), trip: None, wallet: 0, items: Vec::new() };
                    self.ents.push((*entity, n));
                }
            }
            WorldAction::Travel { entity, to } => {
                let map = self.map.clone();
                let Some(n) = self.ent(entity) else { return };
                if n.trip.is_some() {
                    return;
                }
                let here = map.iter().find(|r| r.id == n.region).unwrap();
                if let Some(l) = here.links.iter().find(|l| &l.to == to) {
                    n.trip = Some((to.clone(), l.travel_ticks));
                }
            }
            WorldAction::Deposit { entity, cents } => {
                let Some(n) = self.ent(entity) else { return };
                let c = i128::from(cents.cents());
                if c >= 1 && n.wallet + c <= MONEY_MAX {
                    n.wallet += c;
                }
            }
            WorldAction::Grant { entity, item, qty } => {
                let known = self.items.iter().any(|i| &i.id == item);
                let Some(n) = self.ent(entity) else { return };
                let q = n.count(item) + u64::from(*qty);
                if known && *qty >= 1 && q <= COUNT_MAX {
                    n.set(item, q);
                }
            }
            WorldAction::List { entity, region, item, qty, unit_cents } => {
                let Some(n) = self.ents.iter().find(|(i, _)| i == entity).map(|(_, n)| n.clone()) else { return };
                let unit = i128::from(unit_cents.cents());
                let qty = u64::from(*qty);
                let ok = self.can_trade(&n)
                    && &n.region == region
                    && qty >= 1
                    && self.price_ok(region, unit)
                    && unit * i128::from(qty) <= MONEY_MAX
                    && n.count(item) >= qty;
                let n = self.ent(entity).unwrap();
                if ok {
                    let left = n.count(item) - qty;
                    n.set(item, left);
                    self.listed += 1;
                    let l = NaiveListing { id: self.listed, seller: *entity, region: region.clone(), item: item.clone(), qty, unit };
                    self.listings.push(l);
                }
            }
            WorldAction::Cancel { entity, listing } => {
                let Some(pos) = self.listings.iter().position(|l| l.id == *listing) else { return };
                let l = self.listings[pos].clone();
                let in_region = self.in_region;
                let Some(n) = self.ent(entity) else { return };
                let back = n.count(&l.item) + l.qty;
                if l.seller == *entity && (in_region || n.trip.is_none()) && n.region == l.region && back <= COUNT_MAX {
                    n.set(&l.item, back);
                    self.listings.remove(pos);
                }
            }
            WorldAction::Buy { entity, listing, qty } => {
                let Some(pos) = self.listings.iter().position(|l| l.id == *listing) else { return };
                let l = self.listings[pos].clone();
                let qty = u64::from(*qty);
                let total = l.unit * i128::from(qty);
                let tax = self.fee(&l.region, total);
                let treasury = self.treasury.iter().find(|(r, _)| *r == l.region).map_or(0, |(_, t)| *t);
                let seller_wallet = self.ents.iter().find(|(id, _)| *id == l.seller).unwrap().1.wallet;
                let in_region = self.in_region;
                let Some(b) = self.ent(entity) else { return };
                let ok = (in_region || b.trip.is_none())
                    && b.region == l.region
                    && l.seller != *entity
                    && qty >= 1
                    && qty <= l.qty
                    && b.wallet >= total
                    && treasury + tax <= MONEY_MAX
                    && b.count(&l.item) + qty <= COUNT_MAX
                    && seller_wallet + (total - tax) <= MONEY_MAX;
                if !ok {
                    return;
                }
                b.wallet -= total;
                let have = b.count(&l.item);
                b.set(&l.item, have + qty);
                self.ent(&l.seller).unwrap().wallet += total - tax;
                self.treasury.retain(|(r, _)| *r != l.region);
                self.treasury.push((l.region.clone(), treasury + tax));
                self.listings[pos].qty -= qty;
                if self.listings[pos].qty == 0 {
                    self.listings.remove(pos);
                }
                self.events.push(Ev::Trade(self.tick, l.region, l.seller, *entity, l.item, qty, l.unit, tax));
            }
            WorldAction::SellToTrader { entity, region, item, qty } => {
                let Some(n) = self.ents.iter().find(|(i, _)| i == entity).map(|(_, n)| n.clone()) else { return };
                let qty = u64::from(*qty);
                let Some(value) = self.items.iter().find(|i| &i.id == item).map(|i| i128::from(i.value_cents.cents()))
                else {
                    return; // never held, so never sellable
                };
                if !self.npc_rate.iter().any(|(r, _)| r == region) {
                    return;
                }
                let offer = self.offer(region, value, item);
                let total = offer * i128::from(qty);
                let treasury = self.treasury.iter().find(|(r, _)| r == region).map_or(0, |(_, t)| *t);
                let ok = self.can_trade(&n)
                    && &n.region == region
                    && qty >= 1
                    && n.count(item) >= qty
                    && self.price_ok(region, offer)
                    && total <= MONEY_MAX;
                if !ok {
                    return;
                }
                let tax = self.fee(region, total);
                if n.wallet + total - tax > MONEY_MAX || treasury + tax > MONEY_MAX {
                    return;
                }
                let trader = self.trader(region);
                let n = self.ent(entity).unwrap();
                n.wallet += total - tax;
                let left = n.count(item) - qty;
                n.set(item, left);
                self.treasury.retain(|(r, _)| r != region);
                self.treasury.push((region.clone(), treasury + tax));
                if self.buyback_ticks > 0 {
                    self.buyback_ids += 1;
                    self.buybacks.push(NaiveBuyback {
                        id: self.buyback_ids,
                        player: *entity,
                        region: region.clone(),
                        item: item.clone(),
                        qty,
                        unit: offer,
                        sold_tick: self.tick,
                    });
                }
                self.events.push(Ev::Trade(self.tick, region.clone(), *entity, trader, item.clone(), qty, offer, tax));
            }
            WorldAction::BuyFromTrader { entity, region, item, qty } => {
                let Some(n) = self.ents.iter().find(|(i, _)| i == entity).map(|(_, n)| n.clone()) else { return };
                let qty = u64::from(*qty);
                let ok = self.can_trade(&n) && &n.region == region && qty >= 1;
                let Some(price) = self.stock_price(region, item).filter(|_| ok) else { return };
                let total = price * i128::from(qty);
                let tax = self.fee(region, total);
                let treasury = self.treasury.iter().find(|(r, _)| r == region).map_or(0, |(_, t)| *t);
                if n.wallet < total || n.count(item) + qty > COUNT_MAX || treasury + tax > MONEY_MAX {
                    return;
                }
                let trader = self.trader(region);
                let n = self.ent(entity).unwrap();
                n.wallet -= total;
                let have = n.count(item) + qty;
                n.set(item, have);
                self.treasury.retain(|(r, _)| r != region);
                self.treasury.push((region.clone(), treasury + tax));
                self.bought_from_traders += 1;
                self.events.push(Ev::Trade(self.tick, region.clone(), trader, *entity, item.clone(), qty, price, tax));
            }
            WorldAction::BuyBack { entity, buyback, qty } => {
                let tick = self.tick;
                let window = self.buyback_ticks;
                let Some(pos) = self.buybacks.iter().position(|b| b.id == *buyback && tick < b.sold_tick + window)
                else {
                    return;
                };
                let b = self.buybacks[pos].clone();
                let Some(n) = self.ents.iter().find(|(i, _)| i == entity).map(|(_, n)| n.clone()) else { return };
                let qty = u64::from(*qty);
                let total = b.unit * i128::from(qty);
                let ok = b.player == *entity
                    && self.can_trade(&n)
                    && n.region == b.region
                    && qty >= 1
                    && qty <= b.qty
                    && n.wallet >= total
                    && n.count(&b.item) + qty <= COUNT_MAX;
                if !ok {
                    return;
                }
                let trader = self.trader(&b.region);
                let n = self.ent(entity).unwrap();
                n.wallet -= total;
                let have = n.count(&b.item) + qty;
                n.set(&b.item, have);
                self.buybacks[pos].qty -= qty;
                if self.buybacks[pos].qty == 0 {
                    self.buybacks.remove(pos);
                }
                self.bought_back += 1;
                self.events.push(Ev::Trade(self.tick, b.region, trader, *entity, b.item, qty, b.unit, 0));
            }
            WorldAction::Despawn { enemy } => {
                if let Some(pos) = self.enemies.iter().position(|e| e.0 == *enemy) {
                    let e = self.enemies.remove(pos);
                    self.events.push(Ev::Despawned(self.tick, e.0, e.2));
                }
            }
        }
    }
}

type EntView = (EntityId, RegionId, Option<RegionId>, i128, Vec<(ItemId, u64)>);

fn compare(seed: u64, actions: &[Vec<WorldAction>]) -> Vec<Ev> {
    compare_with(seed, actions, &WorldRules::default()).0
}

/// What the naive simulator counted: (trader sales from stock, buybacks, expired buybacks).
type Counted = (u32, u32, u32);

fn compare_with(seed: u64, actions: &[Vec<WorldAction>], world_rules: &WorldRules) -> (Vec<Ev>, Counted) {
    let data = sample_data();
    let rules = &world_rules.market;
    let mut real = WorldState::from_data_with(seed, &data, world_rules).unwrap();
    if *world_rules == WorldRules::default() {
        assert_eq!(real, <WorldState as Sim>::new(seed, &WorldSetup::sample()));
    }
    let mut naive = Reference {
        tick: 0,
        map: data.regions.records.values().cloned().collect(),
        items: data.items.records.values().cloned().collect(),
        in_region: rules.access == MarketAccess::InRegion,
        npc_rate: data
            .regions
            .records
            .keys()
            .map(|r| (r.clone(), i128::from(rules.npc_buy_rates.get(r).unwrap_or(&rules.npc_buy_rate).raw())))
            .collect(),
        ents: Vec::new(),
        listings: Vec::new(),
        listed: 0,
        treasury: Vec::new(),
        events: Vec::new(),
        data: data.clone(),
        spawn: world_rules.spawn.clone(),
        rng: Rng::for_stream(seed, StreamId::WORLD),
        enemies: Vec::new(),
        spawned: 0,
        buyback_ticks: rules.buyback_ticks,
        buybacks: Vec::new(),
        buyback_ids: 0,
        bought_back: 0,
        expired: 0,
        bought_from_traders: 0,
    };
    let mut real_log = Vec::new();
    for (i, acts) in actions.iter().enumerate() {
        // Like a game: read this tick's events from `step` and keep them.
        let tick_events = real.step(acts).to_vec();
        assert!(tick_events.iter().all(|r| r.tick == real.tick), "only this tick's events");
        assert_eq!(real.events(), &tick_events[..]);
        real_log.extend(tick_events);
        naive.step(acts);
        let t = i + 1;
        assert_eq!(real.tick, naive.tick);

        let mut ents = naive.ents.clone();
        ents.sort_by_key(|(id, _)| *id);
        let naive_ents: Vec<EntView> = ents
            .into_iter()
            .map(|(id, n)| {
                let mut items = n.items;
                items.sort();
                (id, n.region, n.trip.map(|(to, _)| to), n.wallet, items)
            })
            .collect();
        let real_ents: Vec<EntView> = real
            .entities
            .iter()
            .map(|(id, e)| {
                let items = e.items.iter().map(|(i, q)| (i.clone(), u64::from(*q))).collect();
                (*id, e.region.clone(), e.journey.as_ref().map(|j| j.to.clone()), i128::from(e.wallet.cents()), items)
            })
            .collect();
        assert_eq!(real_ents, naive_ents, "seed {seed} tick {t}");

        let real_listings: Vec<NaiveListing> = real
            .listings
            .iter()
            .map(|(id, l)| NaiveListing {
                id: *id,
                seller: l.seller,
                region: l.region.clone(),
                item: l.item.clone(),
                qty: u64::from(l.qty),
                unit: i128::from(l.unit_cents.cents()),
            })
            .collect();
        let mut naive_listings = naive.listings.clone();
        naive_listings.sort_by_key(|l| l.id);
        assert_eq!(real_listings, naive_listings, "seed {seed} tick {t}");
        assert_eq!(real.next_listing, naive.listed + 1);

        for (region, node) in &real.regions {
            let collected = naive.treasury.iter().find(|(r, _)| r == region).map_or(0, |(_, c)| *c);
            assert_eq!(i128::from(node.treasury.cents()), collected, "seed {seed} tick {t} {region}");
        }

        let real_events: Vec<Ev> = real_log
            .iter()
            .map(|r| match &r.event {
                WorldEvent::Moved { entity, from, to } => Ev::Moved(r.tick, *entity, from.clone(), to.clone()),
                WorldEvent::Trade { region, seller, buyer, item, qty, unit_cents, tax_cents } => Ev::Trade(
                    r.tick,
                    region.clone(),
                    *seller,
                    *buyer,
                    item.clone(),
                    u64::from(*qty),
                    i128::from(unit_cents.cents()),
                    i128::from(tax_cents.cents()),
                ),
                WorldEvent::EnemySpawned { enemy, kind, region, level } => {
                    Ev::Spawned(r.tick, *enemy, kind.clone(), region.clone(), *level)
                }
                WorldEvent::EnemyDespawned { enemy, region } => Ev::Despawned(r.tick, *enemy, region.clone()),
            })
            .collect();
        assert_eq!(real_events, naive.events, "seed {seed} tick {t}");

        let real_enemies: Vec<NaiveEnemy> = real
            .enemies
            .iter()
            .map(|(id, e)| (*id, e.kind.clone(), e.region.clone(), e.level, e.drop_rate.raw(), e.spawned))
            .collect();
        let mut naive_enemies = naive.enemies.clone();
        naive_enemies.sort_by_key(|e| e.0);
        assert_eq!(real_enemies, naive_enemies, "seed {seed} tick {t}");
        assert_eq!(real.next_enemy, naive.spawned);

        let real_buybacks: Vec<NaiveBuyback> = real
            .buybacks
            .iter()
            .map(|(id, b)| NaiveBuyback {
                id: *id,
                player: b.player,
                region: b.region.clone(),
                item: b.item.clone(),
                qty: u64::from(b.qty),
                unit: i128::from(b.unit_cents.cents()),
                sold_tick: b.expires - naive.buyback_ticks,
            })
            .collect();
        assert_eq!(real_buybacks, naive.buybacks, "seed {seed} tick {t}");
        assert_eq!(real.next_buyback, naive.buyback_ids + 1);
    }
    (naive.events, (naive.bought_from_traders, naive.bought_back, naive.expired))
}

#[test]
fn matches_naive_simulator_on_random_scripts() {
    for seed in 1..=40 {
        let events = compare(seed, &script(seed, 200));
        let moves = events.iter().filter(|e| matches!(e, Ev::Moved(..))).count();
        assert!(moves > 0, "script too weak: seed {seed} produced no moves");
    }
}

/// Activity seen over 40 seeds of `market_script`, so a weak script can't pass silently.
#[derive(Default, Debug)]
struct Seen {
    trades: u32,
    /// Sales to traders.
    npc_sales: u32,
    /// Sales by traders, from stock.
    from_stock: u32,
    bought_back: u32,
    expired: u32,
    fees_above_min: u32,
    fee_free: u32,
    moves: u32,
    spawns: u32,
    despawns: u32,
}

/// `expiry`: the rules' buyback window is short enough that buybacks must expire.
fn market_run(rules: &WorldRules, expiry: bool) -> Seen {
    let mut seen = Seen::default();
    for seed in 1..=40 {
        let (events, (from_stock, bought_back, expired)) = compare_with(seed, &market_script(seed, 300), rules);
        seen.from_stock += from_stock;
        seen.bought_back += bought_back;
        seen.expired += expired;
        for ev in events {
            match ev {
                Ev::Moved(..) => seen.moves += 1,
                Ev::Trade(_, _, seller, buyer, _, _, _, tax) => {
                    if buyer.0 >= NPC_FIRST {
                        seen.npc_sales += 1
                    } else if seller.0 < NPC_FIRST {
                        seen.trades += 1
                    }
                    seen.fees_above_min += u32::from(tax > 1);
                    seen.fee_free += u32::from(tax == 0);
                }
                Ev::Spawned(..) => seen.spawns += 1,
                Ev::Despawned(..) => seen.despawns += 1,
            }
        }
    }
    let s = &seen;
    let strong = s.trades > 100
        && s.npc_sales > 20
        && s.fees_above_min > 20
        && s.fee_free > 10
        && s.moves > 20
        && s.spawns > 200
        && s.despawns > 50
        && s.from_stock > 100
        && s.bought_back >= 5
        && (!expiry || s.expired > 20);
    assert!(strong, "script too weak: {seen:?}");
    seen
}

#[test]
fn matches_naive_simulator_on_random_market_scripts() {
    market_run(&WorldRules::default(), false);
}

#[test]
fn matches_naive_simulator_with_custom_rules() {
    let rules = WorldRules {
        market: MarketRules {
            access: MarketAccess::InRegion,
            npc_buy_rate: Fixed::from_raw(5_000),
            npc_buy_rates: BTreeMap::from([(RegionId::new("wolfwood").unwrap(), Fixed::from_raw(7_000))]),
            // Short, so buybacks expire during the 300-tick scripts.
            buyback_ticks: 12,
        },
        spawn: SpawnRules {
            alive_per_danger: 2,
            chance_per_danger: Fixed::from_raw(1_500),
            level_bonus_per_danger: Fixed::from_raw(12_500),
            drop_rate_per_level: Fixed::from_raw(2_500),
        },
    };
    market_run(&rules, true);
}
