//! # RIBO Useful-Work Pallet
//!
//! Implements the useful-work layer of the Bounded-Composition Useful Proof-of-Work
//! (BC-UPoW) protocol. Solvers submit RNA inverse-design solutions bound to the current
//! epoch beacon; the pallet validates them, stores the plaintext sequence on-chain as a
//! public scientific commons, and tracks the per-epoch submission count `k` that drives
//! the discount curve `δ(k) = min(δ_max, α·√k)`.
//!
//! ## Calls
//!
//! - [`Call::submit_solution`] — broadcast a verified RNA solution for the current epoch.
//! - [`Call::set_discount_params`] — governance: update the discount curve parameters.
//! - [`Call::set_program_id`] — governance: register a new canonical RNA verifier binary.
//!
//! ## Inherents
//!
//! - [`Call::rotate_epoch`] — called by the consensus layer at the epoch boundary to
//!   rotate the randomness beacon and finalise the discount factor for the next epoch.
//!
//! ## Storage
//!
//! - [`CurrentEpoch`], [`EpochBeacon`]
//! - [`EpochSolutionCount`] — `k_e` for the current epoch
//! - [`SubmitterContribution`] — `(epoch, account) → u32`, enforces the per-key contribution
//!   cap
//! - [`SubmittedSequences`] — append-only ledger of all accepted RNA sequences (the
//!   biological commons)
//! - [`DiscountParams`] — the active discount curve parameters
//! - [`ProgramId`] — hash of the canonical RNA verifier binary

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "runtime-benchmarks")]
mod benchmarking;
#[cfg(test)]
mod tests;
pub mod weights;

pub use pallet::*;

use frame_support::pallet_prelude::*;
use frame_system::pallet_prelude::*;
use ribo_primitives::{
    apply_discount, discount_curve, marginal_delta, Beacon, DiscountParams, EpochIndex, RiboSubmission,
    RnaSequence, SubmissionId, ZkPublicInputs, ZkVerifier, ZkVerifierError,
};

pub trait WeightInfo {
    fn submit_solution() -> Weight;
    fn set_discount_params() -> Weight;
    fn set_program_id() -> Weight;
    fn set_zk_verifier_kind() -> Weight;
    fn rotate_epoch() -> Weight;
}

#[frame_support::pallet]
pub mod pallet {
    use super::*;
    use frame_support::traits::{EnsureOrigin, Time};
    use sp_runtime::traits::{AccountIdConversion, Saturating, Zero};
    use sp_std::vec::Vec;

    /// Configure the pallet by specifying the parameters and types on which it depends.
    #[pallet::config]
    pub trait Config: frame_system::Config {
        /// The overarching event type.
        type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;

        /// The runtime's notion of time. Used to record submission timestamps.
        type Timestamp: Time<Moment = u64>;

        /// Origin permitted to update governance parameters (discount curve, program id).
        type GovernanceOrigin: EnsureOrigin<Self::RuntimeOrigin>;

        /// Origin permitted to submit epoch-rotation inherents (the consensus layer).
        type ConsensusOrigin: EnsureOrigin<Self::RuntimeOrigin>;

        /// The configured zkVM verifier. Defaults to `MockZkVerifier` in tests; a real
        /// deployment wires in SP1 / RISC Zero here.
        type ZkVerifier: ZkVerifier;

        /// Maximum number of submissions to retain *per epoch* in storage. Older epochs
        /// are pruned (their sequences remain in `SubmittedSequences`).
        #[pallet::constant]
        type MaxSubmissionsPerEpoch: Get<u32>;

        /// Maximum number of historical sequences retained across all epochs.
        #[pallet::constant]
        type MaxRetainedSequences: Get<u32>;

        /// Maximum size of the recent-header window used to derive the epoch beacon.
        #[pallet::constant]
        type BeaconWindow: Get<u32>;

        /// The length of an epoch in blocks.
        #[pallet::constant]
        type EpochLength: Get<u32>;

        /// The treasury account that collects the sequencer share of the block reward.
        #[pallet::constant]
        type TreasuryAccount: Get<Self::AccountId>;

        /// Weight information for extrinsics in this pallet.
        type WeightInfo: WeightInfo;
    }

    /// Pallets use a storage prefix to expose their data on chain.
    #[pallet::pallet]
    pub struct Pallet<T>(_);

