use std::sync::Arc;
use std::time::{Duration, Instant};

use graph::prelude::anyhow::Error;
use graph_store_postgres::{
    BlockCompression, ChainStore, CompressBlocksProgress, CompressBlocksReporter,
    CompressBlocksRequest, CompressBlocksStatus,
};

use crate::manager::prompt::prompt_for_confirmation;

const MB: u64 = 1_000_000;

/// How often to print progress
const REPORT_INTERVAL: Duration = Duration::from_secs(10);

struct Reporter {
    start: Instant,
    last_report: Option<Instant>,
}

impl Reporter {
    fn new() -> Self {
        Reporter {
            start: Instant::now(),
            last_report: None,
        }
    }

    /// Return `true` if enough time has passed since we last printed progress
    fn is_due(&mut self) -> bool {
        let due = self
            .last_report
            .is_none_or(|last| last.elapsed() >= REPORT_INTERVAL);
        if due {
            self.last_report = Some(Instant::now());
        }
        due
    }
}

impl CompressBlocksReporter for Reporter {
    fn message(&mut self, msg: &str) {
        println!("{msg}");
    }

    fn copied(&mut self, progress: &CompressBlocksProgress) {
        let done = progress.next_block > progress.last_block;
        if !self.is_due() && !done {
            return;
        }
        let secs = self.start.elapsed().as_secs_f64().max(1.0);
        println!(
            "copied blocks up to {} of {}; {} blocks with {} MB so far, {:.0} blocks/s",
            progress.next_block - 1,
            progress.last_block,
            progress.blocks,
            progress.bytes / MB,
            progress.blocks as f64 / secs
        );
    }

    fn applied(&mut self, changes: usize) {
        if self.is_due() {
            println!("applied {changes} changes to blocks that happened while copying");
        }
    }
}

pub async fn run(
    chain_store: Arc<ChainStore>,
    compression: BlockCompression,
    max_rate: u64,
    swap: bool,
) -> Result<(), Error> {
    let req = CompressBlocksRequest {
        compression,
        max_bytes_per_second: max_rate * MB,
        swap,
    };
    chain_store
        .compress_blocks(&req, &mut Reporter::new())
        .await?;
    if swap {
        println!("compressed the blocks for {}", chain_store.chain);
        println!("run `drop-old` to free the space that the uncompressed blocks use");
    } else {
        println!("run this again without `--no-swap` to start using the compressed blocks");
    }
    Ok(())
}

pub async fn status(chain_store: Arc<ChainStore>) -> Result<(), Error> {
    match chain_store.compress_blocks_status().await? {
        CompressBlocksStatus::NotStarted => println!("not started"),
        CompressBlocksStatus::Running(progress) => println!(
            "unfinished; all blocks before {} of {} have been copied",
            progress.next_block, progress.last_block
        ),
        CompressBlocksStatus::Finished => {
            println!("finished; the uncompressed blocks are still stored")
        }
    }
    Ok(())
}

pub async fn abort(chain_store: Arc<ChainStore>) -> Result<(), Error> {
    chain_store
        .abort_compress_blocks(&mut Reporter::new())
        .await?;
    println!("removed everything from unfinished runs");
    Ok(())
}

pub async fn drop_old(chain_store: Arc<ChainStore>, force: bool) -> Result<(), Error> {
    let prompt = format!(
        "This will delete the uncompressed blocks for {} that compressed blocks replaced.\nProceed?",
        chain_store.chain
    );
    if !force && !prompt_for_confirmation(&prompt)? {
        println!("Aborting.");
        return Ok(());
    }
    if chain_store
        .drop_replaced_blocks(&mut Reporter::new())
        .await?
    {
        println!("deleted the uncompressed blocks");
    } else {
        println!("there is nothing to delete");
    }
    Ok(())
}
