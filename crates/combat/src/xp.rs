//! Sharing a fight's experience among the surviving players.
//!
//! When a fight ends, the **pool** is the sum of `xp` of every defeated enemy
//! (an enemy that fled grants nothing). It is shared among the **survivors**:
//! the players still active at the end (a defeated player earns nothing, even
//! if revived afterwards; a player who fled earns nothing). With no survivors
//! nobody earns anything: a lost fight, or one the players escaped from.
//!
//! The split, [`split_xp`]:
//! 1. **Top-damage bonus.** If some survivor removed any hit points,
//!    `bonus = pool * TOP_DAMAGE_BONUS_PERCENT / 100` (rounded down) goes to
//!    the survivor(s) with the most `damage_dealt`, shared evenly among them.
//!    Otherwise `bonus = 0`.
//! 2. **Even share.** The rest, `pool - bonus`, is shared evenly among all
//!    survivors.
//!
//! "Shared evenly" is [`even_split`]: amounts differ by at most one point and the
//! larger ones go first, in roster order (as `Money::split`). Nothing is lost:
//! the shares always sum to the pool. Healers and other support fighters get
//! the even share; only the small bonus depends on damage.

/// Percentage of the pool that goes to the top damage dealer(s). Placeholder value.
pub const TOP_DAMAGE_BONUS_PERCENT: u64 = 10;

// Tuning guard: the bonus is a part of the pool.
const _: () = assert!(TOP_DAMAGE_BONUS_PERCENT <= 100, "TOP_DAMAGE_BONUS_PERCENT must be <= 100");

/// `total` in `parts` amounts that sum to `total`, differing by at most one,
/// larger first. Empty if `parts == 0`.
pub fn even_split(total: u64, parts: usize) -> Vec<u64> {
    if parts == 0 {
        return Vec::new();
    }
    let n = parts as u64;
    let (base, extra) = (total / n, total % n);
    (0..n).map(|i| base + u64::from(i < extra)).collect()
}

/// Each survivor's share of `pool`, given each survivor's `damage_dealt`, in
/// roster order (see the module docs). Empty if there are no survivors.
pub fn split_xp(pool: u64, damage: &[u64]) -> Vec<u64> {
    let top = damage.iter().copied().max().unwrap_or(0);
    let bonus = if top > 0 { (u128::from(pool) * u128::from(TOP_DAMAGE_BONUS_PERCENT) / 100) as u64 } else { 0 };
    let mut shares = even_split(pool - bonus, damage.len());
    let tops: Vec<usize> = (0..damage.len()).filter(|&i| damage[i] == top).collect();
    for (&i, extra) in tops.iter().zip(even_split(bonus, tops.len())) {
        shares[i] += extra;
    }
    shares
}
