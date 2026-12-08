//! Combat front: turn-based team fights.
//!
//! Up to [`MAX_PLAYERS`] players against up to [`MAX_ENEMIES`] enemies. Each
//! round, every fighter takes a turn in speed order and does one [`Action`]:
//! attack, defend, use an item, flee or use a skill. The caller gives
//! [`Order`]s for the fighters it controls; the others act by their
//! [`Tactics`] ([`tactics`]: the enemies' AI, chosen per enemy as a difficulty,
//! or auto-battle). Skills ([`skills`]) and items can poison, stun, put to
//! sleep or silence ([`ailments`]), against each fighter's resistances. When the fight ends,
//! the surviving players share the experience of the defeated enemies ([`xp`];
//! none on a draw), defeated players are revived or not, as the developer
//! chose ([`DefeatedPlayers`]), and defeated enemies roll their drop tables
//! on the LOOT stream ([`loot`]).
//!
//! Rules are in [`fight`]; skills in [`skills`]; ailments in [`ailments`];
//! tactics in [`tactics`]; the experience split in [`xp`]; state types in
//! [`state`]. Random draws come only
//! from the COMBAT stream (`StreamId::COMBAT`).

pub mod ailments;
pub mod fight;
pub mod loot;
pub mod replay;
pub mod rules;
pub mod skills;
pub mod state;
pub mod tactics;
pub mod xp;

pub use ailments::infliction_chance;
pub use loot::{EnemyDrops, roll_drop_table};
pub use rules::{CombatRules, RULES_REVISION, rules_hash};
pub use fight::{
    FightResult, GUARD_DIVISOR, MAX_ENEMIES, MAX_PLAYERS, MAX_ROUNDS, RESISTANT_DAMAGE_PERCENT, REVIVE_HP, Rejection,
    RoundError, WEAK_DAMAGE_PERCENT, a_acts_first, affinity_damage, attack_damage, base_damage, guarded_damage,
    run_fight, run_fight_in, turn_order,
};
pub use skills::{
    LULLABY_COOLDOWN, LULLABY_SLEEP_CHANCE, LULLABY_SLEEP_TURNS, MEND_COOLDOWN, MEND_HEAL_PERCENT,
    POWER_STRIKE_COOLDOWN, POWER_STRIKE_MULTIPLIER, PURIFY_COOLDOWN, Reach, SHIELD_BASH_COOLDOWN,
    SHIELD_BASH_DIVISOR, SHIELD_BASH_STUN_CHANCE, SHIELD_BASH_STUN_TURNS, SILENCE_CHANCE, SILENCE_COOLDOWN,
    SILENCE_TURNS, SWEEP_COOLDOWN, SWEEP_DIVISOR,
    VENOM_STRIKE_COOLDOWN, VENOM_STRIKE_POISON_CHANCE, VENOM_STRIKE_POISON_PERCENT, VENOM_STRIKE_POISON_TURNS,
    lullaby_sleep, mend_amount, shield_bash_stun, silence_skill, skill_damage, venom_strike_poison,
};
pub use state::{
    Action, Affinity, Affliction, Ailment, AilmentsAfterFight, CombatEvent, Consumable, DefeatedPlayers, Element,
    Fight, Fighter, Infliction, ItemEffect, Order, Outcome, Side, Skill, Stats, Tactics,
};
pub use tactics::{AREA_MIN_TARGETS, FLEE_LEVEL_GAP, HEAL_BELOW_PERCENT, INTERRUPT_SKILLS, PANIC_BELOW_PERCENT};
pub use xp::{TOP_DAMAGE_BONUS_PERCENT, even_split, split_xp};

/// Name of this front.
pub const FRONT: &str = "combat";
