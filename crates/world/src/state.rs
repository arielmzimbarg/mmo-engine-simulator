//! World state: the data model. Every type here is checksummed and snapshotted
//! (declared with `canon_struct!` / `canon_enum!`).
//!
//! Travel model: an entity is always *in* a region. While it travels, `region`
//! stays the origin and `journey` holds the destination and arrival tick; on
//! arrival `region` becomes the destination and `journey` is cleared.
//!
//! Market model: every region has one auction house and one NPC trader. A
//! listing lives in [`WorldState::listings`] and belongs to the region it was
//! posted in; its items are held in escrow (taken out of the seller's holdings)
//! until they are bought or the listing is cancelled. The sales fee goes to the
//! region's `treasury`. See [`crate::market`] and [`crate::trader`].
//!
//! Enemy model: regions with danger > 0 spawn enemies from their spawn list at
//! the end of every tick ([`crate::spawn`]). A spawned enemy is an
//! [`EnemyInstance`] in [`WorldState::enemies`]; it stays in its region until
//! the game removes it with `Despawn`.

use game_contracts::{DropTableId, EnemyId, EntityId, EventRecord, GameEvent, ItemId, RegionId};
use game_core::{Fixed, Money, Streams, canon_enum, canon_struct};
use std::collections::BTreeMap;

canon_struct! {
    /// One region of the map, as the world simulation needs it.
    /// Built from the contracts `Region`.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct RegionNode {
        /// Destination -> travel time (ticks, >= 1). Two-way: the destination
        /// lists this region back with the same time.
        pub links: BTreeMap<RegionId, u32>,
        /// Sales tax on each trade's value, paid by the seller (fraction 0..=1).
        /// The fee charged is at least 1 cent when the rate is above 0, and 0
        /// when the rate is 0 ([`crate::market::fee`]).
        pub tax_rate: Fixed,
        /// Sales fees collected by this region's market (cents, >= 0).
        pub treasury: Money,
        /// The region's NPC trader: the buyer in its trade events. Reserved id
        /// (see [`crate::trader::NPC_ID_BASE`]); never a spawned entity.
        pub trader: EntityId,
        /// Share of an item's reference value (`value_cents`) the NPC trader
        /// pays per unit (fraction 0..=1; 0 = the trader buys nothing).
        pub npc_buy_rate: Fixed,
        /// The least the NPC trader pays per unit, by item: `floor_cents` from
        /// this region's record in `prices.txt` (items without one: no floor).
        pub npc_floors: BTreeMap<ItemId, Money>,
        /// What the NPC trader sells, without limit, and the price of one unit:
        /// the region's `prices.txt` items of kind material or consumable, at
        /// `base_cents` ([`crate::trader`]).
        pub npc_stock: BTreeMap<ItemId, Money>,
        /// Danger level from `regions.txt` (0..=10); drives spawning ([`crate::spawn`]).
        pub danger: u32,
        /// Enemies that can spawn here and their relative weights, in
        /// `regions.txt` order (the order maps the random draw to an enemy).
        pub spawns: Vec<SpawnEntry>,
    }
}

canon_struct! {
    /// Items a player sold to an NPC trader, which only that player can buy
    /// back, at the same unit price, until `expires` ([`crate::trader`]).
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Buyback {
        /// The player who sold them.
        pub player: EntityId,
        /// The trader's region.
        pub region: RegionId,
        pub item: ItemId,
        /// Units left (>= 1; removed at 0).
        pub qty: u32,
        /// What the trader paid per unit, and what buying back costs per unit.
        pub unit_cents: Money,
        /// First tick at which it can no longer be bought back (the sale tick +
        /// the buyback window); removed at the start of that tick.
        pub expires: u64,
    }
}

canon_struct! {
    /// One line of a region's spawn list.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct SpawnEntry {
        pub enemy: EnemyId,
        /// Relative weight (>= 1).
        pub weight: u32,
    }
}

canon_struct! {
    /// What the world needs to know about an enemy type (from `enemies.txt`).
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct EnemyKind {
        /// Base level (>= 1); spawned enemies are this level or higher.
        pub level: u32,
        /// Drop table rolled when one is defeated.
        pub drops: DropTableId,
    }
}

canon_struct! {
    /// One spawned enemy. It belongs to the region it spawned in and never
    /// moves. Combat and loot read its level and drop rate from here.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct EnemyInstance {
        /// The enemy type.
        pub kind: EnemyId,
        pub region: RegionId,
        /// The type's base level plus the bonus rolled at spawn (>= base level).
        pub level: u32,
        /// Drop-rate multiplier (>= 1): scales the weight of every drop-table
        /// entry, see [`EnemyInstance::drop_table`].
        pub drop_rate: Fixed,
        /// Tick it spawned in.
        pub spawned: u64,
    }
}

