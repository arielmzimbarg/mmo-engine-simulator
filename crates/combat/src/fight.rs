//! The rules of a 1-vs-1 fight.
//!
//! A fight is played in rounds. In each round:
//!
//! 1. **Turn order.** The fighter with the higher `speed` acts first. On equal
//!    speed, one draw `rng.below(2)` from the COMBAT stream decides: `0` means
//!    side `a` first, `1` means side `b` first. The tie draw is made once per
//!    round, and only when the speeds are equal.
//! 2. **Attacks.** The first fighter attacks, then (if still standing) the second.
//!    An attack:
//!    - base damage = `max(1, attack - defense)` (saturating: never below 1);
//!    - crit: one draw `rng.chance(crit_chance)` per attack, always made, even
//!      when `crit_chance` is 0 or 1; a crit doubles the damage (saturating at
//!      `u32::MAX`);
//!    - emits `Damage`, then lowers the target's hp (saturating at 0);
//!    - at 0 hp emits `Defeated` and the fight ends: [`Outcome::Won`].
//! 3. **Round cap.** After [`MAX_ROUNDS`] rounds with both fighters standing,
//!    the fight ends as [`Outcome::Draw`].
//!
//! Draw order per round is therefore: `[tie draw]`, first attacker's crit,
//! second attacker's crit (if it gets to act).

use crate::state::{CombatEvent, Fight, Fighter, Outcome};
use game_contracts::{EntityId, GameEvent};
use game_core::{Rng, StreamId, Streams};

/// Rounds after which a fight with both fighters standing ends in a draw.
/// Every attack deals at least 1 damage, so any fight where both fighters have
/// `max_hp <= MAX_ROUNDS` ends with a winner before the cap.
pub const MAX_ROUNDS: u32 = 1_000;

/// Damage of one attack before randomness: `max(1, attack - defense)`.
pub fn base_damage(attack: u32, defense: u32) -> u32 {
    attack.saturating_sub(defense).max(1)
}

/// Damage of one attack: base damage, doubled on a crit.
pub fn attack_damage(attack: u32, defense: u32, crit: bool) -> u32 {
    let base = base_damage(attack, defense);
    if crit { base.saturating_mul(2) } else { base }
}

/// Which side acts first this round. Draws from `rng` only on a speed tie.
pub fn a_acts_first(a_speed: u32, b_speed: u32, rng: &mut Rng) -> bool {
    match a_speed.cmp(&b_speed) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => rng.below(2) == 0,
    }
}

impl Fight {
    /// A new fight between `a` and `b`, drawing from `rng`, which must be the
    /// COMBAT stream (`streams.get(StreamId::COMBAT)`).
    ///
    /// Panics if the two fighters share an id or either starts at 0 hp.
    pub fn new(a: Fighter, b: Fighter, rng: Rng) -> Fight {
        assert!(a.id != b.id, "a fighter cannot fight itself ({:?})", a.id);
        assert!(!a.is_defeated() && !b.is_defeated(), "fighters must start with hp > 0");
        Fight { a, b, round: 0, rng, events: Vec::new(), outcome: Outcome::Ongoing }
    }

    /// A new fight using the COMBAT stream of a fresh game with global `seed`.
    pub fn from_seed(seed: u64, a: Fighter, b: Fighter) -> Fight {
        let rng = Streams::new(seed).get(StreamId::COMBAT).clone();
        Fight::new(a, b, rng)
    }

    pub fn is_over(&self) -> bool {
        self.outcome != Outcome::Ongoing
    }

    /// The winner, once the fight is won.
    pub fn winner(&self) -> Option<EntityId> {
        match self.outcome {
            Outcome::Won { winner, .. } => Some(winner),
            _ => None,
        }
    }

    /// The events as contract [`GameEvent`]s.
    pub fn game_events(&self) -> Vec<GameEvent> {
        self.events.iter().map(GameEvent::from).collect()
    }

    /// Play one round (see the module docs). Does nothing once the fight is over.
    pub fn play_round(&mut self) {
        if self.is_over() {
            return;
        }
        self.round += 1;
        let a_first = a_acts_first(self.a.stats.speed, self.b.stats.speed, &mut self.rng);
        let (first, second) = if a_first {
            (&mut self.a, &mut self.b)
        } else {
            (&mut self.b, &mut self.a)
        };
        let mut outcome = attack(first, second, &mut self.rng, &mut self.events);
        if outcome == Outcome::Ongoing {
            outcome = attack(second, first, &mut self.rng, &mut self.events);
        }
        if outcome == Outcome::Ongoing && self.round >= MAX_ROUNDS {
            outcome = Outcome::Draw;
        }
        self.outcome = outcome;
    }

    /// Play rounds until the fight is over.
    pub fn run(&mut self) {
        while !self.is_over() {
            self.play_round();
        }
    }
}

/// One attack by `attacker` on `target`. Returns `Won` if the target fell.
fn attack(
    attacker: &Fighter,
    target: &mut Fighter,
    rng: &mut Rng,
    events: &mut Vec<CombatEvent>,
) -> Outcome {
    let crit = rng.chance(attacker.stats.crit_chance);
    let amount = attack_damage(attacker.stats.attack, target.stats.defense, crit);
    events.push(CombatEvent::Damage { attacker: attacker.id, target: target.id, amount, crit });
    target.hp = target.hp.saturating_sub(amount);
    if target.is_defeated() {
        events.push(CombatEvent::Defeated { entity: target.id, by: attacker.id });
        Outcome::Won { winner: attacker.id, loser: target.id }
    } else {
        Outcome::Ongoing
    }
}

/// The result of a whole fight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FightResult {
    /// `None` on a draw (round cap reached).
    pub winner: Option<EntityId>,
    /// Rounds played.
    pub rounds: u32,
    /// Every event, as contract events.
    pub events: Vec<GameEvent>,
    /// The final state (fighters' hp, stream position, combat events).
    pub fight: Fight,
}

/// Run a fight between `a` and `b` to completion, drawing from `rng` (the COMBAT stream).
pub fn run_fight(a: Fighter, b: Fighter, rng: Rng) -> FightResult {
    let mut fight = Fight::new(a, b, rng);
    fight.run();
    FightResult { winner: fight.winner(), rounds: fight.round, events: fight.game_events(), fight }
}
