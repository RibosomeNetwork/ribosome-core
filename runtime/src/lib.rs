//! RIBO runtime.
//!
//! Aggregates the consensus, useful-work, and standard Substrate pallets into a coherent
//! chain runtime.

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "std")]
include!(concat!(env!("OUT_DIR"), "/wasm_binary.rs"));

#[cfg(test)]
mod tests;

use codec::Encode;
use sp_core::{crypto::KeyTypeId, OpaqueMetadata, U256};
use sp_runtime::{
    traits::{AccountIdLookup, BlakeTwo256, Block as BlockT, NumberFor},
    transaction_validity::{TransactionSource, TransactionValidity},
    ApplyExtrinsicResult, AccountId32, MultiSignature,
};
use sp_std::prelude::*;
use sp_version::RuntimeVersion;

// Re-export frame_support helpers we use throughout.
pub use frame_support::{
    construct_runtime, parameter_types,
    traits::{
        ConstU128, ConstU32, ConstU64, ConstU8, Currency, Everything, KeyOwnerProofSystem,
        OnUnbalanced, Randomness, StorageInfo, InstanceFilter,
    },
    weights::{
        constants::{BlockExecutionWeight, ExtrinsicBaseWeight, RocksDbWeight, WEIGHT_REF_TIME_PER_SECOND},
        IdentityFee, Weight,
    },
    PalletId, Perbill, StorageValue,
};
use frame_system::limits::{BlockLength, BlockWeights};

pub use pallet_ribo::Config as RiboConfig;
pub use pallet_ribo::Call as RiboCall;
pub use pallet_balances::Call as BalancesCall;
pub use ribo_primitives::discount::DiscountParams;
pub use ribo_primitives::beacon::Beacon;

/// An index to a block.
pub type BlockNumber = u32;

/// Alias to 512-bit hash used in the runtime.
pub type Hash = sp_core::H256;

/// Balance of an account.
pub type Balance = u128;

/// Index of a transaction in the chain.
pub type Index = u32;

/// A hash of some data used by the chain.
pub type BlockHashing = BlakeTwo256;

/// Opaque types used by the CLI to instantiate machinery that doesn't need to know the
/// specifics of the runtime.
pub mod opaque {
    use super::*;

    pub use sp_runtime::OpaqueExtrinsic as UncheckedExtrinsic;

    /// Opaque block header type.
    pub type Header = sp_runtime::generic::Header<BlockNumber, BlakeTwo256>;
    /// Opaque block type.
    pub type Block = sp_runtime::generic::Block<Header, UncheckedExtrinsic>;
    /// Opaque block identifier.
    pub type BlockId = sp_runtime::generic::BlockId<Block>;
}

/// Runtime version.
#[sp_version::runtime_version]
pub const VERSION: RuntimeVersion = RuntimeVersion {
    spec_name: sp_runtime::create_runtime_str!("ribo"),
    impl_name: sp_runtime::create_runtime_str!("ribo"),
    authoring_version: 1,
    spec_version: 2,
    impl_version: 1,
    apis: RUNTIME_API_VERSIONS,
    transaction_version: 1,
    state_version: 1,
};

/// The version information used to identify this runtime when compiled natively.
#[cfg(feature = "std")]
pub fn native_version() -> sp_version::NativeVersion {
    sp_version::NativeVersion {
        runtime_version: VERSION,
        can_author_with: Default::default(),
    }
}

// --- Constants -------------------------------------------------------------

/// We assume ~5 s for an import, so we cap a block to 2 s of compute.
const NORMAL_DISPATCH_RATIO: Perbill = Perbill::from_percent(75);
const MAXIMUM_BLOCK_WEIGHT: Weight = Weight::from_parts(
    WEIGHT_REF_TIME_PER_SECOND.saturating_mul(2),
    u64::MAX,
);
const AVERAGE_BLOCK_INITIALIZATION: Perbill = Perbill::from_percent(25);

