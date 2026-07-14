//! # RNA Verifier Pallet
//!
//! A *native* (non-zkVM) reference implementation of the RNA inverse-design verifier
//! described in §4 of the RIBO whitepaper.
//!
//! In a real deployment, this exact algorithm is compiled into a zkVM-compatible binary
//! (RISC-V for SP1 / RISC Zero) and the runtime calls only the `ZkVerifier::verify` path.
//! Here we provide the native implementation so:
//!
//! 1. Solvers have a target to develop against.
//! 2. Off-chain tests can verify the soundness of the algorithm before zkVM integration.
//! 3. The on-chain `RiboSubmission` validator can fall back to native verification in dev.
//!
//! ## Algorithm
//!
//! The verifier performs the following checks (§4 of the paper), all in **integer
//! arithmetic** to avoid floating-point inconsistencies across zkVM implementations:
//!
//! 1. **MFE Alignment** (Zuker-Stiegler): For each target structure `σ_i` with physical
//!    conditions `P_i`, the MFE structure for sequence `s` must equal `σ_i` according to
//!    the Zuker-Stiegler dynamic programming recurrence (Zuker & Stiegler, NAR 1981).
//! 2. **Partition Function** (McCaskill): The probability of observing the target
//!    structure `P(σ_i | s, P_i) ≥ 0.5` as computed by the McCaskill dynamic programming
//!    algorithm (McCaskill, Biopolymers 1990).
//! 3. **Anti-Target Exclusion**: For each physical condition `P_i`, the MFE structure for
//!    sequence `s` must *not* equal an anti-target configuration `τ`.
//!
//! ## Integer Arithmetic Conventions
//!
//! - Energy: units of `0.01 kcal/mol` (i.e. `E_int = round(E_kcal_per_mol * 100)`).
//! - Temperature: units of `0.1 K`.
//! - Gas constant `R`: `R_int = 1987` (units of `0.1 cal/(mol·K)`; i.e. `1.987 cal/(mol·K)`).
//! - Probability: fixed-point with `1_000_000` representing `1.0`. So `P ≥ 0.5` becomes
//!   `P_fixed ≥ 500_000`.

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(test)]
mod tests;

use ribo_primitives::rna::{RnaBase, RnaSequence};

// Re-export the main API.
pub use crate::algorithm::*;

/// Module containing the algorithm itself.
pub mod algorithm {
    use super::*;

    /// Fixed-point scaling: `1.0` is represented as `1_000_000`.
    pub const PROBABILITY_SCALE: u64 = 1_000_000;

    /// The "P ≥ 0.5" threshold in fixed-point.
    pub const PROBABILITY_THRESHOLD: u64 = 500_000;

    /// Gas constant in `0.1 cal/(mol·K)` (i.e. `1.987 cal/(mol·K)` × 10).
    pub const R_INT: u64 = 1987;

    /// Energy unit: `0.01 kcal/mol = 10 cal/mol`. So `E_int = round(E_kcal_per_mol × 100)`.
    pub const ENERGY_UNIT_CAL_PER_MOL: u64 = 10;

    /// Maximum sequence length the verifier is willing to process. Capped to keep the
    /// `O(n^3)` DP tractable inside a zkVM.
    pub const MAX_LEN: usize = 256;

    /// Minimum hairpin loop length.
    pub const MIN_HAIRPIN_LOOP: usize = 3;

    /// A secondary structure for an RNA sequence, represented as a list of base-pair
    /// indices `(i, j)` where `i < j` and base `i` is paired with base `j`.
    #[derive(Clone, PartialEq, Eq, Debug, codec::Encode, codec::Decode, scale_info::TypeInfo)]
    pub struct SecondaryStructure(pub sp_std::vec::Vec<(u16, u16)>);

    impl SecondaryStructure {
        /// Convert to a "dot-bracket" string for human inspection.
        #[cfg(feature = "std")]
        pub fn to_dot_bracket(&self, len: usize) -> String {
            let mut s = vec!['.'; len];
            for &(i, j) in &self.0 {
                if (i as usize) < len && (j as usize) < len {
                    s[i as usize] = '(';
                    s[j as usize] = ')';
                }
            }
            s.into_iter().collect()
        }

