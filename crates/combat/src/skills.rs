//! The skills: who they reach, what they do, their cooldowns. Every number is
//! a named placeholder constant, to be tuned.
//!
//! | skill | reach | effect | cooldown |
//! |---|---|---|---|
//! | `PowerStrike` | one opponent | hit, base damage × [`POWER_STRIKE_MULTIPLIER`] | [`POWER_STRIKE_COOLDOWN`] |
//! | `Sweep` | every opponent | hit each, base damage ÷ [`SWEEP_DIVISOR`] (at least 1) | [`SWEEP_COOLDOWN`] |
//! | `VenomStrike` | one opponent | hit, normal damage; then poison¹ | [`VENOM_STRIKE_COOLDOWN`] |
//! | `ShieldBash` | one opponent | hit, base ÷ [`SHIELD_BASH_DIVISOR`] (min 1), then stun² | [`SHIELD_BASH_COOLDOWN`] |
//! | `Lullaby` | every opponent | no hit; sleep³ on each | [`LULLABY_COOLDOWN`] |
//! | `Purify` | one ally | cures all its ailments | [`PURIFY_COOLDOWN`] |
//! | `Mend` | one ally | heals [`MEND_HEAL_PERCENT`] % of its max hp (at least 1) | [`MEND_COOLDOWN`] |
//! | `Silence` | one opponent | no hit; silence⁴ (it cannot use skills) | [`SILENCE_COOLDOWN`] |
//!
//! ¹ [`venom_strike_poison`], ² [`shield_bash_stun`], ³ [`lullaby_sleep`], ⁴ [`silence_skill`]: the
//! ailment's chance, turns and power. A strike tries its ailment only if the
//! target survives the hit.
//!
//! "Base damage" is `max(1, attack - defense)`; a crit doubles the skill's
//! damage after the factor above. Used in round `r`, a skill may be used again
//! from round `r + cooldown`.

use crate::fight::base_damage;
use crate::state::{Ailment, Infliction, Skill};
use game_core::Fixed;

/// `PowerStrike` base damage is `base_damage` times this. Placeholder value.
pub const POWER_STRIKE_MULTIPLIER: u32 = 2;
/// Rounds from one `PowerStrike` to the next. Placeholder value.
pub const POWER_STRIKE_COOLDOWN: u32 = 3;

/// `Sweep` base damage is `base_damage` divided by this (at least 1). Placeholder value.
pub const SWEEP_DIVISOR: u32 = 2;
/// Rounds from one `Sweep` to the next. Placeholder value.
pub const SWEEP_COOLDOWN: u32 = 4;

/// Rounds from one `VenomStrike` to the next. Placeholder value.
pub const VENOM_STRIKE_COOLDOWN: u32 = 3;
/// Chance that `VenomStrike` poisons (before resistance). Placeholder value: 0.6.
pub const VENOM_STRIKE_POISON_CHANCE: Fixed = Fixed::from_raw(6_000);
/// Turns the `VenomStrike` poison lasts. Placeholder value.
pub const VENOM_STRIKE_POISON_TURNS: u32 = 3;
/// Poison per turn from `VenomStrike`: this percentage of the striker's
/// attack (at least 1). Placeholder value.
pub const VENOM_STRIKE_POISON_PERCENT: u32 = 25;

/// `ShieldBash` base damage is `base_damage` divided by this (at least 1). Placeholder value.
pub const SHIELD_BASH_DIVISOR: u32 = 2;
/// Rounds from one `ShieldBash` to the next. Placeholder value.
pub const SHIELD_BASH_COOLDOWN: u32 = 4;
/// Chance that `ShieldBash` stuns (before resistance). Placeholder value: 0.5.
pub const SHIELD_BASH_STUN_CHANCE: Fixed = Fixed::from_raw(5_000);
/// Turns the `ShieldBash` stun lasts. Placeholder value.
pub const SHIELD_BASH_STUN_TURNS: u32 = 1;

/// Rounds from one `Lullaby` to the next. Placeholder value.
pub const LULLABY_COOLDOWN: u32 = 5;
/// Chance that `Lullaby` puts each opponent to sleep (before resistance). Placeholder value: 0.4.
pub const LULLABY_SLEEP_CHANCE: Fixed = Fixed::from_raw(4_000);
/// Turns the `Lullaby` sleep lasts (unless a hit wakes the sleeper). Placeholder value.
pub const LULLABY_SLEEP_TURNS: u32 = 3;

