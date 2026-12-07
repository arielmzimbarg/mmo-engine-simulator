//! Setup actions: how money and items enter the world.
//!
//! The market only moves money and items between entities; something has to
//! put them there first. That is what the two setup actions are for:
//!
//! | action | effect | typical sender |
//! |---|---|---|
//! | `Deposit { entity, cents }` | adds `cents` (>= 1) to the entity's wallet | character creation (`start_cents` from `characters.txt`), quest rewards |
//! | `Grant { entity, item, qty }` | adds `qty` (>= 1) units of a catalog item to the entity's holdings | starting kit, loot from combat, crafting output |
//!
//! **Setup actions are sent by the game, never by a player.** The world trusts
//! them: they create money and items from nothing, so the game server must not
//! forward player input as a `Deposit` or `Grant`. They are ordinary actions
//! (not methods) so that replays record them and reproduce the same state.
//!
//! Like every action they work at any time (also on a travelling entity) and
//! are ignored when invalid, changing nothing:
//!
//! - `Deposit` rejections, in check order: `UnknownEntity`, `BadAmount` (< 1 cent),
//!   `Overflow` (the wallet would pass `i64::MAX` cents).
//! - `Grant` rejections, in check order: `UnknownEntity`, `UnknownItem` (not in
//!   `items.txt`), `ZeroQty`, `Overflow` (the count would pass `u32::MAX`).
//!
//! Example, a new merchant character with its starting money and three pelts
//! (replay text form):
//!
//! ```text
//! Spawn{entity=1 region=millbrook}
//! Deposit{entity=1 cents=50000}
//! Grant{entity=1 item=wolf_pelt qty=3}
//! ```

use crate::market::held;
use crate::state::WorldState;
use crate::travel::Rejection;
use game_contracts::{EntityId, ItemId};
use game_core::Money;

impl WorldState {
    /// `Deposit`: add `cents` to the entity's wallet (see the module docs).
    pub(crate) fn deposit(&mut self, entity: EntityId, cents: Money) -> Result<(), Rejection> {
        let e = self.entities.get(&entity).ok_or(Rejection::UnknownEntity)?;
        if cents < Money::from_cents(1) {
            return Err(Rejection::BadAmount);
        }
        let wallet = e.wallet.checked_add(cents).ok_or(Rejection::Overflow)?;
        self.entity_mut(entity).wallet = wallet;
        Ok(())
    }

    /// `Grant`: add `qty` units of `item` to the entity's holdings (see the module docs).
    pub(crate) fn grant(&mut self, entity: EntityId, item: &ItemId, qty: u32) -> Result<(), Rejection> {
        let e = self.entities.get(&entity).ok_or(Rejection::UnknownEntity)?;
        if !self.catalog.contains_key(item) {
            return Err(Rejection::UnknownItem);
        }
        if qty == 0 {
            return Err(Rejection::ZeroQty);
        }
        let have = held(e, item).checked_add(qty).ok_or(Rejection::Overflow)?;
        self.entity_mut(entity).items.insert(item.clone(), have);
        Ok(())
    }
}