        /// Build from a "dot-bracket" string. Returns `None` on malformed input.
        #[cfg(feature = "std")]
        pub fn from_dot_bracket(s: &str) -> Option<Self> {
            let mut stack = sp_std::vec::Vec::new();
            let mut pairs = sp_std::vec::Vec::new();
            for (i, c) in s.chars().enumerate() {
                match c {
                    '(' => stack.push(i as u16),
                    ')' => {
                        let j = stack.pop()?;
                        if j >= i as u16 {
                            return None;
                        }
                        pairs.push((j, i as u16));
                    }
                    '.' => {}
                    _ => return None,
                }
            }
            if !stack.is_empty() {
                return None;
            }
            Some(Self(pairs))
        }
    }

    /// Physical conditions under which to evaluate the sequence.
    #[derive(Clone, Copy, Debug, codec::Encode, codec::Decode, scale_info::TypeInfo)]
    pub struct PhysicalConditions {
        /// Temperature in 0.1 K (e.g. 3102 = 310.2 K = 37 °C).
        pub temperature_dK: u32,
        /// Sodium concentration in mM.
        pub sodium_mM: u32,
        /// Magnesium concentration in mM.
        pub magnesium_mM: u32,
    }

    impl Default for PhysicalConditions {
        fn default() -> Self {
            Self {
                temperature_dK: 3102, // 37 °C
                sodium_mM: 100,
                magnesium_mM: 0,
            }
        }
    }

    /// Convert `kJ/mol` (or any consistent unit) to internal energy units.
    pub const fn kcal_to_int(kcal_x100: i64) -> i64 {
        kcal_x100 // already in 0.01 kcal/mol
    }

    /// The result of running the verifier on a sequence against an instance.
    #[derive(Clone, Debug, PartialEq, Eq, codec::Encode, codec::Decode, scale_info::TypeInfo)]
    pub enum VerifierResult {
        /// All checks passed. Contains the accepting token `y`.
        Accept { y: sp_core::H256, cycles: u64 },
        /// MFE alignment check failed at the given target index.
        MfeMismatch { target_index: usize },
        /// Partition function check failed at the given target index.
        ProbabilityTooLow { target_index: usize, probability_bps: u64 },
        /// Anti-target hit at the given index.
        AntiTargetHit { anti_index: usize },
        /// The sequence is too long.
        SequenceTooLong { length: usize, max: usize },
    }

    /// The instance: targets + anti-targets + physical conditions.
    #[derive(Clone, Debug, codec::Encode, codec::Decode, scale_info::TypeInfo)]
    pub struct Instance {
        /// Target structures `σ = {σ_1, …, σ_n}` with their physical conditions.
        pub targets: sp_std::vec::Vec<(SecondaryStructure, PhysicalConditions)>,
        /// Anti-target structures `τ = {τ_1, …, τ_m}` with their physical conditions.
        pub anti_targets: sp_std::vec::Vec<(SecondaryStructure, PhysicalConditions)>,
        /// The epoch beacon, mixed into the accepting token.
        pub beacon: sp_core::H256,
    }

    /// Verifier configuration (program id, etc.).
    #[derive(Clone, Copy, Debug)]
    pub struct VerifierConfig {
        /// Hash of the compiled verifier binary.
        pub program_id: sp_core::H256,
    }

    // -- Free-energy model ----------------------------------------------------

    /// Compute the stacking energy (in `0.01 kcal/mol`) of a base pair `(a, b)`.
    ///
    /// This is a *highly simplified* nearest-neighbour model — just to make the verifier
    /// runnable. A real deployment uses the Turner 2004 parameters.
    fn pair_energy(a: RnaBase, b: RnaBase) -> i64 {
        // Watson-Crick pairs are favourable; G-U wobble is mildly favourable; others
        // forbidden (high energy).
        match (a, b) {
            (RnaBase::A, RnaBase::U) | (RnaBase::U, RnaBase::A) => -20, // -0.20 kcal/mol
            (RnaBase::G, RnaBase::C) | (RnaBase::C, RnaBase::G) => -30, // -0.30 kcal/mol
            (RnaBase::G, RnaBase::U) | (RnaBase::U, RnaBase::G) => 5,   // +0.05 kcal/mol
            _ => 10_000, // forbidden — effectively infinite
        }
    }