parameter_types! {
    pub const BlockHashCount: BlockNumber = 2400;
    pub const Version: RuntimeVersion = VERSION;
    pub RuntimeBlockWeights: BlockWeights = BlockWeights::builder()
        .base_block(BlockExecutionWeight::get())
        .for_class(DispatchClass::all(), |weights| {
            weights.base_extrinsic = ExtrinsicBaseWeight::get();
        })
        .for_class(DispatchClass::Normal, |weights| {
            weights.max_total = Some(NORMAL_DISPATCH_RATIO * MAXIMUM_BLOCK_WEIGHT);
        })
        .for_class(DispatchClass::Operational, |weights| {
            weights.max_total = Some(MAXIMUM_BLOCK_WEIGHT);
            weights.reserved = Some(
                MAXIMUM_BLOCK_WEIGHT - NORMAL_DISPATCH_RATIO * MAXIMUM_BLOCK_WEIGHT
            );
        })
        .avg_block_initialization(AVERAGE_BLOCK_INITIALIZATION)
        .build_or_panic();
    pub RuntimeBlockLength: BlockLength = BlockLength::max_with_normal_ratio(
        5 * 1024 * 1024,
        NORMAL_DISPATCH_RATIO,
    );
    pub const SS58Prefix: u16 = 42;
}

// --- System ----------------------------------------------------------------

impl frame_system::Config for Runtime {
    type BaseCallFilter = Everything;
    type BlockWeights = RuntimeBlockWeights;
    type BlockLength = RuntimeBlockLength;
    type DbWeight = RocksDbWeight;
    type RuntimeOrigin = RuntimeOrigin;
    type RuntimeCall = RuntimeCall;
    type Nonce = Index;
    type Hash = Hash;
    type Hashing = BlakeTwo256;
    type AccountId = AccountId32;
    type Lookup = AccountIdLookup<AccountId32, ()>;
    type Block = Block;
    type RuntimeEvent = RuntimeEvent;
    type BlockHashCount = BlockHashCount;
    type Version = Version;
    type PalletInfo = PalletInfo;
    type AccountData = pallet_balances::AccountData<Balance>;
    type OnNewAccount = ();
    type OnKilledAccount = ();
    type SystemWeightInfo = ();
    type SS58Prefix = SS58Prefix;
    type OnSetCode = ();
    type MaxConsumers = ConstU32<16>;
}

// --- Timestamp -------------------------------------------------------------

impl pallet_timestamp::Config for Runtime {
    type Moment = u64;
    type OnTimestampSet = ();
    type MinimumPeriod = ConstU64<1_000>;
    type WeightInfo = ();
}

// --- Balances --------------------------------------------------------------

parameter_types! {
    pub const ExistentialDeposit: Balance = 1_000;
    pub const MaxLocks: u32 = 50;
    pub const MaxReserves: u32 = 50;
}

impl pallet_balances::Config for Runtime {
    type MaxLocks = MaxLocks;
    type MaxReserves = MaxReserves;
    type ReserveIdentifier = [u8; 8];
    type Balance = Balance;
    type RuntimeEvent = RuntimeEvent;
    type DustRemoval = ();
    type ExistentialDeposit = ExistentialDeposit;
    type AccountStore = System;
    type WeightInfo = pallet_balances::weights::SubstrateWeight<Runtime>;
}

// --- Transaction payment ---------------------------------------------------

parameter_types! {
    pub const OperationalFeeMultiplier: u8 = 5;
    pub const TransactionByteFee: Balance = 1;
    pub const TargetBlockFullness: Perbill = Perbill::from_percent(25);
    pub AdjustmentVariable: pallet_transaction_payment::Multiplier =
        pallet_transaction_payment::Multiplier::saturating_from_rational(1, 100_000);
    pub MinimumMultiplier: pallet_transaction_payment::Multiplier =
        pallet_transaction_payment::Multiplier::saturating_from_rational(1, 1_000_000_000);
}