/// Rounds from one `Purify` to the next. Placeholder value.
pub const PURIFY_COOLDOWN: u32 = 2;

/// Rounds from one `Mend` to the next. Placeholder value.
pub const MEND_COOLDOWN: u32 = 2;
/// `Mend` heals this percentage of the target's max hp (at least 1). Placeholder value.
pub const MEND_HEAL_PERCENT: u32 = 30;

/// Rounds from one `Silence` to the next. Placeholder value.
pub const SILENCE_COOLDOWN: u32 = 4;
/// Chance that `Silence` lands (before resistance). Placeholder value: 0.7.
pub const SILENCE_CHANCE: Fixed = Fixed::from_raw(7_000);
/// Turns the `Silence` skill's silence lasts. Placeholder value.
pub const SILENCE_TURNS: u32 = 2;

// Tuning guards: a placeholder the rules cannot work with fails the build.
const _: () = {
    assert!(POWER_STRIKE_MULTIPLIER >= 1, "POWER_STRIKE_MULTIPLIER must be >= 1");
    assert!(SWEEP_DIVISOR >= 1, "SWEEP_DIVISOR must be >= 1 (divides)");
    assert!(SHIELD_BASH_DIVISOR >= 1, "SHIELD_BASH_DIVISOR must be >= 1 (divides)");
    assert!(POWER_STRIKE_COOLDOWN >= 1, "cooldowns must be >= 1 (one use per round)");
    assert!(SWEEP_COOLDOWN >= 1, "cooldowns must be >= 1 (one use per round)");
    assert!(VENOM_STRIKE_COOLDOWN >= 1, "cooldowns must be >= 1 (one use per round)");
    assert!(SHIELD_BASH_COOLDOWN >= 1, "cooldowns must be >= 1 (one use per round)");
    assert!(LULLABY_COOLDOWN >= 1, "cooldowns must be >= 1 (one use per round)");
    assert!(PURIFY_COOLDOWN >= 1, "cooldowns must be >= 1 (one use per round)");
    assert!(MEND_COOLDOWN >= 1, "cooldowns must be >= 1 (one use per round)");
    assert!(SILENCE_COOLDOWN >= 1, "cooldowns must be >= 1 (one use per round)");
    assert!(SILENCE_CHANCE.raw() >= 0 && SILENCE_CHANCE.raw() <= 10_000, "chance in 0..=1");
    assert!(SILENCE_TURNS >= 1, "an ailment lasts at least 1 turn");
    assert!(VENOM_STRIKE_POISON_CHANCE.raw() >= 0 && VENOM_STRIKE_POISON_CHANCE.raw() <= 10_000, "chance in 0..=1");
    assert!(SHIELD_BASH_STUN_CHANCE.raw() >= 0 && SHIELD_BASH_STUN_CHANCE.raw() <= 10_000, "chance in 0..=1");
    assert!(LULLABY_SLEEP_CHANCE.raw() >= 0 && LULLABY_SLEEP_CHANCE.raw() <= 10_000, "chance in 0..=1");
    assert!(VENOM_STRIKE_POISON_TURNS >= 1, "an ailment lasts at least 1 turn");
    assert!(SHIELD_BASH_STUN_TURNS >= 1, "an ailment lasts at least 1 turn");
    assert!(LULLABY_SLEEP_TURNS >= 1, "an ailment lasts at least 1 turn");
    assert!(MEND_HEAL_PERCENT >= 1, "MEND_HEAL_PERCENT must be >= 1");
};

/// Who a skill affects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// One opponent: `target` as for `Attack` (`None` = random).
    OneOpponent,
    /// Every opponent active when the skill starts, in roster order; `target` must be `None`.
    AllOpponents,
    /// One ally, itself included: `target` as for a supportive item (`None` = itself).
    OneAlly,
}

impl Skill {
    /// Every skill, in tag order.
    pub const ALL: [Skill; 8] = [
        Skill::PowerStrike,
        Skill::Sweep,
        Skill::VenomStrike,
        Skill::ShieldBash,
        Skill::Lullaby,
        Skill::Purify,
        Skill::Mend,
        Skill::Silence,
    ];