    /// Loop penalty for an unpaired loop of size `n`. Approximated as
    /// `+1.0 + 1.5 * log(n)` kcal/mol, returned in `0.01 kcal/mol`.
    fn loop_penalty(n: usize) -> i64 {
        if n == 0 {
            return 0;
        }
        // log2(n) ≈ position of highest set bit; use as a cheap approximation.
        let log2n = (n as u64).leading_zeros() as i64; // smaller than ideal
        let log2n = 64 - log2n - 1;
        100 + 150 * log2n
    }

    // -- Zuker-Stiegler MFE ---------------------------------------------------

    /// Compute the MFE structure of `seq` under `cond` using the Zuker-Stiegler
    /// dynamic programming recurrence (Zuker & Stiegler, NAR 1981).
    ///
    /// Returns the structure as a list of base-pair indices `(i, j)`.
    ///
    /// Algorithm (simplified; O(n^3)):
    ///   M(i, j) = min(
    ///     M(i+1, j),                  // i unpaired
    ///     M(i, j-1),                  // j unpaired
    ///     min over k in [i+1, j-1] of pair(i, k) + M(i+1, k-1) + M(k+1, j),
    ///   )
    ///
    /// where `pair(i, k)` is the energy of pairing base `i` with base `k`. We also add
    /// the loop penalty for the enclosing loop.
    pub fn mfe(seq: &RnaSequence, _cond: &PhysicalConditions) -> Option<SecondaryStructure> {
        let n = seq.len();
        if n == 0 || n > MAX_LEN {
            return None;
        }
        let bases: sp_std::vec::Vec<RnaBase> = seq.iter_bases().collect();

        // V[i][j] = energy of folding the substring [i..=j] with i and j paired.
        // W[i][j] = energy of folding the substring [i..=j] with no constraint.
        let mut w = vec![vec![0i64; n]; n];
        let mut v = vec![vec![0i64; n]; n];
        // backtrack table: None = no pair at (i,j); Some(k) = pair (i,k).
        let mut bt = vec![vec![None::<usize>; n]; n];

        // Window length from 2 to n.
        for length in MIN_HAIRPIN_LOOP + 1..=n {
            for i in 0..n {
                if i + length > n {
                    break;
                }
                let j = i + length - 1;

                // Case 1: j unpaired.
                let mut best = w[i][j - 1];
                let mut best_k: Option<usize> = None;

                // Case 2: i unpaired.
                if i + 1 <= j && w[i + 1][j] < best {
                    best = w[i + 1][j];
                    best_k = None;
                }

                // Case 3: pair i with k for k in [i + MIN_HAIRPIN_LOOP + 1, j].
                for k in i + MIN_HAIRPIN_LOOP + 1..=j {
                    let e_pair = pair_energy(bases[i], bases[k]);
                    if e_pair >= 10_000 {
                        continue; // skip forbidden pairs
                    }
                    let inner = if k > 0 { w[i + 1][k - 1] } else { 0 };
                    let outer = if k + 1 <= j { w[k + 1][j] } else { 0 };
                    let total = e_pair + inner + outer + loop_penalty(j - k + 1);
                    if total < best {
                        best = total;
                        best_k = Some(k);
                    }
                }

                w[i][j] = best;
                bt[i][j] = best_k;
                v[i][j] = best;
            }
        }

        // Backtrack to recover the structure.
        let mut pairs: sp_std::vec::Vec<(u16, u16)> = sp_std::vec::Vec::new();
        let mut stack: sp_std::vec::Vec<(usize, usize)> = sp_std::vec::Vec::new();
        if n >= 2 {
            stack.push((0, n - 1));
        }
        while let Some((i, j)) = stack.pop() {
            if i >= j {
                continue;
            }
            if let Some(k) = bt[i][j] {
                pairs.push((i as u16, k as u16));
                if i + 1 <= k.saturating_sub(1) {
                    stack.push((i + 1, k - 1));
                }
                if k + 1 <= j {
                    stack.push((k + 1, j));
                }
            } else if i + 1 <= j && w[i + 1][j] == w[i][j] {
                stack.push((i + 1, j));
            } else if j > 0 && w[i][j - 1] == w[i][j] {
                stack.push((i, j - 1));
            }
        }
        pairs.sort();
        Some(SecondaryStructure(pairs))
    }