canon_struct! {
    /// How a region's danger (0..=10) drives spawning. Chosen when the world is
    /// built ([`crate::rules::WorldRules`]); see [`crate::spawn`] for the rules.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct SpawnRules {
        /// Most enemies alive in a region = `danger * alive_per_danger` (0..=100).
        pub alive_per_danger: u32,
        /// Chance per tick that a region below its cap spawns one enemy =
        /// `danger * chance_per_danger`, capped at 1 (0..=1).
        pub chance_per_danger: Fixed,
        /// Highest level bonus = `floor(danger * level_bonus_per_danger)` (0..=10).
        pub level_bonus_per_danger: Fixed,
        /// Drop rate = `1 + level bonus * drop_rate_per_level` (0..=10).
        pub drop_rate_per_level: Fixed,
    }
}

canon_enum! {
    /// Where an entity has to be to use a region's market (`List`, `Cancel`,
    /// `Buy`, `SellToTrader`). Chosen when the world is built
    /// ([`crate::market::MarketRules`]). Append variants only.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum MarketAccess {
        /// At the market: in the region and not travelling (the default; the
        /// player has to be at the auction house).
        AtMarket,
        /// In the region, travelling or not. A traveller still counts as in its
        /// origin region until it arrives, so it can trade there on the way out.
        InRegion,
    }
}

canon_struct! {
    /// A trip in progress.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Journey {
        pub to: RegionId,
        /// Tick at whose start the entity arrives (> the tick it left).
        pub arrive_tick: u64,
    }
}

canon_struct! {
    /// A runtime entity (character, later NPC trader) as the world sees it.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Entity {
        /// Current region (the origin while a journey is in progress).
        pub region: RegionId,
        /// `None` = idle.
        pub journey: Option<Journey>,
        /// Money on hand (cents, >= 0).
        pub wallet: Money,
        /// Items on hand: item -> count. Counts are >= 1; an item whose count
        /// reaches 0 is removed, so equal holdings always encode the same way.
        /// Items on sale are not here: they sit in their listing.
        pub items: BTreeMap<ItemId, u32>,
    }
}

canon_struct! {
    /// Items for sale on a region's market. The items are in escrow: they left
    /// the seller's holdings when listed and go back on cancel.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Listing {
        pub seller: EntityId,
        /// The market it is on (the seller's region when it was listed).
        pub region: RegionId,
        pub item: ItemId,
        /// Units still for sale (>= 1; the listing is removed when it sells out).
        pub qty: u32,
        /// Price of one unit (cents). At least the region's minimum price when
        /// listed ([`crate::market::min_unit_price`]); `unit_cents * qty` fits in `Money`.
        pub unit_cents: Money,
    }
}

canon_enum! {
    /// Something the world simulation produced. `Moved` and `Trade` mirror the
    /// contracts [`GameEvent`] (which has no `Canon` impl, so it cannot be
    /// stored in state directly); convert with [`WorldEvent::to_game_event`].
    /// The enemy events have no contracts kind yet, so they are not part of
    /// `events.txt` logs (adding them is a contracts change).
    /// Append variants only.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum WorldEvent {
        /// An entity finished travelling between linked regions.
        Moved { entity: EntityId, from: RegionId, to: RegionId },
        /// A completed sale: on the auction house, to a region's NPC trader
        /// (`buyer` is the trader's reserved id), or by a trader (`seller` is
        /// the trader: from its stock, or a buyback). The buyer paid
        /// `unit_cents * qty`; the seller received that minus `tax_cents`, which
        /// went to `region`'s treasury. The fee is 0 in regions with a 0 tax
        /// rate, and on buybacks.
        Trade {
            region: RegionId,
            seller: EntityId,
            buyer: EntityId,
            item: ItemId,
            qty: u32,
            unit_cents: Money,
            tax_cents: Money,
        },
        /// A region spawned an enemy (see [`crate::spawn`]).
        EnemySpawned { enemy: EntityId, kind: EnemyId, region: RegionId, level: u32 },
        /// The game removed a spawned enemy (`Despawn`).
        EnemyDespawned { enemy: EntityId, region: RegionId },
    }
}

impl WorldEvent {
    /// The contracts event, for `Moved` and `Trade`; `None` for the enemy
    /// events, which have no contracts kind yet.
    pub fn to_game_event(&self) -> Option<GameEvent> {
        Some(match self {
            WorldEvent::Moved { entity, from, to } => {
                GameEvent::Moved { entity: *entity, from: from.clone(), to: to.clone() }
            }
            WorldEvent::Trade { region, seller, buyer, item, qty, unit_cents, tax_cents } => GameEvent::Trade {
                region: region.clone(),
                seller: *seller,
                buyer: *buyer,
                item: item.clone(),
                qty: *qty,
                unit_cents: *unit_cents,
                tax_cents: *tax_cents,
            },
            WorldEvent::EnemySpawned { .. } | WorldEvent::EnemyDespawned { .. } => return None,
        })
    }
}

