//! Offchain VDF evaluation worker.
//!
//! A long-running task that continuously evaluates VDF proofs for the latest parent
//! block, keeping a "warm" proof ready for the proposer to consume. This decouples
//! VDF evaluation latency (which can be tens of seconds for a 22-bit difficulty) from
//! block production.
//!
//! ## How it works
//!
//! 1. The worker polls the client every `poll_interval_ms` for the latest block hash.
//! 2. If the block hash changed since the last evaluation, it kicks off a new VDF
//!    evaluation in a `spawn_blocking` task.
//! 3. The result is stored in a `Arc<Mutex<Option<VdfProof>>>` shared with the
//!    proposer.
//! 4. When the proposer is ready to build a block, it reads the latest VDF proof
//!    from the shared state and combines it with a freshly-mined PoW nonce.
//!
//! ## Why this matters
//!
//! VDF evaluation is inherently sequential — there's no way to parallelise the
//! `2^t` squarings. By keeping a warm proof, we hide the VDF latency behind the
//! PoW search (which can be parallelised).

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use ribo_primitives::runtime_api::RiboApi as RiboRuntimeApi;
use ribo_primitives::vdf::{evaluate_vdf, VdfDifficulty, VdfProof};
use ribo_runtime::{opaque::Block, AccountId};
use sp_api::ProvideRuntimeApi;
use sp_blockchain::HeaderBackend;
use sp_core::H256;
use tokio::sync::Mutex as AsyncMutex;

/// Shared state holding the latest warm VDF proof.
#[derive(Clone, Default)]
pub struct WarmVdfProof {
    inner: Arc<Mutex<Option<WarmProof>>>,
}

/// A warm VDF proof + the parent block hash it was evaluated against.
#[derive(Clone, Debug)]
pub struct WarmProof {
    /// The parent block hash the VDF was evaluated on.
    pub parent_hash: H256,
    /// The VDF difficulty (bits) the proof was evaluated at.
    pub difficulty_bits: u8,
    /// The VDF proof itself.
    pub proof: VdfProof,
    /// When the proof was computed (Unix millis).
    pub computed_at_ms: u64,
}

impl WarmVdfProof {
    /// Create a new empty warm-proof slot.
    pub fn new() -> Self {
        Self::default()
    }

    /// Get the current warm proof, if any.
    pub fn get(&self) -> Option<WarmProof> {
        self.inner.lock().clone()
    }

    /// Replace the warm proof.
    pub fn put(&self, proof: WarmProof) {
        *self.inner.lock() = Some(proof);
    }
}

/// Configuration for the offchain VDF worker.
#[derive(Clone, Debug)]
pub struct VdfWorkerConfig {
    /// How often to poll the client for a new parent hash, in milliseconds.
    pub poll_interval_ms: u64,
    /// Maximum VDF difficulty (in bits) the worker will attempt. Difficulties above
    /// this are skipped (the proposer must wait for the next poll). Default: 32.
    pub max_difficulty_bits: u8,
}

impl Default for VdfWorkerConfig {
    fn default() -> Self {
        Self {
            poll_interval_ms: 1_000,
            max_difficulty_bits: 32,
        }
    }
}

/// Spawn the offchain VDF evaluation worker.
///
/// The worker runs indefinitely, polling the client for the latest block hash and
/// evaluating VDF proofs in a `spawn_blocking` task. Results are pushed to the
/// `WarmVdfProof` shared state.
pub fn spawn_vdf_worker<Client>(
    client: Arc<Client>,
    warm: WarmVdfProof,
    config: VdfWorkerConfig,
    task_manager: &mut sc_service::TaskManager,
) where
    Client: ProvideRuntimeApi<Block> + HeaderBackend<Block> + 'static + Send + Sync,
    Client::Api: RiboRuntimeApi<Block, AccountId>,
{
    log::info!(
        target: "ribo-vdf-worker",
        "Spawning offchain VDF worker (poll_interval_ms={})",
        config.poll_interval_ms
    );

    task_manager.spawn_handle().spawn(
        "ribo-vdf-worker",
        None,
        async move {
            let mut last_parent_hash: H256 = H256::zero();
            let mut ticker = tokio::time::interval(Duration::from_millis(config.poll_interval_ms));

            loop {
                ticker.tick().await;

                let best_hash = client.info().best_hash;
                if best_hash == last_parent_hash {
                    continue; // no new block since last poll
                }

                // Pull VDF difficulty from the runtime.
                let api = client.runtime_api();
                let vdf_bits = match api.next_vdf_difficulty_bits(best_hash) {
                    Ok(b) => b,
                    Err(e) => {
                        log::warn!(
                            target: "ribo-vdf-worker",
                            "runtime API next_vdf_difficulty_bits: {e}"
                        );
                        continue;
                    }
                };
                let _seed = match api.next_vdf_seed(best_hash) {
                    Ok(s) => s,
                    Err(e) => {
                        log::warn!(
                            target: "ribo-vdf-worker",
                            "runtime API next_vdf_seed: {e}"
                        );
                        continue;
                    }
                };
                drop(api);

                if vdf_bits > config.max_difficulty_bits {
                    log::warn!(
                        target: "ribo-vdf-worker",
                        "VDF difficulty {} exceeds max {}, skipping",
                        vdf_bits,
                        config.max_difficulty_bits
                    );
                    continue;
                }

                let parent_hash = best_hash;
                let difficulty = VdfDifficulty::new(vdf_bits);

                // Evaluate the VDF in a blocking task to avoid blocking the async
                // runtime. The result is pushed to the warm state.
                let warm_clone = warm.clone();
                tokio::task::spawn_blocking(move || {
                    let start = std::time::Instant::now();
                    log::info!(
                        target: "ribo-vdf-worker",
                        "Evaluating VDF (parent={}, bits={})",
                        parent_hash,
                        vdf_bits
                    );
                    let proof = evaluate_vdf(&parent_hash, &difficulty);
                    let elapsed = start.elapsed();
                    log::info!(
                        target: "ribo-vdf-worker",
                        "VDF evaluated in {} ms (parent={}, bits={})",
                        elapsed.as_millis(),
                        parent_hash,
                        vdf_bits
                    );

                    let computed_at_ms = {
                        use std::time::{SystemTime, UNIX_EPOCH};
                        SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0)
                    };

                    warm_clone.put(WarmProof {
                        parent_hash,
                        difficulty_bits: vdf_bits,
                        proof,
                        computed_at_ms,
                    });
                })
                .await
                .ok();

                last_parent_hash = best_hash;
            }
        }
        .boxed(),
    );
}

/// Convenience: build a `WarmVdfProof` and spawn the worker in one call.
pub fn spawn_default<Client>(
    client: Arc<Client>,
    task_manager: &mut sc_service::TaskManager,
) -> WarmVdfProof
where
    Client: ProvideRuntimeApi<Block> + HeaderBackend<Block> + 'static + Send + Sync,
    Client::Api: RiboRuntimeApi<Block, AccountId>,
{
    let warm = WarmVdfProof::new();
    spawn_vdf_worker(
        client,
        warm.clone(),
        VdfWorkerConfig::default(),
        task_manager,
    );
    warm
}
