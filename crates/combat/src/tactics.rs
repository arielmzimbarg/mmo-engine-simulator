//! Tactics: what a fighter does on its turn when it has no [`Order`](crate::Order).
//! For enemies this is their AI, chosen per enemy as a difficulty level
//! ([`Fighter::with_tactics`](crate::Fighter::with_tactics)); for players it is
//! auto-battle. The default is [`Tactics::Normal`].
//!
//! The decision is made **when the fighter's turn comes** (after its guard
//! ended and its ailments acted), from the state at that moment, and is
//! **deterministic**: it draws nothing from the stream (only the chosen
//! action does, as any action would). Ties are always broken by roster order
//! (and items by id order), so the same state always gives the same action.
//! [`Fight::decide`] shows what a fighter would do now.
//!
//! # The rules
//!
//! The first rule that applies, in order; each level uses some of them.
//!
//! | # | rule | Wild | Easy | Normal | Hard |
//! |---|---|---|---|---|---|
//! | 1 | **Retreat** from opponents [`FLEE_LEVEL_GAP`]+ levels above it | yes | yes | yes | yes |
//! | 2 | **Heal** an ally at or below [`HEAL_BELOW_PERCENT`] % of its max hp | – | – | yes | yes |
//! | 3 | **Panic**: flee when jolted at or below [`PANIC_BELOW_PERCENT`] % hp | – | yes | yes | – |
//! | 4 | **Brace**: defend when one more such blow would defeat it | – | – | yes | yes |
//! | 5 | **Free** an ally who loses turns, or a silenced caster | – | – | – | yes |
//! | 6 | **Lullaby** when it can put [`AREA_MIN_TARGETS`] opponents to sleep | – | – | yes | yes |
//! | 7 | **Sweep** when [`AREA_MIN_TARGETS`] opponents are in the fight | – | – | yes | yes, if none is asleep |
//! | 8 | pick the **target** | random | weakest | fewest hits | fewest hits, no waking, healers first |
//! | 9 | **Finish**: a plain attack if it defeats the target | – | – | – | yes |
//! | 10 | **Interrupt**: silence the target if it is about to cast | – | – | yes | yes |
//! | 11 | **Ailment** on the target (stun, burn, item) | – | – | yes | yes |
//! | 12 | **PowerStrike** the target | – | – | yes | yes |
//! | 13 | **Attack** the target | yes | yes | yes | yes |
//!
//! A skill "is ready" when the fighter knows it, its cooldown is over, and the
//! fighter is not silenced. An ailment "can land" on a fighter that does not
//! already have it and whose resistance to it is below 1. Allies include the
//! fighter itself. A fighter is **jolted** when it took a critical hit or a
//! hit on an element it is weak to since its last turn (`jolted` holds the
//! worst such hit's damage; see [`crate::fight`]).
//!
//! 1. **Retreat.** If the highest level among active opponents is at least
//!    its own level + [`FLEE_LEVEL_GAP`]: flee. (With the default level 1 on
//!    both sides this never happens; set levels with `with_level` /
//!    `Fighter::from_enemy`.)
//! 2. **Heal.** Allies with `hp < max_hp` and `hp * 100 <= max_hp *
//!    HEAL_BELOW_PERCENT`; the one with the lowest `hp / max_hp`. Tool: `Mend`
//!    if ready, else the supportive item with the largest `heal_hp > 0`. No
//!    tool: the rule does not apply.
//! 3. **Panic** (Easy, Normal). Jolted, and `hp * 100 <= max_hp *
//!    PANIC_BELOW_PERCENT`: flee. (Wild beasts fight on when hurt, so `Wild`
//!    fighters of equal levels play exactly the first version of the rules;
//!    Hard ones brace instead.)
//! 4. **Brace.** Jolted, and `jolted >= hp` (one more blow like it would
//!    defeat it): defend (halves the next hits until its next turn).
//! 5. **Free** (Hard). Allies, most urgent first: stunned or asleep (they lose
//!    turns), then silenced while knowing a skill; ties by roster. The first
//!    one it can help: `Purify` if ready, else the supportive item curing the
//!    most of the ailments that made it urgent (at least one). (Burn is not
//!    worth a turn: curing it cost more fights than it saved, see below.)
//! 6. **Lullaby** if ready and sleep can land on at least [`AREA_MIN_TARGETS`]
//!    opponents.
//! 7. **Sweep** if ready and at least [`AREA_MIN_TARGETS`] opponents are in the
//!    fight (Hard: and none of them is asleep, so nobody is woken).
//! 8. **Target.** Wild: a random opponent (`Attack { target: None }`). Easy:
//!    the *weakest* (fewest hit points). Normal and Hard: for each opponent,
//!    `damage` = its plain attack's damage without a crit, scaled by the
//!    opponent's affinity for its element (so weaknesses are exploited and
//!    resistances avoided) and divided by the guard if the opponent defends,
//!    and `hits = ceil(hp / damage)`, the attacks needed to defeat it.
//!    Smallest key:
//!    - Normal: `(hits, most damage, fewest hp, roster)`: kills first, then
//!      where its damage matters most. (Neither "weakest" nor "most damage"
//!      alone: the first ignores defense, the second ignores hp.)
//!    - Hard: `(wakes, hits, healer, most damage, fewest hp, roster)`, where
//!      `wakes` puts last a sleeping opponent the hit would not defeat, and
//!      `healer` puts first opponents that know `Mend` or `Purify`.
//! 9. **Finish** (Hard). If `damage >= hp`: attack (keeps the cooldowns).
//! 10. **Interrupt.** If `Silence` is ready, silence can land on the target, and
//!     the target **is about to cast**: its own tactics, asked what it would do
//!     at its next turn (judged for the next round), answer one of the
//!     [`INTERRUPT_SKILLS`]. (The prediction makes no predictions of its own.
//!     `Wild` and `Easy` fighters never cast.)
//! 11. **Ailment** on the target, the first that applies: `ShieldBash` if ready
//!     and stun can land; `FlameStrike` if ready and burn can land; the first
//!     offensive item whose ailment can land.
//! 12. **PowerStrike** the target if ready.
//! 13. **Attack** the target.
//!
//! # Why these rules
//!
//! Measured on 400 seeds of a 3-player party against 4 skilled enemies
//! (`tactics::difficulty_is_ordered` keeps this true): silencing anyone
//! who merely *could* cast, or silencing before using area skills, made Hard
//! easier than Normal (the silences cost attacks and landed on fighters that
//! were not going to cast); so did spending turns curing burn. Predicting
//! the cast, keeping to high-impact skills and to the chosen target, made both
//! levels clearly harder, and Hard harder than Normal.
//!
//! Retreat, panic and brace were added later and measured the same way: the
//! ladder still holds (an enemy that flees counts as a player success).
//!
//! Not yet: per-enemy rule tuning; the constants here are placeholders.

