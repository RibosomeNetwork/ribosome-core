//! RIBO consensus glue: `BlockImport` wrapper, PoW miner, inherent data provider,
//! custom proposer, proposer factory, manual-seal scaffolding, and offchain VDF
//! worker.

pub mod block_import;
pub mod inherent;
pub mod manual_seal;
pub mod miner;
pub mod proposer;
pub mod proposer_factory;
pub mod vdf_worker;

pub use block_import::{convert_digest, RiboBlockImport, RIBO_ENGINE_ID};
pub use inherent::EpochRotationInherentDataProvider;
pub use manual_seal::{build_timer, spawn_manual_seal, ManualSealConfig};
pub use miner::{MinerConfig, MinerHandle, MineResult, RiboMiner};
pub use proposer::{miner_config_from_runtime, RiboProposer};
pub use proposer_factory::{mine_sealing_digest, RiboProposerFactory};
pub use vdf_worker::{spawn_default as spawn_vdf_worker, spawn_vdf_worker as spawn_vdf_worker_with_config, VdfWorkerConfig, WarmProof, WarmVdfProof};
