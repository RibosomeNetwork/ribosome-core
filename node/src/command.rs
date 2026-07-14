//! Command-line entry point for the RIBO node.

use crate::{
    cli::{Cli, Subcommand},
    service,
};
use ribo_runtime::Block;
use sc_cli::SubstrateCli;
use sc_service::PartialComponents;

/// Run the node.
pub fn run() -> sc_cli::Result<()> {
    let cli = Cli::from_args();

    match &cli.subcommand {
        Some(Subcommand::Key(cmd)) => cmd.run(&cli),
        Some(Subcommand::BuildSpec(cmd)) => {
            let runner = cli.create_runner(cmd)?;
            runner.sync_run(|config| cmd.run(config.chain_spec, config.network))
        }
        Some(Subcommand::CheckBlock(cmd)) => {
            let runner = cli.create_runner(cmd)?;
            runner.async_run(|config| {
                let PartialComponents { client, .. } = service::new_partial(&config)?;
                Ok((cmd.run(client), vec![]))
            })
        }
        Some(Subcommand::ExportBlocks(cmd)) => {
            let runner = cli.create_runner(cmd)?;
            runner.async_run(|config| {
                let PartialComponents { client, .. } = service::new_partial(&config)?;
                Ok((cmd.run(client, config.database), vec![]))
            })
        }
        Some(Subcommand::ExportState(cmd)) => {
            let runner = cli.create_runner(cmd)?;
            runner.async_run(|config| {
                let PartialComponents { client, .. } = service::new_partial(&config)?;
                Ok((cmd.run(client, config.chain_spec), vec![]))
            })
        }
        Some(Subcommand::ImportBlocks(cmd)) => {
            let runner = cli.create_runner(cmd)?;
            runner.async_run(|config| {
                let PartialComponents {
                    client,
                    import_queue,
                    ..
                } = service::new_partial(&config)?;
                Ok((cmd.run(client, import_queue), vec![]))
            })
        }
        Some(Subcommand::PurgeChain(cmd)) => {
            let runner = cli.create_runner(cmd)?;
            runner.sync_run(|config| cmd.run(config.database))
        }
        Some(Subcommand::Revert(cmd)) => {
            let runner = cli.create_runner(cmd)?;
            runner.async_run(|config| {
                let PartialComponents {
                    client, backend, ..
                } = service::new_partial(&config)?;
                Ok((cmd.run(client, backend, None), vec![]))
            })
        }
        Some(Subcommand::Benchmark(cmd)) => {
            if cfg!(feature = "runtime-benchmarks") {
                let runner = cli.create_runner(cmd)?;
                runner.sync_run(|config| cmd.run::<Block, ()>(config))
            } else {
                Err("Benchmarking is not enabled. Rebuild with --features runtime-benchmarks.".into())
            }
        }
        #[cfg(feature = "try-runtime")]
        Some(Subcommand::TryRuntime(cmd)) => {
            if cfg!(feature = "try-runtime") {
                let runner = cli.create_runner(cmd)?;
                runner.async_run(|config| {
                    let registry = config.prometheus_registry().cloned();
                    let task_manager = sc_service::TaskManager::new(
                        config.task_executor.clone(),
                        registry,
                    )?;
                    Ok((cmd.run::<Block, ()>(task_manager), vec![]))
                })
            } else {
                Err("Try-runtime is not enabled. Rebuild with --features try-runtime.".into())
            }
        }
        Some(Subcommand::ChainInfo(cmd)) => {
            let runner = cli.create_runner(cmd)?;
            runner.sync_run(|config| cmd.run::<Block>(&config))
        }
        None => {
            let runner = cli.create_runner(&cli.run)?;
            let consensus_mode = cli.ribo_consensus;
            let block_period_ms = cli.ribo_block_period_ms;
            runner.run_node_until_exit(move |config| async move {
                service::new_full(config, consensus_mode, block_period_ms)
                    .map(|(_, _, task_manager, _)| task_manager)
            })
        }
    }
}
