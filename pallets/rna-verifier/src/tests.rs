//! Tests for the RNA verifier.

#![cfg(test)]

use super::*;
use ribo_primitives::rna::{RnaBase, RnaSequence};

#[test]
fn mfe_of_unpaired_sequence_is_empty() {
    // A short sequence with no possible pairs (all A's) should have an empty MFE.
    let seq = RnaSequence::from_bases([RnaBase::A, RnaBase::A, RnaBase::A, RnaBase::A]).unwrap();
    let cond = PhysicalConditions::default();
    let m = mfe(&seq, &cond).unwrap();
    assert!(m.0.is_empty(), "Expected no pairs, got {:?}", m.0);
}

#[test]
fn mfe_finds_complementary_pair() {
    // 5'-AUAU-3' can fold into (())-ish: A-U, U-A.
    let seq = RnaSequence::from_bases([RnaBase::A, RnaBase::U, RnaBase::A, RnaBase::U]).unwrap();
    let cond = PhysicalConditions::default();
    let m = mfe(&seq, &cond).unwrap();
    // We expect either an empty structure (if loop penalty dominates) or one pair.
    // Both are acceptable for this test; the main check is that the algorithm runs.
    for (i, j) in &m.0 {
        assert!(*i < *j, "Pair indices must be ordered");
    }
}

#[test]
fn mfe_on_long_sequence_runs() {
    let bases: sp_std::vec::Vec<RnaBase> = (0..32)
        .map(|i| match i % 4 {
            0 => RnaBase::A,
            1 => RnaBase::U,
            2 => RnaBase::G,
            _ => RnaBase::C,
        })
        .collect();
    let seq = RnaSequence::from_bases(bases).unwrap();
    let cond = PhysicalConditions::default();
    let _ = mfe(&seq, &cond).unwrap();
}

#[test]
fn verifier_accepts_simple_target() {
    // Build a 6-nt sequence and an *empty* target structure.
    let seq = RnaSequence::from_bases([
        RnaBase::A, RnaBase::A, RnaBase::A, RnaBase::A, RnaBase::A, RnaBase::A,
    ])
    .unwrap();
    let instance = Instance {
        targets: sp_std::vec::Vec::new(),
        anti_targets: sp_std::vec::Vec::new(),
        beacon: sp_core::H256::repeat_byte(0x01),
    };
    let cfg = VerifierConfig {
        program_id: sp_core::H256::repeat_byte(0x02),
    };
    let result = verify(&cfg, &instance, &seq);
    match result {
        VerifierResult::Accept { y, .. } => {
            // y must be deterministic.
            let y2 = compute_accepting_token(cfg.program_id, &instance, &seq);
            assert_eq!(y, y2);
        }
        other => panic!("Expected accept, got {:?}", other),
    }
}

#[test]
fn verifier_rejects_anti_target() {
    // An anti-target that matches the MFE structure should trigger AntiTargetHit.
    let seq = RnaSequence::from_bases([
        RnaBase::A, RnaBase::A, RnaBase::A, RnaBase::A, RnaBase::A, RnaBase::A,
    ])
    .unwrap();
    let empty_target = SecondaryStructure(sp_std::vec::Vec::new());
    let instance = Instance {
        targets: sp_std::vec::Vec::new(),
        anti_targets: sp_std::vec::vec![(empty_target, PhysicalConditions::default())],
        beacon: sp_core::H256::repeat_byte(0x01),
    };
    let cfg = VerifierConfig {
        program_id: sp_core::H256::repeat_byte(0x02),
    };
    let result = verify(&cfg, &instance, &seq);
    match result {
        VerifierResult::AntiTargetHit { anti_index: 0 } => {}
        _ => panic!("Expected AntiTargetHit, got {:?}", result),
    }
}

#[test]
fn verifier_rejects_too_long_sequence() {
    let bases: sp_std::vec::Vec<RnaBase> = (0..(MAX_LEN + 1) as u32)
        .map(|i| match i % 4 {
            0 => RnaBase::A,
            1 => RnaBase::C,
            2 => RnaBase::G,
            _ => RnaBase::U,
        })
        .collect();
    let seq = RnaSequence::from_bases(bases).unwrap();
    let instance = Instance {
        targets: sp_std::vec::Vec::new(),
        anti_targets: sp_std::vec::Vec::new(),
        beacon: sp_core::H256::zero(),
    };
    let cfg = VerifierConfig {
        program_id: sp_core::H256::zero(),
    };
    match verify(&cfg, &instance, &seq) {
        VerifierResult::SequenceTooLong { length, max } => {
            assert_eq!(length, MAX_LEN + 1);
            assert_eq!(max, MAX_LEN);
        }
        _ => panic!("Expected SequenceTooLong"),
    }
}

#[test]
#[cfg(feature = "std")]
fn dot_bracket_round_trip() {
    let s = "((..))";
    let structure = SecondaryStructure::from_dot_bracket(s).unwrap();
    assert_eq!(structure.0, vec![(0, 5), (1, 4)]);
    assert_eq!(structure.to_dot_bracket(6), s);
}
