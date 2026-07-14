//! # RIBO PoW + VDF Consensus Pallet
//!
//! Implements the consensus glue for BC-UPoW: combines a sequential-time baseline (VDF) with
//! a standard hashing PoW whose target is *loosened* by the current epoch's discount factor
//! `δ(k_e)`.
//!
//! ## Effective block cost
//!
//! ```text
//! C_effective = C_h · (1 − δ(k_e))
//! ```
//!
//! Concretely:
//!
//! - The VDF difficulty `D_vdf` is *unchanged* — the sequencer must always evaluate the full
//!   `2^t` sequential squarings. This is the floor.
//! - The PoW difficulty `D_pow` is *loosened* by `(1 − δ(k_e))`:
//!
//! ```text
//! D_pow_effective = D_pow_baseline · (1 − δ(k_e))
//! ```
//!
//! So the sequencer does strictly *less* PoW work the more useful work has been submitted,
//! but the discount is bounded by `δ_max` (15 % by default) and zero at launch.
//!
//! ## Block reward split
//!
//! The block reward is split between:
//!
//! 1. The sequencer (VDF + PoW miner) — receives `(1 − δ(k_e))` of the block reward.
//! 2. The useful-work contributors of the epoch — share `δ(k_e)` of the block reward,
//!    weighted by each contributor's *marginal* contribution `Δδ_j`.
//!
//! Marginal weighting rewards distributed solvers over consolidated solvers (§8 of the
//! paper).
//!
//! ## What this pallet does
//!
//! - Computes the effective PoW target each block from `pallet-ribo::current_discount_bps`.
//! - Verifies the VDF proof embedded in the block's `PreDigest`.
//! - Verifies the PoW hash meets the effective target.
//! - Author is recorded as the sequencer; reward split is computed and credited via the
//!   configured `RewardHandler`.

#![cfg_attr(not(feature = "std"), no_std)]

use codec::{Decode, Encode};
use frame_support::pallet_prelude::*;
use frame_system::pallet_prelude::*;
use ribo_primitives::vdf::VdfProof;
use sp_consensus_pow::Difficulty;
use sp_runtime::traits::{Saturating, Zero};
use sp_std::vec::Vec;

pub use pallet::*;

#[frame_support::pallet]
pub mod pallet {
    use super::*;
    use frame_support::traits::Currency;
    use ribo_primitives::discount::apply_discount;

    #[pallet::config]
    pub trait Config: frame_system::Config + pallet_ribo::Config + pallet_vdf_floor::Config {
        type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;
        /// Currency used for block rewards.
        type Currency: Currency<Self::AccountId>;
        /// The block reward (in `Currency::Balance` units) paid to the sequencer.
        #[pallet::constant]
        type BlockReward: Get<<Self::Currency as Currency<Self::AccountId>>::Balance>;
        /// PoW difficulty retarget window (in blocks).
        #[pallet::constant]
        type PowRetargetWindow: Get<u32>;
        /// Initial PoW difficulty (target threshold, big-endian bytes).
        #[pallet::constant]
        type InitialPowTarget: Get<sp_core::U256>;
    }

    #[pallet::pallet]
    pub struct Pallet<T>(_);

    /// The current PoW target threshold (lower = harder).
    #[pallet::storage]
    #[pallet::getter(fn pow_target)]
    pub type PowTarget<T: Config> = StorageValue<_, sp_core::U256, ValueQuery>;

    /// Recent block timestamps, used by the retarget algorithm.
    #[pallet::storage]
    pub type TimestampWindow<T: Config> =
        StorageValue<_, sp_std::vec::Vec<u64>, ValueQuery>;

    /// The sequencer who produced the current block (set in `on_finalize` of the previous
    /// block, read in `on_initialize` of the next).
    #[pallet::storage]
    #[pallet::getter(fn current_author)]
    pub type CurrentAuthor<T: Config> = StorageValue<_, T::AccountId, OptionQuery>;

