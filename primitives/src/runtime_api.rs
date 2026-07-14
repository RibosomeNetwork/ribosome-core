//! Runtime API trait for RIBO-specific queries.
//!
//! Implemented by the runtime's `impl_runtime_apis!` block; consumed by the node's RPC
//! layer and the `RiboBlockImport` wrapper.

use codec::{Decode, Encode};
use scale_info::TypeInfo;
use sp_api::decl_runtime_apis;
use sp_core::U256;

use crate::{beacon::Beacon, discount::DiscountParams, rna::RnaSequence};

/// The sealing pre-digest embedded by the sequencer in the block header.
///
/// Mirrors `pallet_ribo_pow::SealingPreDigest` but lives in `primitives` so the runtime
/// API and the client can both refer to it without circular dependencies.
#[derive(Clone, PartialEq, Eq, Encode, Decode, Debug, TypeInfo)]
pub struct SealingPreDigest {
    /// VDF proof against the parent block hash.
    pub vdf: crate::vdf::VdfProof,
    /// The PoW hash (Keccak256 of the block header) claimed by the sequencer.
    pub pow_hash: sp_core::H256,
    /// The sequencer's account id (32-byte SS58).
    pub sequencer: [u8; 32],
}

/// Errors returned by `verify_sealing`.
#[derive(Clone, Copy, PartialEq, Eq, Encode, Decode, Debug, TypeInfo)]
pub enum VerifySealingError {
    /// The VDF proof in the block header is invalid.
    InvalidVdf,
    /// The PoW hash does not meet the effective target.
    InvalidPow,
    /// The PoW target was not set.
    MissingPowTarget,
}

decl_runtime_apis! {
    /// RIBO-specific runtime API.
    pub trait RiboApi<AccountId> {
        /// The current epoch index.
        fn current_epoch() -> u32;
        /// The beacon value bound to the current epoch.
        fn current_beacon() -> Beacon;
        /// Current `δ(k_e)` in basis points.
        fn current_discount_bps() -> u16;
        /// Current effective-cost multiplier `(1 − δ(k_e))` in basis points.
        fn current_effective_cost_bps() -> u16;
        /// Number of submissions accepted in epoch `epoch`.
        fn epoch_solution_count(epoch: u32) -> u32;
        /// Active discount curve parameters.
        fn discount_params() -> DiscountParams;
        /// Hash of the canonical RNA verifier binary.
        fn program_id() -> sp_core::H256;
        /// Total number of sequences ever stored on-chain.
        fn total_sequences() -> u64;
        /// Look up a previously-submitted sequence by its index in the public ledger.
        fn get_sequence(index: u64) -> Option<RnaSequence>;
        /// Active VDF difficulty (in bits).
        fn vdf_difficulty_bits() -> u8;
        /// Active PoW target threshold.
        fn pow_target() -> U256;
        /// Marginal contribution (in bps) of the next submission by `who`.
        fn next_marginal_delta(who: AccountId) -> u16;

        /// Verify a candidate block's sealing pre-digest.
        ///
        /// Called by `RiboBlockImport` before importing a block. Returns `Ok(())` if the
        /// VDF + PoW are valid, `Err(...)` otherwise.
        fn verify_sealing(digest: SealingPreDigest) -> Result<(), VerifySealingError>;

        /// Returns the seed the next VDF proof must be evaluated on (parent block hash).
        fn next_vdf_seed() -> sp_core::H256;

        /// Returns the VDF difficulty that the next block's VDF proof must satisfy.
        fn next_vdf_difficulty_bits() -> u8;
    }
}

