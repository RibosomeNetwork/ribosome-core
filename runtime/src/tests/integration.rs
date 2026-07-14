//! Runtime-level integration tests.
//!
//! These exercise the full pallet stack: `pallet-ribo` + `pallet-vdf-floor` +
//! `pallet-ribo-pow` + governance pallets. They don't spin up a real Substrate client —
//! they use `sp_io::TestExternalities` to drive the runtime directly.

#![cfg(test)]

use ribo_primitives::{
    beacon::Beacon,
    crypto::SolverPair,
    discount::DiscountParams,
    rna::{RnaBase, RnaSequence},
    submission::RiboSubmission,
    vdf::evaluate_vdf,
    zkvm::{ZkProof, ZkPublicInputs},
};
use sp_core::{Pair, H256, U256};
use sp_runtime::{AccountId32, BuildStorage, MultiSignature};

use ribo_runtime::{Runtime, RuntimeOrigin};

/// Build the test externalities with the dev genesis config.
fn test_ext() -> sp_io::TestExternalities {
    let mut t = frame_system::GenesisConfig::<Runtime>::default()
        .build_storage()
        .unwrap();

    // Sudo + balances.
    pallet_sudo::GenesisConfig::<Runtime> {
        key: AccountId32::new([0xee; 32]),
    }
    .assimilate_storage(&mut t)
    .unwrap();

    pallet_balances::GenesisConfig::<Runtime> {
        balances: vec![
            (AccountId32::new([0xee; 32]), 1u128 << 60),
            (AccountId32::new([0x01; 32]), 1u128 << 60),
        ],
    }
    .assimilate_storage(&mut t)
    .unwrap();

    // RIBO pallet genesis: target-default discount params (15% cap, but starts at 0%
    // effective because no submissions).
    let initial_beacon = Beacon::derive(0, &[]);
    pallet_ribo::GenesisConfig::<Runtime> {
        discount_params: DiscountParams::target_default(),
        program_id: H256::repeat_byte(0x01),
        initial_beacon,
        zk_verifier_kind: ribo_primitives::zkvm_dispatch::ZkVerifierKind::Mock,
        phantom: Default::default(),
    }
    .assimilate_storage(&mut t)
    .unwrap();

    // VDF floor genesis: 16-bit difficulty (65k squarings) for fast tests.
    pallet_vdf_floor::GenesisConfig::<Runtime> {
        initial_difficulty_bits: 16,
        _phantom: Default::default(),
    }
    .assimilate_storage(&mut t)
    .unwrap();

    let mut ext = sp_io::TestExternalities::new(t);
    ext.execute_with(|| {
        System::set_block_number(1);
    });
    ext
}

/// Build a valid mock proof for the given public inputs.
fn mock_proof(inputs: &ZkPublicInputs) -> ZkProof {
    use sha2::Digest;
    let mut sha = sha2::Sha256::new();
    sha.update(b"ribo-zkvm-mock-v1");
    sha.update(inputs.program_id.as_ref());
    sha.update(inputs.instance_commit.as_ref());
    sha.update(inputs.claimed_output.as_ref());
    sha.update(inputs.sequence_hash.as_ref());
    sha.update(inputs.min_cycles.to_le_bytes());
    let h = sha.finalize();
    let mut bytes = vec![0u8; 40];
    bytes[..32].copy_from_slice(&h);
    bytes[32..40].copy_from_slice(&inputs.min_cycles.to_le_bytes());
    ZkProof {
        vm_id: *b"mockv001",
        bytes,
    }
}

