//! Travel logic: building the world from the data set, applying actions,
//! advancing a tick.
//!
//! Order inside one tick `t` (the tick counter is incremented first):
//! 1. **Arrivals**: every entity whose journey has `arrive_tick == t` arrives, in
//!    ascending `EntityId` order, emitting `Moved` at tick `t`. An entity that
//!    arrives can therefore leave again in the same tick.
//! 2. **Actions**, in the order given. `Travel` accepted at tick `t` over a link of
//!    `n` ticks arrives at tick `t + n` (`n >= 1`, so never in the same tick).
//! 3. **Spawns**: regions spawn enemies ([`crate::spawn`]), in region id order.
//!    This is the only step that draws random numbers (`WORLD` stream).
//!
//! Before step 1 the previous tick's events are cleared and the buybacks whose
//! window has ended are removed ([`crate::trader`]); `step` returns the new
//! tick's events ([`crate::events`]).
//!
//! Invalid actions are ignored: they change nothing (no state, no event, no
//! random draw), so the checksum after the tick is the same as if they were
//! absent. [`WorldState::apply`] reports why as a [`Rejection`] for callers and
//! tests; [`WorldState::tick`] drops it.
//!
//! The other actions follow the same rules: setup actions (`Deposit`, `Grant`)
//! are in [`crate::setup`], auction-house actions (`List`, `Cancel`, `Buy`) in
//! [`crate::market`], `SellToTrader`, `BuyFromTrader` and `BuyBack` in
//! [`crate::trader`], `Despawn` in [`crate::spawn`].

use crate::rules::{SetupError, WorldRules, validate_data};
use crate::spawn::is_reserved;
use crate::state::{
    EnemyKind, Entity, Journey, RegionNode, SpawnEntry, WorldAction, WorldEvent, WorldEventRecord, WorldState,
};
use crate::trader::{NPC_ID_BASE, stock_for};
use game_contracts::dataset::DataSet;
use game_contracts::{EntityId, RegionId};
use game_core::{Money, Streams};
use std::collections::BTreeMap;

/// Why an action was ignored. Not state: never stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rejection {
    /// `Spawn` with a reserved id (`>= spawn::ENEMY_ID_BASE`: spawned enemies
    /// and NPC traders).
    ReservedEntity,
    /// `Spawn` with an id that already exists.
    EntityExists,
    /// The entity was never spawned.
    UnknownEntity,
    /// The region is not on the map.
    UnknownRegion,
    /// `Travel` while a journey is in progress; also `List`, `Cancel`, `Buy` and
    /// `SellToTrader` while travelling when the market access is `AtMarket`
    /// (the player has left the market of the region it is still counted in).
    NotIdle,
    /// `Travel` to a region with no link from the current one (including itself).
    NotLinked,
    // Market rejections (see `crate::market`).
    /// A quantity of 0.
    ZeroQty,
    /// `Deposit` of less than 1 cent.
    BadAmount,
    /// `Grant` of an item that is not in the catalog.
    UnknownItem,
    /// `List` or `SellToTrader` of more units than the seller holds.
    NotEnoughItems,
    /// `List` below the region's minimum price (`market::min_unit_price`: the
    /// seller must keep at least 1 cent after the fee); `SellToTrader` when the
    /// trader's offer is below it.
    BelowMinPrice,
    /// `List` whose total (`unit * qty`) is too large for `Money`.
    PriceTooHigh,
    /// `List` or `SellToTrader` on a market other than the seller's current
    /// region; `Cancel` or `Buy` of a listing on another region's market.
    WrongRegion,
    /// `Cancel` or `Buy` of a listing id that is not open.
    UnknownListing,
    /// `Cancel` of someone else's listing; `BuyBack` of another player's sale.
    NotSeller,
    /// `Buy` from one's own listing.
    OwnListing,
    /// `Buy` of more units than the listing has left; `BuyBack` of more units
    /// than the buyback has left.
    ExceedsListed,
    /// `Buy`, `BuyFromTrader` or `BuyBack` costing more than the buyer's wallet holds.
    InsufficientFunds,
    /// A wallet, treasury or item count would overflow.
    Overflow,
    /// `Despawn` of an id that is not a spawned enemy alive.
    UnknownEnemy,
    /// `BuyFromTrader` of an item the region's trader doesn't sell.
    NotForSale,
    /// `BuyBack` of an id that is not open (never made, bought back, or expired).
    UnknownBuyback,
}

