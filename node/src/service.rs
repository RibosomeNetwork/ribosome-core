//! Substrate service for the RIBO node.

use std::sync::Arc;

use futures::FutureExt;
use sc_client_api::Backend;
use sc_executor::NativeElseWasmExecutor;
use sc_keystore::LocalKeystore;
use sc_network::NetworkService;
use sc_service::{
    Configuration, PartialComponents, TaskManager,
};
use sc_telemetry::{Telemetry, TelemetryWorker};
use sc_transaction_pool_api::OffchainTransactionPoolFactory;
use sp_api::ProvideRuntimeApi;
use sp_consensus::SyncOracle;
use sp_keystore::KeystorePtr;

use ribo_runtime::{opaque::Block, RuntimeApi};

use crate::consensus::{EpochRotationInherentDataProvider, RiboBlockImport};

/// The full client type used by the RIBO node.
pub type FullClient =
    sc_service::TFullClient<Block, RuntimeApi, NativeElseWasmExecutor<NativeExecutor>>;

/// Native executor type.
pub struct NativeExecutor;

impl sc_executor::NativeExecutionDispatch for NativeExecutor {
    type ExtendHostFunctions = ();

    fn dispatch(method: &str, data: &[u8]) -> Option<Vec<u8>> {
        ribo_runtime::api::dispatch(method, data)
    }

    fn native_version() -> sc_executor::NativeVersion {
        ribo_runtime::native_version()
    }
}

/// All the partial components needed by the RIBO node.
pub type ServicePartialComponents = PartialComponents<
    FullClient,
    FullBackend,
    FullSelectChain,
    sc_consensus::DefaultImportQueue<Block>,
    sc_transaction_pool::FullPool<Block, FullClient>,
    (
        Option<Telemetry>,
        Option<TelemetryWorkerHandle>,
        Arc<LocalKeystore>,
    ),
>;

/// Telemetry worker handle.
pub type TelemetryWorkerHandle = sc_telemetry::TelemetryWorkerHandle;
/// Full backend.
pub type FullBackend = sc_service::TFullBackend<Block>;
/// Full select chain.
pub type FullSelectChain = sc_consensus::LongestChain<FullBackend, Block>;

/// Builds the partial components of the node service.
pub fn new_partial(
    config: &Configuration,
) -> Result<ServicePartialComponents, sc_service::Error> {
    let telemetry = config
        .telemetry_endpoints
        .clone()
        .filter(|x| !x.is_empty())
        .map(|endpoints| -> Result<_, sc_telemetry::Error> {
            let worker = TelemetryWorker::new(16)?;
            let telemetry = worker.handle().new_telemetry(endpoints);
            Ok((worker, telemetry))
        })
        .transpose()?;

    let executor = NativeElseWasmExecutor::<NativeExecutor>::new(
        config.wasm_method,
        config.default_heap_pages,
        config.max_runtime_instances,
        config.runtime_cache_size,
    );

    let (client, backend, keystore_container, task_manager) =
        sc_service::new_full_parts::<Block, RuntimeApi, _>(
            config,
            telemetry.as_ref().map(|(_, telemetry)| telemetry.handle()),
            executor,
        )?;

    let client = Arc::new(client);
    let telemetry = telemetry.map(|(worker, telemetry)| {
        task_manager.spawn_handle().spawn("telemetry", None, worker.run());
        telemetry
    });

    let keystore = keystore_container
        .local_keystore()
        .expect("Keystore is initialised");

    let select_chain = sc_consensus::LongestChain::new(backend.clone());

    let transaction_pool = sc_transaction_pool::BasicPool::new_full(
        config.transaction_pool.clone(),
        config.role.is_authority().into(),
        config.prometheus_registry(),
        task_manager.spawn_essential_handle(),
        client.clone(),
    );

    // Build the Aura import queue, but wrap its block-import in our RIBO wrapper so
    // the sealing pre-digest is verified on import.
    let aura_block_import =
        sc_consensus_aura::block_import::<sp_consensus_aura::sr25519::AuthorityPair, _, _, _, _>(
            client.clone(),
            client.clone(),
        );
    let ribo_block_import = RiboBlockImport::new(aura_block_import, client.clone());

    let import_queue = sc_consensus_aura::import_queue::<
        sp_consensus_aura::sr25519::AuthorityPair,
        _,
        _,
        _,
        _,
        _,
    >(sc_consensus_aura::ImportQueueParams {
        block_import: ribo_block_import,
        justification_import: None,
        client: client.clone(),
        create_inherent_data_providers: move |_, ()| async move {
            let timestamp = sp_timestamp::InherentDataProvider::from_system_time();
            Ok(timestamp)
        },
        spawner: &task_manager.spawn_essential_handle(),
        registry: config.prometheus_registry(),
        check_for_equivocation: Default::default(),
        telemetry: telemetry.as_ref().map(|telemetry| telemetry.handle()),
        compatibility_mode: Default::default(),
    })?;

    Ok(PartialComponents {
        client,
        backend,
        keystore_container,
        task_manager,
        transaction_pool,
        import_queue,
        select_chain,
        other: (telemetry, None, keystore),
    })
}