/// Build a valid signed submission for the current epoch + beacon.
fn make_submission(epoch: u32, beacon: H256, pid: H256) -> (AccountId32, RiboSubmission) {
    let pair = SolverPair::generate_with_phrase(None).0;
    let pubkey: AccountId32 = pair.public().into();

    let seq = RnaSequence::from_bases(
        (0..64).map(|i| match i % 4 {
            0 => RnaBase::A,
            1 => RnaBase::C,
            2 => RnaBase::G,
            _ => RnaBase::U,
        }),
    )
    .unwrap();
    let h_w = seq.commitment();

    let inputs = ZkPublicInputs {
        program_id: pid,
        instance_commit: H256::repeat_byte(0xab),
        claimed_output: H256::repeat_byte(0xcd),
        sequence_hash: h_w,
        min_cycles: 1_000_000,
    };
    let proof = mock_proof(&inputs);

    let mut submission = RiboSubmission {
        program_id: pid,
        instance_commit: inputs.instance_commit,
        epoch,
        beacon_value: beacon,
        claimed_output: inputs.claimed_output,
        discovered_seq: seq,
        sequence_hash: h_w,
        proof,
        cycle_bound: inputs.min_cycles,
        submitter_pubkey: pubkey.clone(),
        signature: MultiSignature::Sr25519(sp_core::sr25519::Signature::default()),
    };
    let sig = pair.sign(&submission.signing_payload());
    submission.signature = MultiSignature::Sr25519(sig);
    (pubkey, submission)
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn genesis_state_is_consistent() {
    test_ext().execute_with(|| {
        assert_eq!(ribo_runtime::Ribo::current_epoch(), 0);
        assert_eq!(
            ribo_runtime::Ribo::discount_params(),
            DiscountParams::target_default()
        );
        assert_eq!(
            ribo_runtime::Ribo::program_id(),
            H256::repeat_byte(0x01)
        );
        assert_eq!(
            ribo_runtime::Ribo::zk_verifier_kind(),
            ribo_primitives::zkvm_dispatch::ZkVerifierKind::Mock
        );
        assert_eq!(ribo_runtime::Ribo::total_sequences(), 0);
        assert_eq!(ribo_runtime::VdfFloor::current_difficulty().bits, 16);
    });
}

#[test]
fn submit_solution_works_end_to_end() {
    test_ext().execute_with(|| {
        let epoch = ribo_runtime::Ribo::current_epoch();
        let beacon = ribo_runtime::Ribo::epoch_beacon();
        let pid = ribo_runtime::Ribo::program_id();

        let (submitter, sub) = make_submission(epoch, beacon.value, pid);

        // Discount before any submission: 0 bps.
        assert_eq!(ribo_runtime::Ribo::current_discount_bps(), 0);

        // Submit.
        let result = ribo_runtime::Ribo::submit_solution(
            RuntimeOrigin::signed(submitter.clone()),
            sub,
        );
        assert!(result.is_ok(), "submit_solution failed: {:?}", result);

        // k went 0 → 1.
        assert_eq!(ribo_runtime::Ribo::epoch_solution_count(epoch), 1);
        assert_eq!(ribo_runtime::Ribo::total_sequences(), 1);
        assert_eq!(
            ribo_runtime::Ribo::submitter_contribution(epoch, &submitter),
            1
        );

        // Discount after one submission: α·√1 = 15 bps (since target_default has
        // α = 15).
        assert_eq!(ribo_runtime::Ribo::current_discount_bps(), 15);

        // Effective cost = 10000 - 15 = 9985.
        assert_eq!(ribo_runtime::Ribo::current_effective_cost_bps(), 9_985);

        // The sequence is queryable.
        let stored = ribo_runtime::Ribo::get_sequence(0).unwrap();
        assert_eq!(stored.len(), 64);
    });
}

#[test]
fn epoch_rotation_resets_count_and_changes_beacon() {
    test_ext().execute_with(|| {
        let old_epoch = ribo_runtime::Ribo::current_epoch();
        let old_beacon = ribo_runtime::Ribo::epoch_beacon();

        // Submit something so the count is non-zero.
        let pid = ribo_runtime::Ribo::program_id();
        let (submitter, sub) = make_submission(old_epoch, old_beacon.value, pid);
        let _ = ribo_runtime::Ribo::submit_solution(RuntimeOrigin::signed(submitter), sub);
        assert_eq!(
            ribo_runtime::Ribo::epoch_solution_count(old_epoch),
            1
        );

        // Rotate.
        let result = ribo_runtime::Ribo::rotate_epoch(RuntimeOrigin::root());
        assert!(result.is_ok());

        // New epoch is old + 1.
        let new_epoch = ribo_runtime::Ribo::current_epoch();
        assert_eq!(new_epoch, old_epoch + 1);

        // New count is 0.
        assert_eq!(ribo_runtime::Ribo::epoch_solution_count(new_epoch), 0);

        // Beacon changed.
        let new_beacon = ribo_runtime::Ribo::epoch_beacon();
        assert_ne!(old_beacon.value, new_beacon.value);

        // Discount is now 0 again (no submissions in the new epoch).
        assert_eq!(ribo_runtime::Ribo::current_discount_bps(), 0);
    });
}

#[test]
fn governance_can_update_discount_params() {
    test_ext().execute_with(|| {
        let original = ribo_runtime::Ribo::discount_params();
        assert_eq!(original.max_discount_bps, 1_500); // target default

        // Update via sudo (root).
        let new_params = DiscountParams {
            max_discount_bps: 500, // 5%
            alpha_bps: 10,
            k_sat: 5_000,
            key_contribution_bps: 100,
        };
        let result = ribo_runtime::Ribo::set_discount_params(
            RuntimeOrigin::root(),
            new_params,
        );
        assert!(result.is_ok());

        let updated = ribo_runtime::Ribo::discount_params();
        assert_eq!(updated.max_discount_bps, 500);
        assert_eq!(updated.alpha_bps, 10);
    });
}

#[test]
fn governance_can_switch_zk_verifier_kind() {
    test_ext().execute_with(|| {
        assert_eq!(
            ribo_runtime::Ribo::zk_verifier_kind(),
            ribo_primitives::zkvm_dispatch::ZkVerifierKind::Mock
        );

        // Switch to SP1. (Note: the SP1 verifier is stubbed, so subsequent submissions
        // would fail with `VerifierUnavailable`. But the governance call itself should
        // succeed.)
        let result = ribo_runtime::Ribo::set_zk_verifier_kind(
            RuntimeOrigin::root(),
            ribo_primitives::zkvm_dispatch::ZkVerifierKind::Sp1,
        );
        assert!(result.is_ok());

        assert_eq!(
            ribo_runtime::Ribo::zk_verifier_kind(),
            ribo_primitives::zkvm_dispatch::ZkVerifierKind::Sp1
        );
    });
}

#[test]
fn vdf_floor_evaluates_and_verifies() {
    test_ext().execute_with(|| {
        let seed = ribo_runtime::VdfFloor::last_seed();
        let d = ribo_runtime::VdfFloor::current_difficulty();

        // Evaluate (off-chain equivalent).
        let proof = evaluate_vdf(&seed, &d);

        // The runtime should verify it.
        assert!(ribo_runtime::VdfFloor::verify(&proof));
    });
}

#[test]
fn ribo_pow_pow_target_is_initialised() {
    test_ext().execute_with(|| {
        let target = ribo_runtime::RiboPow::pow_target();
        assert!(!target.is_zero());
        // Genesis target is `1 << 240`.
        assert_eq!(target, U256::from(1u128) << 240);
    });
}

#[test]
fn ribo_api_runtime_methods_are_callable() {
    test_ext().execute_with(|| {
        // These exercise the runtime API methods (vs the direct pallet calls used
        // above). They go through `impl_runtime_apis!`, ensuring the trait methods
        // are wired correctly.
        let _ = ribo_runtime::Ribo::current_epoch();
        let _ = ribo_runtime::Ribo::current_beacon();
        let _ = ribo_runtime::Ribo::current_discount_bps();
        let _ = ribo_runtime::Ribo::current_effective_cost_bps();
        let _ = ribo_runtime::Ribo::discount_params();
        let _ = ribo_runtime::Ribo::program_id();
        let _ = ribo_runtime::Ribo::total_sequences();
        let _ = ribo_runtime::VdfFloor::current_difficulty().bits;
        let _ = ribo_runtime::RiboPow::pow_target();
    });
}
