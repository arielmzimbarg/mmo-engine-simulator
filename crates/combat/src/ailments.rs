//! Ailments: poison, stun, sleep and silence. They are part of the fight
//! state: each fighter's `ailments` holds what it suffers from now (turns
//! left, power, source) and `resist` its resistances.
//!
//! **Inflicting.** Skills (`VenomStrike`, `ShieldBash`, `Lullaby`, `Silence`) and
//! offensive items try to inflict an ailment with an [`Infliction`]. One draw
//! `rng.chance(p)` from the COMBAT stream, always made, with
//! `p = chance * (1 - resistance)` ([`infliction_chance`]; `Fixed` arithmetic,
//! 4 decimals, rounded half away from zero). A resistance of 1 makes the
//! target immune (`p = 0`, the draw is still made).
//! - success: `AilmentApplied`. If the target already has that ailment it is
//!   refreshed, not stacked: turns and power become the larger of old and
//!   new, and the source becomes the new one.
//! - failure: `AilmentResisted`; nothing changes.
//!
//! A hit skill tries its ailment only if the target is still active after the
//! hit (no draw otherwise).
//!
//! **Start of the afflicted fighter's turn**, after its guard ends, in order:
//! 1. **Poison**: it loses `power` hit points (not reduced by defense or guard;
//!    overkill not counted), emitting `PoisonDamage` (a contract `Damage` from
//!    the source). The source's `damage_dealt` grows by the hit points removed.
//!    If that defeats it: `Defeated` by the source, and the turn is over.
//!    Otherwise the poison loses one turn.
//! 2. **Stun or sleep**: if it has either, it loses the turn (`TurnLost`), and
//!    each of the two it has loses one turn.
//! 3. Otherwise it acts.
//!
//! **Silence**: a silenced fighter cannot use skills. An order to use one is
//! refused while it is silenced (`Rejection::Silenced`); if it is silenced
//! during the round, before its turn, the skill is blocked when the turn
//! comes (`SkillBlocked`): the turn is lost and the skill does not go on
//! cooldown. **At the end of each of its turns** (acted, lost or blocked),
//! if still active, a silenced fighter's silence loses one turn. So a silence
//! of `n` turns covers its next `n` turns, the current one included if it has
//! not acted yet this round.
//!
//! An ailment that reaches 0 turns ends (`AilmentEnded`), right after the
//! event that used its last turn.
//!
//! **Waking.** A hit (any `Damage` from an attack or skill, not poison) on a
//! sleeping fighter that survives it ends the sleep (`AilmentEnded`).
//!
//! **Curing.** `Purify` ends every ailment of its target; a supportive item
//! ends the ailments in its `cures` the target has. One `AilmentEnded` each,
//! in ailment order (poison, stun, sleep, silence).
//!
//! **Lifetime.** By default ailments last only for the fight: when it ends
//! they are all removed, without events ([`AilmentsAfterFight::Clear`]). A
//! developer can keep them instead ([`AilmentsAfterFight::Keep`], per fight):
//! they stay in the final state, and `Fight::new` keeps the ailments fighters
//! bring, so they carry into the next fight. A carried ailment keeps its
//! source even if that fighter is not in the new fight (its poison damage is
//! then credited to nobody). A defeated or fled fighter keeps its ailments,
//! with no effect. Orders for a stunned or sleeping fighter are accepted: it
//! may be woken or cured before its turn; if not, the order is lost with the
//! turn.

use crate::state::{Affliction, Ailment, AilmentsAfterFight, CombatEvent, Fight, Infliction, Side};
use game_contracts::EntityId;
use game_core::Fixed;

/// Chance that an infliction lands: `chance * (1 - resist)`, with both
/// clamped to 0..=1.
pub fn infliction_chance(chance: Fixed, resist: Fixed) -> Fixed {
    let chance = chance.clamp(Fixed::ZERO, Fixed::ONE);
    let resist = resist.clamp(Fixed::ZERO, Fixed::ONE);
    (chance * (Fixed::ONE - resist)).clamp(Fixed::ZERO, Fixed::ONE)
}

