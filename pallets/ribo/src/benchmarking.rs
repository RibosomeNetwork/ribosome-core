//! Benchmarking for `pallet-ribo`.

#![cfg(feature = "runtime-benchmarks")]

use super::*;
use crate::Pallet as Ribo;

use frame_benchmarking::{benchmarks, whitelisted_caller};
use frame_system::RawOrigin;
use ribo_primitives::{
    crypto::SolverPair, Beacon, DiscountParams, RiboSubmission, RnaBase, RnaSequence, ZkProof,
    ZkPublicInputs, ZkVerifier,
};
use sp_core::{H256, Pair};
use sp_runtime::{AccountId32, MultiSignature};

fn mock_proof_for(inputs: &ZkPublicInputs) -> ZkProof {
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
    ZkProof { vm_id: *b"mockv001", bytes }
}

benchmarks! {
    submit_solution {
        let caller: T::AccountId = whitelisted_caller();
        let epoch = Ribo::<T>::current_epoch();
        let beacon = Ribo::<T>::epoch_beacon();

        let pair = SolverPair::generate_with_phrase(None).0;
        let pubkey: AccountId32 = pair.public().into();
        // align caller with submitter_pubkey
        let caller_aligned: T::AccountId = pubkey.clone().into();

        let seq = RnaSequence::from_bases(
            (0..64).map(|i| match i % 4 { 0 => RnaBase::A, 1 => RnaBase::C, 2 => RnaBase::G, _ => RnaBase::U })
        ).unwrap();
        let h_w = seq.commitment();

        let inputs = ZkPublicInputs {
            program_id: Ribo::<T>::program_id(),
            instance_commit: H256::repeat_byte(0xab),
            claimed_output: H256::repeat_byte(0xcd),
            sequence_hash: h_w,
            min_cycles: 1_000_000,
        };
        let proof = mock_proof_for(&inputs);

        let mut submission = RiboSubmission {
            program_id: inputs.program_id,
            instance_commit: inputs.instance_commit,
            epoch,
            beacon_value: beacon.value,
            claimed_output: inputs.claimed_output,
            discovered_seq: seq,
            sequence_hash: h_w,
            proof: proof.clone(),
            cycle_bound: inputs.min_cycles,
            submitter_pubkey: pubkey.clone(),
            signature: MultiSignature::Sr25519(sp_core::sr25519::Signature::default()),
        };
        // Sign the payload.
        let sig = pair.sign(&submission.signing_payload());
        submission.signature = MultiSignature::Sr25519(sig);
    }: _(RawOrigin::Signed(caller_aligned), submission)

    set_discount_params {
        let new = DiscountParams { max_discount_bps: 100, alpha_bps: 15, k_sat: 10_000, key_contribution_bps: 100 };
    }: _(
        RawOrigin::Root,
        new
    )

    set_program_id {
        let new_pid = H256::repeat_byte(0xee);
    }: _(
        RawOrigin::Root,
        new_pid
    )

    set_zk_verifier_kind {
        let new_kind = ribo_primitives::zkvm_dispatch::ZkVerifierKind::Sp1;
    }: _(
        RawOrigin::Root,
        new_kind
    )

    rotate_epoch {
    }: _(RawOrigin::Root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{new_test_ext, Test};
    use frame_support::assert_ok;

    #[test]
    fn submit_solution_benchmark() {
        new_test_ext().execute_with(|| {
            assert_ok!(test_benchmark_submit_solution::<Test>());
        });
    }
}
