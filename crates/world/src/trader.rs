//! NPC traders: one per region. A trader buys any catalog item from players,
//! sells basic materials and potions from an unlimited stock, and lets a player
//! buy back what that player sold it, for a while.
//!
//! # Buying from players (`SellToTrader`)
//!
//! A region's trader buys any catalog item at a fixed share of the item's
//! **reference value** (`value_cents` in `items.txt`), never at the auction-house
//! price, never below the item's floor in the region's `prices.txt` record, and
//! never above what the trader itself sells the item for:
//!
//! ```text
//! offer = min(max(value_cents * npc_buy_rate, floor_cents), stock price)
//! ```
//!
//! The product is rounded to the cent (ties away from zero). Items without a
//! `prices.txt` entry in that region have no floor; items the trader doesn't
//! stock have no cap. The rate is per region, 60% by default and set with
//! [`crate::market::MarketRules`] (0.5..=0.7 is the intended band). A rate of 0
//! means the region's trader buys nothing: the offer is 0 and the floor does not
//! apply. The cap stops a loop that would create money: buying an item from the
//! trader and selling it straight back at a higher price (possible with a high
//! rate, e.g. ashford sells iron ingots at 85 while their value is 90).
//!
//! Because a player can always sell to the trader at that price, auction-house
//! prices don't stay far below it: the trader is the price floor that keeps the
//! market near an item's average value.
//!
//! - `region` must be the region the seller is in (the same rule as `List`),
//!   and the seller must be allowed to use the market ([`crate::state::MarketAccess`]).
//! - The trader pays `offer * qty`. It is an ordinary sale: the seller pays the
//!   region's fee ([`crate::market::fee`]) out of it, the treasury receives the
//!   fee, and a `Trade` event is logged with the trader as the buyer.
//! - An offer below the region's minimum price ([`crate::market::min_unit_price`])
//!   is refused (`BelowMinPrice`), e.g. for items worth almost nothing without a
//!   floor, or when the rate is 0.
//! - The trader has unlimited money. What it buys leaves the world: it is never
//!   sold to anyone else, and after the buyback window nobody can get it back.
//! - When the buyback window is above 0, the sale becomes a [`Buyback`] for
//!   that player (see below).
//!
//! Rejections, in check order: `UnknownEntity`, `NotIdle` (travelling, under
//! `AtMarket`), `WrongRegion`, `ZeroQty`, `NotEnoughItems`, `BelowMinPrice`,
//! `Overflow`.
//!
//! # Selling to players (`BuyFromTrader`)
//!
//! A trader sells **basic materials and potions**: the items of kind `material`
//! or `consumable` that its region's `prices.txt` record lists, at their
//! `base_cents` (which the contracts keep at or below `ceiling_cents`, the most
//! an NPC may ask). The stock is unlimited. Weapons, armor and tools are not
//! sold, nor is anything the trader bought. A region without a `prices.txt`
//! record (wolfwood in the sample) has a trader that sells nothing. Items
//! priced below the region's minimum price are not stocked.
//!
//! Sample stock: ashford iron_ore 20, iron_ingot 85, health_potion 150;
//! millbrook iron_ingot 100, health_potion 120, wolf_pelt 70.
//!
//! The buyer pays `price * qty`. It is an ordinary sale with the trader as the
//! seller: the trader pays the region's fee out of it, so the treasury receives
//! the fee and the rest leaves the world. A `Trade` event is logged with the
//! trader as the seller.
//!
//! Rejections, in check order: `UnknownEntity`, `NotIdle` (travelling, under
//! `AtMarket`), `WrongRegion`, `ZeroQty`, `NotForSale`, `InsufficientFunds`,
//! `Overflow`.
//!
//! # Buying back (`BuyBack`)
//!
//! The trader keeps what a player sold it, for that player only, for
//! `MarketRules::buyback_ticks` ticks ([`crate::market::DEFAULT_BUYBACK_TICKS`]:
//! 1440, which is 24 hours at one tick per minute). Until then the player can
//! buy any part of it back **at the unit price the trader paid**, with no fee.
//! The fee the player paid when selling is not refunded, so selling and buying
//! back costs exactly that fee. Each sale is one [`Buyback`] in
//! [`WorldState::buybacks`] with its own id. A sale at tick `t` can be bought
//! back in ticks `t` to `t + buyback_ticks - 1`; at the start of tick
//! `t + buyback_ticks` it is removed, and the items are gone for good. A
//! `Trade` event is logged with the trader as the seller and a fee of 0.
//!
//! Rejections, in check order: `UnknownEntity`, `UnknownBuyback` (no such id,
//! or expired), `NotSeller` (another player's sale), `NotIdle` (travelling,
//! under `AtMarket`), `WrongRegion` (not at that trader), `ZeroQty`,
//! `ExceedsListed` (more than is left), `InsufficientFunds`, `Overflow`.
//!
//! # Trader ids
//!
//! A trade event needs a buyer or seller id, so each trader has an [`EntityId`]
//! from a reserved range: the trader of the `i`-th region in id order is
//! `NPC_ID_BASE + i` (sample map: ashford `NPC_ID_BASE`, millbrook `+ 1`,
//! wolfwood `+ 2`). `Spawn` rejects every reserved id (`ReservedEntity`; the
//! range also holds spawned enemies, see [`crate::spawn::ENEMY_ID_BASE`]), so a
//! trader id never belongs to a player. Adding a region to the map renumbers the
//! traders of the regions after it.

