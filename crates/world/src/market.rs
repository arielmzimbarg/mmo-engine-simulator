//! Markets: one auction house per region, the sales fee, and the market rules.
//!
//! - `List` takes `qty` units out of the seller's holdings into a new listing on
//!   the market of the region the seller is in. The action names that region and
//!   is rejected if it is not the seller's current one. The unit price must be at
//!   least the region's [`min_unit_price`].
//! - `Cancel` removes the seller's own listing and returns the unsold units. The
//!   seller must be at that market, so cancelling can't move items between regions.
//! - `Buy` takes units from a listing on the market of the buyer's region. The
//!   buyer pays `total = unit_cents * qty`; the seller pays the [`fee`] on that
//!   total out of the proceeds, receiving `total - fee`, and the region's treasury
//!   receives the fee. A listing that sells out is removed.
//! - The seller gets paid wherever they are.
//! - Where an entity has to be to use a market is [`MarketAccess`], chosen with
//!   [`MarketRules`] when the world is built. By default (`AtMarket`) `List`,
//!   `Cancel`, `Buy` and `SellToTrader` are rejected with `NotIdle` while travelling.
//!
//! # Fee and minimum price
//!
//! In a region whose tax rate is 0 there is no fee. Otherwise
//! `fee(total) = max(1 cent, total * tax_rate)`, the product rounded to the
//! nearest cent, ties away from zero ([`Money::mul_fixed`]). It is charged per
//! sale (per `Buy` or `SellToTrader`), so several small purchases can add up to a
//! different fee than one large one.
//!
//! A unit price is allowed if selling **one** unit at it leaves the seller at
//! least 1 cent: `unit - fee(unit) >= 1`. [`min_unit_price`] is the smallest such
//! price (1 cent when the rate is 0, 2 cents for any other rate below 75%, none
//! when the rate is 100%). Then a sale of any quantity leaves the seller at least
//! 1 cent too:
//! - if there is no fee: `unit * qty >= unit >= 1`;
//! - if the fee is the 1-cent minimum: `unit * qty - 1 >= unit - 1 >= 1`, because
//!   an allowed unit price is then at least 2;
//! - otherwise the fee is at most `total * rate + 0.5`, and `unit - fee(unit) >= 1`
//!   gives `unit * (1 - rate) >= 0.5`, so for `qty >= 2` the seller keeps at
//!   least `qty * unit * (1 - rate) - 0.5 >= 0.5`, i.e. at least 1 whole cent.
//!
//! Money is conserved by auction-house trades: what the buyer pays equals what
//! the seller and the treasury receive. Items are conserved by `List`, `Cancel`
//! and `Buy`. (Setup actions and the NPC trader add and remove both; see
//! [`crate::setup`] and [`crate::trader`].)
//!
//! Every check runs before anything changes, so a rejected action leaves the
//! state untouched (see [`crate::travel`]). Checks run in the order the
//! `Rejection`s are listed on each method.

use crate::rules::SetupError;
use crate::state::{Entity, Listing, MarketAccess, WorldEvent, WorldState};
use crate::travel::Rejection;
use game_contracts::{EntityId, ItemId, RegionId};
use game_core::{Fixed, Money, canon_struct};
use std::collections::BTreeMap;

/// What the NPC traders pay by default: 60% of an item's reference value.
pub const DEFAULT_NPC_BUY_RATE: Fixed = Fixed::from_raw(6_000);

/// Default buyback window: 24 hours at one tick per minute (1440 ticks). The
/// world has no fixed tick length, so a game with another tick length sets
/// `MarketRules::buyback_ticks` to its own 24 hours.
pub const DEFAULT_BUYBACK_TICKS: u64 = 24 * 60;

canon_struct! {
    /// Market options, part of [`crate::rules::WorldRules`] (chosen when the world
    /// is built). A `canon_struct` so it is part of the `rules` fingerprint
    /// ([`crate::sim::rules_hash`]).
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct MarketRules {
        /// Where an entity has to be to use a market. Default: [`MarketAccess::AtMarket`].
        pub access: MarketAccess,
        /// Share of the reference value every region's NPC trader pays, unless
        /// overridden below (fraction 0..=1; 0.5..=0.7 is the intended band; the
        /// region's `prices.txt` floor still applies, see [`crate::trader`]).
        /// Default: [`DEFAULT_NPC_BUY_RATE`].
        pub npc_buy_rate: Fixed,
        /// Per-region NPC buy rates that replace `npc_buy_rate` (fraction 0..=1).
        pub npc_buy_rates: BTreeMap<RegionId, Fixed>,
        /// How long a player can buy back what they sold to an NPC trader
        /// (ticks; 0 = no buybacks). Default: [`DEFAULT_BUYBACK_TICKS`].
        pub buyback_ticks: u64,
    }
}

impl Default for MarketRules {
    fn default() -> Self {
        MarketRules {
            access: MarketAccess::AtMarket,
            npc_buy_rate: DEFAULT_NPC_BUY_RATE,
            npc_buy_rates: BTreeMap::new(),
            buyback_ticks: DEFAULT_BUYBACK_TICKS,
        }
    }
}

