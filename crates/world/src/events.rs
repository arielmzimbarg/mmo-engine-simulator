//! Events: what happened in the latest tick.
//!
//! # The rule
//!
//! [`WorldState::tick_events`] holds the events of the **current tick only**.
//! [`WorldState::step`] clears it at the start of every tick and returns the new
//! tick's events. The game reads them after each tick, from the return value or
//! with [`WorldState::events`]. Reading borrows the state immutably (`&self`),
//! so it cannot change the state, its checksum or a replay. Nothing has to be
//! drained: the simulation discards the previous tick's events itself, so the
//! state never grows with the number of ticks played.
//!
//! ```text
//! loop {
//!     let events = world.step(&actions);   // this tick's events, in order
//!     send_to_clients(events);             // copy what should be kept
//! }
//! ```
//!
//! Events produced by [`WorldState::apply`] outside `step` (tests, tools) join
//! the current tick's list and are cleared by the next `step`. Events the game
//! does not read before the next `step` are gone. A game that needs a history
//! keeps its own copy (for example the `events.txt` log, see
//! [`crate::state::WorldEventRecord::to_event_record`]).
//!
//! # Why this design
//!
//! Previously every event ever produced stayed in the state, so memory,
//! snapshots and every checksum computation grew with the length of the game.
//! The alternatives considered:
//!
//! 1. **A `drain_events()` that empties the list.** It mutates checksummed state
//!    outside an action. A live game that drains after each tick and a replay
//!    re-run (which never drains) would then compute different checksums, and
//!    `verify` would report a divergence. It also relies on the game never
//!    forgetting to drain. Rejected.
//! 2. **Events outside the checksummed state** (a separate outbox, or only a
//!    return value). Reading would not touch the checksum, but replays would stop
//!    checking events: a bug that logs a wrong event (say a wrong `tax_cents`)
//!    while updating the state correctly would pass every replay. `canon_struct!`
//!    also has no way to leave a field out, and hand-written `Canon` impls are
//!    forbidden. Rejected.
//! 3. **Only the current tick's events in the state, cleared by `step`** (chosen).
//!    - Memory is bounded by one tick's events.
//!    - Each tick's checksum still covers that tick's events, and a replay checks
//!      every tick, so every event of the game is still verified.
//!    - Reading is `&self`, so it can't affect checksums or replays.
//!    - The clearing is part of the simulation, so a replay re-run does exactly
//!      the same thing.
//!    - Cost: a game that does not read a tick's events before the next `step`
//!      loses them. `step` returns them to make that hard to miss.
//!
//! The field was renamed from `events` to `tick_events` so that code expecting
//! the old full history fails to compile instead of silently seeing one tick.

use crate::state::{WorldEvent, WorldEventRecord, WorldState};

impl WorldState {
    /// The events of the current tick, in the order they happened. Same as the
    /// slice [`WorldState::step`] returned; read-only, so reading never changes
    /// the state or its checksum.
    pub fn events(&self) -> &[WorldEventRecord] {
        &self.tick_events
    }

    /// Record an event at the current tick.
    pub(crate) fn emit(&mut self, event: WorldEvent) {
        self.tick_events.push(WorldEventRecord { tick: self.tick, event });
    }
}
