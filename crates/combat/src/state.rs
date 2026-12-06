//! Combat state types. All declared with `canon_struct!`/`canon_enum!`, so every
//! field is checksummed and snapshotted.

use game_contracts::{EntityId, GameEvent, StatBlock};
use game_core::{Fixed, Rng, canon_enum, canon_struct};

canon_struct! {
    /// Combat stats, a field-for-field mirror of the contract [`StatBlock`].
    ///
    /// The mirror exists because `StatBlock` has no `Canon` impl, so it cannot
    /// sit inside checksummed state. Convert with `Stats::from(&stat_block)`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Stats {
        /// Maximum hit points (points, >= 1).
        pub max_hp: u32,
        /// Attack (points).
        pub attack: u32,
        /// Defense (points).
        pub defense: u32,
        /// Speed; higher acts first (points).
        pub speed: u32,
        /// Chance of a critical hit per attack (fraction 0..=1).
        pub crit_chance: Fixed,
    }
}

impl From<&StatBlock> for Stats {
    fn from(s: &StatBlock) -> Stats {
        Stats {
            max_hp: s.max_hp,
            attack: s.attack,
            defense: s.defense,
            speed: s.speed,
            crit_chance: s.crit_chance,
        }
    }
}

canon_struct! {
    /// One combatant: who it is, its stats, and its current hit points.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Fighter {
        pub id: EntityId,
        pub stats: Stats,
        /// Current hit points (points, 0..=max_hp). 0 = defeated.
        pub hp: u32,
    }
}

impl Fighter {
    /// A fighter at full health.
    pub fn new(id: EntityId, stats: &StatBlock) -> Fighter {
        let stats = Stats::from(stats);
        Fighter { id, hp: stats.max_hp, stats }
    }

    pub fn is_defeated(&self) -> bool {
        self.hp == 0
    }
}

canon_enum! {
    /// Something that happened in a fight. Mirrors the combat variants of the
    /// contract [`GameEvent`] (which has no `Canon` impl); convert with
    /// `GameEvent::from(&event)`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum CombatEvent {
        /// Damage dealt (hit points, after defense and crit; not capped at the
        /// target's remaining hp).
        Damage { attacker: EntityId, target: EntityId, amount: u32, crit: bool },
        /// `entity` reached 0 hit points from an attack by `by`.
        Defeated { entity: EntityId, by: EntityId },
    }
}

impl From<&CombatEvent> for GameEvent {
    fn from(e: &CombatEvent) -> GameEvent {
        match *e {
            CombatEvent::Damage { attacker, target, amount, crit } => {
                GameEvent::Damage { attacker, target, amount, crit }
            }
            CombatEvent::Defeated { entity, by } => GameEvent::Defeated { entity, by },
        }
    }
}

canon_enum! {
    /// Where a fight stands.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Outcome {
        /// Still running.
        Ongoing,
        /// `loser` was defeated by `winner`.
        Won { winner: EntityId, loser: EntityId },
        /// The round cap was reached with both fighters standing.
        Draw,
    }
}

canon_struct! {
    /// A 1-vs-1 fight. `a` and `b` are the two sides, in the order given to
    /// [`Fight::new`](crate::Fight::new); the order matters only for speed ties.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Fight {
        pub a: Fighter,
        pub b: Fighter,
        /// Rounds completed so far (0 before the first round).
        pub round: u32,
        /// The COMBAT random stream (`StreamId::COMBAT`).
        pub rng: Rng,
        /// Every event emitted, in order.
        pub events: Vec<CombatEvent>,
        pub outcome: Outcome,
    }
}