    // ---------------------------------------------------------------------------------------------
    // Storage
    // ---------------------------------------------------------------------------------------------

    /// Current epoch index.
    #[pallet::storage]
    #[pallet::getter(fn current_epoch)]
    pub type CurrentEpoch<T: Config> = StorageValue<_, EpochIndex, ValueQuery>;

    /// Beacon for the current epoch. Bound to every submission.
    #[pallet::storage]
    #[pallet::getter(fn epoch_beacon)]
    pub type EpochBeacon<T: Config> = StorageValue<_, Beacon, ValueQuery>;

    /// Number of submissions accepted in each epoch. Pruned to `MaxSubmissionsPerEpoch`
    /// epochs back.
    #[pallet::storage]
    #[pallet::getter(fn epoch_solution_count)]
    pub type EpochSolutionCount<T: Config> =
        StorageMap<_, Twox64Concat, EpochIndex, u32, ValueQuery>;

    /// Per-(epoch, submitter) contribution count. Used to enforce the per-key contribution
    /// cap.
    #[pallet::storage]
    #[pallet::getter(fn submitter_contribution)]
    pub type SubmitterContribution<T: Config> = StorageDoubleMap<
        _,
        Twox64Concat,
        EpochIndex,
        Twox64Concat,
        T::AccountId,
        u32,
        ValueQuery,
    >;

    /// Append-only ledger of all accepted RNA sequences (the biological commons).
    ///
    /// Keyed by a monotonic counter so we can iterate cheaply.
    #[pallet::storage]
    #[pallet::getter(fn submitted_sequence)]
    pub type SubmittedSequences<T: Config> =
        StorageMap<_, Twox64Concat, u64, RnaSequence, OptionQuery>;

    /// Total number of sequences ever stored. Monotonic counter.
    #[pallet::storage]
    #[pallet::getter(fn total_sequences)]
    pub type TotalSequences<T: Config> = StorageValue<_, u64, ValueQuery>;

    /// Discount curve parameters.
    #[pallet::storage]
    #[pallet::getter(fn discount_params)]
    pub type DiscountParamsStorage<T: Config> = StorageValue<_, DiscountParams, ValueQuery>;

    /// Hash of the canonical RNA verifier binary.
    #[pallet::storage]
    #[pallet::getter(fn program_id)]
    pub type ProgramId<T: Config> = StorageValue<_, ribo_primitives::ProgramId, ValueQuery>;

    /// The configured zkVM verifier kind. Governance-updatable via `set_zk_verifier_kind`.
    ///
    /// Defaults to `Mock` at genesis. Switching to `Sp1` / `RiscZero` / `Jolt` requires
    /// the corresponding verifier to be compiled into the runtime binary.
    #[pallet::storage]
    #[pallet::getter(fn zk_verifier_kind)]
    pub type ZkVerifierKindStorage<T: Config> =
        StorageValue<_, ribo_primitives::zkvm_dispatch::ZkVerifierKind, ValueQuery>;

    /// Mapping of submission id → submission record (for de-duplication / indexing).
    #[pallet::storage]
    #[pallet::getter(fn submission)]
    pub type Submissions<T: Config> =
        StorageMap<_, Twox64Concat, SubmissionId, RiboSubmission, OptionQuery>;

    // ---------------------------------------------------------------------------------------------
    // Genesis config
    // ---------------------------------------------------------------------------------------------

    #[pallet::genesis_config]
    #[derive(frame_support::DefaultNoBound)]
    pub struct GenesisConfig<T: Config> {
        /// Initial discount parameters. Defaults to `launch_default()` (δ_max = 0).
        pub discount_params: DiscountParams,
        /// Initial program id (hash of the canonical RNA verifier binary).
        pub program_id: ribo_primitives::ProgramId,
        /// Genesis beacon. Usually `Beacon::derive(0, &[])`.
        pub initial_beacon: Beacon,
        /// Initial zkVM verifier kind. Defaults to `Mock`.
        pub zk_verifier_kind: ribo_primitives::zkvm_dispatch::ZkVerifierKind,
        /// _Marker for type parameter inference._
        pub phantom: PhantomData<T>,
    }

