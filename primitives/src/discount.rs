//! The bounded discount function `δ(k)` and the marginal per-solver reward `Δδ_j`.
//!
//! ## Mathematical formulation
//!
//! Given `k` publicly verified useful-work submissions in an epoch, the protocol applies a
//! discount to the cost of producing the next block:
//!
//! ```text
//! δ(k) = min(δ_max, α · √k)
//! ```
//!
//! The effective block cost becomes:
//!
//! ```text
//! C_effective = C_h · (1 − δ(k))
//! ```
//!
//! where `C_h` is the honest cost of the sequential baseline (VDF + PoW).
//!
//! Because `δ` is *concave* in `k`, each additional submission has a strictly decreasing
//! marginal contribution:
//!
//! ```text
//! Δδ_j = α · (√j − √(j − 1))
//! ```
//!
//! This penalises consolidation: a single entity spamming `n` submissions earns diminishing
//! marginal rewards, while a distributed group of solvers each earns a larger share.

use codec::{Decode, Encode, MaxEncodedLen};
use scale_info::TypeInfo;
use sp_core::RuntimeDebug;
use sp_std::prelude::*;

/// Discount parameters, all expressed in basis points (1 bp = 0.01 %) so we can keep
/// everything as integers on-chain.
///
/// `δ_max` and `α` are scaled by `10_000`; the square-root is computed against the raw `k`
/// (count of submissions).
#[derive(Clone, Copy, PartialEq, Eq, Default, Encode, Decode, MaxEncodedLen, TypeInfo, RuntimeDebug)]
pub struct DiscountParams {
    /// `δ_max` in basis points. 0..=10_000. 15 % = 1_500.
    pub max_discount_bps: u16,
    /// `α` in basis points per √k. 0.0015 = 15 bps.
    pub alpha_bps: u64,
    /// Saturation point `k_sat`.
    pub k_sat: u32,
    /// Per-key contribution cap (basis points of epoch total).
    pub key_contribution_bps: u16,
}

impl DiscountParams {
    /// The default **launch** parameters — `δ_max = 0`. Useful work is recorded but does
    /// *not* discount the baseline. Governance may ratchet this up later.
    pub const fn launch_default() -> Self {
        Self {
            max_discount_bps: 0,
            alpha_bps: 15,
            k_sat: 10_000,
            key_contribution_bps: 100,
        }
    }

    /// The **target** long-run parameters — `δ_max = 15 %`.
    pub const fn target_default() -> Self {
        Self {
            max_discount_bps: 1_500,
            alpha_bps: 15,
            k_sat: 10_000,
            key_contribution_bps: 100,
        }
    }

    /// Returns `true` if the parameters are internally consistent.
    pub fn validate(&self) -> bool {
        self.max_discount_bps <= 10_000
            && self.alpha_bps > 0
            && self.k_sat > 0
            && self.key_contribution_bps > 0
            && self.key_contribution_bps <= 10_000
    }
}

/// Integer square root.
///
/// On-chain we cannot use floating point; instead we compute √k via Newton's method on
/// 64-bit integers.
pub const fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// Compute `δ(k)` in basis points (0..=10_000).
///
/// `δ(k) = min(δ_max, α · √k)` where `α` is also expressed in bps per √k.
pub fn discount_curve(params: &DiscountParams, k: u32) -> u16 {
    if k == 0 {
        return 0;
    }
    let sqrt_k = isqrt(k as u64);
    // α (bps) · √k — both are u64; product fits in u128 defensively.
    let raw = (params.alpha_bps as u128).saturating_mul(sqrt_k as u128);
    // raw is in bps already (because α is bps per √k).
    let capped = raw.min(params.max_discount_bps as u128);
    capped as u16
}

/// Effective cost multiplier `(1 − δ(k))` in basis points (0..=10_000).
///
/// A return value of `10_000` means no discount (full baseline cost). A return value of
/// `8_500` means the block cost is 85 % of baseline (the 15 % cap).
pub fn apply_discount(params: &DiscountParams, k: u32) -> u16 {
    10_000u16.saturating_sub(discount_curve(params, k))
}

/// Marginal contribution of the `j`-th submission (1-indexed) in basis points.
///
/// `Δδ_j = α · (√j − √(j − 1))`
pub fn marginal_delta(params: &DiscountParams, j: u32) -> u16 {
    if j == 0 {
        return 0;
    }
    let a = isqrt(j as u64);
    let b = isqrt((j as u64).saturating_sub(1));
    let diff = a.saturating_sub(b);
    let raw = (params.alpha_bps as u128).saturating_mul(diff as u128);
    raw.min(params.max_discount_bps as u128) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isqrt_known_values() {
        assert_eq!(isqrt(0), 0);
        assert_eq!(isqrt(1), 1);
        assert_eq!(isqrt(4), 2);
        assert_eq!(isqrt(9), 3);
        assert_eq!(isqrt(15), 3);
        assert_eq!(isqrt(16), 4);
        assert_eq!(isqrt(99), 9);
        assert_eq!(isqrt(100), 10);
        assert_eq!(isqrt(10_000), 100);
    }

    #[test]
    fn discount_curve_monotone_and_capped() {
        let p = DiscountParams::target_default();
        let mut prev = 0u16;
        for k in 0..=20_000 {
            let d = discount_curve(&p, k);
            assert!(d >= prev, "non-monotone at k={k}: d={d}, prev={prev}");
            assert!(d <= p.max_discount_bps);
            prev = d;
        }
        // At saturation the cap is hit.
        assert_eq!(discount_curve(&p, p.k_sat), p.max_discount_bps);
    }

    #[test]
    fn marginal_delta_decreasing() {
        let p = DiscountParams::target_default();
        let mut prev = u16::MAX;
        for j in 1..=1_000 {
            let d = marginal_delta(&p, j);
            assert!(d <= prev, "non-decreasing at j={j}");
            prev = d;
        }
    }

    #[test]
    fn launch_default_has_zero_discount() {
        let p = DiscountParams::launch_default();
        assert_eq!(p.max_discount_bps, 0);
        // Even with a huge k, the discount is 0.
        assert_eq!(discount_curve(&p, 1_000_000), 0);
        assert_eq!(apply_discount(&p, 1_000_000), 10_000);
    }

    #[test]
    fn apply_discount_inverts() {
        let p = DiscountParams::target_default();
        for k in [0u32, 1, 10, 100, 1_000, 10_000, 100_000] {
            let d = discount_curve(&p, k);
            let eff = apply_discount(&p, k);
            assert_eq!(d.saturating_add(eff), 10_000);
        }
    }
}