canon_struct! {
    /// One event and the tick it happened in.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct WorldEventRecord {
        pub tick: u64,
        pub event: WorldEvent,
    }
}

impl WorldEventRecord {
    /// As a contracts event-log line (`events.txt`); `None` for events that
    /// have no contracts kind (see [`WorldEvent`]).
    pub fn to_event_record(&self) -> Option<EventRecord> {
        Some(EventRecord { tick: self.tick, event: self.event.to_game_event()? })
    }
}

canon_enum! {
    /// Input to the world simulation. Append variants only (tags are positions).
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum WorldAction {
        /// Place a new entity, idle, in `region`.
        Spawn { entity: EntityId, region: RegionId },
        /// Start travelling from the entity's current region to a linked `to`.
        Travel { entity: EntityId, to: RegionId },
        /// Setup action: add money to an entity's wallet (`cents >= 1`). Sent by
        /// the game, never by a player (see [`crate::setup`]).
        Deposit { entity: EntityId, cents: Money },
        /// Setup action: add items to an entity's holdings (`qty >= 1`, item in
        /// the catalog). Sent by the game, never by a player (see [`crate::setup`]).
        Grant { entity: EntityId, item: ItemId, qty: u32 },
        /// Put `qty` of the seller's items up for sale at `unit_cents` each on the
        /// market of `region`, which must be the region the seller is in.
        List { entity: EntityId, region: RegionId, item: ItemId, qty: u32, unit_cents: Money },
        /// Take the seller's own listing off the market; the unsold items return.
        Cancel { entity: EntityId, listing: u64 },
        /// Buy `qty` units from a listing on the market of the buyer's region.
        Buy { entity: EntityId, listing: u64, qty: u32 },
        /// Sell `qty` units to the NPC trader of `region`, which must be the
        /// region the seller is in, at the trader's price ([`crate::trader`]).
        SellToTrader { entity: EntityId, region: RegionId, item: ItemId, qty: u32 },
        /// Game action: remove a spawned enemy (e.g. after combat defeated it),
        /// freeing room for new spawns in its region. Never sent by a player.
        Despawn { enemy: EntityId },
        /// Buy `qty` units from the stock of the NPC trader of `region`, which
        /// must be the region the buyer is in ([`crate::trader`]).
        BuyFromTrader { entity: EntityId, region: RegionId, item: ItemId, qty: u32 },
        /// Buy back `qty` units of the player's own sale to an NPC trader, at
        /// the price the trader paid, before it expires ([`crate::trader`]).
        BuyBack { entity: EntityId, buyback: u64, qty: u32 },
    }
}

canon_struct! {
    /// The whole world simulation state.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct WorldState {
        /// Ticks completed; the first `tick()` makes it 1.
        pub tick: u64,
        /// Random streams; the world draws only from `StreamId::WORLD`
        /// (travel itself draws nothing yet).
        pub streams: Streams,
        /// The region graph.
        pub regions: BTreeMap<RegionId, RegionNode>,
        /// Who may use a market; fixed when the world is built.
        pub market_access: MarketAccess,
        /// How long a sale to an NPC trader can be bought back (ticks; 0 = never);
        /// fixed when the world is built.
        pub buyback_ticks: u64,
        /// Items that exist (the contracts item catalog) and their reference
        /// value (`value_cents`), which NPC traders pay a share of. Only these
        /// can be granted, so only these can be traded.
        pub catalog: BTreeMap<ItemId, Money>,
        pub entities: BTreeMap<EntityId, Entity>,
        /// Open listings on every market, by listing id.
        pub listings: BTreeMap<u64, Listing>,
        /// Id the next listing gets. Starts at 1; ids are never reused.
        pub next_listing: u64,
        /// Items players sold to NPC traders that they can still buy back, by id.
        pub buybacks: BTreeMap<u64, Buyback>,
        /// Id the next buyback gets. Starts at 1; ids are never reused.
        pub next_buyback: u64,
        /// Enemy types that can spawn, from `enemies.txt`.
        pub bestiary: BTreeMap<EnemyId, EnemyKind>,
        /// How danger drives spawning; fixed when the world is built.
        pub spawn_rules: SpawnRules,
        /// Spawned enemies alive, by id (ids from [`crate::spawn::ENEMY_ID_BASE`]).
        pub enemies: BTreeMap<EntityId, EnemyInstance>,
        /// Id the next spawned enemy gets. Ids are never reused.
        pub next_enemy: u64,
        /// The events of the current tick only, in order. Cleared at the start
        /// of every `step`; see [`crate::events`] for why.
        pub tick_events: Vec<WorldEventRecord>,
    }
}