    #[pallet::genesis_build]
    impl<T: Config> BuildGenesisConfig for GenesisConfig<T> {
        fn build(&self) {
            assert!(
                self.discount_params.validate(),
                "Invalid discount params at genesis"
            );
            DiscountParamsStorage::<T>::put(self.discount_params);
            ProgramId::<T>::put(self.program_id);
            ZkVerifierKindStorage::<T>::put(self.zk_verifier_kind);
            CurrentEpoch::<T>::put(0);
            EpochBeacon::<T>::put(self.initial_beacon);
            TotalSequences::<T>::put(0);
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Events
    // ---------------------------------------------------------------------------------------------

    /// A submission was accepted and permanently recorded on-chain.
    #[pallet::event]
    #[pallet::generate_deposit(pub(super) fn deposit_event)]
    pub enum Event<T: Config> {
        /// A new RNA solution was accepted and stored. Fields: submitter, epoch, k (new count),
        /// submission id, sequence index in the public ledger.
        SolutionSubmitted {
            submitter: T::AccountId,
            epoch: EpochIndex,
            new_k: u32,
            submission_id: SubmissionId,
            sequence_index: u64,
            sequence_hash: sp_core::H256,
        },
        /// The epoch was rotated. The beacon for the new epoch is bound to all subsequent
        /// submissions.
        EpochRotated {
            new_epoch: EpochIndex,
            new_beacon: Beacon,
        },
        /// The discount curve parameters were updated.
        DiscountParamsUpdated {
            old: DiscountParams,
            new: DiscountParams,
        },
        /// A new RNA verifier binary was registered.
        ProgramIdUpdated {
            old: ribo_primitives::ProgramId,
            new: ribo_primitives::ProgramId,
        },
        /// The configured zkVM verifier kind was changed (e.g. `Mock` → `Sp1`).
        ZkVerifierKindUpdated {
            old: ribo_primitives::zkvm_dispatch::ZkVerifierKind,
            new: ribo_primitives::zkvm_dispatch::ZkVerifierKind,
        },
        /// A submission was rejected at the pallet level (post-signature check).
        SolutionRejected {
            submitter: T::AccountId,
            epoch: EpochIndex,
            reason: RejectionReason,
        },
    }

    /// Why a submission was rejected.
    #[pallet::error]
    #[derive(PartialEq, Eq)]
    pub enum Error<T> {
        /// The submission's epoch does not match the current epoch.
        WrongEpoch,
        /// The submission's beacon does not match the current epoch beacon.
        BeaconMismatch,
        /// The sequence hash does not match `H(discovered_seq)`.
        SequenceHashMismatch,
        /// The submission's signature is invalid.
        BadSignature,
        /// The submitter has exceeded their per-epoch contribution cap.
        ContributionCapExceeded,
        /// The total submission count for the epoch is at the cap.
        EpochSubmissionCapExceeded,
        /// The program id does not match the configured verifier binary.
        ProgramIdMismatch,
        /// The zkVM proof verification failed.
        ZkProofVerificationFailed(ZkVerifierError),
        /// The cycle bound declared in the submission is below the protocol minimum.
        CycleBoundTooLow,
        /// The submission is a duplicate (same submission id already seen).
        DuplicateSubmission,
        /// The discount parameters are invalid.
        InvalidDiscountParams,
        /// The epoch length must be > 0.
        InvalidEpochLength,
        /// The beacon window exceeds available block history.
        BeaconWindowTooLarge,
    }

    /// Reasons for submission rejection (mirrored from `Error` for the `SolutionRejected`
    /// event).
    #[derive(Encode, Decode, Clone, PartialEq, Eq, RuntimeDebug, TypeInfo, MaxEncodedLen)]
    pub enum RejectionReason {
        WrongEpoch,
        BeaconMismatch,
        SequenceHashMismatch,
        BadSignature,
        ContributionCapExceeded,
        ProgramIdMismatch,
        ZkProofFailed,
        CycleBoundTooLow,
        Duplicate,
    }

    // ---------------------------------------------------------------------------------------------
    // Calls
    // ---------------------------------------------------------------------------------------------

    #[pallet::call]
    impl<T: Config> Pallet<T> {
        /// Submit a verified RNA inverse-design solution for the current epoch.
        ///
        /// This extrinsic performs the full validation pipeline described in §5 of the
        /// paper:
        ///
        /// 1. Recompute the sequence hash and assert it matches the public input.
        /// 2. Assert the beacon matches the current epoch beacon.
        /// 3. Assert the program id matches the configured verifier binary.
        /// 4. Verify the signature against the submitter's public key.
        /// 5. Verify the zkVM proof against the public inputs.
        /// 6. Enforce the per-key contribution cap.
        /// 7. Append the plaintext sequence to the public ledger.
        /// 8. Increment the per-epoch and per-submitter counters.
        ///
        /// Weight: `WeightInfo::submit_solution`.
        #[pallet::call_index(0)]
        #[pallet::weight(T::WeightInfo::submit_solution())]
        pub fn submit_solution(
            origin: OriginFor<T>,
            submission: RiboSubmission,
        ) -> DispatchResult {
            // The submitter must be signed.
            let who = ensure_signed(origin)?;

            // Quick de-duplication check.
            let id = submission.id();
            ensure!(
                !Submissions::<T>::contains_key(id),
                Error::<T>::DuplicateSubmission
            );

            // The submitter's account must match the declared public key.
            let derived: T::AccountId = submission.submitter_pubkey.clone().into();
            ensure!(derived == who, Error::<T>::BadSignature);

            // 1. Recompute the sequence hash and compare.
            let h_w = submission.discovered_seq.commitment();
            if h_w != submission.sequence_hash {
                Self::deposit_event(Event::SolutionRejected {
                    submitter: who.clone(),
                    epoch: submission.epoch,
                    reason: RejectionReason::SequenceHashMismatch,
                });
                return Err(Error::<T>::SequenceHashMismatch.into());
            }

            // 2. Beacon + epoch binding.
            let current_epoch = CurrentEpoch::<T>::get();
            let current_beacon = EpochBeacon::<T>::get();
            if submission.epoch != current_epoch {
                Self::deposit_event(Event::SolutionRejected {
                    submitter: who.clone(),
                    epoch: submission.epoch,
                    reason: RejectionReason::WrongEpoch,
                });
                return Err(Error::<T>::WrongEpoch.into());
            }
            if submission.beacon_value != current_beacon.value {
                Self::deposit_event(Event::SolutionRejected {
                    submitter: who.clone(),
                    epoch: submission.epoch,
                    reason: RejectionReason::BeaconMismatch,
                });
                return Err(Error::<T>::BeaconMismatch.into());
            }

            // 3. Program id check.
            let pid = ProgramId::<T>::get();
            if submission.program_id != pid {
                Self::deposit_event(Event::SolutionRejected {
                    submitter: who.clone(),
                    epoch: submission.epoch,
                    reason: RejectionReason::ProgramIdMismatch,
                });
                return Err(Error::<T>::ProgramIdMismatch.into());
            }

            // 4. Signature verification.
            if !submission.verify_signature() {
                Self::deposit_event(Event::SolutionRejected {
                    submitter: who.clone(),
                    epoch: submission.epoch,
                    reason: RejectionReason::BadSignature,
                });
                return Err(Error::<T>::BadSignature.into());
            }

            // 5. zkVM proof verification.
            //
            // Dispatch goes through `T::ZkVerifier::verify`. The runtime's `ZkVerifier`
            // implementation is expected to consult `ZkVerifierKindStorage` (governance-
            // updatable) and dispatch to the appropriate concrete verifier. See
            // `ribo_primitives::zkvm_dispatch::ZkVerifierImpl` for the dispatch enum.
            let inputs = ZkPublicInputs {
                program_id: submission.program_id,
                instance_commit: submission.instance_commit,
                claimed_output: submission.claimed_output,
                sequence_hash: submission.sequence_hash,
                min_cycles: submission.cycle_bound,
            };
            if let Err(e) = T::ZkVerifier::verify(&submission.proof, &inputs) {
                Self::deposit_event(Event::SolutionRejected {
                    submitter: who.clone(),
                    epoch: submission.epoch,
                    reason: RejectionReason::ZkProofFailed,
                });
                return Err(Error::<T>::ZkProofVerificationFailed(e).into());
            }

            // 6. Per-key contribution cap.
            let params = DiscountParamsStorage::<T>::get();
            let current_k = EpochSolutionCount::<T>::get(current_epoch);
            let my_contribution = SubmitterContribution::<T>::get(current_epoch, &who);
            // `key_contribution_bps / 10_000` of (current_k + 1) rounded up.
            let cap = ((current_k + 1) as u64 * params.key_contribution_bps as u64 + 9_999) / 10_000;
            let cap = cap.max(1) as u32;
            if my_contribution >= cap {
                Self::deposit_event(Event::SolutionRejected {
                    submitter: who.clone(),
                    epoch: current_epoch,
                    reason: RejectionReason::ContributionCapExceeded,
                });
                return Err(Error::<T>::ContributionCapExceeded.into());
            }

            // 7. Append the sequence to the public ledger.
            let sequence_index = TotalSequences::<T>::get();
            SubmittedSequences::<T>::insert(sequence_index, submission.discovered_seq.clone());
            TotalSequences::<T>::put(sequence_index.saturating_add(1));

            // 8. Increment counters.
            let new_k = current_k.saturating_add(1);
            EpochSolutionCount::<T>::insert(current_epoch, new_k);
            SubmitterContribution::<T>::insert(
                current_epoch,
                &who,
                my_contribution.saturating_add(1),
            );
            Submissions::<T>::insert(id, submission.clone());

            Self::deposit_event(Event::SolutionSubmitted {
                submitter: who,
                epoch: current_epoch,
                new_k,
                submission_id: id,
                sequence_index,
                sequence_hash: h_w,
            });

            Ok(())
        }

        /// Governance: update the discount curve parameters.
        ///
        /// Only callable by `T::GovernanceOrigin`. The new parameters must pass
        /// `DiscountParams::validate`.
        #[pallet::call_index(1)]
        #[pallet::weight(T::WeightInfo::set_discount_params())]
        pub fn set_discount_params(
            origin: OriginFor<T>,
            new_params: DiscountParams,
        ) -> DispatchResult {
            T::GovernanceOrigin::ensure_origin(origin)?;
            ensure!(new_params.validate(), Error::<T>::InvalidDiscountParams);
            let old = DiscountParamsStorage::<T>::get();
            DiscountParamsStorage::<T>::put(new_params);
            Self::deposit_event(Event::DiscountParamsUpdated { old, new: new_params });
            Ok(())
        }

        /// Governance: register a new canonical RNA verifier binary.
        #[pallet::call_index(2)]
        #[pallet::weight(T::WeightInfo::set_program_id())]
        pub fn set_program_id(
            origin: OriginFor<T>,
            new_pid: ribo_primitives::ProgramId,
        ) -> DispatchResult {
            T::GovernanceOrigin::ensure_origin(origin)?;
            let old = ProgramId::<T>::get();
            ProgramId::<T>::put(new_pid);
            Self::deposit_event(Event::ProgramIdUpdated { old, new: new_pid });
            Ok(())
        }

        /// Governance: switch the configured zkVM verifier.
        ///
        /// Allows governance to switch between `Mock`, `Sp1`, `RiscZero`, and `Jolt`
        /// without a runtime upgrade — *provided* the target verifier is compiled
        /// into the runtime binary. Switching to a verifier that is not compiled in
        /// will cause all subsequent `submit_solution` calls to fail with
        /// `ZkProofVerificationFailed(VerifierUnavailable)`.
        #[pallet::call_index(4)]
        #[pallet::weight(T::WeightInfo::set_zk_verifier_kind())]
        pub fn set_zk_verifier_kind(
            origin: OriginFor<T>,
            new_kind: ribo_primitives::zkvm_dispatch::ZkVerifierKind,
        ) -> DispatchResult {
            T::GovernanceOrigin::ensure_origin(origin)?;
            let old = ZkVerifierKindStorage::<T>::get();
            ZkVerifierKindStorage::<T>::put(new_kind);
            Self::deposit_event(Event::ZkVerifierKindUpdated { old, new: new_kind });
            Ok(())
        }

        /// Consensus inherent: rotate the epoch.
        ///
        /// Called by the consensus layer at the epoch boundary. Derives a fresh beacon from
        /// the recent `T::BeaconWindow` block headers and bumps the epoch counter.
        #[pallet::call_index(3)]
        #[pallet::weight(T::WeightInfo::rotate_epoch())]
        pub fn rotate_epoch(origin: OriginFor<T>) -> DispatchResult {
            T::ConsensusOrigin::ensure_origin(origin)?;
            let old_epoch = CurrentEpoch::<T>::get();
            let new_epoch = old_epoch.saturating_add(1);

            // Derive the new beacon from the last `T::BeaconWindow` block hashes.
            let window = Self::collect_header_window();
            let new_beacon = Beacon::derive(new_epoch, &window);

            CurrentEpoch::<T>::put(new_epoch);
            EpochBeacon::<T>::put(new_beacon);
            EpochSolutionCount::<T>::insert(new_epoch, 0);

            Self::deposit_event(Event::EpochRotated { new_epoch, new_beacon });
            Ok(())
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Inherent data
    // ---------------------------------------------------------------------------------------------

    #[pallet::inherent]
    impl<T: Config> ProvideInherent for Pallet<T> {
        type Call = Call<T>;
        type Error = InherentError;

        const INHERENT_IDENTIFIER: [u8; 8] = *b"riboepoh";

        fn create_inherent(data: &InherentData) -> Option<Self::Call> {
            // The consensus layer signals "rotate the epoch now" via the inherent data.
            // We just call `rotate_epoch` if the flag is set; otherwise no-op.
            if data.get_data::<bool>(&Self::INHERENT_IDENTIFIER).ok().flatten()? {
                Some(Call::rotate_epoch { })
            } else {
                None
            }
        }

        fn check_inherent(call: &Self::Call, _data: &InherentData) -> Result<(), Self::Error> {
            match call {
                Call::rotate_epoch { .. } => Ok(()),
                _ => Err(InherentError::UnexpectedCall),
            }
        }

        fn is_inherent(call: &Self::Call) -> bool {
            matches!(call, Call::rotate_epoch { .. })
        }
    }

    #[derive(Encode, Decode, sp_runtime::RuntimeDebug)]
    pub enum InherentError {
        UnexpectedCall,
    }

    impl frame_support::inherent::IsFatalError for InherentError {}

    // ---------------------------------------------------------------------------------------------
    // Hooks
    // ---------------------------------------------------------------------------------------------

    #[pallet::hooks]
    impl<T: Config> Hooks<BlockNumberFor<T>> for Pallet<T> {
        /// Prune old per-epoch storage to keep the state bounded.
        fn on_initialize(_now: BlockNumberFor<T>) -> Weight {
            let current = CurrentEpoch::<T>::get();
            let prune_before = current.saturating_sub(T::MaxSubmissionsPerEpoch::get());
            // Single-step prune: only the oldest known epoch per block to keep weight flat.
            if prune_before > 0 {
                EpochSolutionCount::<T>::remove(prune_before);
            }
            // Return a small constant weight for bookkeeping.
            T::DbWeight::get().writes(1)
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Public helpers (read API used by other pallets and the runtime)
    // ---------------------------------------------------------------------------------------------

    impl<T: Config> Pallet<T> {
        /// Collect the last `T::BeaconWindow` block header hashes.
        fn collect_header_window() -> Vec<sp_core::H256> {
            let mut window = Vec::with_capacity(T::BeaconWindow::get() as usize);
            let current_block = frame_system::Pallet::<T>::block_number();
            let start = current_block
                .saturating_sub(T::BeaconWindow::get().into());
            let mut cursor = start;
            while cursor < current_block {
                if let Some(h) = frame_system::Pallet::<T>::block_hash(cursor) {
                    window.push(h);
                }
                cursor += 1u32.into();
            }
            window
        }

        /// Current `δ(k_e)` in basis points, where `k_e` is the current epoch's submission
        /// count.
        pub fn current_discount_bps() -> u16 {
            let params = DiscountParamsStorage::<T>::get();
            let k = EpochSolutionCount::<T>::get(CurrentEpoch::<T>::get());
            discount_curve(&params, k)
        }

        /// Current effective-cost multiplier `(1 − δ(k_e))` in basis points.
        pub fn current_effective_cost_bps() -> u16 {
            let params = DiscountParamsStorage::<T>::get();
            let k = EpochSolutionCount::<T>::get(CurrentEpoch::<T>::get());
            apply_discount(&params, k)
        }

        /// Marginal contribution (in bps) of the next submission by `submitter`.
        pub fn next_marginal_delta(submitter: &T::AccountId) -> u16 {
            let params = DiscountParamsStorage::<T>::get();
            let epoch = CurrentEpoch::<T>::get();
            let j = SubmitterContribution::<T>::get(epoch, submitter).saturating_add(1);
            marginal_delta(&params, j)
        }

        /// Look up a previously-submitted sequence by its index in the public ledger.
        pub fn get_sequence(index: u64) -> Option<RnaSequence> {
            SubmittedSequences::<T>::get(index)
        }
    }
}