impl WorldState {
    /// A fresh world at tick 0 over a loaded data set, with chosen rules. Uses
    /// the regions (links, tax, danger, spawns), the items (ids and values), the
    /// prices (NPC floors) and the enemies (base level, drop table).
    /// Refuses data that breaks what the world relies on
    /// ([`crate::rules::validate_data`]; the contracts loader already enforces
    /// it for loaded files) and out-of-range rules, in that order.
    /// Region `i` (in id order) gets trader `NPC_ID_BASE + i`.
    pub fn from_data_with(seed: u64, data: &DataSet, rules: &WorldRules) -> Result<WorldState, SetupError> {
        validate_data(data)?;
        let market = &rules.market;
        market.validate(|id| data.regions.records.contains_key(id))?;
        rules.spawn.validate()?;
        let regions = (0u64..)
            .zip(data.regions.records.values())
            .map(|(i, r)| {
                let floors = data.prices.records.get(&r.id).map_or_else(BTreeMap::new, |p| {
                    p.prices.iter().map(|e| (e.item.clone(), e.floor_cents)).collect()
                });
                let node = RegionNode {
                    links: r.links.iter().map(|l| (l.to.clone(), l.travel_ticks)).collect(),
                    tax_rate: r.tax_rate,
                    treasury: Money::ZERO,
                    trader: EntityId(NPC_ID_BASE + i),
                    npc_buy_rate: market.npc_rate_for(&r.id),
                    npc_floors: floors,
                    npc_stock: stock_for(data, r),
                    danger: r.danger,
                    spawns: r.spawns.iter().map(|s| SpawnEntry { enemy: s.enemy.clone(), weight: s.weight }).collect(),
                };
                (r.id.clone(), node)
            })
            .collect();
        let bestiary = data
            .enemies
            .records
            .values()
            .map(|e| (e.id.clone(), EnemyKind { level: e.level, drops: e.drops.clone() }))
            .collect();
        Ok(WorldState {
            tick: 0,
            streams: Streams::new(seed),
            regions,
            market_access: market.access,
            buyback_ticks: market.buyback_ticks,
            catalog: data.items.records.values().map(|i| (i.id.clone(), i.value_cents)).collect(),
            entities: BTreeMap::new(),
            listings: BTreeMap::new(),
            next_listing: 1,
            buybacks: BTreeMap::new(),
            next_buyback: 1,
            bestiary,
            spawn_rules: rules.spawn.clone(),
            enemies: BTreeMap::new(),
            next_enemy: 0,
            tick_events: Vec::new(),
        })
    }

    /// Advance one tick: clear the previous tick's events, then arrivals,
    /// `actions` in order (invalid ones ignored) and spawns. Returns this tick's
    /// events (also available from [`WorldState::events`] until the next `step`).
    pub fn step(&mut self, actions: &[WorldAction]) -> &[WorldEventRecord] {
        self.tick = self.tick.checked_add(1).expect("tick overflow");
        self.tick_events.clear();
        self.expire_buybacks();
        self.arrivals();
        for a in actions {
            let _ignored = self.apply(a);
        }
        self.spawn_enemies();
        &self.tick_events
    }

    /// Apply one action at the current tick.
    pub fn apply(&mut self, action: &WorldAction) -> Result<(), Rejection> {
        match action {
            WorldAction::Spawn { entity, region } => {
                if is_reserved(*entity) {
                    return Err(Rejection::ReservedEntity);
                }
                if self.entities.contains_key(entity) {
                    return Err(Rejection::EntityExists);
                }
                if !self.regions.contains_key(region) {
                    return Err(Rejection::UnknownRegion);
                }
                let e = Entity { region: region.clone(), journey: None, wallet: Money::ZERO, items: BTreeMap::new() };
                self.entities.insert(*entity, e);
                Ok(())
            }
            WorldAction::Travel { entity, to } => {
                let e = self.entities.get(entity).ok_or(Rejection::UnknownEntity)?;
                if e.journey.is_some() {
                    return Err(Rejection::NotIdle);
                }
                let ticks = self.travel_ticks(&e.region, to).ok_or(Rejection::NotLinked)?;
                let arrive_tick = self.tick.checked_add(u64::from(ticks)).expect("arrive_tick overflow");
                let e = self.entities.get_mut(entity).expect("checked above");
                e.journey = Some(Journey { to: to.clone(), arrive_tick });
                Ok(())
            }
            WorldAction::Deposit { entity, cents } => self.deposit(*entity, *cents),
            WorldAction::Grant { entity, item, qty } => self.grant(*entity, item, *qty),
            WorldAction::List { entity, region, item, qty, unit_cents } => self.list(*entity, region, item, *qty, *unit_cents),
            WorldAction::Cancel { entity, listing } => self.cancel(*entity, *listing),
            WorldAction::Buy { entity, listing, qty } => self.buy(*entity, *listing, *qty),
            WorldAction::SellToTrader { entity, region, item, qty } => self.sell_to_trader(*entity, region, item, *qty),
            WorldAction::Despawn { enemy } => self.despawn(*enemy),
            WorldAction::BuyFromTrader { entity, region, item, qty } => self.buy_from_trader(*entity, region, item, *qty),
            WorldAction::BuyBack { entity, buyback, qty } => self.buy_back(*entity, *buyback, *qty),
        }
    }

    /// Travel time of the direct link `from -> to`, if there is one.
    pub fn travel_ticks(&self, from: &RegionId, to: &RegionId) -> Option<u32> {
        self.regions.get(from)?.links.get(to).copied()
    }

    /// Finish every journey due this tick, in entity id order.
    fn arrivals(&mut self) {
        let tick = self.tick;
        let mut moved = Vec::new();
        for (id, e) in self.entities.iter_mut() {
            if e.journey.as_ref().is_some_and(|j| j.arrive_tick == tick) {
                let j = e.journey.take().expect("checked");
                let from = std::mem::replace(&mut e.region, j.to.clone());
                moved.push(WorldEvent::Moved { entity: *id, from, to: j.to });
            }
        }
        for event in moved {
            self.emit(event);
        }
    }

    /// Ids of entities currently travelling, ascending.
    pub fn travelling(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.entities.iter().filter(|(_, e)| e.journey.is_some()).map(|(id, _)| *id)
    }
}