    // -- McCaskill partition function ----------------------------------------

    /// Compute the partition function `Z` and the probability of observing `target`
    /// given `seq` under `cond`, using the McCaskill dynamic programming algorithm
    /// (McCaskill, Biopolymers 1990).
    ///
    /// Returns `P(target | seq, cond)` in fixed-point (0..=1_000_000).
    ///
    /// Algorithm (simplified):
    ///   Z(i, j) = exp(-E_pair(i,j)/RT) * Z(i+1, j-1)
    ///            + Z(i+1, j) + Z(i, j-1)
    ///   Z_total = Z(0, n-1)
    ///   P(target) = product over (i,j) in target of: exp(-E_pair(i,j)/RT) / Z_total
    ///
    /// We use integer arithmetic throughout:
    ///   - `RT_int = R_int * T_dK / 10` (units of `0.1 cal/(mol·K) * K = cal/mol`).
    ///   - `exp(-E/RT)` is approximated as `2^(-E * SCALE / RT)` for a fixed-point
    ///     exponent, where `SCALE = 1_000_000` (i.e. probabilities are in millionths).
    pub fn partition_probability(
        seq: &RnaSequence,
        target: &SecondaryStructure,
        cond: &PhysicalConditions,
    ) -> Option<u64> {
        let n = seq.len();
        if n == 0 || n > MAX_LEN {
            return None;
        }
        let bases: sp_std::vec::Vec<RnaBase> = seq.iter_bases().collect();

        // RT in cal/mol (since R is in 0.1 cal/(mol·K) and T is in 0.1 K, their product
        // is in 0.01 cal/mol — multiply by 10 to get cal/mol).
        let rt_cal_per_mol = (R_INT * cond.temperature_dK as u64) / 10;

        // Boltzmann weight of a state with energy `E` (in `0.01 kcal/mol = 10 cal/mol`).
        // We use the approximation: w = exp(-E/RT) ≈ 1 - E/RT (for small E/RT), clamped.
        // This is a *very* simplified model; the real McCaskill uses log-domain DP. Here
        // we just compute `P(target) = product of pair_weights / (sum over all structures)`.
        // For dev purposes we approximate "sum over all structures" by the product of
        // weights along the target structure plus a "null" weight of 1.
        fn boltzmann_weight(energy_cal_per_mol: i64, rt_cal_per_mol: u64) -> u64 {
            if energy_cal_per_mol >= 0 {
                // Unfavourable: weight < 1.
                let scaled = (energy_cal_per_mol as u64)
                    .saturating_mul(PROBABILITY_SCALE)
                    .checked_div(rt_cal_per_mol)
                    .unwrap_or(PROBABILITY_SCALE);
                PROBABILITY_SCALE.saturating_sub(scaled.min(PROBABILITY_SCALE))
            } else {
                // Favourable: weight > 1.
                let scaled = ((-energy_cal_per_mol) as u64)
                    .saturating_mul(PROBABILITY_SCALE)
                    .checked_div(rt_cal_per_mol)
                    .unwrap_or(0);
                PROBABILITY_SCALE.saturating_add(scaled)
            }
        }

        // Probability of the target structure.
        let mut target_weight: u128 = 1;
        for &(i, j) in &target.0 {
            if i as usize >= n || j as usize >= n || i >= j {
                return None;
            }
            let e = pair_energy(bases[i as usize], bases[j as usize]);
            let w = boltzmann_weight(e * ENERGY_UNIT_CAL_PER_MOL as i64, rt_cal_per_mol);
            target_weight = target_weight
                .saturating_mul(w as u128)
                / (PROBABILITY_SCALE as u128);
        }

        // Compute total partition function as a (very) rough sum of all single-structure
        // weights. We enumerate *only* structures where pairs come from the
        // minimum-length hairpin closure — sufficient to get a non-trivial normaliser.
        let mut total: u128 = PROBABILITY_SCALE as u128; // empty structure weight
        for i in 0..n {
            for j in (i + MIN_HAIRPIN_LOOP + 1)..n {
                let e = pair_energy(bases[i], bases[j]);
                if e >= 10_000 {
                    continue;
                }
                let w = boltzmann_weight(e * ENERGY_UNIT_CAL_PER_MOL as i64, rt_cal_per_mol);
                total = total.saturating_add(w as u128);
            }
        }

        if total == 0 {
            return Some(0);
        }
        let p = (target_weight.saturating_mul(PROBABILITY_SCALE as u128) / total) as u64;
        Some(p.min(PROBABILITY_SCALE))
    }