use crate::fight::{affinity_damage, attack_damage, guarded_damage};
use crate::state::{Action, Ailment, Fight, Fighter, Side, Skill, Tactics};
use game_contracts::{EntityId, ItemId};
use game_core::Fixed;
use std::cmp::Reverse;

/// Rule 1: a fighter flees opponents at least this many levels above it. Placeholder value.
pub const FLEE_LEVEL_GAP: u32 = 5;

/// Rule 2: allies at or below this percentage of their max hp get healed. Placeholder value.
pub const HEAL_BELOW_PERCENT: u32 = 35;

/// Rule 3: a jolted fighter at or below this percentage of its max hp flees. Placeholder value.
pub const PANIC_BELOW_PERCENT: u32 = 25;

/// Rules 6 and 7: area skills are used against at least this many opponents. Placeholder value.
pub const AREA_MIN_TARGETS: usize = 2;

/// Rule 10: the skills worth silencing a fighter who is about to cast them:
/// heals and cures undo damage, area skills hit everyone. Placeholder choice.
pub const INTERRUPT_SKILLS: [Skill; 4] = [Skill::Mend, Skill::Purify, Skill::Sweep, Skill::Lullaby];

const _: () = {
    assert!(HEAL_BELOW_PERCENT <= 100, "HEAL_BELOW_PERCENT must be <= 100");
    assert!(PANIC_BELOW_PERCENT <= 100, "PANIC_BELOW_PERCENT must be <= 100");
    assert!(FLEE_LEVEL_GAP >= 1, "FLEE_LEVEL_GAP must be >= 1, or fighters flee their equals");
};

impl Fight {
    /// What fighter `id` would do by its tactics if its turn came now, at the
    /// start of the next round (round `self.round + 1`). `None` if the fight
    /// is over, or `id` is not an active fighter of it. (For `Wild`, the random
    /// target is picked only when the attack happens.)
    pub fn decide(&self, id: EntityId) -> Option<Action> {
        let (side, i) = self.locate(id)?;
        (!self.is_over() && self.team(side)[i].is_active()).then(|| self.decide_for(side, i, self.round + 1))
    }

