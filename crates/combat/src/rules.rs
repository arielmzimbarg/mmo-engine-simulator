//! The fight rules a replay depends on besides the fight itself.
//!
//! A [`Fight`](crate::Fight) holds its fighters, their stats and items, so its
//! checksum covers all of a fight's data. What it does not cover are the rule
//! constants a round reads (damage percentages, skill multipliers, cooldowns,
//! chances, tactics thresholds) and the formulas that use them. A replay
//! records their fingerprint as the setup part `rules` ([`setup_parts`]), so
//! a replay recorded under other rules is refused by name ("the setup differs
//! from the replay's: rules ...") instead of diverging at some later round, or
//! passing because the changed rule was never used.
//!
//! [`CombatRules::CURRENT`] lists every constant a round reads; changing one
//! changes the fingerprint by itself. A change to a formula (code, not a
//! constant) must bump [`RULES_REVISION`]. The constants experience and drops
//! use are not here: they apply when a fight is finished, outside the replay.

use crate::fight::{
    GUARD_DIVISOR, MAX_ENEMIES, MAX_PLAYERS, MAX_ROUNDS, RESISTANT_DAMAGE_PERCENT, REVIVE_HP, WEAK_DAMAGE_PERCENT,
};
use crate::skills::{
    LULLABY_COOLDOWN, LULLABY_SLEEP_CHANCE, LULLABY_SLEEP_TURNS, MEND_COOLDOWN, MEND_HEAL_PERCENT,
    POWER_STRIKE_COOLDOWN, POWER_STRIKE_MULTIPLIER, PURIFY_COOLDOWN, SHIELD_BASH_COOLDOWN, SHIELD_BASH_DIVISOR,
    SHIELD_BASH_STUN_CHANCE, SHIELD_BASH_STUN_TURNS, SILENCE_CHANCE, SILENCE_COOLDOWN, SILENCE_TURNS,
    SWEEP_COOLDOWN, SWEEP_DIVISOR, VENOM_STRIKE_COOLDOWN, VENOM_STRIKE_POISON_CHANCE, VENOM_STRIKE_POISON_PERCENT,
    VENOM_STRIKE_POISON_TURNS,
};
use crate::state::Skill;
use crate::tactics::{AREA_MIN_TARGETS, FLEE_LEVEL_GAP, HEAL_BELOW_PERCENT, INTERRUPT_SKILLS, PANIC_BELOW_PERCENT};
use game_core::canon::to_bytes;
use game_core::hash::fnv64;
use game_core::{Fixed, canon_struct};

/// Bump on any change to how a round plays out that is not a change of a
/// constant in [`CombatRules`] (a damage formula, the turn order, a tactic).
/// Replays recorded before the bump are then refused as made under other rules.
pub const RULES_REVISION: u32 = 1;

canon_struct! {
    /// Every rule constant a round reads, with [`RULES_REVISION`].
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CombatRules {
        pub revision: u32,
        pub max_rounds: u32,
        pub max_players: u32,
        pub max_enemies: u32,
        pub guard_divisor: u32,
        pub revive_hp: u32,
        pub weak_damage_percent: u32,
        pub resistant_damage_percent: u32,
        pub power_strike_multiplier: u32,
        pub power_strike_cooldown: u32,
        pub sweep_divisor: u32,
        pub sweep_cooldown: u32,
        pub venom_strike_cooldown: u32,
        pub venom_strike_poison_chance: Fixed,
        pub venom_strike_poison_turns: u32,
        pub venom_strike_poison_percent: u32,
        pub shield_bash_divisor: u32,
        pub shield_bash_cooldown: u32,
        pub shield_bash_stun_chance: Fixed,
        pub shield_bash_stun_turns: u32,
        pub lullaby_cooldown: u32,
        pub lullaby_sleep_chance: Fixed,
        pub lullaby_sleep_turns: u32,
        pub purify_cooldown: u32,
        pub mend_cooldown: u32,
        pub mend_heal_percent: u32,
        pub silence_cooldown: u32,
        pub silence_chance: Fixed,
        pub silence_turns: u32,
        pub flee_level_gap: u32,
        pub heal_below_percent: u32,
        pub panic_below_percent: u32,
        pub area_min_targets: u32,
        pub interrupt_skills: Vec<Skill>,
    }
}

impl CombatRules {
    /// The rules this build plays by.
    pub fn current() -> CombatRules {
        CombatRules {
            revision: RULES_REVISION,
            max_rounds: MAX_ROUNDS,
            // The team sizes and AREA_MIN_TARGETS are small `usize` constants.
            max_players: MAX_PLAYERS as u32,
            max_enemies: MAX_ENEMIES as u32,
            guard_divisor: GUARD_DIVISOR,
            revive_hp: REVIVE_HP,
            weak_damage_percent: WEAK_DAMAGE_PERCENT,
            resistant_damage_percent: RESISTANT_DAMAGE_PERCENT,
            power_strike_multiplier: POWER_STRIKE_MULTIPLIER,
            power_strike_cooldown: POWER_STRIKE_COOLDOWN,
            sweep_divisor: SWEEP_DIVISOR,
            sweep_cooldown: SWEEP_COOLDOWN,
            venom_strike_cooldown: VENOM_STRIKE_COOLDOWN,
            venom_strike_poison_chance: VENOM_STRIKE_POISON_CHANCE,
            venom_strike_poison_turns: VENOM_STRIKE_POISON_TURNS,
            venom_strike_poison_percent: VENOM_STRIKE_POISON_PERCENT,
            shield_bash_divisor: SHIELD_BASH_DIVISOR,
            shield_bash_cooldown: SHIELD_BASH_COOLDOWN,
            shield_bash_stun_chance: SHIELD_BASH_STUN_CHANCE,
            shield_bash_stun_turns: SHIELD_BASH_STUN_TURNS,
            lullaby_cooldown: LULLABY_COOLDOWN,
            lullaby_sleep_chance: LULLABY_SLEEP_CHANCE,
            lullaby_sleep_turns: LULLABY_SLEEP_TURNS,
            purify_cooldown: PURIFY_COOLDOWN,
            mend_cooldown: MEND_COOLDOWN,
            mend_heal_percent: MEND_HEAL_PERCENT,
            silence_cooldown: SILENCE_COOLDOWN,
            silence_chance: SILENCE_CHANCE,
            silence_turns: SILENCE_TURNS,
            flee_level_gap: FLEE_LEVEL_GAP,
            heal_below_percent: HEAL_BELOW_PERCENT,
            panic_below_percent: PANIC_BELOW_PERCENT,
            area_min_targets: AREA_MIN_TARGETS as u32,
            interrupt_skills: INTERRUPT_SKILLS.to_vec(),
        }
    }
}

/// Fingerprint of a set of rules: FNV-1a 64 over their canonical encoding.
pub fn rules_hash(rules: &CombatRules) -> u64 {
    fnv64(&to_bytes(rules))
}

/// The setup parts a fight replay records and checks: `rules`, the
/// fingerprint of [`CombatRules::current`].
pub fn setup_parts() -> Vec<(&'static str, u64)> {
    vec![("rules", rules_hash(&CombatRules::current()))]
}