/// Builds a full service (with networking and RPC).
#[allow(clippy::type_complexity)]
pub fn new_full(
    config: Configuration,
    consensus_mode: crate::cli::ConsensusMode,
    block_period_ms: u64,
) -> Result<
    (
        Arc<FullClient>,
        Arc<FullBackend>,
        sc_service::TaskManager,
        Option<Telemetry>,
    ),
    sc_service::Error,
> {
    let PartialComponents {
        client,
        backend,
        mut task_manager,
        import_queue,
        keystore_container,
        transaction_pool,
        select_chain,
        other: (mut telemetry, _, keystore),
    } = new_partial(&config)?;

    let mut net_config = sc_network::config::FullNetworkConfiguration::new(&config.network);
    net_config.add_request_response_protocol(sc_network::config::ProtocolConfig::default());

    let (network, system_rpc_tx, tx_handler, network_starter) =
        sc_service::build_network(sc_service::BuildNetworkParams {
            config: &config,
            client: client.clone(),
            transaction_pool: transaction_pool.clone(),
            spawn_handle: task_manager.spawn_handle(),
            import_queue: import_queue.clone(),
            block_announce_validator_builder: None,
            warping_sync: None,
        })?;

    if config.offchain_worker.enabled {
        task_manager.spawn_handle().spawn(
            "offchain-workers-runner",
            None,
            sc_offchain::OffchainWorkers::new::<_, _, <FullClient as ProvideRuntimeApi<Block>>::RuntimeApi>(
                client.clone(),
                task_manager.spawn_handle(),
                transaction_pool.clone(),
                network.clone(),
                config.offchain_worker.clone(),
            )
            .run(client.clone(), task_manager.spawn_handle())
            .boxed(),
        );
    }

    let prometheus_registry = config.prometheus_registry().cloned();

    let rpc_builder = {
        let client = client.clone();
        let pool = transaction_pool.clone();
        Box::new(move |deny_unsafe, _| {
            let deps = crate::rpc::FullDeps {
                client: client.clone(),
                pool: pool.clone(),
                deny_unsafe,
            };
            crate::rpc::create_full(deps).map_err(Into::into)
        })
    };

    let _rpc_handlers = sc_service::spawn_tasks(sc_service::SpawnTasksParams {
        config: &config,
        client: client.clone(),
        backend: backend.clone(),
        network: network.clone(),
        sync_oracle: network.clone(),
        transaction_pool: transaction_pool.clone(),
        rpc_builder,
        keystore: keystore_container.keystore(),
        task_manager: &mut task_manager,
        telemetry: telemetry.as_mut(),
        system_rpc_tx,
        tx_handler,
        prometheus_registry: prometheus_registry.as_ref(),
    })?;

    // If we're an authority, spawn the RIBO PoW miner + proposer loop.
    if config.role.is_authority() {
        log::info!(
            target: "ribo",
            "Spawning RIBO PoW miner + proposer as authority (consensus={:?})",
            consensus_mode
        );

        // The miner is wrapped in an `Arc<AsyncMutex<...>>` so the proposer can share
        // it with the mining loop.
        let sequencer = sp_core::sr25519::Public::default().into();
        let miner = std::sync::Arc::new(tokio::sync::Mutex::new(
            crate::consensus::miner::RiboMiner::new(
                crate::consensus::miner::MinerConfig::default(),
                sequencer,
            ),
        ));

        // Spawn a background task that periodically pulls the runtime's VDF + PoW
        // parameters and pushes them to the miner via `MinerHandle`. (In a real
        // manual-seal deployment, the proposer pulls these on-demand per block; this
        // task is here to keep the miner warm.)
        let client_for_mining = client.clone();
        let miner_for_task = miner.clone();
        task_manager.spawn_handle().spawn(
            "ribo-mining-watcher",
            None,
            async move {
                use ribo_primitives::runtime_api::RiboApi as _;
                use sp_api::ProvideRuntimeApi as _;
                let mut ticker =
                    tokio::time::interval(std::time::Duration::from_secs(10));
                loop {
                    ticker.tick().await;
                    let best = client_for_mining.info().best_hash;
                    let api = client_for_mining.runtime_api();
                    let seed = match api.next_vdf_seed(best) {
                        Ok(s) => s,
                        Err(e) => {
                            log::warn!(target: "ribo-miner", "runtime API next_vdf_seed: {e}");
                            continue;
                        }
                    };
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
                    let mut miner_guard = miner_for_task.lock().await;
                    miner_guard.update(
                        ribo_primitives::vdf::VdfDifficulty::new(vdf_bits),
                        pow_target,
                    );
                    let _ = seed;
                }
            }
            .boxed(),
        );

        // If manual-seal mode is requested, spawn the manual-seal timer + worker.
        if matches!(consensus_mode, crate::cli::ConsensusMode::ManualSeal) {
            log::info!(
                target: "ribo",
                "Manual-seal mode: spawning timer (block_period_ms={})",
                block_period_ms
            );
            crate::consensus::manual_seal::spawn_manual_seal(
                client.clone(),
                backend.clone(),
                miner.clone(),
                crate::consensus::manual_seal::ManualSealConfig {
                    block_period_ms: Some(block_period_ms),
                },
                &mut task_manager,
            );

            // Spawn the timer task ourselves (since spawn_manual_seal is a stub).
            let (_tx, timer_future) = crate::consensus::manual_seal::build_timer(
                crate::consensus::manual_seal::ManualSealConfig {
                    block_period_ms: Some(block_period_ms),
                },
            );
            task_manager.spawn_handle().spawn(
                "ribo-manual-seal-timer",
                None,
                timer_future,
            );
        }

        // Always spawn the offchain VDF worker for authority nodes. This keeps a
        // warm VDF proof ready for the proposer to consume, hiding VDF latency
        // behind PoW search.
        log::info!(target: "ribo", "Spawning offchain VDF worker");
        let _warm_vdf = crate::consensus::vdf_worker::spawn_default(
            client.clone(),
            &mut task_manager,
        );
    }

    network_starter.start_network();

    Ok((client, backend, task_manager, telemetry))
}

/// Convenience: build the epoch-rotation inherent data provider for the current block.
pub fn epoch_rotation_provider(
    block_number: u32,
    epoch_length: u32,
) -> EpochRotationInherentDataProvider {
    EpochRotationInherentDataProvider {
        force: None,
        block_number,
        epoch_length,
    }
}