    /// The tactics of `team(side)[i]`, which is active, for a turn in round `now`.
    pub(crate) fn decide_for(&self, side: Side, i: usize, now: u32) -> Action {
        let me = &self.team(side)[i];
        // 1. Retreat.
        let strongest = self.foes(side).map(|t| t.level).max().expect("an opponent is active");
        if strongest >= me.level.saturating_add(FLEE_LEVEL_GAP) {
            return Action::Flee;
        }
        match me.tactics {
            // 3. Panic, 8. and 13.
            Tactics::Easy if panics(me) => Action::Flee,
            Tactics::Wild => Action::Attack { target: None },
            Tactics::Easy => {
                let weakest = self.foes(side).min_by_key(|t| t.hp).expect("an opponent is active");
                Action::Attack { target: Some(weakest.id) }
            }
            Tactics::Normal => Plan { fight: self, now, predicting: false }.plan(side, i, false),
            Tactics::Hard => Plan { fight: self, now, predicting: false }.plan(side, i, true),
        }
    }

    /// Active opponents of side `side`, in roster order.
    fn foes(&self, side: Side) -> impl Iterator<Item = &Fighter> {
        self.team(side.other()).iter().filter(|f| f.is_active())
    }

    /// Active allies of side `side` (the actor included), in roster order.
    fn friends(&self, side: Side) -> impl Iterator<Item = &Fighter> {
        self.team(side).iter().filter(|f| f.is_active())
    }
}

/// A decision for a turn in round `now`.
struct Plan<'a> {
    fight: &'a Fight,
    now: u32,
    /// Predicting an opponent's move: no predictions of our own (no rule 10).
    predicting: bool,
}

impl<'a> Plan<'a> {
    fn foes(&self, side: Side) -> impl Iterator<Item = &'a Fighter> + use<'a> {
        self.fight.foes(side)
    }

    fn friends(&self, side: Side) -> impl Iterator<Item = &'a Fighter> + use<'a> {
        self.fight.friends(side)
    }

    /// Whether `me` can use `skill` in this turn.
    fn ready(&self, me: &Fighter, skill: Skill) -> bool {
        !me.has(Ailment::Silence) && me.skills.get(&skill).is_some_and(|&r| r <= self.now)
    }

    /// Whether opponent `t` (of side `side.other()`), by its own tactics, would
    /// use one of the [`INTERRUPT_SKILLS`] at its next turn (judged for round
    /// `now + 1`).
    fn about_to_cast(&self, side: Side, t: &Fighter) -> bool {
        let hard = match t.tactics {
            Tactics::Wild | Tactics::Easy => return false,
            Tactics::Normal => false,
            Tactics::Hard => true,
        };
        let j = self.fight.team(side.other()).iter().position(|f| f.id == t.id).expect("in the fight");
        let theirs = Plan { fight: self.fight, now: self.now + 1, predicting: true };
        let move_ = theirs.plan(side.other(), j, hard);
        matches!(move_, Action::UseSkill { skill, .. } if INTERRUPT_SKILLS.contains(&skill))
    }

