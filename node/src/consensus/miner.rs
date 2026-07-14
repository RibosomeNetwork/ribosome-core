//! RIBO PoW miner.
//!
//! Combines VDF evaluation + PoW hash search to produce a valid `SealingPreDigest` for
//! the next block.
//!
//! The miner runs as a background task and notifies the proposer when a winning
//! `(VdfProof, pow_hash)` pair is found.

use std::sync::Arc;

use parking_lot::Mutex;
use rand::Rng;
use ribo_primitives::vdf::{evaluate_vdf, verify_vdf, VdfDifficulty, VdfProof};
use sp_core::{H256, U256};
use tiny_keccak::{Hasher, Keccak};

use crate::consensus::block_import::SealingPreDigest;

/// Configuration for the miner.
#[derive(Clone, Debug)]
pub struct MinerConfig {
    /// VDF difficulty (in bits, `2^t` squarings).
    pub vdf_difficulty: VdfDifficulty,
    /// PoW target threshold (lower = harder).
    pub pow_target: U256,
    /// Maximum number of PoW iterations per VDF proof. Defaults to `1_000_000`.
    pub max_pow_iterations: u64,
}

impl Default for MinerConfig {
    fn default() -> Self {
        Self {
            vdf_difficulty: VdfDifficulty::new(22),
            pow_target: U256::from(1u128) << 240, // easy at genesis
            max_pow_iterations: 1_000_000,
        }
    }
}

/// The result of a successful mining round.
#[derive(Clone, Debug)]
pub struct MineResult {
    /// The sealing pre-digest to embed in the block header.
    pub digest: SealingPreDigest,
    /// How many PoW iterations were tried.
    pub iterations: u64,
    /// How long the VDF evaluation took (in microseconds).
    pub vdf_duration_us: u128,
}

/// The RIBO miner. Drives VDF evaluation + PoW hash search.
pub struct RiboMiner {
    config: MinerConfig,
    sequencer: ribo_runtime::AccountId,
}

impl RiboMiner {
    /// Create a new miner with the given config and sequencer account.
    pub fn new(config: MinerConfig, sequencer: ribo_runtime::AccountId) -> Self {
        Self {
            config,
            sequencer,
        }
    }

    /// Update the miner's parameters (called by the proposer when difficulty retargets).
    pub fn update(&mut self, vdf_difficulty: VdfDifficulty, pow_target: U256) {
        self.config.vdf_difficulty = vdf_difficulty;
        self.config.pow_target = pow_target;
    }

    /// Mine a single block.
    ///
    /// This is *blocking* — run it inside `tokio::task::spawn_blocking`.
    pub fn mine(&self, parent_hash: H256) -> Option<MineResult> {
        log::info!(
            target: "ribo-miner",
            "Mining on parent={} (vdf_bits={}, pow_target={:#x})",
            parent_hash,
            self.config.vdf_difficulty.bits,
            self.config.pow_target,
        );

        // 1. Evaluate the VDF (sequential-time baseline).
        let vdf_start = std::time::Instant::now();
        let vdf = evaluate_vdf(&parent_hash, &self.config.vdf_difficulty);
        let vdf_duration_us = vdf_start.elapsed().as_micros();

        // Sanity-check: the proof should verify.
        if !verify_vdf(&parent_hash, &vdf, &self.config.vdf_difficulty) {
            log::error!(target: "ribo-miner", "VDF self-verify failed!");
            return None;
        }

        log::info!(
            target: "ribo-miner",
            "VDF evaluated in {} us; starting PoW search",
            vdf_duration_us
        );

        // 2. Search for a PoW nonce. We hash `parent_hash || vdf.output || nonce` with
        //    Keccak-256 and check the result is below `pow_target`.
        let mut rng = rand::thread_rng();
        let mut iterations: u64 = 0;
        let start_nonce: u64 = rng.gen();

        for offset in 0..self.config.max_pow_iterations {
            iterations = offset + 1;
            let nonce = start_nonce.wrapping_add(offset);

            let mut k = Keccak::v256();
            k.update(parent_hash.as_ref());
            k.update(vdf.output.as_ref());
            k.update(&nonce.to_le_bytes());
            let mut hash = [0u8; 32];
            k.finalize(&mut hash);

            let hash_int = U256::from_big_endian(&hash);
            if hash_int < self.config.pow_target {
                log::info!(
                    target: "ribo-miner",
                    "Found PoW solution after {} iterations (hash={:#x})",
                    iterations,
                    hash_int
                );
                let digest = SealingPreDigest {
                    vdf: vdf.clone(),
                    pow_hash: H256::from(hash),
                    sequencer: self.sequencer.clone(),
                };
                return Some(MineResult {
                    digest,
                    iterations,
                    vdf_duration_us,
                });
            }
        }

        log::warn!(
            target: "ribo-miner",
            "Exhausted {} PoW iterations without a solution",
            iterations
        );
        None
    }
}

/// A handle that lets the proposer share the miner's parameters with the miner task
/// without rebuilding it.
#[derive(Clone, Default)]
pub struct MinerHandle {
    inner: Arc<Mutex<Option<MinerConfig>>>,
}

impl MinerHandle {
    /// Push updated parameters to the miner.
    pub fn push(&self, config: MinerConfig) {
        *self.inner.lock() = Some(config);
    }

    /// Pull the latest parameters, if any.
    pub fn pop(&self) -> Option<MinerConfig> {
        self.inner.lock().take()
    }
}