use crate::market::{held, min_unit_price, set_held};
use crate::state::{Buyback, WorldEvent, WorldState};
use crate::travel::Rejection;
use game_contracts::dataset::DataSet;
use game_contracts::{EntityId, ItemId, ItemKind, Region, RegionId};
use game_core::{Fixed, Money};
use std::collections::BTreeMap;

/// First reserved NPC entity id (2^63). Ids from here up are never spawned.
pub const NPC_ID_BASE: u64 = 1 << 63;

/// Whether `id` is in the reserved NPC range.
pub fn is_npc(id: EntityId) -> bool {
    id.0 >= NPC_ID_BASE
}

/// What `region`'s trader sells and for how much (see the module docs): its
/// `prices.txt` items of kind material or consumable, at `base_cents`, if at
/// least the region's minimum price.
pub(crate) fn stock_for(data: &DataSet, region: &Region) -> BTreeMap<ItemId, Money> {
    let Some(prices) = data.prices.records.get(&region.id) else {
        return BTreeMap::new();
    };
    let min = min_unit_price(region.tax_rate);
    prices
        .prices
        .iter()
        .filter(|p| {
            data.items.records.get(&p.item).is_some_and(|i| matches!(i.kind, ItemKind::Material | ItemKind::Consumable))
        })
        .filter(|p| min.is_some_and(|min| p.base_cents >= min))
        .map(|p| (p.item.clone(), p.base_cents))
        .collect()
}

impl WorldState {
    /// What `region`'s trader pays for one unit of `item` (before the fee):
    /// `min(max(value * rate, floor), stock price)`, or 0 when the rate is 0.
    /// `None` for an unknown region or item.
    pub fn npc_offer(&self, region: &RegionId, item: &ItemId) -> Option<Money> {
        let node = self.regions.get(region)?;
        let value = self.catalog.get(item)?;
        if node.npc_buy_rate == Fixed::ZERO {
            return Some(Money::ZERO);
        }
        let share = value.mul_fixed(node.npc_buy_rate)?;
        let offer = node.npc_floors.get(item).map_or(share, |floor| share.max(*floor));
        Some(node.npc_stock.get(item).map_or(offer, |price| offer.min(*price)))
    }

    /// What `region`'s trader sells `item` for, if it sells it.
    pub fn npc_price(&self, region: &RegionId, item: &ItemId) -> Option<Money> {
        self.regions.get(region)?.npc_stock.get(item).copied()
    }

