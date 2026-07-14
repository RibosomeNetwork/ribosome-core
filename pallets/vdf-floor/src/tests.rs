//! Tests for `pallet-vdf-floor`.

#![cfg(test)]

use crate::{self as pallet_vdf_floor, *};
use frame_support::{assert_ok, parameter_types, traits::ConstU32, ConstU64, ConstU8};
use ribo_primitives::vdf::{evaluate_vdf, VdfDifficulty, VdfProof};
use sp_core::H256;
use sp_runtime::{
    testing::Header,
    traits::{BlakeTwo256, IdentityLookup},
    AccountId32, BuildStorage,
};

type Block = frame_system::mocking::MockBlock<Test>;
type UncheckedExtrinsic = frame_system::mocking::MockUncheckedExtrinsic<Test>;

frame_support::construct_runtime!(
    pub struct Test
    where
        Block = Block,
        NodeBlock = Block,
        UncheckedExtrinsic = UncheckedExtrinsic,
    {
        System: frame_system,
        VdfFloor: pallet_vdf_floor,
    }
);

impl frame_system::Config for Test {
    type BaseCallFilter = frame_support::traits::Everything;
    type BlockWeights = ();
    type BlockLength = ();
    type DbWeight = ();
    type RuntimeOrigin = RuntimeOrigin;
    type RuntimeCall = RuntimeCall;
    type RuntimeTask = RuntimeTask;
    type Nonce = u64;
    type Hash = H256;
    type Hashing = BlakeTwo256;
    type AccountId = AccountId32;
    type Lookup = IdentityLookup<Self::AccountId>;
    type Block = Block;
    type RuntimeEvent = RuntimeEvent;
    type BlockHashCount = ConstU32<250>;
    type Version = ();
    type PalletInfo = PalletInfo;
    type AccountData = ();
    type OnNewAccount = ();
    type OnKilledAccount = ();
    type SystemWeightInfo = ();
    type SS58Prefix = ();
    type OnSetCode = ();
    type MaxConsumers = ConstU32<16>;
}

parameter_types! {
    pub const InitialDifficultyBits: u8 = 16;
    pub const RetargetWindow: u32 = 32;
    pub const TargetBlockTimeMillis: u64 = 300_000; // 5 minutes
}

impl pallet_vdf_floor::Config for Test {
    type RuntimeEvent = RuntimeEvent;
    type ConsensusOrigin = frame_system::EnsureRoot<Self::AccountId>;
    type InitialDifficultyBits = ConstU8<16>;
    type RetargetWindow = RetargetWindow;
    type TargetBlockTimeMillis = TargetBlockTimeMillis;
}

pub fn new_test_ext() -> sp_io::TestExternalities {
    let mut t = frame_system::GenesisConfig::<Test>::default()
        .build_storage()
        .unwrap();
    pallet_vdf_floor::GenesisConfig::<Test> {
        initial_difficulty_bits: 16,
        _phantom: Default::default(),
    }
    .assimilate_storage(&mut t)
    .unwrap();
    sp_io::TestExternalities::new(t)
}

#[test]
fn verify_accepts_valid_proof() {
    new_test_ext().execute_with(|| {
        let seed = VdfFloor::last_seed();
        let d = VdfDifficulty::new(16);
        // Override difficulty to keep the test fast.
        crate::pallet::CurrentDifficulty::<Test>::put(d);
        let proof = evaluate_vdf(&seed, &d);
        assert!(VdfFloor::verify(&proof));
    });
}

#[test]
fn verify_rejects_wrong_seed() {
    new_test_ext().execute_with(|| {
        let wrong_seed = H256::repeat_byte(0x99);
        let d = VdfDifficulty::new(16);
        let proof = evaluate_vdf(&wrong_seed, &d);
        assert!(!VdfFloor::verify(&proof));
    });
}

#[test]
fn retarget_decreases_when_blocks_slow() {
    new_test_ext().execute_with(|| {
        let before = VdfFloor::current_difficulty().bits;
        // Observed 2× target → should decrease.
        assert_ok!(VdfFloor::retarget_difficulty(
            RuntimeOrigin::root(),
            600_000,
        ));
        let after = VdfFloor::current_difficulty().bits;
        assert_eq!(after, before.saturating_sub(1));
    });
}

#[test]
fn retarget_increases_when_blocks_fast() {
    new_test_ext().execute_with(|| {
        let before = VdfFloor::current_difficulty().bits;
        // Observed 0.5× target → should increase.
        assert_ok!(VdfFloor::retarget_difficulty(
            RuntimeOrigin::root(),
            150_000,
        ));
        let after = VdfFloor::current_difficulty().bits;
        assert_eq!(after, before.saturating_add(1));
    });
}
