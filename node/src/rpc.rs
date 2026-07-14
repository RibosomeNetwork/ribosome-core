//! RPC module for the RIBO node.
//!
//! Combines the standard Substrate RPCs (system, transaction-payment) with RIBO-specific
//! RPCs for querying the discount curve, beacon, and submitted RNA sequences.

use std::sync::Arc;

use ribo_primitives::runtime_api::RiboApi as RiboRuntimeApi;
use ribo_runtime::{opaque::Block, AccountId};
use sc_rpc_api::DenyUnsafe;
use sc_transaction_pool_api::TransactionPool;
use sp_api::ProvideRuntimeApi;
use sp_blockchain::{Error as BlockChainError, HeaderBackend};

/// Full RPC dependencies.
pub struct FullDeps<C, P> {
    /// The client.
    pub client: Arc<C>,
    /// The transaction pool.
    pub pool: Arc<P>,
    /// Whether to deny unsafe calls.
    pub deny_unsafe: DenyUnsafe,
}

/// Build the full RPC module.
pub fn create_full<C, P>(
    deps: FullDeps<C, P>,
) -> Result<sc_rpc::RpcModule<()>, sc_rpc::DenyUnsafeError>
where
    C: ProvideRuntimeApi<Block> + HeaderBackend<Block> + 'static,
    C::Api: RiboRuntimeApi<Block, AccountId>,
    P: TransactionPool + 'static,
{
    use substrate_frame_rpc_system::SystemApiClient;
    use pallet_transaction_payment_rpc::TransactionPaymentApiClient;

    let mut io = sc_rpc::RpcModule::new(());
    let FullDeps {
        client,
        pool,
        deny_unsafe,
    } = deps;

    io.merge(
        substrate_frame_rpc_system::create_full(
            substrate_frame_rpc_system::FullDeps {
                client: client.clone(),
                pool,
                deny_unsafe,
            },
            deny_unsafe,
        )
        .map_err(|_| sc_rpc::DenyUnsafeError::Unavailable)?,
    )
    .map_err(|_| sc_rpc::DenyUnsafeError::Unavailable)?;

    io.merge(
        pallet_transaction_payment_rpc::create_full(
            pallet_transaction_payment_rpc::FullDeps {
                client: client.clone(),
                deny_unsafe,
            },
        )
        .map_err(|_| sc_rpc::DenyUnsafeError::Unavailable)?,
    )
    .map_err(|_| sc_rpc::DenyUnsafeError::Unavailable)?;

    // Register RIBO-specific RPC handlers.
    register_ribo_rpc(&mut io, client).map_err(|_| sc_rpc::DenyUnsafeError::Unavailable)?;

    Ok(io)
}

fn register_ribo_rpc<C>(
    io: &mut sc_rpc::RpcModule<()>,
    client: Arc<C>,
) -> Result<(), sc_rpc::Error>
where
    C: ProvideRuntimeApi<Block> + HeaderBackend<Block> + 'static,
    C::Api: RiboRuntimeApi<Block, AccountId>,
{
    use jsonrpsee::{core::RpcResult, proc_macros::rpc};

    #[rpc(client, server, namespace = "ribo")]
    pub trait RiboRpcApi {
        /// The current epoch index.
        #[method(name = "currentEpoch")]
        fn current_epoch(&self) -> RpcResult<u32>;

        /// The current beacon.
        #[method(name = "currentBeacon")]
        fn current_beacon(&self) -> RpcResult<ribo_primitives::Beacon>;

        /// Current discount factor in basis points.
        #[method(name = "currentDiscountBps")]
        fn current_discount_bps(&self) -> RpcResult<u16>;

        /// Current effective-cost multiplier in basis points.
        #[method(name = "currentEffectiveCostBps")]
        fn current_effective_cost_bps(&self) -> RpcResult<u16>;

        /// Number of submissions in a given epoch.
        #[method(name = "epochSolutionCount")]
        fn epoch_solution_count(&self, epoch: u32) -> RpcResult<u32>;

        /// Active discount parameters.
        #[method(name = "discountParams")]
        fn discount_params(&self) -> RpcResult<ribo_primitives::DiscountParams>;

        /// Hash of the canonical RNA verifier binary.
        #[method(name = "programId")]
        fn program_id(&self) -> RpcResult<sp_core::H256>;

        /// Total number of sequences ever stored on-chain.
        #[method(name = "totalSequences")]
        fn total_sequences(&self) -> RpcResult<u64>;

        /// Look up a sequence by its index in the public ledger.
        #[method(name = "getSequence")]
        fn get_sequence(&self, index: u64) -> RpcResult<Option<ribo_primitives::RnaSequence>>;

        /// Active VDF difficulty (in bits).
        #[method(name = "vdfDifficultyBits")]
        fn vdf_difficulty_bits(&self) -> RpcResult<u8>;

        /// Active PoW target threshold.
        #[method(name = "powTarget")]
        fn pow_target(&self) -> RpcResult<sp_core::U256>;

        /// Marginal contribution (in bps) of the next submission by `who`.
        #[method(name = "nextMarginalDelta")]
        fn next_marginal_delta(&self, who: AccountId) -> RpcResult<u16>;
    }

    /// Server implementation of the RIBO RPC.
    pub struct RiboRpcServerImpl<C> {
        client: Arc<C>,
    }

    #[async_trait::async_trait]
    impl<C> RiboRpcApiServer for RiboRpcServerImpl<C>
    where
        C: ProvideRuntimeApi<Block> + HeaderBackend<Block> + 'static,
        C::Api: RiboRuntimeApi<Block, AccountId>,
    {
        fn current_epoch(&self) -> RpcResult<u32> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.current_epoch(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn current_beacon(&self) -> RpcResult<ribo_primitives::Beacon> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.current_beacon(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn current_discount_bps(&self) -> RpcResult<u16> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.current_discount_bps(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn current_effective_cost_bps(&self) -> RpcResult<u16> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.current_effective_cost_bps(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn epoch_solution_count(&self, epoch: u32) -> RpcResult<u32> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.epoch_solution_count(best, epoch).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn discount_params(&self) -> RpcResult<ribo_primitives::DiscountParams> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.discount_params(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn program_id(&self) -> RpcResult<sp_core::H256> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.program_id(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn total_sequences(&self) -> RpcResult<u64> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.total_sequences(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn get_sequence(&self, index: u64) -> RpcResult<Option<ribo_primitives::RnaSequence>> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.get_sequence(best, index).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn vdf_difficulty_bits(&self) -> RpcResult<u8> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.vdf_difficulty_bits(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn pow_target(&self) -> RpcResult<sp_core::U256> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.pow_target(best).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }

        fn next_marginal_delta(&self, who: AccountId) -> RpcResult<u16> {
            let api = self.client.runtime_api();
            let best = self.client.info().best_hash;
            Ok(api.next_marginal_delta(best, &who).map_err(|e| {
                jsonrpsee::core::Error::Custom(format!("runtime error: {e}"))
            })?)
        }
    }

    let server = RiboRpcServerImpl { client };
    io.register("ribo", server).map_err(sc_rpc::Error::Custom)?;
    Ok(())
}
