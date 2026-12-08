#!/usr/bin/env bash
# Hand-check of the combat front (crates/combat): every test, what it checks,
# lints, the rest of the workspace, and the traps (planted bugs that the tests
# must catch).
#
# Usage: bash crates/combat/check.sh [section...]
#   sections: catalog  - every test with what it checks (cross-checked against
#                        the real test list: a test missing here, or listed
#                        here but gone, fails the check); also written to
#                        crates/combat/TESTS.md
#             tests    - run every combat test, one line per test
#             lint     - clippy (warnings are errors) and rustdoc (broken links are errors)
#             workspace- run the tests of every crate in the workspace
#             traps    - plant each bug of crates/combat/traps/*.patch (and the
#                        repo's tools/mutants/combat-*.patch), run the suite,
#                        report which tests caught it; the source is restored after.
#                        Patches are applied strictly (`patch --fuzz=0`, like
#                        `git apply`): a patch whose context moved is STALE, never
#                        planted at a nearby wrong spot.
#   default: all of them, in that order.
#
# Everything printed is also written to target/combat-check/report.txt; the
# full output of every trap run is in target/combat-check/traps/<trap>.log.
# Exit code 0 only if every section passes and every trap is caught.
#
# A full run takes about 15 minutes, almost all of it in `traps` (one test
# build and run per planted bug); `catalog tests lint` alone take under a minute.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)   # crates/combat
ROOT=$(cd "$HERE/../.." && pwd)       # the workspace
. "$HERE/env.sh"
cd "$ROOT" || exit 2

OUT="$ROOT/target/combat-check"
mkdir -p "$OUT/traps"
exec > >(tee "$OUT/report.txt") 2>&1
export RUST_BACKTRACE=0