impl pallet_transaction_payment::Config for Runtime {
    type RuntimeEvent = RuntimeEvent;
    type OnChargeTransaction = pallet_transaction_payment::CurrencyAdapter<Balances, ()>;
    type OperationalFeeMultiplier = OperationalFeeMultiplier;
    type WeightToFee = IdentityFee<Balance>;
    type LengthToFee = IdentityFee<Balance>;
    type FeeMultiplierUpdate = pallet_transaction_payment::TargetedFeeAdjustment<
        Self,
        TargetBlockFullness,
        AdjustmentVariable,
        MinimumMultiplier,
    >;
    type WeightInfo = ();
}

// --- Sudo ------------------------------------------------------------------

impl pallet_sudo::Config for Runtime {
    type RuntimeEvent = RuntimeEvent;
    type RuntimeCall = RuntimeCall;
    type WeightInfo = ();
}

// --- Aura (used as a stop-gap finality gadget) -----------------------------

impl pallet_aura::Config for Runtime {
    type AuthorityId = pallet_aura::sr25519::AuthorityId;
    type DisabledValidators = ();
    type MaxAuthorities = ConstU32<32>;
}

// --- Authorship ------------------------------------------------------------

impl pallet_authorship::Config for Runtime {
    type FindAuthor = pallet_ribo_pow::FindAuthorHelper<Runtime>;
    type EventHandler = ();
}

// --- Randomness ------------------------------------------------------------

impl pallet_insecure_randomness_collective_flip::Config {}

// --- RIBO pallet -----------------------------------------------------------

parameter_types! {
    pub const RiboMaxSubmissionsPerEpoch: u32 = 10_000;
    pub const RiboMaxRetainedSequences: u32 = 1_000_000;
    pub const RiboBeaconWindow: u32 = 64;
    pub const RiboEpochLength: u32 = 2_016;
    pub const RiboTreasuryAccount: AccountId32 = AccountId32::new([0xff; 32]);
}

impl RiboConfig for Runtime {
    type RuntimeEvent = RuntimeEvent;
    type Timestamp = Timestamp;
    type GovernanceOrigin = pallet_collective::EnsureProportionAtLeast<AccountId32, CouncilCollective, 1, 2>;
    type ConsensusOrigin = frame_system::EnsureRoot<AccountId32>;
    type ZkVerifier = ribo_primitives::zkvm_dispatch::RuntimeDispatchedZkVerifier;
    type MaxSubmissionsPerEpoch = RiboMaxSubmissionsPerEpoch;
    type MaxRetainedSequences = RiboMaxRetainedSequences;
    type BeaconWindow = RiboBeaconWindow;
    type EpochLength = RiboEpochLength;
    type TreasuryAccount = RiboTreasuryAccount;
    type WeightInfo = pallet_ribo::weights::WeightInfo<Runtime>;
}

// --- VDF floor -------------------------------------------------------------

parameter_types! {
    pub const VdfRetargetWindow: u32 = 32;
    pub const VdfTargetBlockTimeMillis: u64 = 5 * 60 * 1_000;
}

impl pallet_vdf_floor::Config for Runtime {
    type RuntimeEvent = RuntimeEvent;
    type ConsensusOrigin = frame_system::EnsureRoot<AccountId32>;
    type InitialDifficultyBits = ConstU8<22>;
    type RetargetWindow = VdfRetargetWindow;
    type TargetBlockTimeMillis = VdfTargetBlockTimeMillis;
}

// --- RIBO PoW + VDF consensus ---------------------------------------------

parameter_types! {
    pub const RiboBlockReward: Balance = 1_000_000_000_000;
    pub const RiboPowRetargetWindow: u32 = 32;
    pub const RiboInitialPowTarget: U256 = U256::from(1u128) << 240;
}

impl pallet_ribo_pow::Config for Runtime {
    type RuntimeEvent = RuntimeEvent;
    type Currency = Balances;
    type BlockReward = RiboBlockReward;
    type PowRetargetWindow = RiboPowRetargetWindow;
    type InitialPowTarget = RiboInitialPowTarget;
}

// --- Council (governance) --------------------------------------------------