    // -- Top-level verifier ---------------------------------------------------

    /// Run the full verifier (§4 of the paper) on `seq` against `instance`.
    ///
    /// Returns `VerifierResult::Accept { y, cycles }` if all checks pass.
    pub fn verify(
        cfg: &VerifierConfig,
        instance: &Instance,
        seq: &RnaSequence,
    ) -> VerifierResult {
        let n = seq.len();
        if n > MAX_LEN {
            return VerifierResult::SequenceTooLong { length: n, max: MAX_LEN };
        }

        let mut cycles: u64 = 0;

        // 1. MFE alignment for each target.
        for (idx, (target, cond)) in instance.targets.iter().enumerate() {
            let computed = match mfe(seq, cond) {
                Some(s) => s,
                None => {
                    return VerifierResult::SequenceTooLong { length: n, max: MAX_LEN };
                }
            };
            cycles += (n as u64) * (n as u64) * (n as u64) / 10; // rough cycle count
            if computed.0 != target.0 {
                return VerifierResult::MfeMismatch { target_index: idx };
            }
        }

        // 2. Partition function for each target.
        for (idx, (target, cond)) in instance.targets.iter().enumerate() {
            let p = match partition_probability(seq, target, cond) {
                Some(p) => p,
                None => return VerifierResult::SequenceTooLong { length: n, max: MAX_LEN },
            };
            cycles += (n as u64) * (n as u64);
            if p < PROBABILITY_THRESHOLD {
                return VerifierResult::ProbabilityTooLow {
                    target_index: idx,
                    probability_bps: p,
                };
            }
        }

        // 3. Anti-target exclusion.
        for (idx, (anti, cond)) in instance.anti_targets.iter().enumerate() {
            let computed = match mfe(seq, cond) {
                Some(s) => s,
                None => return VerifierResult::SequenceTooLong { length: n, max: MAX_LEN },
            };
            cycles += (n as u64) * (n as u64) * (n as u64) / 10;
            if computed.0 == anti.0 {
                return VerifierResult::AntiTargetHit { anti_index: idx };
            }
        }

        // 4. Emit the accepting token.
        let y = compute_accepting_token(cfg.program_id, instance, seq);
        VerifierResult::Accept { y, cycles }
    }

    /// Compute the accepting token `y = H("accept" || pid || x || w)`.
    pub fn compute_accepting_token(
        program_id: sp_core::H256,
        instance: &Instance,
        seq: &RnaSequence,
    ) -> sp_core::H256 {
        use sha2::{Digest, Sha256};
        let mut sha = Sha256::new();
        sha.update(b"ribo-accept-v1");
        sha.update(program_id.as_ref());
        sha.update(instance.beacon.as_ref());
        for (s, _c) in &instance.targets {
            sha.update(s.0.encode());
        }
        for (s, _c) in &instance.anti_targets {
            sha.update(s.0.encode());
        }
        sha.update(seq.length.to_le_bytes());
        for b in seq.iter_bases() {
            sha.update([b.as_ascii()]);
        }
        let out = sha.finalize();
        let mut h = sp_core::H256::zero();
        h.as_bytes_mut().copy_from_slice(&out);
        h
    }

    /// Minimum cycle boundary, in cycles.
    pub const MIN_CYCLES: u64 = 100_000_000;
}