sections=("$@")
[ ${#sections[@]} -eq 0 ] && sections=(catalog tests lint workspace traps)
failed=()

banner() { printf '\n==== %s ====\n' "$*"; }

# ---------------------------------------------------------------------------
# The test catalog: <module>::<test>|<what it checks>. One line per test.
# ---------------------------------------------------------------------------
CATALOG=$(cat <<'EOF'
actions::a_failed_flee_costs_the_turn|A failed Flee emits FleeAttempted{escaped: false}; the fighter stays in the fight and does not also attack that round.
actions::a_fled_fighter_is_out_of_the_fight|After a successful flee: orders for the fighter are rejected (ActorNotActive), it is never hit again and keeps its hp; when its partner then falls, the outcome is Fled{Players} and there is no winner.
actions::an_attack_on_a_target_that_fell_this_round_goes_to_another|Two players aim at the same enemy; the first kills it, so the second's attack goes to the remaining enemy (re-targeting, no draw with one candidate).
actions::an_item_can_heal_an_ally_but_not_an_enemy|UseItem on an ally heals the ally and uses one unit; an enemy target is rejected (WrongSide), an unknown id too (UnknownTarget).
actions::an_item_for_an_ally_who_fell_this_round_heals_the_user|The chosen ally is killed earlier in the round; the potion then heals the user itself (exact events).
actions::an_item_heals_up_to_max_hp_and_is_used_up|Potion heals 30, then only up to max hp (21); the used-up item leaves the pouch; a third use is rejected (NoSuchItem).
actions::bad_orders_reject_the_whole_round|Unknown actor, duplicate order, wrong-side target, unknown target: rejected with the right order index and reason, and the fight (stream included) is unchanged. Valid orders for both sides are accepted.
actions::defend_lasts_until_the_defenders_next_turn|Fast defender: the guard covers the enemy's hit in the same round and ends at its next turn. Slow defender: the guard covers the enemy's hit in the next round. Exact events and hp.
actions::enemies_can_flee_too|Orders also work for enemies: a lone enemy that escapes ends the fight as Fled{Enemies}.
actions::flee_is_one_draw_against_the_fastest_opponent|Over 400 seeds: escape == (below(s + o) < s) with o the FASTEST enemy, exactly one draw; an escape ends the fight before the enemies act; escape rate about 9/16.
actions::guard_applies_after_the_crit|A crit on a defending fighter: damage doubled first, then divided by GUARD_DIVISOR; the event says crit.
actions::guard_divides_damage_at_least_one|guarded_damage divides by GUARD_DIVISOR, rounds down, never goes below 1, no overflow at u32::MAX.
actions::only_consumables_go_in_the_pouch|Fighter::with_item panics for a non-consumable (a weapon).
actions::only_damage_and_defeat_are_contract_events|The full event list of a fight with Defend and UseItem; game_events() keeps only Damage and Defeated, in order.
actions::only_known_skills_can_be_used|UseSkill with a skill the fighter does not know is rejected (UnknownSkill).
actions::orders_for_defeated_fighters_or_on_defeated_targets_are_rejected|A defeated actor is rejected (ActorNotActive); attacking a defeated target is rejected (TargetNotActive).
actions::orders_have_a_canonical_text_form_for_replays|Every kind of order round-trips through the canonical text form used by replays; one exact text is pinned.
actions::power_strike_multiplies_damage_and_cools_down|PowerStrike deals base * POWER_STRIKE_MULTIPLIER; ready again in round 1 + POWER_STRIKE_COOLDOWN; rejected with SkillNotReady{ready_round} every round before, accepted that round; the enemy's hp adds up.
actions::skill_damage_by_skill|skill_damage for both skills with and without crit (crit doubles after the skill factor), Sweep never below 1, saturation; Skill::cooldown() equals the constants.
actions::sweep_hits_every_active_enemy_in_roster_order|Sweep with a target is rejected (SkillTakesNoTarget). Sweep hits all 3 enemies in roster order with max(1, base / SWEEP_DIVISOR), a kill emits Defeated right after its hit; cooldown recorded.
actions::sweep_that_clears_the_field_wins_at_once|A Sweep that defeats all 5 enemies ends the fight as Won{Players} before any enemy acts.
actions::the_pouch_adds_up|with_item twice adds the quantities; item_qty of an item not carried is 0.
affinity::a_weak_hit_is_announced_and_scaled_after_the_crit_before_the_guard|A fire crit on a fire-weak, defending enemy: AffinityHit, then Damage = guard(weak(crit(10))) = 15. The order of the steps is pinned.
affinity::affinity_damage_scales_and_never_drops_below_one|affinity_damage: neutral unchanged, weak and resistant scaled by their constants, resistant never below 1, weak saturating.
affinity::crits_and_weak_hits_jolt_the_survivor_until_the_end_of_its_turn|A crit on a weakness sets the target's jolted to the damage; it is cleared at the end of the target's next turn (same round if it acts later, next round otherwise).
affinity::hitting_skills_use_the_attackers_element|A fire Sweep hits a fire-weak and a fire-resistant enemy for weak(sweep) and resisted(sweep).
affinity::level_zero_is_refused|with_level(0) panics.
affinity::levels_come_from_the_contract_and_start_at_one|Fighter::from_enemy takes the contract enemy's level; Fighter::new starts at level 1.
affinity::only_crits_and_weaknesses_jolt_and_only_survivors|Plain and resisted plain hits do not jolt; a resisted crit and a weakness hit do (with the damage taken); a defeated fighter is not jolted.
affinity::resistances_reduce_and_other_elements_are_neutral|An ice hit on an ice-resistant enemy is announced and halved; a lightning hit is neutral and not announced.
ailments::a_bad_round_with_ailments_changes_nothing|A round rejected (duplicate order) while ailments are active leaves the whole fight unchanged.
ailments::a_lost_turn_also_wears_silence_down|Silenced (2 turns) and stunned (1 turn) before its turn: the turn is lost, the stun ends, and the silence loses a turn too.
ailments::a_resistance_above_one_is_refused|with_resistance panics for a resistance above 1.
ailments::a_silence_landing_before_the_turn_blocks_the_ordered_skill|The enemy silences P before P's turn: P's ordered PowerStrike is blocked (SkillBlocked), no cooldown, and the blocked turn counts for the silence. Exact events.
ailments::a_silenced_fighter_cannot_order_skills_but_can_do_the_rest|While silenced: skill orders are refused (Silenced), after UnknownSkill and before SkillNotReady in the check order; Defend and Attack are accepted.
ailments::a_sleeper_woken_before_its_turn_carries_out_its_order|A sleeping enemy hit earlier in the round wakes up and carries out its order (Defend) on its turn.
ailments::a_stunned_fighter_loses_its_turns_then_acts_again|Stun for 2 turns: TurnLost in rounds 1 and 2 (then AilmentEnded), the enemy acts again in round 3. Exact events.
ailments::ailment_state_survives_a_snapshot|A fight with an active poison and a resistance round-trips through the snapshot bytes unchanged.
ailments::ailments_end_with_the_fight_by_default|Default AilmentsAfterFight::Clear: P poisoned during the fight has no ailment afterwards, removed without an event.
ailments::an_ailment_of_zero_turns_is_refused|An infliction lasting 0 turns is refused (panic).
ailments::an_echo_herb_ends_a_silence_before_the_turn|An ally's echo herb ends P's silence before P's turn, so P's ordered skill goes through. Exact events.
ailments::an_infliction_chance_above_one_is_refused|An infliction chance above 1 is refused (panic).
ailments::an_item_cannot_both_help_and_hinder|An item that both heals and inflicts is refused (panic).
ailments::an_item_cures_an_ally|Smelling salts on a sleeping ally wake it (AilmentEnded) and it acts in the same round. Exact events.
ailments::an_offensive_item_at_a_fallen_target_picks_another|A bomb aimed at an enemy killed earlier in the round goes to the other enemy.
ailments::carried_ailments_act_in_the_next_fight|A poison kept from a Keep fight acts in the next fight: it ticks at the start of P's turn, is credited to nobody (its source is absent), and a poison defeat is 'by' that absent source. Exact events.
ailments::full_resistance_is_immunity_and_still_draws|Resistance 1: always AilmentResisted, and exactly the documented draws are made (the roll, then the enemy's crit).
ailments::hits_do_not_end_a_stun|Hitting a stunned enemy does not end the stun: it still loses both turns.
ailments::infliction_chance_is_chance_times_one_minus_resistance|infliction_chance examples: 0.6 / 0.3 / 0.375, immunity, 4-decimal rounding half away from zero, clamping.
ailments::keep_leaves_ailments_in_the_final_state|With AilmentsAfterFight::Keep the poison (turns left, power, source) is still on P after the fight; the events are the same as with Clear.
ailments::offensive_items_target_opponents_and_supportive_items_allies|A bomb at an ally or oneself is WrongSide, an antidote at an enemy is WrongSide; the right sides are accepted; a bomb with no target hits the only enemy.
ailments::one_item_id_has_one_effect|Carrying the same item id with two different effects is refused (panic).
ailments::orders_for_a_stunned_fighter_are_accepted_and_lost|An order for a stunned fighter passes check(); the turn is lost and the order (Defend) is not carried out.
ailments::poison_can_defeat_and_the_poisoner_gets_the_kill|Poison defeats the enemy at the start of its turn: Defeated by the thrower, XP to the thrower, damage credit = hp actually removed, contract events Damage + Defeated.
ailments::poison_does_not_wake_a_sleeper|A sleeping, poisoned enemy: the poison ticks, the turn is lost, and it stays asleep.
ailments::poison_hits_at_the_start_of_each_turn_then_runs_out|Poison for 3 turns at 4: PoisonDamage at the start of each of the enemy's turns, AilmentEnded after the third, none after; hp and the thrower's damage credit add up. Exact events.
ailments::poison_ignores_defense_and_guard|Poison on a defending enemy with defense 50 still removes its full power.
ailments::poison_without_power_is_refused|A poison with power 0 is refused (panic).
ailments::reapplying_refreshes_instead_of_stacking|Poison 3 turns at 4, then 2 turns at 6 from another player: 3 turns, 6 per tick, credited to the second player.
ailments::resistances_are_kept_and_default_to_zero|with_resistance stores the value; an ailment without one has resistance 0.
ailments::silence_covers_the_next_turns_and_ends_after_the_last|A 2-turn silence applied before P's turn covers rounds 1 and 2 and ends (AilmentEnded) right after P's round-2 turn; applied after P's turn it covers rounds 2 and 3.
ailments::sleep_lasts_until_a_hit_wakes_the_sleeper|Sleep for 3 turns: two lost turns, then a hit wakes the enemy (AilmentEnded right after the Damage) and it strikes back in the same round.
ailments::sleep_runs_out_without_hits|Sleep for 2 turns without hits: two lost turns, AilmentEnded, then the enemy acts again.
ailments::statistics_of_a_partial_resistance|60% chance against resistance 0.25 lands about 45% of the time over 600 seeds.
ailments::stunned_and_asleep_both_wear_down_on_one_lost_turn|Stunned (1 turn) and asleep (1 turn): one TurnLost, then both ailments end, stun first.
ailments::supportive_items_cure_what_they_cure_and_nothing_else|Smelling salts heal (capped) but leave a poison; an antidote ends it and the ticks stop. Exact events.
ailments::the_ailments_choice_is_made_before_the_end|with_ailments_after_fight on a finished fight panics.
ailments::the_roll_is_one_draw_against_the_resisted_chance|Over 400 seeds: a 100% sleep powder against resistance 0.5 lands exactly when below(10000) < 5000; about half land.
determinism::different_seeds_give_different_fights|20 seeds give more than 15 distinct results, for 1v1 fights and for 3v5 fights played with the same orders.
determinism::from_seed_uses_the_combat_stream|Fight::from_seed draws from StreamId::COMBAT of the global seed.
determinism::golden_checksum|Pinned 1v1 fight between Wild fighters: winner, 9 rounds and 19 contract events, exactly as in the first version of the rules; the checksum is pinned too (it changes with the state layout or the rules).
determinism::golden_checksum_ai_fight|Pinned AI-only fight (no orders): a Normal auto-battling party against one enemy of each level. Before round 7 the player healer (9/90 hp) would mend itself, and in round 7 the Hard caster tries to silence exactly it; outcome, rounds, events, checksum pinned.
determinism::golden_checksum_ailment_fight|Pinned 3v5 fight with the first seven skills and six kit items, everyone Wild: the same outcome, rounds and events as before silence and tactics existed; 13 event kinds; the survivors' XP equals the XP of the enemies that fell; checksum pinned.
determinism::golden_checksum_team_fight|Pinned 3v5 fight (every fighter Wild: the pre-AI behaviour): all 7 original event kinds occur; damage per player; the worked XP example (pool 86: player 2 dealt the most but fled, gets 0; player 1 gets 39 + bonus 8 = 47; player 3 gets 39); outcome, rounds and events identical to before tactics existed, checksum pinned.
determinism::golden_schema|Pinned schema hash of the Fight state: a change means old snapshots are rejected.
determinism::same_seed_and_orders_same_team_fight|Same seed and same orders give the identical team fight, checksum included.
determinism::same_seed_same_fight|Same seed gives the identical 1v1 fight, checksum included.
determinism::snapshot_mid_ailment_fight_resumes_identically|A fight with ailments in the state (more than 20 fighter-rounds afflicted), snapshotted every round and resumed with the recorded orders, always ends identically.
determinism::snapshot_mid_fight_resumes_identically|A 1v1 fight snapshotted after every round, restored and finished, always ends with the same checksum.
determinism::snapshot_mid_team_fight_resumes_identically|Same for a team fight with recorded orders: guards, cooldowns, pouches, fled flags and damage survive the snapshot.
loot::a_fixed_quantity_is_still_drawn|A table entry with a fixed quantity (2..=2) still draws its quantity: one roll moves LOOT by exactly two raw draws (the pick and the quantity), as game_items::roll_drops does.
loot::a_missing_table_is_refused_before_anything_changes|finish() with a defeated enemy's table missing panics with a clear message, and neither the COMBAT nor the LOOT stream has moved.
loot::a_table_is_rolled_rolls_times|With nothing_weight 0, a table of rolls = 0..4 drops exactly that many stacks, each quantity in its range.
loot::drops_are_rolled_once_at_the_end|roll_drops before the end panics; into_result (no LOOT stream) has no drops; finish has one entry per defeated enemy.
loot::drops_become_contract_item_dropped_events|EnemyDrops::item_dropped_events gives one contract ItemDropped per dropped stack, with the region and the enemy as source.
loot::drops_continue_the_loot_stream_across_fights|The second fight's drops are rolled where the first fight left the game's LOOT stream.
loot::enemies_without_a_table_are_listed_with_nothing_and_players_never_drop|Defeated enemies without a table are listed with table None and no items (and make no draw); a defeated player never drops, even with a table.
loot::every_defeated_enemy_rolls_its_table_in_the_order_they_fell|Three enemies killed in the order 23, 21, 22: drops come in that order, each equal to rolling its table by hand on the game's LOOT stream, and LOOT moved by exactly those rolls.
loot::fled_enemies_drop_nothing_but_those_who_fell_before_do|One enemy killed, the other flees (Fled{Enemies}): only the killed one drops; checked on more than 15 seeds.
loot::loot_draws_only_from_the_loot_stream|After a fight with drops: COMBAT is where the fight left it, LOOT has moved, WORLD and ECONOMY are untouched.
loot::run_fight_in_with_a_missing_table_changes_nothing|The one-call path run_fight_in with a missing table panics before the COMBAT stream is handed back or LOOT is touched.
loot::sample_tables_drop_what_they_list_at_their_rates|The sample wolf (via Fighter::from_enemy and DataSet::drops) killed 2000 times: pelts about 70%, herbs about 10%, nothing about 20%, quantities within their ranges.
loot::the_fallen_drop_whatever_the_outcome_and_survivors_do_not|The players kill one enemy then lose (Won{Enemies}), or kill one then flee (Fled{Players}): the killed enemy still drops; the one still standing does not.
loot::the_same_game_drops_the_same_items|Same seed, same drops; 20 seeds give more than 10 different drop lists.
reference::matches_reference_at_the_round_cap|Unkillable 1v1 fighters: a draw at MAX_ROUNDS with 2 events per round, as in the reference.
reference::matches_reference_exhaustively_on_tiny_fights|2304 tiny 1v1 fights (every combination of small stats, 4 seeds each) match the first version's rules exactly: events, winner, rounds, stream position.
reference::matches_reference_on_random_small_fights|3000 random 1v1 fights without orders between Wild fighters match the first version's rules exactly; both sides win often.
replay::a_changed_order_is_caught_at_its_round|Replacing one recorded order makes verify report a divergence exactly at that round.
replay::a_recorded_fight_verifies_and_round_trips_as_text|Five fights with rich orders, recorded with game_combat::replay::record: the replay (core's format) round-trips as text and verifies to the same final fight.
replay::a_refused_round_replays_identically|A recorded round with a bad order changes nothing (same checksum as the round before) and replays identically.
replay::a_tampered_checksum_and_a_wrong_schema_are_caught|A flipped checksum bit is a divergence at its round; a wrong schema hash is SchemaMismatch.
replay::an_empty_replay_still_checks_the_starting_fight|A replay with no rounds verifies against its own starting fight and is refused (divergence at round 0) for another one: only the start checksum can catch that.
replay::a_replay_records_the_rules_fingerprint|A recorded fight replay carries exactly one setup part, `rules`, the fingerprint of CombatRules::current(), and its text has the line `setup rules=<hash>`.
replay::a_replay_made_under_other_rules_is_refused_by_name|A replay whose `rules` fingerprint differs from this build's is refused before any round with SetupMismatch naming `rules` (recorded and given hashes); a replay with no setup parts is refused too.
replay::every_rule_changes_the_fingerprint|Changing any one of the 34 fields of CombatRules (each number by one, each chance by one raw unit, the interrupt list by one skill) changes rules_hash.
replay::the_current_rules_are_the_constants|CombatRules::current() holds RULES_REVISION and the crate's constants (spot checks across fight, skills and tactics).
replay::another_starting_fight_is_caught_at_round_zero|Verifying from a different starting fight (1 hp less) is a divergence at round 0.
rules::a_fighter_cannot_fight_itself|The same id on both sides panics.
rules::base_damage_is_attack_minus_defense_at_least_one|base_damage = max(1, attack - defense), saturating at both ends.
rules::crit_chance_one_always_crits_zero_never|Crit chance 1 always crits (damage doubled), crit chance 0 never does.
rules::crit_doubles_damage|attack_damage doubles on a crit, saturating (the test the repo's mutant combat-01 targets).
rules::crit_rate_follows_crit_chance|A 25% crit chance gives 400..=600 crits over 2000 hits.
rules::defeat_ends_the_fight_at_once|A one-shot ends the fight in round 1 before the loser acts: exact events, hp, outcome.
rules::faster_fighter_acts_first_whatever_the_side|The faster fighter opens every round, whichever side it is on; no draw without a speed tie.
rules::hp_tracks_damage_until_defeat|hp after every round; the winner after round 4; play_round after the end returns FightOver and changes nothing.
rules::small_fights_always_end_in_exactly_one_defeat|500 random 1v1 fights end with exactly one Defeated, as the last event, and a standing winner.
rules::speed_tie_is_one_draw_below_2|a_acts_first on a speed tie is exactly one below(2) draw, about 50/50.
skills::a_strike_that_kills_makes_no_ailment_roll|VenomStrike and ShieldBash that defeat the target make no ailment draw (only the crit draw) and no ailment event.
skills::every_skill_has_a_reach_and_a_cooldown|The skill table: 8 skills, each one's reach, which ones hit, every cooldown >= 1.
skills::every_skill_is_refused_until_its_cooldown_is_over_and_accepted_that_round|For EVERY skill: used in round 1; refused with SkillNotReady{1 + cooldown} in every round before that (check() and play_round, nothing changes); accepted in round 1 + cooldown, which sets the next ready round.
skills::lullaby_rolls_once_per_opponent_in_roster_order_and_deals_no_damage|Lullaby on 3 enemies (one immune): one roll each in roster order matching the documented draws, no damage, exactly the sleepers lose their turns.
skills::mend_heals_a_share_of_max_hp_capped|Mend heals mend_amount(max hp) of the ally (Healed event); on itself at 95/100 it restores only 5.
skills::new_skill_damage_and_effects|VenomStrike and ShieldBash damage (with crit, minimum 1); VenomStrike poison power from attack (minimum 1, no overflow); mend_amount.
skills::purify_ends_every_ailment_of_an_ally_in_order|Purify on an ally with all four ailments: four AilmentEnded in ailment order (poison, stun, sleep, silence); the ally then acts in the same round.
skills::purify_without_a_target_or_on_a_fallen_ally_purifies_the_user|Purify with no target, or aimed at an ally who fell earlier in the round, cures the user itself.
skills::shield_bash_hits_softer_then_may_stun|Over 300 seeds: ShieldBash damage is base / SHIELD_BASH_DIVISOR; the stun lands exactly per the documented draw; a stunned enemy loses its turn, otherwise it strikes back.
skills::skill_targets_must_be_on_the_right_side|For every skill: the right target side is accepted; the wrong side is WrongSide (SkillTakesNoTarget for area skills); an unknown id is UnknownTarget.
skills::skills_that_do_not_hit_have_no_damage|skill_damage for a skill that does not hit (Lullaby) panics.
skills::the_cooldown_boundary_through_check|For EVERY skill and several rounds: ready round = next round is accepted, ready round = the round after is refused with that round, never used is accepted.
skills::the_silence_skill_rolls_once_and_deals_no_damage|Over 300 seeds: the Silence skill makes exactly one roll (SILENCE_CHANCE) matching the documented draw, deals no damage; both outcomes occur.
skills::two_skills_cool_down_independently|Using PowerStrike does not put Mend on cooldown.
skills::venom_strike_hits_then_may_poison_with_one_more_draw|Over 300 seeds: VenomStrike deals normal damage, then poisons exactly per the documented draw (turns, power from attack, source); both outcomes occur.
streams::a_chain_of_fights_is_deterministic_and_reaches_the_same_place|Five fights in a row on one game: same seed, same fights and same final Streams; another seed, other fights.
streams::continuing_is_not_replaying|A fresh COMBAT stream replays the first fight exactly; the continued stream gives a different second fight.
streams::handing_back_a_running_fight_is_refused|return_stream before the fight is over panics.
streams::handing_back_twice_is_caught|Handing the same fight's stream back twice panics (the stream moved).
streams::other_streams_are_untouched|Two fights on the COMBAT stream leave the LOOT and WORLD streams exactly where they were.
streams::the_result_carries_the_final_stream|FightResult::rng is the final stream, stream_start the first; a from_seed fight can hand its stream to a fresh game of that seed.
streams::the_stream_survives_a_snapshot_of_the_game_mid_fight|The game's Streams and a fight in progress, snapshotted together and restored, then finished and handed back: identical to never stopping.
streams::two_fights_holding_the_stream_at_once_are_caught|Two fights begun from the same Streams before either is handed back: handing back the second panics (it would repeat the first one's draws).
streams::two_fights_in_a_row_continue_the_same_stream|THE continuity test: after fight 1, the game's COMBAT stream is where fight 1 stopped; fight 2 starts there (stream_start) and leaves it further on; fight 2 equals a fight played by hand from fight 1's final stream.
tactics::a_crit_on_a_weakness_makes_a_normal_enemy_panic_and_flee|In a fight: a fire crit on a fire-weak Normal enemy leaves it at 25% and jolted; on its turn it flees.
tactics::a_defending_opponent_is_less_attractive|A one-hit opponent becomes a two-hit one while it defends, so Normal prefers an opponent taking more damage.
tactics::a_silenced_ally_without_skills_needs_no_help|Hard does not Purify a silenced ally that knows no skills; it does if the ally knows one.
tactics::ailment_skills_and_items_only_where_they_can_land|The ailment rule (rule 11), in its order: ShieldBash if stun can land; VenomStrike if the target is already stunned or immune to stun; the sleep powder if stunned and poisoned; PowerStrike when nothing can land.
tactics::an_outleveled_enemy_flees_at_once_and_gives_no_xp|A level-1 enemy against a level-20 hero tries to flee on its first turn, every seed; when it escapes: Fled{Enemies}, 0 XP.
tactics::brace_when_one_more_such_blow_would_defeat_it|Normal defends when jolted >= hp (not when jolted < hp); Hard defends even when low (it never panics); Easy never braces.
tactics::decide_between_rounds_looks_at_the_next_round|Regression for a bug found while writing these tests: between rounds, decide() judges the next round. A PowerStrike coming off cooldown is predicted exactly in the round it becomes usable, and that is what the enemy then does.
tactics::difficulty_is_ordered|Three match-ups, 400 seeds each, every enemy on the same level: player successes (enemies defeated or fled) are Wild >= Easy > Normal > Hard (e.g. 400/400/61/41). Keeps the difficulty ladder true when rules or constants are tuned.
tactics::easy_attacks_the_weakest_and_never_uses_skills_or_items|Easy attacks the opponent with the fewest hp (ties: roster order) even when it knows skills and carries a bomb.
tactics::every_level_retreats_from_opponents_far_above_it|Every level flees when the strongest active opponent is FLEE_LEVEL_GAP levels above, not one level short, and not because of a defeated strong opponent.
tactics::hard_does_not_wake_sleepers_unless_it_can_finish_them|Hard targets an awake opponent over a sleeper it would only wake; Normal takes the sleeper (fewest hits); a sleeper one hit defeats is fine for Hard.
tactics::hard_finishes_with_a_plain_attack|Hard attacks plainly when that defeats the target (keeping PowerStrike); Normal uses PowerStrike.
tactics::hard_frees_the_most_urgent_ally_it_can_help|Hard Purifies the sleeping ally before the poisoned one; Normal frees nobody; with only an antidote Hard attacks (poison is not worth a turn); with smelling salts it wakes the sleeper.
tactics::hard_hunts_healers_first|With equal hits, Hard targets the opponent that knows Mend/Purify, Normal the roster order; a healer needing more hits is not preferred.
tactics::hard_hunts_the_healer_and_silences_it_before_it_heals|Hard targets the healer (equal hits) and, since it is about to mend an ally, silences it; Normal attacks roster-first.
tactics::heal_the_lowest_ally_at_or_below_the_threshold|Mend on an ally exactly at HEAL_BELOW_PERCENT, not at one point above; the ally with the lowest hp share among two; itself when it is the low one.
tactics::heal_with_the_strongest_potion_when_mend_is_not_ready|With Mend cooling down, or while silenced, the AI heals with the potion that heals most.
tactics::healing_comes_before_panic_and_brace|A jolted, low Normal fighter that knows Mend mends itself instead of fleeing.
tactics::lullaby_needs_two_opponents_it_can_put_to_sleep|Lullaby with two awake, non-immune opponents; not when only one of three can be put to sleep.
tactics::no_silence_on_a_silenced_or_immune_target|No interrupt on a target already silenced or immune to silence.
tactics::no_tool_no_heal|A low fighter with neither Mend nor a healing item just attacks.
tactics::nobody_decides_once_the_fight_is_over|decide() returns None after the fight ended.
tactics::normal_breaks_ties_by_damage_then_hp_then_roster|Same hits: more damage first; same damage: fewer hp; all equal: roster order.
tactics::normal_is_the_default_and_decide_needs_an_active_fighter|Fighter::new has Normal tactics; decide() is None for an unknown or defeated fighter.
tactics::normal_prefers_a_kill|Normal attacks the opponent one hit defeats rather than a weaker one behind high defense.
tactics::normal_targets_the_fewest_hits_not_the_weakest|The target rule: Normal attacks the opponent needing 3 hits, not the 10-hp tank needing 10; Easy attacks the tank (weakest).
tactics::only_the_skills_worth_it_are_interrupted|A target about to PowerStrike is not silenced (not in INTERRUPT_SKILLS); one about to Sweep is.
tactics::only_the_target_is_interrupted|A healer about to mend is not silenced when it is not the AI's target.
tactics::panic_flees_when_jolted_and_low_but_not_wild_or_hard|Easy and Normal flee when jolted at PANIC_BELOW_PERCENT hp, not when unjolted or one point above; Wild fights on; Hard does not panic.
tactics::players_without_orders_auto_battle_with_their_tactics|A player without an order mends a low ally by its tactics; with an order it does what it is told.
tactics::silence_the_target_when_it_is_about_to_heal|Normal and Hard silence their target when its own tactics would Mend next turn, and do not when nobody needs healing; a healer one hit defeats is finished by Hard, silenced by Normal.
tactics::skills_on_cooldown_or_while_silenced_are_not_chosen|A skill cooling down, or any skill while silenced, is not chosen: plain attack.
tactics::sweep_needs_two_opponents_and_hard_will_not_wake_anyone|Sweep needs two opponents; with one asleep Normal still sweeps, Hard does not.
tactics::tactics_decisions_draw_nothing|A Normal/Hard fight with crit chance 0 and distinct speeds: same seed, same fight, and the stream moved exactly one draw per hit and per ailment roll: the decisions drew nothing.
tactics::the_decision_is_made_when_the_turn_comes|Before the round the enemy would attack P3; a faster ally kills P3 first, and when its turn comes it attacks P1 instead.
tactics::the_decision_is_what_happens|The fastest enemy's decide() before the round (ShieldBash on P3) is exactly what it does in the round.
tactics::the_prediction_is_judged_for_the_next_round|Before round 1, a healer's Mend ready in round 2 counts as about to cast (silenced), one ready in round 3 does not.
tactics::weaknesses_are_exploited_and_resistances_avoided|Normal targets the fire-weak opponent (fewer hits) and avoids the fire-resistant one.
tactics::wild_and_easy_fighters_never_cast_so_are_never_interrupted|A Wild or Easy healer is never predicted to cast, so never silenced.
tactics::wild_attacks_a_random_opponent|Wild decides Attack { target: None } (a random opponent).
team_reference::drawn_team_fights_match_reference|40 fights built to reach the round cap (with ailment skills and a fragile enemy that dies early) match the reference; at least 30 are draws, and in every draw nobody earns XP although an enemy fell.
team_reference::order_checks_match_reference|Over 1000 random fights: more than 50000 random, mostly invalid orders give the same check() verdict as an independent validator written from the docs (including Silenced and the check order); batches of three (with duplicates) give the same play_round verdict, and a rejected round changes nothing. More than 100 skill orders land exactly on the last round of a cooldown, and more than 100 during one.
team_reference::team_fights_match_reference|3000 random team fights (1-3 vs 1-5, random skills incl. Silence, items with effects, resistances, tactics Wild/Easy/Normal/Hard, levels, elements and affinities, carried-in ailments, revive and keep-ailments choices, random drop tables (valid per the contract, 40% of entries at a fixed quantity); rich random orders for the players and in a third of the fights the enemies; everyone else acts by its tactics) compared ROUND BY ROUND with an independent implementation of the docs, including its own AI rules: events, stream position, and every fighter's whole state; then the drops of every defeated enemy, in defeat order, and the LOOT position, against an independent roll written from docs/contracts.md. All four endings more than 50 times; all 16 event kinds more than 50 times (SkillBlocked more than 20); more than 500 items dropped, more than 100 of them from fixed-quantity entries.
team_reference::team_fights_without_orders_match_reference|1000 random team fights without any orders (every fighter acts by its tactics, with random levels, elements and affinities) match the independent implementation; retreat, panic and brace each fire more than 50 times.
teams::a_fight_needs_enemies|A fight with 0 enemies panics.
teams::a_fight_needs_players|A fight with 0 players panics.
teams::a_tie_of_k_is_k_minus_1_draws_and_every_order_is_possible|A 3-way speed tie (between a faster and a slower fighter) is exactly below(3) then below(2) as documented; all 6 orders occur, roughly uniformly.
teams::defeated_and_fled_fighters_are_never_targeted|200 3v5 fights with players fleeing: no Damage on anyone after their Defeated or successful flee; more than 100 escapes.
teams::everyone_starts_standing|A fighter at 0 hp makes Fight::new panic.
teams::fighter_and_side_lookup|fighter(), side_of(), team() and Side::other().
teams::fighters_defeated_mid_round_lose_their_turn|A player killed before its turn does not act that round.
teams::fights_without_orders_end_with_a_winner_when_a_side_has_little_hp|The MAX_ROUNDS promise with teams: players with at most 300 hp each lose before the cap against very tanky enemies.
teams::four_players_is_too_many|4 players panics ("1..=3 players, got 4").
teams::ids_are_unique_within_a_side|The same id twice on one side panics.
teams::random_targets_are_uniform_over_active_opponents|A Wild enemy's target among 3 players is one below(3) draw; roughly uniform over 300 seeds.
teams::six_enemies_is_too_many|6 enemies panics ("1..=5 enemies, got 6").
teams::the_last_defeat_ends_the_round_at_once|When the last player falls, the 3 enemies still to act do not; outcome Won{Enemies}.
teams::three_players_against_five_enemies_is_the_largest_fight|MAX_PLAYERS = 3, MAX_ENEMIES = 5; 1v1, 3v1, 1v5, 3v5 and 2v3 all play to a winner.
teams::turn_order_is_by_speed_without_draws|turn_order sorts by speed, highest first, with no draw when there is no tie; an empty list is fine.
teams::two_way_tie_matches_a_acts_first|turn_order of two fighters agrees with a_acts_first, with the same draws.
xp::a_draw_gives_no_xp|A fight that reaches the round cap after the player killed an enemy worth 25 xp: Draw, every xp_earned is 0, no XpAwarded event.
xp::a_draw_still_revives_and_reports_zero_xp|The same draw with Revive: FightResult reports 0 xp for every player, no winner, MAX_ROUNDS rounds; the fallen player is revived (last event).
xp::a_healer_who_dealt_no_damage_still_gets_the_even_share|split_xp(300, [120, 80, 0]): the healer (0 damage) and the second-best get the same base share; the top damage dealer gets base + bonus.
xp::a_lost_fight_earns_nothing_but_revive_still_applies|The players kill one enemy, then lose: nobody earns XP; with Revive both are at REVIVE_HP, with StayDefeated at 0; the outcome stays Won{Enemies}.
xp::a_new_fight_starts_counters_afresh|A fighter from a finished fight keeps its hp, resistances and ailments (as with AilmentsAfterFight::Keep), but its guard, damage_dealt and xp_earned start afresh in the next Fight::new.
xp::a_player_who_fled_earns_nothing_while_the_others_win|Player 2 flees, player 1 wins alone: XP {1: 30, 2: 0}.
xp::damage_dealt_counts_hp_removed_not_overkill|A 50-damage hit on a 1 hp enemy counts 1 in damage_dealt (the Damage event still says 50).
xp::defeated_players_stay_defeated_by_default|A new fight's policy is StayDefeated.
xp::enemies_from_contract_records_grant_their_xp|Fighter::from_enemy takes the stats, xp and drop table of a contract Enemy record.
xp::enemies_that_flee_grant_nothing|Enemy 101 (30 xp) killed, enemy 102 (500 xp) flees: the player earns 30; outcome Fled{Enemies}; checked on more than 15 seeds.
xp::escaping_earns_nothing|A lone player kills one enemy, then escapes: Fled{Players}, 0 XP and no XpAwarded event; checked on more than 15 seeds.
xp::even_split_loses_nothing_and_puts_larger_shares_first|even_split examples: remainders go to the first shares, 1 part, 0 total, 0 parts.
xp::no_damage_at_all_means_no_bonus|If no survivor dealt damage, there is no bonus: the split is fully even.
xp::no_survivors_no_shares|No survivors: no shares.
xp::nothing_is_earned_before_the_end|Mid-fight every xp_earned is 0, and a fallen player is not revived yet (even with Revive).
xp::one_survivor_takes_the_whole_pool|A single survivor gets the whole pool, with or without damage.
xp::results_report_xp_for_every_player|FightResult.xp lists every player, sums to the pool, equals fight.xp_earned(); the top damage dealer earns more.
xp::revive_brings_defeated_players_back_after_the_split|A fallen player stays at 0 hp until the end, then comes back at REVIVE_HP with a final Revived event; it earns 0 XP; enemies stay dead; XP and events equal the StayDefeated run except the Revived event.
xp::shares_always_add_up_to_the_pool|5000 random splits: one share per survivor, shares sum to the pool, highest minus lowest <= bonus + 1; no overflow at 5 * u32::MAX.
xp::survivors_share_the_xp_of_every_defeated_enemy_and_the_dead_get_none|Player 3 dies in round 1; survivors 1 and 2 split 70 with the bonus to player 1 (most damage); player 3 gets 0 and stays at 0 hp; XpAwarded events come last, in roster order; they are not contract events.
xp::the_bonus_is_small|TOP_DAMAGE_BONUS_PERCENT is in 1..=25 (design guard: the split stays mostly even).
xp::the_revive_choice_is_made_before_the_end|with_defeated_players on a finished fight panics.
xp::the_same_kill_gives_xp_when_the_fight_is_won|Control for the draw tests: the same opening, but the player then wins: both kills count (25 + 99).
xp::tied_top_damage_dealers_share_the_bonus|Two players tied for most damage share the bonus evenly.
xp::top_damage_dealer_gets_a_small_bonus_on_top_of_an_even_share|split_xp(100, [20, 75, 0]): the top damage dealer gets even share + bonus; with the 10% placeholder exactly [30, 40, 30].
EOF
)

# What each test file is about: <module>|<description>.
MODULES=$(cat <<'EOF'
actions|The five actions (attack, defend, use an item, flee, use a skill) and order checking, one rule at a time on hand-built fights with exact expected events.
affinity|Elements and affinities (weak / resistant damage, when it applies), jolts (what a crit or weakness hit leaves behind) and levels.
ailments|Poison, stun, sleep and silence: chances and resistances, timing within turns, waking, curing, items with effects, and their lifetime (cleared, or kept across fights).
loot|Drops: every defeated enemy rolls its drop table on the LOOT stream when the fight is handed back, in defeat order; fled and standing enemies drop nothing; the roll is the contract's (game_items::roll_drops, draw for draw).
determinism|Same seed same fight; snapshots resume identically; pinned golden fights whose outcome, rounds and events must not change without a deliberate rule or layout change.
reference|The first version's 1v1 rules, written plainly and independently: Wild fighters without orders must still play exactly like them (same events, same draws).
replay|Fight replays in core's replay format (thin wrappers over core's record_from / verify_from): recording, text round trip, and every kind of tampering caught.
rules|The first version's rules on hand-built 1v1 fights between Wild fighters: damage, crits, turn order, defeat, the end of a fight.
skills|Each skill's effect and draws, targeting by reach, and cooldowns (every skill, at the exact boundary round).
streams|The COMBAT stream across fights: a fight takes it where it stands and hands it back where it stopped, so consecutive fights continue one stream; overlaps are caught.
tactics|The AI (Wild, Easy, Normal, Hard): each rule on hand-built states via decide(), the decision made at turn time and drawing nothing, and the difficulty ladder measured over many fights.
team_reference|An independent implementation of all the rules (AI included), compared round by round with the engine over thousands of random fights; plus an independent order validator.
teams|Team fights: size limits, turn order with ties, random targets, mid-round defeats, how a team fight ends.
xp|Experience: the split (even share plus a small top-damage bonus), who earns (survivors only; nothing on a draw or an escape), and revival after the fight.
EOF
)

# Writes crates/combat/TESTS.md: every test and what it checks, by file.
write_tests_md() {
  local md="$HERE/TESTS.md" current="" module
  {
    echo "# The combat tests"
    echo
    echo "Generated by \`bash crates/combat/check.sh catalog\` from its catalog, which is"
    echo "checked against the real test list (a test missing here fails the check)."
    echo "All tests are in one binary: \`cargo test -p game-combat --test suite\`."
    while IFS='|' read -r name desc; do
      module=${name%%::*}
      if [ "$module" != "$current" ]; then
        current=$module
        printf '\n## `%s` (tests/suite/%s.rs)\n\n' "$module" "$module"
        printf '%s\n\n' "$(printf '%s\n' "$MODULES" | sed -n "s/^$module|//p")"
      fi
      printf -- '- **%s**: %s\n' "${name#*::}" "$desc"
    done <<< "$CATALOG"
  } > "$md"
  echo "wrote ${md#"$ROOT"/}"
}

section_catalog() {
  banner "Test catalog (crates/combat/tests/suite, one binary)"
  local listed actual
  listed=$(printf '%s\n' "$CATALOG" | cut -d'|' -f1 | sort)
  actual=$(cargo test -q -p game-combat --test suite -- --list 2>/dev/null | sed -n 's/: test$//p' | sort)
  if [ -z "$actual" ]; then
    echo "could not list the tests (does the suite compile?)"; failed+=(catalog); return
  fi
  local current=""
  while IFS='|' read -r name desc; do
    local module=${name%%::*}
    if [ "$module" != "$current" ]; then
      current=$module
      printf '\n[%s] tests/suite/%s.rs\n' "$module" "$module"
      printf '  (%s)\n' "$(printf '%s\n' "$MODULES" | sed -n "s/^$module|//p")"
    fi
    printf '  %s\n      %s\n' "${name#*::}" "$desc"
  done <<< "$CATALOG"
  echo
  local missing extra
  missing=$(comm -13 <(echo "$listed") <(echo "$actual"))
  extra=$(comm -23 <(echo "$listed") <(echo "$actual"))
  write_tests_md
  echo "tests in the suite: $(echo "$actual" | wc -l), described here: $(echo "$listed" | wc -l)"
  if [ -n "$missing" ] || [ -n "$extra" ]; then
    [ -n "$missing" ] && printf 'NOT DESCRIBED here (add them to CATALOG):\n%s\n' "$missing"
    [ -n "$extra" ] && printf 'DESCRIBED but not in the suite:\n%s\n' "$extra"
    failed+=(catalog)
  else
    echo "catalog matches the suite exactly"
  fi
}

section_tests() {
  banner "Toolchain"
  cargo --version; rustc --version
  banner "All combat tests (cargo test -p game-combat)"
  if ! cargo test -p game-combat 2>&1; then failed+=(tests); fi
}

section_lint() {
  banner "clippy -p game-combat --all-targets (warnings are errors)"
  if cargo clippy -p game-combat --all-targets -- -D warnings 2>&1; then echo "clippy: clean"; else failed+=(clippy); fi
  banner "rustdoc -p game-combat (warnings, e.g. broken links, are errors)"
  if RUSTDOCFLAGS="-D warnings" cargo doc -p game-combat --no-deps 2>&1; then echo "rustdoc: clean"; else failed+=(rustdoc); fi
}

section_workspace() {
  banner "Every crate of the workspace (cargo test --workspace)"
  if cargo test --workspace 2>&1 | grep -E '^(test result|     Running|   Doc-tests|error|test .* FAILED)'; then :; fi
  if ! cargo test -q --workspace >/dev/null 2>&1; then failed+=(workspace); fi
}

# --- traps -------------------------------------------------------------------

# The traps edit source in place: crates/combat/src, and crates/core/src for
# the traps on core code combat relies on. A copy of both is kept for the whole
# section and put back after every trap, and on exit or interrupt (Ctrl-C).
BACKUP=""
TRAPPED_DIRS=("$HERE/src" "$ROOT/crates/core/src")
restore_source() {
  [ -n "$BACKUP" ] && [ -d "$BACKUP/0" ] || return 0
  local n=0
  for dir in "${TRAPPED_DIRS[@]}"; do
    if ! diff -rq "$BACKUP/$n" "$dir" >/dev/null 2>&1; then
      # Plain cp on purpose: restored files get a fresh mtime, so cargo
      # rebuilds them (cp -a would keep the old mtime, and cargo would keep
      # running the binary built with the trap in it).
      cp -R "$BACKUP/$n/." "$dir/"
      echo "(source restored from the backup: ${dir#"$ROOT"/})"
    fi
    n=$((n + 1))
  done
}
cleanup_traps() {
  restore_source
  [ -n "$BACKUP" ] && rm -rf "$BACKUP"
  BACKUP=""
}

section_traps() {
  banner "Traps: planted bugs the tests must catch"
  BACKUP=$(mktemp -d)
  local n=0
  for dir in "${TRAPPED_DIRS[@]}"; do
    cp -a "$dir" "$BACKUP/$n"
    n=$((n + 1))
  done
  trap cleanup_traps EXIT
  trap 'cleanup_traps; exit 130' INT TERM

  if ! cargo test -q -p game-combat --test suite >/dev/null 2>&1; then
    echo "the suite fails WITHOUT any trap: fix that first (every trap would look caught)"
    failed+=(traps); return
  fi

  local results=() caught=0 total=0
  for patch in "$HERE"/traps/*.patch "$ROOT"/tools/mutants/combat-*.patch; do
    [ -f "$patch" ] || continue
    local name log
    name=$(basename "$patch" .patch)
    log="$OUT/traps/$name.log"
    total=$((total + 1))
    printf '\n---- trap %s  (%s)\n' "$name" "${patch#"$ROOT"/}"
    # What the trap breaks: its header, or for repo mutants, just the diff.
    sed -n '/^--- /q; s/^# \{0,1\}/  | /p' "$patch"
    echo "  the planted change:"
    sed -n '/^@@/,$p' "$patch" | grep -E '^[-+]' | sed 's/^/    /'
    if ! patch -p1 --fuzz=0 -s --dry-run --no-backup-if-mismatch -d "$ROOT" < "$patch" >/dev/null 2>&1; then
      echo "  => STALE: the patch no longer applies (regenerate it)"
      results+=("STALE   $name"); continue
    fi
    patch -p1 --fuzz=0 -s --no-backup-if-mismatch -d "$ROOT" < "$patch"
    cargo test -p game-combat --test suite --no-fail-fast > "$log" 2>&1
    local status=$?
    patch -p1 --fuzz=0 -R -s --no-backup-if-mismatch -d "$ROOT" < "$patch"
    restore_source
    if grep -qE '^error(\[E[0-9]+\])?:' "$log" && ! grep -q '^test result' "$log"; then
      echo "  => BROKEN: the trap does not compile (see $log)"
      results+=("BROKEN  $name"); continue
    fi
    local catchers
    catchers=$(sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' "$log")
    if [ "$status" -eq 0 ] || [ -z "$catchers" ]; then
      echo "  => MISSED: every test passed with this bug"
      results+=("MISSED  $name"); continue
    fi
    local n
    n=$(echo "$catchers" | wc -l)
    echo "  => CAUGHT by $n test(s); first failure line of each (full output: ${log#"$ROOT"/}):"
    while read -r t; do
      local msg
      msg=$(awk -v t="$t" '
        $0 == "---- " t " stdout ----" { on = 1; next }
        on && /^---- / { exit }
        on && /panicked at/ { getline m; print m; exit }' "$log")
      printf '    %s\n        %.300s\n' "$t" "$msg"
    done <<< "$catchers"
    caught=$((caught + 1))
    results+=("caught  $name ($n tests)")
  done
  banner "Trap summary: $caught/$total caught"
  printf '  %s\n' "${results[@]}"
  [ "$caught" -eq "$total" ] || failed+=(traps)
}

for s in "${sections[@]}"; do
  case "$s" in
    catalog) section_catalog ;;
    tests) section_tests ;;
    lint) section_lint ;;
    workspace) section_workspace ;;
    traps) section_traps ;;
    *) echo "unknown section '$s' (catalog, tests, lint, workspace, traps)"; exit 2 ;;
  esac
done

banner "Result"
if [ ${#failed[@]} -eq 0 ]; then
  echo "ALL PASSED: ${sections[*]}"
  echo "report: ${OUT#"$ROOT"/}/report.txt"
  exit 0
else
  echo "FAILED: ${failed[*]}"
  echo "report: ${OUT#"$ROOT"/}/report.txt"
  exit 1
fi
