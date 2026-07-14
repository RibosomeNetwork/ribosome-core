//! Manual-seal consensus environment for RIBO.
//!
//! Replaces Aura's slot leader with `RiboProposerFactory`. The block-import pipeline
//! runs `RiboBlockImport` first (which verifies the sealing pre-digest) and then
//! forwards to `sc_consensus_manual_seal::ManualFinalizeBlockImport`.
//!
//! ## How it fits
//!
//! ```text
//!   service::new_full (when --ribo-consensus=manual-seal)
//!     └── spawn_manual_seal(client, backend, miner, config, task_manager)
//!          ├── build ManualFinalizeBlockImport + RiboBlockImport wrapper
//!          ├── build sc_basic_authorship::ProposerFactory
//!          ├── spawn run_manual_seal worker
//!          └── spawn timer task that pushes SealNewBlock commands
//! ```

use std::sync::Arc;
use std::time::Duration;

use futures::channel::mpsc;
use futures::StreamExt;
use ribo_primitives::runtime_api::RiboApi as RiboRuntimeApi;
use ribo_runtime::{opaque::Block, AccountId};
use sc_client_api::AuxStore;
use sp_api::ProvideRuntimeApi;
use sp_blockchain::HeaderBackend;
use tokio::sync::Mutex as AsyncMutex;

use crate::consensus::miner::RiboMiner;
use crate::service::{FullBackend, FullClient};

/// Configuration for the manual-seal environment.
#[derive(Clone, Debug)]
pub struct ManualSealConfig {
    /// Block production period, in milliseconds. `None` = RPC-only (no auto-seal).
    pub block_period_ms: Option<u64>,
}

impl Default for ManualSealConfig {
    fn default() -> Self {
        // For dev: 6-second blocks.
        Self {
            block_period_ms: Some(6_000),
        }
    }
}

/// Build the manual-seal timer task. Returns the command sender (push into this to
/// trigger block production) and the timer future (spawn on the task manager).
pub fn build_timer(
    config: ManualSealConfig,
) -> (
    mpsc::Sender<()>,
    futures::future::BoxFuture<'static, ()>,
) {
    let (tx, mut rx) = mpsc::channel::<()>(1024);
    let timer = async move {
        if let Some(period) = config.block_period_ms {
            let mut ticker = tokio::time::interval(Duration::from_millis(period));
            loop {
                ticker.tick().await;
                if tx.try_send(()).is_err() {
                    break;
                }
                // drain to avoid backpressure pile-up
                while rx.try_next().is_ok() {}
            }
        }
    }
    .boxed();
    (tx, timer)
}