    /// `player`'s open buybacks, by ascending id.
    pub fn buybacks_of(&self, player: EntityId) -> impl Iterator<Item = (u64, &Buyback)> + '_ {
        self.buybacks.iter().filter(move |(_, b)| b.player == player).map(|(id, b)| (*id, b))
    }

    /// `SellToTrader` (see the module docs).
    pub(crate) fn sell_to_trader(
        &mut self,
        entity: EntityId,
        region: &RegionId,
        item: &ItemId,
        qty: u32,
    ) -> Result<(), Rejection> {
        let e = self.market_user(entity)?;
        if &e.region != region {
            return Err(Rejection::WrongRegion);
        }
        if qty == 0 {
            return Err(Rejection::ZeroQty);
        }
        let left = held(e, item).checked_sub(qty).ok_or(Rejection::NotEnoughItems)?;
        // Held items are always catalog items (only `Grant` creates them).
        let offer = self.npc_offer(region, item).ok_or(Rejection::Overflow)?;
        if self.min_price(region).is_none_or(|min| offer < min) {
            return Err(Rejection::BelowMinPrice);
        }
        let total = offer.checked_times(i64::from(qty)).ok_or(Rejection::Overflow)?;
        let (proceeds, fee, treasury) = self.split_sale(region, total)?;
        let wallet = e.wallet.checked_add(proceeds).ok_or(Rejection::Overflow)?;

        let trader = self.regions[region].trader;
        let e = self.entity_mut(entity);
        e.wallet = wallet;
        set_held(e, item, left);
        self.regions.get_mut(region).expect("checked above").treasury = treasury;
        if self.buyback_ticks > 0 {
            let id = self.next_buyback;
            self.next_buyback = id.checked_add(1).expect("buyback id overflow");
            let expires = self.tick.saturating_add(self.buyback_ticks);
            let b = Buyback { player: entity, region: region.clone(), item: item.clone(), qty, unit_cents: offer, expires };
            self.buybacks.insert(id, b);
        }
        self.emit(WorldEvent::Trade {
            region: region.clone(),
            seller: entity,
            buyer: trader,
            item: item.clone(),
            qty,
            unit_cents: offer,
            tax_cents: fee,
        });
        Ok(())
    }

    /// `BuyFromTrader` (see the module docs).
    pub(crate) fn buy_from_trader(
        &mut self,
        entity: EntityId,
        region: &RegionId,
        item: &ItemId,
        qty: u32,
    ) -> Result<(), Rejection> {
        let e = self.market_user(entity)?;
        if &e.region != region {
            return Err(Rejection::WrongRegion);
        }
        if qty == 0 {
            return Err(Rejection::ZeroQty);
        }
        let price = self.npc_price(region, item).ok_or(Rejection::NotForSale)?;
        let total = price.checked_times(i64::from(qty)).ok_or(Rejection::InsufficientFunds)?;
        let wallet = e.wallet.checked_sub(total).filter(|w| *w >= Money::ZERO).ok_or(Rejection::InsufficientFunds)?;
        let have = held(e, item).checked_add(qty).ok_or(Rejection::Overflow)?;
        let (_kept_by_trader, fee, treasury) = self.split_sale(region, total)?;

        let trader = self.regions[region].trader;
        let e = self.entity_mut(entity);
        e.wallet = wallet;
        set_held(e, item, have);
        self.regions.get_mut(region).expect("checked above").treasury = treasury;
        self.emit(WorldEvent::Trade {
            region: region.clone(),
            seller: trader,
            buyer: entity,
            item: item.clone(),
            qty,
            unit_cents: price,
            tax_cents: fee,
        });
        Ok(())
    }

    /// `BuyBack` (see the module docs).
    pub(crate) fn buy_back(&mut self, entity: EntityId, buyback: u64, qty: u32) -> Result<(), Rejection> {
        self.entities.get(&entity).ok_or(Rejection::UnknownEntity)?;
        let b = self.buybacks.get(&buyback).filter(|b| self.tick < b.expires).ok_or(Rejection::UnknownBuyback)?;
        if b.player != entity {
            return Err(Rejection::NotSeller);
        }
        let e = self.market_user(entity)?;
        if e.region != b.region {
            return Err(Rejection::WrongRegion);
        }
        if qty == 0 {
            return Err(Rejection::ZeroQty);
        }
        if qty > b.qty {
            return Err(Rejection::ExceedsListed);
        }
        // Fits: the trader paid unit_cents * (at least) qty when it bought them.
        let total = b.unit_cents.checked_times(i64::from(qty)).ok_or(Rejection::InsufficientFunds)?;
        let wallet = e.wallet.checked_sub(total).filter(|w| *w >= Money::ZERO).ok_or(Rejection::InsufficientFunds)?;
        let have = held(e, &b.item).checked_add(qty).ok_or(Rejection::Overflow)?;

        let (region, item, unit_cents) = (b.region.clone(), b.item.clone(), b.unit_cents);
        let trader = self.regions[&region].trader;
        let e = self.entity_mut(entity);
        e.wallet = wallet;
        set_held(e, &item, have);
        let b = self.buybacks.get_mut(&buyback).expect("checked above");
        b.qty -= qty;
        if b.qty == 0 {
            self.buybacks.remove(&buyback);
        }
        self.emit(WorldEvent::Trade {
            region,
            seller: trader,
            buyer: entity,
            item,
            qty,
            unit_cents,
            tax_cents: Money::ZERO,
        });
        Ok(())
    }

    /// Remove the buybacks whose window has ended (`expires <= tick`). Part of
    /// the start of every tick.
    pub(crate) fn expire_buybacks(&mut self) {
        let tick = self.tick;
        self.buybacks.retain(|_, b| tick < b.expires);
    }
}
