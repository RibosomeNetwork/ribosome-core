//! CLI argument definitions for the RIBO node.

use clap::Parser;
use sc_cli::{RunCmd, SubstrateCli};

/// RIBO node CLI.
#[derive(Debug, Parser)]
pub struct Cli {
    /// Run the node.
    #[command(subcommand)]
    pub subcommand: Option<Subcommand>,

    #[clap(flatten)]
    pub run: RunCmd,

    /// Consensus mode.
    ///
    /// - `aura` (default): use Aura as the block-production engine. RIBO sealing
    ///   verification still happens on import via `RiboBlockImport`, but block
    ///   production goes through Aura's slot leader.
    /// - `manual-seal`: use `sc-consensus-manual-seal` with `RiboProposerFactory`.
    ///   Block production is driven by VDF + PoW. The block period is controlled by
    ///   `--ribo-block-period-ms`.
    #[clap(long, value_enum, default_value_t = ConsensusMode::Aura)]
    pub ribo_consensus: ConsensusMode,

    /// Block period (in milliseconds) for manual-seal mode. Default: 6000 (6s).
    #[clap(long, default_value_t = 6_000)]
    pub ribo_block_period_ms: u64,
}

/// Consensus mode selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ConsensusMode {
    /// Aura slot-leader block production.
    Aura,
    /// Manual-seal block production driven by VDF + PoW.
    ManualSeal,
}

/// Sub-commands supported by the RIBO node.
#[derive(Debug, clap::Subcommand)]
pub enum Subcommand {
    /// Key management utilities.
    #[command(subcommand)]
    Key(sc_cli::KeySubcommand),

    /// Build a chain spec.
    BuildSpec(sc_cli::BuildSpecCmd),

    /// Validate a chain spec.
    CheckBlock(sc_cli::CheckBlockCmd),

    /// Export blocks to a file.
    ExportBlocks(sc_cli::ExportBlocksCmd),

    /// Export the state.
    ExportState(sc_cli::ExportStateCmd),

    /// Import blocks from a file.
    ImportBlocks(sc_cli::ImportBlocksCmd),

    /// Remove the whole chain data.
    PurgeChain(sc_cli::PurgeChainCmd),

    /// Revert the chain to a previous state.
    Revert(sc_cli::RevertCmd),

    /// Sub-commands concerned with benchmarking.
    #[command(subcommand)]
    Benchmark(frame_benchmarking_cli::BenchmarkCmd),

    /// Try some state migration on the runtime.
    #[cfg(feature = "try-runtime")]
    TryRuntime(try_runtime_cli::TryRuntimeCmd),

    /// Db meta columns information.
    ChainInfo(sc_cli::ChainInfoCmd),
}

impl SubstrateCli for Cli {
    fn impl_name() -> String {
        "RIBO Node".into()
    }

    fn impl_version() -> String {
        env!("CARGO_PKG_VERSION").into()
    }

    fn description() -> String {
        env!("CARGO_PKG_DESCRIPTION").into()
    }

    fn author() -> String {
        env!("CARGO_PKG_AUTHORS").replace(':', ", ")
    }

    fn support_url() -> String {
        "https://github.com/ribo-chain/ribo/issues".into()
    }

    fn copyright_start_year() -> i32 {
        2024
    }

    fn executable_name() -> String {
        "ribo-node".into()
    }

    fn load_spec(&self, id: &str) -> Result<Box<dyn sc_service::ChainSpec>, String> {
        Ok(match id {
            "dev" => Box::new(crate::chain_spec::development_config()?),
            "local" => Box::new(crate::chain_spec::local_config()?),
            "testnet" => Box::new(crate::chain_spec::testnet_config()?),
            "" | "ribo" => Box::new(crate::chain_spec::development_config()?),
            path => Box::new(crate::chain_spec::ChainSpec::from_json_file(
                std::path::PathBuf::from(path),
            )?),
        })
    }
}