parameter_types! {
    pub const CouncilMotionDuration: BlockNumber = 5 * 60 * 24; // ~5 days @ 5 min blocks
    pub const CouncilMaxProposals: u32 = 100;
    pub const CouncilMaxMembers: u32 = 50;
}

impl pallet_collective::Config<CouncilCollective> for Runtime {
    type RuntimeOrigin = RuntimeOrigin;
    type Proposal = RuntimeCall;
    type RuntimeEvent = RuntimeEvent;
    type MotionDuration = CouncilMotionDuration;
    type MaxProposals = CouncilMaxProposals;
    type MaxMembers = CouncilMaxMembers;
    type DefaultVote = pallet_collective::PrimeDefaultVote;
    type WeightInfo = pallet_collective::weights::SubstrateWeight<Runtime>;
}

// --- Treasury --------------------------------------------------------------

parameter_types! {
    pub const TreasuryPalletId: PalletId = PalletId(*b"ri/trsry");
    pub const ProposalBond: Permill = Permill::from_percent(5);
    pub const ProposalBondMinimum: Balance = 1_000;
    pub const SpendPeriod: BlockNumber = 2_016; // 1 epoch
    pub const Burn: Permill = Permill::from_percent(50);
    pub const TreasuryMaxApprovals: u32 = 100;
}

impl pallet_treasury::Config for Runtime {
    type PalletId = TreasuryPalletId;
    type Currency = Balances;
    type ApproveOrigin = pallet_collective::EnsureProportionAtLeast<AccountId32, CouncilCollective, 2, 3>;
    type RejectOrigin = pallet_collective::EnsureProportionMoreThan<AccountId32, CouncilCollective, 1, 2>;
    type RuntimeEvent = RuntimeEvent;
    type OnSlash = Treasury;
    type ProposalBond = ProposalBond;
    type ProposalBondMinimum = ProposalBondMinimum;
    type ProposalBondMaximum = ();
    type SpendPeriod = SpendPeriod;
    type Burn = Burn;
    type BurnDestination = ();
    type SpendFunds = ();
    type MaxApprovals = TreasuryMaxApprovals;
    type WeightInfo = pallet_treasury::weights::SubstrateWeight<Runtime>;
    type SpendOrigin = frame_support::traits::NeverEnsureOrigin<Balance>;
}

// --- Preimage (required by democracy/scheduler) ----------------------------

parameter_types! {
    pub const PreimageMaxSize: u32 = 4096 * 1024;
    pub const PreimageBaseDeposit: Balance = 1_000;
    pub const PreimageByteDeposit: Balance = 1;
}

impl pallet_preimage::Config for Runtime {
    type WeightInfo = pallet_preimage::weights::SubstrateWeight<Runtime>;
    type RuntimeEvent = RuntimeEvent;
    type Currency = Balances;
    type ManagerOrigin = frame_system::EnsureRoot<AccountId32>;
    type BaseDeposit = PreimageBaseDeposit;
    type ByteDeposit = PreimageByteDeposit;
}

// --- Scheduler (required by democracy) -------------------------------------

parameter_types! {
    pub const SchedulerMaxWeight: Weight = Weight::from_parts(10_000_000, 0);
    pub const SchedulerMaxScheduledPerBlock: u32 = 50;
}

impl pallet_scheduler::Config for Runtime {
    type RuntimeEvent = RuntimeEvent;
    type RuntimeOrigin = RuntimeOrigin;
    type RuntimeCall = RuntimeCall;
    type PalletsOrigin = OriginCaller;
    type ScheduleOrigin = frame_system::EnsureRoot<AccountId32>;
    type MaxScheduledPerBlock = SchedulerMaxScheduledPerBlock;
    type WeightInfo = pallet_scheduler::weights::SubstrateWeight<Runtime>;
    type OriginPrivilegeCmp = frame_support::traits::EqualPrivilegeOnly;
    type Preimages = Preimage;
}

// --- Democracy (for δ_max upgrades) ---------------------------------------