impl Fight {
    /// `source` tries to give `team(side)[t]` the ailment of `inf` (one draw).
    pub(crate) fn inflict(&mut self, source: EntityId, side: Side, t: usize, inf: &Infliction) {
        let target = &self.team(side)[t];
        let p = infliction_chance(inf.chance, target.resistance(inf.ailment));
        let landed = self.rng.chance(p);
        let target = &mut self.team_mut(side)[t];
        let id = target.id;
        if !landed {
            self.events.push(CombatEvent::AilmentResisted { source, target: id, ailment: inf.ailment });
            return;
        }
        let now = match target.ailments.get(&inf.ailment) {
            Some(old) => Affliction { turns: old.turns.max(inf.turns), power: old.power.max(inf.power), source },
            None => Affliction { turns: inf.turns, power: inf.power, source },
        };
        let turns = now.turns;
        target.ailments.insert(inf.ailment, now);
        self.events.push(CombatEvent::AilmentApplied { source, target: id, ailment: inf.ailment, turns });
    }

    /// The start of `team(side)[i]`'s turn (see the module docs). Returns
    /// whether it may act.
    pub(crate) fn start_turn(&mut self, side: Side, i: usize) -> bool {
        let fighter = &mut self.team_mut(side)[i];
        let id = fighter.id;
        if let Some(poison) = fighter.ailments.get(&Ailment::Poison).cloned() {
            let removed = poison.power.min(fighter.hp);
            fighter.hp -= removed;
            let defeated = fighter.is_defeated();
            if let Some((s, j)) = self.locate(poison.source) {
                let source = &mut self.team_mut(s)[j];
                source.damage_dealt = source.damage_dealt.saturating_add(u64::from(removed));
            }
            self.events.push(CombatEvent::PoisonDamage { source: poison.source, target: id, amount: poison.power });
            if defeated {
                self.events.push(CombatEvent::Defeated { entity: id, by: poison.source });
                return false;
            }
            self.use_turn_of(side, i, Ailment::Poison);
        }
        let fighter = &self.team(side)[i];
        if fighter.has(Ailment::Stun) || fighter.has(Ailment::Sleep) {
            self.events.push(CombatEvent::TurnLost { entity: id });
            for ailment in [Ailment::Stun, Ailment::Sleep] {
                if self.team(side)[i].has(ailment) {
                    self.use_turn_of(side, i, ailment);
                }
            }
            return false;
        }
        true
    }

    /// The end of `team(side)[i]`'s turn: a silence wears down (see the module docs).
    pub(crate) fn end_turn(&mut self, side: Side, i: usize) {
        let fighter = &self.team(side)[i];
        if fighter.is_active() && fighter.has(Ailment::Silence) {
            self.use_turn_of(side, i, Ailment::Silence);
        }
    }

    /// One turn of `ailment` on `team(side)[i]` is used up; it ends at 0.
    fn use_turn_of(&mut self, side: Side, i: usize, ailment: Ailment) {
        let fighter = &mut self.team_mut(side)[i];
        let a = fighter.ailments.get_mut(&ailment).expect("has the ailment");
        a.turns -= 1;
        if a.turns == 0 {
            self.end_ailment(side, i, ailment);
        }
    }

    /// `team(side)[i]` no longer has `ailment` (if it had it).
    pub(crate) fn end_ailment(&mut self, side: Side, i: usize, ailment: Ailment) {
        let fighter = &mut self.team_mut(side)[i];
        if fighter.ailments.remove(&ailment).is_some() {
            let entity = fighter.id;
            self.events.push(CombatEvent::AilmentEnded { entity, ailment });
        }
    }

    /// Ends each of `ailments` that `team(side)[i]` has, in ailment order.
    pub(crate) fn cure(&mut self, side: Side, i: usize, ailments: impl IntoIterator<Item = Ailment>) {
        let mut list: Vec<Ailment> = ailments.into_iter().collect();
        list.sort();
        list.dedup();
        for ailment in list {
            self.end_ailment(side, i, ailment);
        }
    }

    /// The end of the fight: removes every ailment of every fighter, without
    /// events, unless they are kept ([`AilmentsAfterFight`]).
    pub(crate) fn ailments_at_the_end(&mut self) {
        if self.ailments_after_fight == AilmentsAfterFight::Keep {
            return;
        }
        for f in self.players.iter_mut().chain(&mut self.enemies) {
            f.ailments.clear();
        }
    }
}