impl MarketRules {
    /// Check every rate is in 0..=1 and every override names a region on the map.
    pub(crate) fn validate(&self, is_region: impl Fn(&RegionId) -> bool) -> Result<(), SetupError> {
        let ok = |r: Fixed| (Fixed::ZERO..=Fixed::ONE).contains(&r);
        if !ok(self.npc_buy_rate) {
            return Err(SetupError::NpcRateOutOfRange { region: None, rate: self.npc_buy_rate });
        }
        for (region, rate) in &self.npc_buy_rates {
            if !is_region(region) {
                return Err(SetupError::UnknownRegion(region.clone()));
            }
            if !ok(*rate) {
                return Err(SetupError::NpcRateOutOfRange { region: Some(region.clone()), rate: *rate });
            }
        }
        Ok(())
    }

    /// The NPC buy rate of `region`: its override, else the default rate.
    pub(crate) fn npc_rate_for(&self, region: &RegionId) -> Fixed {
        self.npc_buy_rates.get(region).copied().unwrap_or(self.npc_buy_rate)
    }
}

/// The fee on a sale of `total` in a region with `tax_rate`: 0 when the rate is
/// 0, else `max(1 cent, total * tax_rate)` (rounded to the cent, ties away from
/// zero). `None` on overflow (impossible for rates in 0..=1).
pub fn fee(total: Money, tax_rate: Fixed) -> Option<Money> {
    if tax_rate == Fixed::ZERO {
        return Some(Money::ZERO);
    }
    total.mul_fixed(tax_rate).map(|t| t.max(Money::from_cents(1)))
}

/// The lowest unit price that leaves the seller at least 1 cent after the fee
/// on a one-unit sale (see the module docs). `None` if there is none (rate 1).
pub fn min_unit_price(tax_rate: Fixed) -> Option<Money> {
    // `u - fee(u)` never decreases as `u` grows (the fee grows by at most 1 cent
    // per cent of price when the rate is <= 1, or is always 0), so binary search works.
    let keeps_a_cent = |u: i64| {
        let u = Money::from_cents(u);
        fee(u, tax_rate).is_some_and(|f| u.checked_sub(f).is_some_and(|net| net >= Money::from_cents(1)))
    };
    let (mut lo, mut hi) = (1i64, i64::MAX);
    if !keeps_a_cent(hi) {
        return None;
    }
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if keeps_a_cent(mid) { hi = mid } else { lo = mid + 1 }
    }
    Some(Money::from_cents(lo))
}

impl WorldState {
    /// The lowest unit price allowed on `region`'s market (also the lowest NPC
    /// offer that is accepted). `None` for unknown regions and 100% tax.
    pub fn min_price(&self, region: &RegionId) -> Option<Money> {
        min_unit_price(self.regions.get(region)?.tax_rate)
    }