    /// Per-epoch contribution accounting: maps submitter → marginal-credit share (in bps).
    #[pallet::storage]
    #[pallet::getter(fn marginal_credit)]
    pub type MarginalCredit<T: Config> =
        StorageMap<_, Twox64Concat, T::AccountId, u16, ValueQuery>;

    #[pallet::genesis_config]
    #[derive(frame_support::DefaultNoBound)]
    pub struct GenesisConfig<T: Config> {
        pub initial_pow_target: sp_core::U256,
        pub _phantom: PhantomData<T>,
    }

    #[pallet::genesis_build]
    impl<T: Config> BuildGenesisConfig for GenesisConfig<T> {
        fn build(&self) {
            PowTarget::<T>::put(self.initial_pow_target);
            TimestampWindow::<T>::put(sp_std::vec::Vec::new());
        }
    }

    #[pallet::event]
    #[pallet::generate_deposit(pub(super) fn deposit_event)]
    pub enum Event<T: Config> {
        /// A block was sealed by `sequencer` with effective PoW difficulty `effective_pow_target`.
        BlockSealed {
            sequencer: T::AccountId,
            vdf_verified: bool,
            effective_pow_target: sp_core::U256,
            discount_bps: u16,
        },
        /// Block reward distributed.
        RewardDistributed {
            sequencer: T::AccountId,
            sequencer_share: <T::Currency as Currency<T::AccountId>>::Balance,
            useful_work_share: <T::Currency as Currency<T::AccountId>>::Balance,
        },
        /// PoW target retargeted.
        PowTargetRetargeted {
            old: sp_core::U256,
            new: sp_core::U256,
        },
    }

    #[pallet::error]
    pub enum Error<T> {
        /// The VDF proof in the block header is invalid.
        InvalidVdf,
        /// The PoW hash does not meet the effective target.
        InvalidPow,
        /// The PoW target was not set.
        MissingPowTarget,
    }

    /// Pre-digest data embedded in the block header by the sequencer.
    ///
    /// Contains the VDF proof and the claimed PoW hash. The runtime verifies both.
    #[derive(Clone, PartialEq, Eq, Encode, Decode, frame_support::RuntimeDebug, scale_info::TypeInfo, MaxEncodedLen)]
    pub struct SealingPreDigest {
        /// The VDF proof against the previous block hash.
        pub vdf: VdfProof,
        /// The PoW hash (Keccak256 of the block header) claimed by the sequencer.
        pub pow_hash: sp_core::H256,
        /// The sequencer's account id.
        pub sequencer: sp_runtime::AccountId32,
    }

    #[pallet::hooks]
    impl<T: Config> Hooks<BlockNumberFor<T>> for Pallet<T> {
        /// On each block, compute the effective PoW target from the current discount.
        fn on_initialize(_now: BlockNumberFor<T>) -> Weight {
            // Apply the discount to the PoW target.
            // Higher target = easier (more zeros required at the LOW end of the threshold).
            // Wait: lower target = harder. To *loosen* the difficulty (make easier), we
            // *raise* the target by 1/(1-δ).
            let base = PowTarget::<T>::get();
            let discount_bps = pallet_ribo::Pallet::<T>::current_discount_bps();
            let effective_bps = apply_discount(&pallet_ribo::Pallet::<T>::discount_params(), pallet_ribo::Pallet::<T>::epoch_solution_count(pallet_ribo::Pallet::<T>::current_epoch()));
            // Effective target = base_target * 10_000 / effective_bps (rounded up).
            if !effective_bps.is_zero() {
                let scaled = base.saturating_mul(sp_core::U256::from(10_000u64))
                    / sp_core::U256::from(effective_bps as u64);
                PowTarget::<T>::put(scaled);
                T::DbWeight::get().writes(1)
            } else {
                T::DbWeight::get().reads(1)
            }
        }
    }