    /// Rounds from one use to the next: used in round `r`, usable again from
    /// round `r + cooldown`.
    pub fn cooldown(self) -> u32 {
        match self {
            Skill::PowerStrike => POWER_STRIKE_COOLDOWN,
            Skill::Sweep => SWEEP_COOLDOWN,
            Skill::VenomStrike => VENOM_STRIKE_COOLDOWN,
            Skill::ShieldBash => SHIELD_BASH_COOLDOWN,
            Skill::Lullaby => LULLABY_COOLDOWN,
            Skill::Purify => PURIFY_COOLDOWN,
            Skill::Mend => MEND_COOLDOWN,
            Skill::Silence => SILENCE_COOLDOWN,
        }
    }

    /// Who the skill affects.
    pub fn reach(self) -> Reach {
        match self {
            Skill::PowerStrike | Skill::VenomStrike | Skill::ShieldBash | Skill::Silence => Reach::OneOpponent,
            Skill::Sweep | Skill::Lullaby => Reach::AllOpponents,
            Skill::Purify | Skill::Mend => Reach::OneAlly,
        }
    }

    /// Whether the skill hits (deals damage, with a crit draw) its targets.
    pub fn hits(self) -> bool {
        matches!(self, Skill::PowerStrike | Skill::Sweep | Skill::VenomStrike | Skill::ShieldBash)
    }
}

/// Damage of one hit of `skill`: the skill's base damage (see the module
/// docs), doubled on a crit (saturating). Panics for a skill that does not hit.
pub fn skill_damage(skill: Skill, attack: u32, defense: u32, crit: bool) -> u32 {
    let base = base_damage(attack, defense);
    let base = match skill {
        Skill::PowerStrike => base.saturating_mul(POWER_STRIKE_MULTIPLIER),
        Skill::Sweep => (base / SWEEP_DIVISOR).max(1),
        Skill::VenomStrike => base,
        Skill::ShieldBash => (base / SHIELD_BASH_DIVISOR).max(1),
        Skill::Lullaby | Skill::Purify | Skill::Mend | Skill::Silence => panic!("{skill:?} does not hit"),
    };
    if crit { base.saturating_mul(2) } else { base }
}

/// The poison a `VenomStrike` by a fighter with `attack` tries to inflict:
/// `max(1, attack * VENOM_STRIKE_POISON_PERCENT / 100)` per turn.
pub fn venom_strike_poison(attack: u32) -> Infliction {
    let power = (u64::from(attack) * u64::from(VENOM_STRIKE_POISON_PERCENT) / 100).max(1);
    Infliction {
        ailment: Ailment::Poison,
        chance: VENOM_STRIKE_POISON_CHANCE,
        turns: VENOM_STRIKE_POISON_TURNS,
        power: u32::try_from(power).unwrap_or(u32::MAX),
    }
}

/// The stun a `ShieldBash` tries to inflict.
pub fn shield_bash_stun() -> Infliction {
    Infliction { ailment: Ailment::Stun, chance: SHIELD_BASH_STUN_CHANCE, turns: SHIELD_BASH_STUN_TURNS, power: 0 }
}

/// The sleep a `Lullaby` tries to inflict on each opponent.
pub fn lullaby_sleep() -> Infliction {
    Infliction { ailment: Ailment::Sleep, chance: LULLABY_SLEEP_CHANCE, turns: LULLABY_SLEEP_TURNS, power: 0 }
}

/// The silence a `Silence` tries to inflict.
pub fn silence_skill() -> Infliction {
    Infliction { ailment: Ailment::Silence, chance: SILENCE_CHANCE, turns: SILENCE_TURNS, power: 0 }
}

/// Hit points a `Mend` restores to a fighter with `max_hp` (before the cap):
/// `max(1, max_hp * MEND_HEAL_PERCENT / 100)`.
pub fn mend_amount(max_hp: u32) -> u32 {
    let amount = (u64::from(max_hp) * u64::from(MEND_HEAL_PERCENT) / 100).max(1);
    u32::try_from(amount).unwrap_or(u32::MAX)
}