    /// Open listings on `region`'s market, by ascending listing id.
    pub fn market<'a>(&'a self, region: &'a RegionId) -> impl Iterator<Item = (u64, &'a Listing)> + 'a {
        self.listings.iter().filter(move |(_, l)| &l.region == region).map(|(id, l)| (*id, l))
    }

    /// Put `qty` units of `item` up for sale at `unit_cents` each on `region`'s
    /// market, as listing `next_listing`.
    /// Rejections: `UnknownEntity`, `NotIdle` (travelling, under `AtMarket`),
    /// `WrongRegion` (not the seller's current region; this covers unknown
    /// regions too), `ZeroQty`, `BelowMinPrice`, `PriceTooHigh`, `NotEnoughItems`.
    pub(crate) fn list(
        &mut self,
        entity: EntityId,
        region: &RegionId,
        item: &ItemId,
        qty: u32,
        unit_cents: Money,
    ) -> Result<(), Rejection> {
        let e = self.market_user(entity)?;
        if &e.region != region {
            return Err(Rejection::WrongRegion);
        }
        if qty == 0 {
            return Err(Rejection::ZeroQty);
        }
        if self.min_price(region).is_none_or(|min| unit_cents < min) {
            return Err(Rejection::BelowMinPrice);
        }
        // Bounding the total here means every later purchase's total fits too.
        if unit_cents.checked_times(i64::from(qty)).is_none() {
            return Err(Rejection::PriceTooHigh);
        }
        let left = held(e, item).checked_sub(qty).ok_or(Rejection::NotEnoughItems)?;

        let id = self.next_listing;
        self.next_listing = id.checked_add(1).expect("listing id overflow");
        set_held(self.entity_mut(entity), item, left);
        let listing = Listing { seller: entity, region: region.clone(), item: item.clone(), qty, unit_cents };
        self.listings.insert(id, listing);
        Ok(())
    }

    /// Take the entity's own listing off the market; the unsold units go back
    /// to its holdings.
    /// Rejections: `UnknownEntity`, `UnknownListing`, `NotSeller`, `NotIdle`
    /// (travelling, under `AtMarket`), `WrongRegion` (not at the listing's
    /// market), `Overflow`.
    pub(crate) fn cancel(&mut self, entity: EntityId, listing: u64) -> Result<(), Rejection> {
        self.entities.get(&entity).ok_or(Rejection::UnknownEntity)?;
        let l = self.listings.get(&listing).ok_or(Rejection::UnknownListing)?;
        if l.seller != entity {
            return Err(Rejection::NotSeller);
        }
        let e = self.market_user(entity)?;
        if e.region != l.region {
            return Err(Rejection::WrongRegion);
        }
        let back = held(e, &l.item).checked_add(l.qty).ok_or(Rejection::Overflow)?;

        let l = self.listings.remove(&listing).expect("checked above");
        set_held(self.entity_mut(entity), &l.item, back);
        Ok(())
    }

    /// Buy `qty` units from a listing on the market of the buyer's region.
    /// Rejections: `UnknownEntity`, `UnknownListing`, `NotIdle` (travelling,
    /// under `AtMarket`), `WrongRegion` (the listing is on another region's
    /// market), `OwnListing`, `ZeroQty`, `ExceedsListed`, `InsufficientFunds`,
    /// `Overflow`.
    pub(crate) fn buy(&mut self, buyer: EntityId, listing: u64, qty: u32) -> Result<(), Rejection> {
        self.entities.get(&buyer).ok_or(Rejection::UnknownEntity)?;
        let l = self.listings.get(&listing).ok_or(Rejection::UnknownListing)?;
        let b = self.market_user(buyer)?;
        if b.region != l.region {
            return Err(Rejection::WrongRegion);
        }
        if l.seller == buyer {
            return Err(Rejection::OwnListing);
        }
        if qty == 0 {
            return Err(Rejection::ZeroQty);
        }
        if qty > l.qty {
            return Err(Rejection::ExceedsListed);
        }
        // Fits: `List` checked `unit_cents * listed qty`, and qty <= listed qty.
        let total = l.unit_cents.checked_times(i64::from(qty)).expect("bounded when listed");
        let buyer_wallet =
            b.wallet.checked_sub(total).filter(|w| *w >= Money::ZERO).ok_or(Rejection::InsufficientFunds)?;
        let buyer_items = held(b, &l.item).checked_add(qty).ok_or(Rejection::Overflow)?;
        let seller = self.entities.get(&l.seller).expect("entities are never removed");
        let (proceeds, fee, treasury) = self.split_sale(&l.region, total)?;
        let seller_wallet = seller.wallet.checked_add(proceeds).ok_or(Rejection::Overflow)?;

        let (seller_id, region, item, unit_cents) = (l.seller, l.region.clone(), l.item.clone(), l.unit_cents);
        let b = self.entity_mut(buyer);
        b.wallet = buyer_wallet;
        set_held(b, &item, buyer_items);
        self.entity_mut(seller_id).wallet = seller_wallet;
        self.regions.get_mut(&region).expect("checked above").treasury = treasury;
        let l = self.listings.get_mut(&listing).expect("checked above");
        l.qty -= qty;
        if l.qty == 0 {
            self.listings.remove(&listing);
        }
        self.emit(WorldEvent::Trade { region, seller: seller_id, buyer, item, qty, unit_cents, tax_cents: fee });
        Ok(())
    }

    /// Split a sale of `total` on `region`'s market into (what the seller
    /// receives, the fee, the region's treasury after the fee).
    pub(crate) fn split_sale(&self, region: &RegionId, total: Money) -> Result<(Money, Money, Money), Rejection> {
        let node = self.regions.get(region).expect("sales only happen in known regions");
        let fee = fee(total, node.tax_rate).ok_or(Rejection::Overflow)?;
        let proceeds = total.checked_sub(fee).ok_or(Rejection::Overflow)?;
        let treasury = node.treasury.checked_add(fee).ok_or(Rejection::Overflow)?;
        Ok((proceeds, fee, treasury))
    }

    /// An existing entity allowed to use a market right now under
    /// [`WorldState::market_access`] (it must still be in the right region).
    pub(crate) fn market_user(&self, entity: EntityId) -> Result<&Entity, Rejection> {
        let e = self.entities.get(&entity).ok_or(Rejection::UnknownEntity)?;
        match self.market_access {
            MarketAccess::AtMarket if e.journey.is_some() => Err(Rejection::NotIdle),
            MarketAccess::AtMarket | MarketAccess::InRegion => Ok(e),
        }
    }

    pub(crate) fn entity_mut(&mut self, entity: EntityId) -> &mut Entity {
        self.entities.get_mut(&entity).expect("checked by the caller")
    }
}

/// Units of `item` the entity holds.
pub(crate) fn held(e: &Entity, item: &ItemId) -> u32 {
    e.items.get(item).copied().unwrap_or(0)
}

/// Set the count of `item`, dropping the entry at 0 (holdings never store 0).
pub(crate) fn set_held(e: &mut Entity, item: &ItemId, qty: u32) {
    if qty == 0 {
        e.items.remove(item);
    } else {
        e.items.insert(item.clone(), qty);
    }
}