parameter_types! {
    pub const LaunchPeriod: BlockNumber = 2_016;
    pub const VotingPeriod: BlockNumber = 2_016;
    pub const FastTrackVotingPeriod: BlockNumber = 201;
    pub const MinimumDeposit: Balance = 1_000_000;
    pub const EnactmentPeriod: BlockNumber = 2_016;
    pub const CooloffPeriod: BlockNumber = 2_016;
    pub const MaxVotes: u32 = 100;
    pub const MaxProposals: u32 = 100;
}

impl pallet_democracy::Config for Runtime {
    type RuntimeEvent = RuntimeEvent;
    type Currency = Balances;
    type EnactmentPeriod = EnactmentPeriod;
    type LaunchPeriod = LaunchPeriod;
    type VotingPeriod = VotingPeriod;
    type VoteLockingPeriod = EnactmentPeriod;
    type FastTrackVotingPeriod = FastTrackVotingPeriod;
    type MinimumDeposit = MinimumDeposit;
    type MaxVotes = MaxVotes;
    type MaxProposals = MaxProposals;
    type MaxDeposits = ConstU32<100>;
    type SubmitOrigin = frame_system::EnsureSigned<AccountId32>;
    type CancelProposalOrigin = pallet_collective::EnsureProportionAtLeast<AccountId32, CouncilCollective, 2, 3>;
    type ExternalDefaultVote = pallet_democracy::AccountDefaultVote;
    type FastTrackOrigin = pallet_collective::EnsureProportionAtLeast<AccountId32, CouncilCollective, 2, 3>;
    type InstantOrigin = pallet_collective::EnsureProportionAtLeast<AccountId32, CouncilCollective, 1, 1>;
    type InstantAllowed = frame_support::traits::ConstBool<true>;
    type Slash = Treasury;
    type PalletsOrigin = OriginCaller;
    type WeightInfo = pallet_democracy::weights::SubstrateWeight<Runtime>;
}

// --- Construct the runtime -------------------------------------------------

construct_runtime!(
    pub struct Runtime
    where
        Block = Block,
        NodeBlock = Block,
        UncheckedExtrinsic = UncheckedExtrinsic,
    {
        System: frame_system = 0,
        Timestamp: pallet_timestamp = 1,
        Balances: pallet_balances = 2,
        TransactionPayment: pallet_transaction_payment = 3,
        Sudo: pallet_sudo = 4,
        RandomnessCollectiveFlip: pallet_insecure_randomness_collective_flip = 5,
        Authorship: pallet_authorship = 6,
        Aura: pallet_aura = 7,

        // Governance.
        Council: pallet_collective::<Instance1> = 10,
        Treasury: pallet_treasury = 11,
        Preimage: pallet_preimage = 12,
        Scheduler: pallet_scheduler = 13,
        Democracy: pallet_democracy = 14,

        // RIBO pallets.
        Ribo: pallet_ribo = 20,
        VdfFloor: pallet_vdf_floor = 21,
        RiboPow: pallet_ribo_pow = 22,
    }
);

/// The Council collective instance.
pub type CouncilCollective = pallet_collective::Instance1;

/// The address format for describing accounts.
pub type Address = sp_runtime::MultiAddress<AccountId32, ()>;
/// Block header type as expected by this runtime.
pub type Header = sp_runtime::generic::Header<BlockNumber, BlakeTwo256>;
/// Block type as expected by this runtime.
pub type Block = sp_runtime::generic::Block<Header, UncheckedExtrinsic>;
/// The SignedExtension to the basic transaction logic.
pub type SignedExtra = (
    frame_system::CheckNonZeroSender<Runtime>,
    frame_system::CheckSpecVersion<Runtime>,
    frame_system::CheckTxVersion<Runtime>,
    frame_system::CheckGenesis<Runtime>,
    frame_system::CheckEra<Runtime>,
    frame_system::CheckNonce<Runtime>,
    frame_system::CheckWeight<Runtime>,
    pallet_transaction_payment::ChargeTransactionPayment<Runtime>,
);
/// Unchecked extrinsic type as expected by this runtime.
pub type UncheckedExtrinsic =
    sp_runtime::generic::UncheckedExtrinsic<Address, RuntimeCall, MultiSignature, SignedExtra>;