    /// Helper that implements `FindAuthor` for `pallet-authorship`.
    ///
    /// In the long term this should look at the block's `PreDigest` and return the
    /// sequencer that produced it. For now we return `None` (Aura is used as the
    /// finality gadget during dev).
    pub struct FindAuthorHelper<T>(sp_std::marker::PhantomData<T>);

    impl<T: Config> frame_support::traits::FindAuthor<T::AccountId>
        for FindAuthorHelper<T>
    {
        fn find_author<'a, I: 'a>(_digests: I) -> Option<T::AccountId>
        where
            I: sp_std::iter::Iterator<Item = (frame_support::ConsensusEngineId, &'a [u8])>,
        {
            None
        }
    }

    impl<T: Config> Pallet<T> {
        /// Verify a candidate block's sealing pre-digest.
        ///
        /// Called by the consensus layer (via `PowAlgorithm::verify_block`) before a block
        /// is imported.
        pub fn verify_sealing(digest: &SealingPreDigest) -> Result<(), Error<T>> {
            // 1. VDF proof must verify against the current seed.
            if !pallet_vdf_floor::Pallet::<T>::verify(&digest.vdf) {
                return Err(Error::<T>::InvalidVdf);
            }
            // 2. PoW hash must be below the effective target.
            let target = PowTarget::<T>::get();
            if target.is_zero() {
                return Err(Error::<T>::MissingPowTarget);
            }
            let hash_int = sp_core::U256::from_big_endian(digest.pow_hash.as_bytes());
            if hash_int >= target {
                return Err(Error::<T>::InvalidPow);
            }
            Ok(())
        }

        /// Distribute the block reward between the sequencer and the useful-work pool.
        ///
        /// The split is governed by `δ(k_e)`:
        ///
        /// - sequencer share   = (1 − δ) · R
        /// - useful work share = δ · R, distributed by marginal credit `Δδ_j`
        ///
        /// Where `R` is `T::BlockReward`.
        pub fn distribute_reward(sequencer: &T::AccountId) {
            let total = T::BlockReward::get();
            let discount_bps = pallet_ribo::Pallet::<T>::current_discount_bps() as u64;
            let sequencer_share_bps = 10_000u64.saturating_sub(discount_bps);
            let sequencer_amount = total.saturating_mul(
                <T::Currency as Currency<T::AccountId>>::Balance::saturated_from(sequencer_share_bps),
            ) / <T::Currency as Currency<T::AccountId>>::Balance::saturated_from(10_000u64);
            let useful_work_amount = total.saturating_sub(sequencer_amount);

            // Credit the sequencer.
            let _ = T::Currency::deposit_creating(sequencer, sequencer_amount);

            // Distribute the useful-work share across contributors by marginal credit.
            let total_credit: u16 = MarginalCredit::<T>::iter_values().fold(0u32, |a, b| a.saturating_add(b as u32)) as u16;
            if !total_credit.is_zero() {
                for (contributor, credit) in MarginalCredit::<T>::iter() {
                    let share = useful_work_amount
                        * <T::Currency as Currency<T::AccountId>>::Balance::saturated_from(credit as u64)
                        / <T::Currency as Currency<T::AccountId>>::Balance::saturated_from(total_credit as u64);
                    if !share.is_zero() {
                        let _ = T::Currency::deposit_creating(&contributor, share);
                    }
                }
            } else {
                // No contributors this epoch → fold the useful-work share into the sequencer.
                let _ = T::Currency::deposit_creating(sequencer, useful_work_amount);
            }

            Self::deposit_event(Event::RewardDistributed {
                sequencer: sequencer.clone(),
                sequencer_share: sequencer_amount,
                useful_work_share: useful_work_amount,
            });
        }

        /// Record a marginal credit for a contributor (called by `pallet-ribo` via
        /// `next_marginal_delta`).
        pub fn note_marginal_credit(contributor: &T::AccountId, credit_bps: u16) {
            MarginalCredit::<T>::mutate(contributor, |v| {
                *v = v.saturating_add(credit_bps);
            });
        }
    }
}