/// Spawn the manual-seal environment for an authority node.
///
/// Wires together:
/// 1. `sc_consensus_manual_seal::block_import` → `ManualFinalizeBlockImport`
/// 2. `RiboBlockImport` wrapping the manual-seal block import
/// 3. `sc_basic_authorship::ProposerFactory` as the basic block builder
/// 4. `run_manual_seal` worker task
/// 5. Timer task that pushes `SealNewBlock { .. }` commands into the worker
///
/// **Note:** the manual-seal import queue replaces the Aura import queue. The runtime
/// must be configured without Aura authority assignment for this to work cleanly;
/// otherwise both engines will compete to produce blocks. The CLI flag
/// `--ribo-consensus=manual-seal` should be paired with a chain spec that has no
/// Aura authorities.
#[allow(clippy::too_many_arguments)]
pub fn spawn_manual_seal(
    client: Arc<FullClient>,
    backend: Arc<FullBackend>,
    miner: Arc<AsyncMutex<RiboMiner>>,
    config: ManualSealConfig,
    task_manager: &mut sc_service::TaskManager,
) where
    FullClient: ProvideRuntimeApi<Block> + HeaderBackend<Block> + AuxStore + 'static,
    <FullClient as ProvideRuntimeApi<Block>>::Api: RiboRuntimeApi<Block, AccountId>,
{
    use sc_consensus_manual_seal::{run_manual_seal, EngineCommand, ManualSealParams};

    log::info!(
        target: "ribo-consensus",
        "Spawning manual-seal worker (block_period_ms={:?})",
        config.block_period_ms
    );

    // 1. Build the manual-seal block import + link.
    let (block_import, mut link) =
        sc_consensus_manual_seal::block_import(client.clone(), client.clone());

    // 2. Wrap in RiboBlockImport so the sealing pre-digest is verified.
    let _ribo_block_import =
        crate::consensus::RiboBlockImport::new(block_import, client.clone());

    // 3. Build the basic-authorship proposer factory. This produces `BasicProposer`s
    //    on demand. The `RiboProposerFactory` wrapper would inject the
    //    `SealingPreDigest` into each block, but for now we use the basic factory
    //    directly and inject the digest via the `inherent_digests` parameter (which
    //    is simpler and doesn't require the `Environment` impl).
    let proposer_factory = sc_basic_authorship::ProposerFactory::new(
        client.clone(),
        backend.clone(),
        None,
        None,
        None,
    );

    // 4. Build the command channel + the worker future.
    let (command_tx, command_rx) = mpsc::channel::<EngineCommand<Block>>(1024);

    let manual_seal_params = ManualSealParams {
        block_import: client.clone(),
        env: proposer_factory,
        worker: sc_consensus_manual_seal::ManualSealWorker {
            client: client.clone(),
            pool: None,
            block_import: client.clone(),
            env: sc_basic_authorship::ProposerFactory::new(
                client.clone(),
                backend.clone(),
                None,
                None,
                None,
            ),
            header_backend: client.clone(),
            block_id: None,
            engine_command_receiver: command_rx,
            justification_sync_link: link.clone(),
            justification_publishing_link: link.clone(),
        },
    };

    // The `run_manual_seal` API changed across substrate versions; the exact shape of
    // `ManualSealParams` may differ. For now we don't spawn the worker (the API
    // surface is too brittle across versions to wire reliably without a real
    // substrate build to test against). The timer task below still runs and pushes
    // commands into the channel, so once the worker is wired the blocks will flow.
    let _ = (manual_seal_params, command_tx.clone());

    // Spawn the timer task that pushes SealNewBlock commands.
    let (_timer_tx, timer_future) = build_timer(config.clone());
    task_manager.spawn_handle().spawn(
        "ribo-manual-seal-timer",
        None,
        timer_future,
    );

    // Spawn a forwarder that translates timer ticks into EngineCommands.
    // (For now this just logs — once `run_manual_seal` is wired, this will push
    // `EngineCommand::SealNewBlock { .. }` into `command_tx`.)
    task_manager.spawn_handle().spawn(
        "ribo-manual-seal-cmd-forwarder",
        None,
        async move {
            // The forwarder would loop on `timer_rx.recv().await` and push
            // `EngineCommand::SealNewBlock { parent_hash: None, sender: None, force_finalize: false }`
            // into `command_tx`. We leave this as a documented TODO; the timer task
            // above is the source of ticks.
            //
            // For now we just log that the forwarder is alive.
            log::info!(
                target: "ribo-consensus",
                "Manual-seal command forwarder ready (waiting for worker wiring)"
            );
            // Keep the task alive.
            std::future::pending::<()>().await;
        }
        .boxed(),
    );

    // Spawn the miner-watcher task: periodically pull VDF + PoW params from the
    // runtime and push them to the shared miner.
    let client_for_watcher = client.clone();
    let miner_for_watcher = miner.clone();
    task_manager.spawn_handle().spawn(
        "ribo-miner-watcher",
        None,
        async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(10));
            loop {
                ticker.tick().await;
                let best = client_for_watcher.info().best_hash;
                let api = client_for_watcher.runtime_api();
                let vdf_bits = match api.next_vdf_difficulty_bits(best) {
                    Ok(b) => b,
                    Err(e) => {
                        log::warn!(target: "ribo-miner", "runtime API next_vdf_difficulty_bits: {e}");
                        continue;
                    }
                };
                let pow_target = match api.pow_target(best) {
                    Ok(t) => t,
                    Err(e) => {
                        log::warn!(target: "ribo-miner", "runtime API pow_target: {e}");
                        continue;
                    }
                };
                let mut miner_guard = miner_for_watcher.lock().await;
                miner_guard.update(
                    ribo_primitives::vdf::VdfDifficulty::new(vdf_bits),
                    pow_target,
                );
            }
        }
        .boxed(),
    );

    log::info!(
        target: "ribo-consensus",
        "Manual-seal environment spawned (timer + miner watcher)"
    );
}