/// Executive: handles dispatch to the various modules.
pub type Executive = frame_executive::Executive<
    Runtime,
    Block,
    frame_system::ChainContext<Runtime>,
    Runtime,
    AllPalletsWithSystem,
>;

// --- Runtime API implementation -------------------------------------------

sp_api::impl_runtime_apis! {
    impl sp_api::Core<Block> for Runtime {
        fn version() -> RuntimeVersion { VERSION }
        fn execute_block(block: Block) {
            Executive::execute_block(block);
        }
        fn initialize_block(header: &<Block as BlockT>::Header) {
            Executive::initialize_block(header)
        }
    }

    impl sp_api::Metadata<Block> for Runtime {
        fn metadata() -> OpaqueMetadata {
            OpaqueMetadata::new(Runtime::metadata().into())
        }
        fn metadata_at_version(_version: u32) -> Option<OpaqueMetadata> {
            None
        }
        fn metadata_versions() -> sp_std::vec::Vec<u32> {
            sp_std::vec![1]
        }
    }

    impl sp_block_builder::BlockBuilder<Block> for Runtime {
        fn apply_extrinsic(extrinsic: <Block as BlockT>::Extrinsic) -> ApplyExtrinsicResult {
            Executive::apply_extrinsic(extrinsic)
        }
        fn finalize_block() -> <Block as BlockT>::Header {
            Executive::finalize_block()
        }
        fn inherent_extrinsics(data: sp_inherents::InherentData) -> sp_std::vec::Vec<<Block as BlockT>::Extrinsic> {
            data.create_extrinsics()
        }
        fn check_inherents(
            block: Block,
            data: sp_inherents::InherentData,
        ) -> sp_inherents::CheckInherentsResult {
            data.check_extrinsics(&block)
        }
    }

    impl sp_transaction_pool::runtime_api::TaggedTransactionQueue<Block> for Runtime {
        fn validate_transaction(
            source: TransactionSource,
            tx: <Block as BlockT>::Extrinsic,
            block_hash: <Block as BlockT>::Hash,
        ) -> TransactionValidity {
            Executive::validate_transaction(source, tx, block_hash)
        }
    }

    impl sp_offchain::OffchainWorkerApi<Block> for Runtime {
        fn offchain_worker(header: &<Block as BlockT>::Header) {
            Executive::offchain_worker(header)
        }
    }

    impl frame_system_rpc_runtime_api::AccountNonceApi<Block, AccountId32, Index> for Runtime {
        fn account_nonce(account: AccountId32) -> Index {
            System::account_nonce(account)
        }
    }

    impl pallet_transaction_payment_rpc_runtime_api::TransactionPaymentApi<
        Block,
        Balance,
    > for Runtime {
        fn query_info(uxt: <Block as BlockT>::Extrinsic, len: u32) ->
            pallet_transaction_payment_rpc_runtime_api::RuntimeDispatchInfo<Balance>
        {
            TransactionPayment::query_info(uxt, len)
        }
        fn query_length_to_fee(length: u32) -> Balance {
            TransactionPayment::length_to_fee(length)
        }
        fn query_weight_to_fee(weight: Weight) -> Balance {
            TransactionPayment::weight_to_fee(weight)
        }
        fn query_fee_details(uxt: <Block as BlockT>::Extrinsic, len: u32) ->
            pallet_transaction_payment_rpc_runtime_api::FeeDetails<Balance>
        {
            TransactionPayment::query_fee_details(uxt, len)
        }
    }

    /// RIBO-specific RPC API.
    impl ribo_primitives::runtime_api::RiboApi<Block, AccountId32> for Runtime {
        fn current_epoch() -> u32 {
            Ribo::current_epoch()
        }
        fn current_beacon() -> Beacon {
            Ribo::epoch_beacon()
        }
        fn current_discount_bps() -> u16 {
            Ribo::current_discount_bps()
        }
        fn current_effective_cost_bps() -> u16 {
            Ribo::current_effective_cost_bps()
        }
        fn epoch_solution_count(epoch: u32) -> u32 {
            Ribo::epoch_solution_count(epoch)
        }
        fn discount_params() -> DiscountParams {
            Ribo::discount_params()
        }
        fn program_id() -> sp_core::H256 {
            Ribo::program_id()
        }
        fn total_sequences() -> u64 {
            Ribo::total_sequences()
        }
        fn get_sequence(index: u64) -> Option<ribo_primitives::RnaSequence> {
            Ribo::get_sequence(index)
        }
        fn vdf_difficulty_bits() -> u8 {
            VdfFloor::current_difficulty().bits
        }
        fn pow_target() -> U256 {
            RiboPow::pow_target()
        }
        fn next_marginal_delta(who: AccountId32) -> u16 {
            Ribo::next_marginal_delta(&who)
        }

        fn verify_sealing(
            digest: ribo_primitives::runtime_api::SealingPreDigest,
        ) -> Result<(), ribo_primitives::runtime_api::VerifySealingError> {
            use ribo_primitives::runtime_api::VerifySealingError;
            // Re-construct the pallet-ribo-pow SealingPreDigest from the primitives
            // version (which uses [u8; 32] instead of AccountId32 to stay no-std-safe).
            let pallet_digest = pallet_ribo_pow::SealingPreDigest {
                vdf: digest.vdf,
                pow_hash: digest.pow_hash,
                sequencer: AccountId32::from(digest.sequencer),
            };
            pallet_ribo_pow::Pallet::<Runtime>::verify_sealing(&pallet_digest)
                .map_err(|e| match e {
                    pallet_ribo_pow::Error::<Runtime>::InvalidVdf => VerifySealingError::InvalidVdf,
                    pallet_ribo_pow::Error::<Runtime>::InvalidPow => VerifySealingError::InvalidPow,
                    pallet_ribo_pow::Error::<Runtime>::MissingPowTarget => VerifySealingError::MissingPowTarget,
                    _ => VerifySealingError::InvalidPow,
                })
        }

        fn next_vdf_seed() -> sp_core::H256 {
            pallet_vdf_floor::Pallet::<Runtime>::next_challenge().0
        }

        fn next_vdf_difficulty_bits() -> u8 {
            pallet_vdf_floor::Pallet::<Runtime>::next_challenge().1.bits
        }
    }

    #[cfg(feature = "try-runtime")]
    impl frame_try_runtime::TryRuntime<Block> for Runtime {
        fn on_runtime_upgrade(_checks: frame_try_runtime::UpgradeCheckSelect) -> (Weight, Weight) {
            (Weight::zero(), Weight::zero())
        }

        fn execute_block(
            block: Block,
            state_root_check: bool,
            signature_check: bool,
            select: frame_try_runtime::TryStateSelect,
        ) -> Weight {
            Executive::try_execute_block(block, state_root_check, signature_check, select)
                .expect("try_execute_block failed")
        }
    }

    #[cfg(feature = "runtime-benchmarks")]
    impl frame_benchmarking::Benchmark<Block> for Runtime {
        fn benchmark_metadata(extra: bool) -> (
            sp_std::vec::Vec<frame_benchmarking::BenchmarkList>,
            sp_std::vec::Vec<frame_support::traits::StorageInfo>,
        ) {
            use frame_benchmarking::{Benchmarking, BenchmarkList};
            use frame_support::traits::StorageInfoTrait;

            let mut list: sp_std::vec::Vec<BenchmarkList> = sp_std::vec::Vec::new();
            list_benchmarks!(list, extra);
            let storage_info = AllPalletsWithSystem::storage_info();
            (list, storage_info)
        }

        fn dispatch_benchmark(
            _config: frame_benchmarking::BenchmarkConfig,
        ) -> sp_std::result::Result<
            sp_std::vec::Vec<frame_benchmarking::BenchmarkBatch>,
            sp_runtime::RuntimeString,
        > {
            Ok(sp_std::vec::Vec::new())
        }
    }
}
