//! Slot inventory.
//!
//! An [`Inventory`] has a fixed number of slots, each empty or one [`Stack`]
//! (an item id and a count `1..=stack_max`), and a carry limit in grams.
//!
//! Order rules (these are part of the simulation and must not change silently):
//! - [`Inventory::add`] tops up existing stacks of the item first, in slot order
//!   (lowest index first), then fills empty slots in slot order.
//! - [`Inventory::remove`] takes from stacks of the item in **reverse** slot order
//!   (highest index first); a stack that reaches 0 leaves its slot empty. With
//!   `add`'s order this drains the partial stack before touching full ones.
//! - Both are all-or-nothing: on error the inventory is unchanged.

use game_contracts::{Item, ItemId};
use game_core::canon_struct;
use std::collections::BTreeMap;
use std::fmt;

/// Item definitions by id, e.g. `DataSet::items.records`.
pub type Catalog = BTreeMap<ItemId, Item>;

canon_struct! {
    /// Some units of one item in one slot (`1 <= qty <= stack_max`).
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Stack {
        pub item: ItemId,
        pub qty: u32,
    }
}

canon_struct! {
    /// A fixed number of slots and a carry limit. See the module docs for the order rules.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Inventory {
        slots: Vec<Option<Stack>>,
        /// Carry limit (grams).
        carry_g: u32,
    }
}

/// Why an inventory change was refused. Checked in this order:
/// zero quantity, unknown item, then (add) slots, then (add) weight.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum InvError {
    /// The quantity was 0.
    ZeroQty,
    /// The item is not in the catalog.
    UnknownItem(ItemId),
    /// Not enough slot room: only `room` of the `qty` units fit.
    NoRoom { item: ItemId, qty: u32, room: u64 },
    /// Adding would bring the total weight to `need_g`, above `carry_g`.
    TooHeavy { need_g: u64, carry_g: u32 },
    /// Removing `qty` but only `have` are held.
    NotEnough { item: ItemId, qty: u32, have: u64 },
}

impl fmt::Display for InvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InvError::ZeroQty => write!(f, "quantity must be at least 1"),
            InvError::UnknownItem(i) => write!(f, "unknown item `{i}`"),
            InvError::NoRoom { item, qty, room } => {
                write!(
                    f,
                    "no room for {qty} `{item}`: only {room} fit in the free slots"
                )
            }
            InvError::TooHeavy { need_g, carry_g } => {
                write!(f, "too heavy: would carry {need_g} g, limit is {carry_g} g")
            }
            InvError::NotEnough { item, qty, have } => {
                write!(f, "cannot remove {qty} `{item}`: only {have} held")
            }
        }
    }
}

impl std::error::Error for InvError {}

fn lookup<'a>(catalog: &'a Catalog, item: &ItemId) -> Result<&'a Item, InvError> {
    catalog
        .get(item)
        .ok_or_else(|| InvError::UnknownItem(item.clone()))
}

impl Inventory {
    /// An empty inventory with `slots` slots and a carry limit of `carry_g` grams.
    pub fn new(slots: usize, carry_g: u32) -> Inventory {
        Inventory {
            slots: vec![None; slots],
            carry_g,
        }
    }

    /// An inventory with exactly these slots. Not checked: call [`Inventory::validate`].
    pub fn from_slots(slots: Vec<Option<Stack>>, carry_g: u32) -> Inventory {
        Inventory { slots, carry_g }
    }

    /// The slots in order.
    pub fn slots(&self) -> &[Option<Stack>] {
        &self.slots
    }

    /// Carry limit (grams).
    pub fn carry_g(&self) -> u32 {
        self.carry_g
    }

    /// Units of `item` held, over all slots.
    pub fn count(&self, item: &ItemId) -> u64 {
        self.stacks_of(item).map(|s| u64::from(s.qty)).sum()
    }