    /// Rules 2 to 13 for Normal and Hard (see the module docs).
    fn plan(&self, side: Side, i: usize, hard: bool) -> Action {
        let me = &self.fight.team(side)[i];
        let skill = |s: Skill, target: Option<EntityId>| Action::UseSkill { skill: s, target };

        // 2. Heal.
        let low = self
            .friends(side)
            .filter(|a| a.hp < a.stats.max_hp)
            .filter(|a| u64::from(a.hp) * 100 <= u64::from(a.stats.max_hp) * u64::from(HEAL_BELOW_PERCENT))
            .min_by(|a, b| {
                (u64::from(a.hp) * u64::from(b.stats.max_hp)).cmp(&(u64::from(b.hp) * u64::from(a.stats.max_hp)))
            });
        if let Some(ally) = low {
            if self.ready(me, Skill::Mend) {
                return skill(Skill::Mend, Some(ally.id));
            }
            let potion = me
                .items
                .iter()
                .filter(|(_, c)| !c.effect.is_offensive() && c.effect.heal_hp > 0)
                .min_by_key(|(_, c)| Reverse(c.effect.heal_hp));
            if let Some((item, _)) = potion {
                return Action::UseItem { item: item.clone(), target: Some(ally.id) };
            }
        }

        // 3. Panic (Normal), 4. Brace.
        if !hard && panics(me) {
            return Action::Flee;
        }
        if me.jolted > 0 && me.jolted >= me.hp {
            return Action::Defend;
        }

        // 5. Free an ally (Hard).
        if hard && let Some(action) = self.free_an_ally(side, me) {
            return action;
        }

        // 6. Lullaby, 7. Sweep.
        let sleepy = self.foes(side).filter(|t| can_land(t, Ailment::Sleep)).count();
        if self.ready(me, Skill::Lullaby) && sleepy >= AREA_MIN_TARGETS {
            return skill(Skill::Lullaby, None);
        }
        if self.ready(me, Skill::Sweep)
            && self.foes(side).count() >= AREA_MIN_TARGETS
            && (!hard || !self.foes(side).any(|t| t.has(Ailment::Sleep)))
        {
            return skill(Skill::Sweep, None);
        }

        // 8. Target.
        let damage = |t: &Fighter| {
            let d = affinity_damage(attack_damage(me.stats.attack, t.stats.defense, false), t.affinity(me.element));
            if t.guarding { guarded_damage(d) } else { d }
        };
        let hits = |t: &Fighter| t.hp.div_ceil(damage(t));
        let target = if hard {
            let healer = |t: &Fighter| !(t.skills.contains_key(&Skill::Mend) || t.skills.contains_key(&Skill::Purify));
            let wakes = |t: &Fighter| t.has(Ailment::Sleep) && damage(t) < t.hp;
            self.foes(side).min_by_key(|t| (wakes(t), hits(t), healer(t), Reverse(damage(t)), t.hp))
        } else {
            self.foes(side).min_by_key(|t| (hits(t), Reverse(damage(t)), t.hp))
        }
        .expect("an opponent is active");
        let at = Some(target.id);

        // 9. Finish (Hard).
        if hard && damage(target) >= target.hp {
            return Action::Attack { target: at };
        }

        // 10. Interrupt.
        if !self.predicting
            && self.ready(me, Skill::Silence)
            && can_land(target, Ailment::Silence)
            && self.about_to_cast(side, target)
        {
            return skill(Skill::Silence, at);
        }

        // 11. Ailment on the target.
        if self.ready(me, Skill::ShieldBash) && can_land(target, Ailment::Stun) {
            return skill(Skill::ShieldBash, at);
        }
        if self.ready(me, Skill::FlameStrike) && can_land(target, Ailment::Burn) {
            return skill(Skill::FlameStrike, at);
        }
        let inflicting =
            me.items.iter().find(|(_, c)| c.effect.inflicts.as_ref().is_some_and(|inf| can_land(target, inf.ailment)));
        if let Some((item, _)) = inflicting {
            return Action::UseItem { item: item.clone(), target: at };
        }

        // 12. PowerStrike, 13. Attack.
        if self.ready(me, Skill::PowerStrike) {
            return skill(Skill::PowerStrike, at);
        }
        Action::Attack { target: at }
    }

    /// Rule 5: the most urgent ally `me` can free from an ailment, and how.
    fn free_an_ally(&self, side: Side, me: &Fighter) -> Option<Action> {
        let urgent = |a: &Fighter| -> (u8, Vec<Ailment>) {
            if a.has(Ailment::Stun) || a.has(Ailment::Sleep) {
                (3, [Ailment::Stun, Ailment::Sleep].into_iter().filter(|x| a.has(*x)).collect())
            } else if a.has(Ailment::Silence) && !a.skills.is_empty() {
                (2, vec![Ailment::Silence])
            } else {
                (0, Vec::new())
            }
        };
        let mut allies: Vec<(u8, usize, &Fighter, Vec<Ailment>)> = self
            .friends(side)
            .enumerate()
            .map(|(n, a)| {
                let (level, ailments) = urgent(a);
                (level, n, a, ailments)
            })
            .filter(|(level, ..)| *level > 0)
            .collect();
        allies.sort_by_key(|(level, n, ..)| (Reverse(*level), *n));
        for (_, _, ally, ailments) in allies {
            if self.ready(me, Skill::Purify) {
                return Some(Action::UseSkill { skill: Skill::Purify, target: Some(ally.id) });
            }
            let cures = |item: &(&ItemId, &crate::Consumable)| {
                ailments.iter().filter(|x| item.1.effect.cures.contains(x)).count()
            };
            let best = me
                .items
                .iter()
                .filter(|it| !it.1.effect.is_offensive() && cures(it) > 0)
                .min_by_key(|it| Reverse(cures(it)));
            if let Some((item, _)) = best {
                return Some(Action::UseItem { item: item.clone(), target: Some(ally.id) });
            }
        }
        None
    }
}

/// Rule 3: jolted, and at or below [`PANIC_BELOW_PERCENT`] % of its max hp.
fn panics(me: &Fighter) -> bool {
    me.jolted > 0 && u64::from(me.hp) * 100 <= u64::from(me.stats.max_hp) * u64::from(PANIC_BELOW_PERCENT)
}

/// Whether `ailment` can land on `t`: it does not have it, and is not immune.
fn can_land(t: &Fighter, ailment: Ailment) -> bool {
    !t.has(ailment) && t.resistance(ailment) < Fixed::ONE
}

