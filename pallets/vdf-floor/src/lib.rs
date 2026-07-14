//! # VDF Floor Pallet
//!
//! Wraps the sequential-time baseline primitive `Π_floor` (§2 of the paper). The pallet
//! tracks the current VDF difficulty and exposes verification helpers that the consensus
//! layer (`pallet-ribo-pow`) uses to validate the sequential work embedded in each block
//! header.
//!
//! ## What it stores
//!
//! - [`CurrentDifficulty`] — the active VDF difficulty (in bits, `2^t` squarings).
//! - [`DifficultyHistory`] — a rolling window of past difficulties, used by the retarget
//!   algorithm.
//! - [`LastSeed`] — the seed (block hash) the next VDF proof must be evaluated on.
//!
//! ## What it does *not* do
//!
//! It does *not* evaluate VDFs on chain — that would defeat the point. VDF evaluation is
//! done off-chain by sequencers; the runtime only verifies proofs.

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(test)]
mod tests;

use frame_support::pallet_prelude::*;
use frame_system::pallet_prelude::*;

use ribo_primitives::vdf::{verify_vdf, VdfDifficulty, VdfProof};
use sp_runtime::traits::Saturating;

#[frame_support::pallet]
pub mod pallet {
    use super::*;

    #[pallet::config]
    pub trait Config: frame_system::Config {
        type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;
        /// Origin permitted to retarget the difficulty (consensus layer).
        type ConsensusOrigin: EnsureOrigin<Self::RuntimeOrigin>;
        /// Initial VDF difficulty (in bits).
        #[pallet::constant]
        type InitialDifficultyBits: Get<u8>;
        /// Window size for the retarget algorithm.
        #[pallet::constant]
        type RetargetWindow: Get<u32>;
        /// Target block time in milliseconds.
        #[pallet::constant]
        type TargetBlockTimeMillis: Get<u64>;
    }

    #[pallet::pallet]
    pub struct Pallet<T>(_);

    #[pallet::storage]
    #[pallet::getter(fn current_difficulty)]
    pub type CurrentDifficulty<T: Config> = StorageValue<_, VdfDifficulty, ValueQuery>;

    #[pallet::storage]
    #[pallet::getter(fn difficulty_history)]
    pub type DifficultyHistory<T: Config> =
        StorageValue<_, sp_std::vec::Vec<(u32, VdfDifficulty)>, ValueQuery>;

    #[pallet::storage]
    #[pallet::getter(fn last_seed)]
    pub type LastSeed<T: Config> = StorageValue<_, sp_core::H256, ValueQuery>;

    #[pallet::genesis_config]
    #[derive(frame_support::DefaultNoBound)]
    pub struct GenesisConfig<T: Config> {
        pub initial_difficulty_bits: u8,
        pub _phantom: PhantomData<T>,
    }

    #[pallet::genesis_build]
    impl<T: Config> BuildGenesisConfig for GenesisConfig<T> {
        fn build(&self) {
            let d = VdfDifficulty::new(self.initial_difficulty_bits);
            CurrentDifficulty::<T>::put(d);
            LastSeed::<T>::put(sp_core::H256::repeat_byte(0x42));
        }
    }

    #[pallet::event]
    #[pallet::generate_deposit(pub(super) fn deposit_event)]
    pub enum Event<T: Config> {
        /// The VDF difficulty was retargeted.
        DifficultyRetargeted {
            old: VdfDifficulty,
            new: VdfDifficulty,
            observed_block_time_millis: u64,
        },
        /// A VDF proof was verified (recorded for inspection).
        VdfVerified { block_number: BlockNumberFor<T>, prover: T::AccountId },
        /// The current seed was rotated.
        SeedRotated { new: sp_core::H256 },
    }

    #[pallet::error]
    pub enum Error<T> {
        /// The VDF proof is invalid.
        InvalidProof,
        /// The proof's seed does not match the expected seed.
        WrongSeed,
    }

    #[pallet::call]
    impl<T: Config> Pallet<T> {
        /// Consensus call: rotate the seed to the parent block hash.
        #[pallet::call_index(0)]
        #[pallet::weight(10_000)]
        pub fn rotate_seed(origin: OriginFor<T>, new_seed: sp_core::H256) -> DispatchResult {
            T::ConsensusOrigin::ensure_origin(origin)?;
            LastSeed::<T>::put(new_seed);
            Self::deposit_event(Event::SeedRotated { new: new_seed });
            Ok(())
        }

        /// Consensus call: retarget the VDF difficulty based on observed block times.
        ///
        /// Algorithm: simple bounded step retarget similar to Bitcoin's.
        /// If observed_block_time > target × 1.25 → decrease difficulty by 1 bit.
        /// If observed_block_time < target × 0.75 → increase difficulty by 1 bit.
        /// Difficulty is clamped to [16, 32] bits.
        #[pallet::call_index(1)]
        #[pallet::weight(10_000)]
        pub fn retarget_difficulty(
            origin: OriginFor<T>,
            observed_block_time_millis: u64,
        ) -> DispatchResult {
            T::ConsensusOrigin::ensure_origin(origin)?;
            let current = CurrentDifficulty::<T>::get();
            let target = T::TargetBlockTimeMillis::get();
            let mut new_bits = current.bits;
            if observed_block_time_millis > target.saturating_mul(5) / 4 {
                new_bits = new_bits.saturating_sub(1).max(16);
            } else if observed_block_time_millis.saturating_mul(4) < target.saturating_mul(3) {
                new_bits = new_bits.saturating_add(1).min(32);
            }
            let new = VdfDifficulty::new(new_bits);
            CurrentDifficulty::<T>::put(new);
            let mut hist = DifficultyHistory::<T>::get();
            hist.push((frame_system::Pallet::<T>::block_number().try_into().unwrap_or(0), new));
            if hist.len() as u32 > T::RetargetWindow::get() {
                hist.remove(0);
            }
            DifficultyHistory::<T>::put(hist);
            Self::deposit_event(Event::DifficultyRetargeted {
                old: current,
                new,
                observed_block_time_millis,
            });
            Ok(())
        }
    }

    impl<T: Config> Pallet<T> {
        /// Verify a VDF proof against the current seed and difficulty.
        pub fn verify(proof: &VdfProof) -> bool {
            let seed = LastSeed::<T>::get();
            let difficulty = CurrentDifficulty::<T>::get();
            if proof.seed != seed {
                return false;
            }
            verify_vdf(&seed, proof, &difficulty)
        }

        /// Snapshot the expected (seed, difficulty) for the next block. Used by the
        /// consensus layer's `FindAuthor`/`PowAlgorithm` hooks.
        pub fn next_challenge() -> (sp_core::H256, VdfDifficulty) {
            (LastSeed::<T>::get(), CurrentDifficulty::<T>::get())
        }
    }
}