    /// Total weight of everything held (grams). Panics if an item is missing
    /// from `catalog` (an inventory only ever holds catalog items).
    pub fn total_weight_g(&self, catalog: &Catalog) -> u64 {
        let mut total: u64 = 0;
        for s in self.slots.iter().flatten() {
            let item = catalog
                .get(&s.item)
                .unwrap_or_else(|| panic!("inventory holds unknown item `{}`", s.item));
            let w = u64::from(s.qty) * u64::from(item.weight_g);
            total = total
                .checked_add(w)
                .expect("inventory weight overflows u64");
        }
        total
    }

    /// Add `qty` units of `item`: existing stacks first (slot order), then empty
    /// slots (slot order). All-or-nothing.
    pub fn add(&mut self, catalog: &Catalog, item: &ItemId, qty: u32) -> Result<(), InvError> {
        if qty == 0 {
            return Err(InvError::ZeroQty);
        }
        let def = lookup(catalog, item)?;
        let stack_max = def.stack_max;
        assert!(stack_max >= 1, "item `{item}` has stack_max 0");

        let room: u64 = self
            .slots
            .iter()
            .map(|s| match s {
                None => u64::from(stack_max),
                Some(s) if s.item == *item => u64::from(stack_max.saturating_sub(s.qty)),
                Some(_) => 0,
            })
            .sum();
        if room < u64::from(qty) {
            return Err(InvError::NoRoom {
                item: item.clone(),
                qty,
                room,
            });
        }
        let need_g = self
            .total_weight_g(catalog)
            .checked_add(u64::from(qty) * u64::from(def.weight_g))
            .expect("inventory weight overflows u64");
        if need_g > u64::from(self.carry_g) {
            return Err(InvError::TooHeavy {
                need_g,
                carry_g: self.carry_g,
            });
        }

        let mut left = qty;
        for s in self.slots.iter_mut().flatten().filter(|s| s.item == *item) {
            let take = left.min(stack_max.saturating_sub(s.qty));
            s.qty += take;
            left -= take;
        }
        for slot in self.slots.iter_mut().filter(|s| s.is_none()) {
            if left == 0 {
                break;
            }
            let take = left.min(stack_max);
            *slot = Some(Stack {
                item: item.clone(),
                qty: take,
            });
            left -= take;
        }
        debug_assert_eq!(left, 0, "room was checked");
        Ok(())
    }

    /// Remove `qty` units of `item`, from the highest slot holding it downwards.
    /// All-or-nothing. Does not need the catalog: any held item can be removed.
    pub fn remove(&mut self, item: &ItemId, qty: u32) -> Result<(), InvError> {
        if qty == 0 {
            return Err(InvError::ZeroQty);
        }
        let have = self.count(item);
        if have < u64::from(qty) {
            return Err(InvError::NotEnough {
                item: item.clone(),
                qty,
                have,
            });
        }
        let mut left = qty;
        for slot in self.slots.iter_mut().rev() {
            if left == 0 {
                break;
            }
            if let Some(s) = slot
                && s.item == *item
            {
                let take = left.min(s.qty);
                s.qty -= take;
                left -= take;
                if s.qty == 0 {
                    *slot = None;
                }
            }
        }
        Ok(())
    }

    /// Check the invariants against `catalog`: every stack is a known item with
    /// `1 <= qty <= stack_max`, and the total weight is within the carry limit.
    pub fn validate(&self, catalog: &Catalog) -> Result<(), String> {
        for (i, s) in self.slots.iter().enumerate() {
            if let Some(s) = s {
                let def = catalog
                    .get(&s.item)
                    .ok_or_else(|| format!("slot {i}: unknown item `{}`", s.item))?;
                if s.qty == 0 || s.qty > def.stack_max {
                    return Err(format!(
                        "slot {i}: qty {} not in 1..={}",
                        s.qty, def.stack_max
                    ));
                }
            }
        }
        let w = self.total_weight_g(catalog);
        if w > u64::from(self.carry_g) {
            return Err(format!("weight {w} g above carry limit {} g", self.carry_g));
        }
        Ok(())
    }

    fn stacks_of<'a>(&'a self, item: &'a ItemId) -> impl Iterator<Item = &'a Stack> + 'a {
        self.slots.iter().flatten().filter(move |s| s.item == *item)
    }
}
