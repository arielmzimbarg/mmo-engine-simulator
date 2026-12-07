//! World and economy front: regions, travel, regional markets and enemy spawning.
//!
//! - [`state`]: the data model (`WorldState`, `WorldAction`, `WorldEvent`).
//! - [`travel`]: applying actions and advancing ticks (order of a tick, rejections).
//! - [`setup`]: setup actions that put money and items into the world (`Deposit`, `Grant`).
//! - [`market`]: the auction houses (`List`, `Cancel`, `Buy`), the sales fee and
//!   minimum price, and the market options ([`MarketRules`]).
//! - [`trader`]: the NPC trader of each region: buys from players
//!   (`SellToTrader`), sells basic materials and potions (`BuyFromTrader`),
//!   and lets a player buy back what they sold (`BuyBack`).
//! - [`spawn`]: enemies spawned by regions from their spawn lists and danger (`Despawn`).
//! - [`rules`]: options chosen when the world is built ([`WorldRules`]) and the
//!   checks on them and on the data ([`SetupError`]).
//! - [`events`]: the current tick's events, how the game reads them, and why
//!   the state keeps only one tick's worth.
//! - [`sim`]: `game_core::Sim` for replays: the world's setup (data set + rules,
//!   [`WorldSetup`]) and its fingerprint.
//!
//! See CLAUDE.md before adding anything.

pub mod events;
pub mod market;
pub mod rules;
pub mod setup;
pub mod sim;
pub mod spawn;
pub mod state;
pub mod trader;
pub mod travel;

pub use market::MarketRules;
pub use rules::{SetupError, WorldRules};
pub use sim::WorldSetup;
pub use state::{
    Buyback, EnemyInstance, EnemyKind, Entity, Journey, Listing, MarketAccess, RegionNode, SpawnEntry, SpawnRules,
    WorldAction, WorldEvent, WorldEventRecord, WorldState,
};
pub use travel::Rejection;

/// Name of this front.
pub const FRONT: &str = "world";
