//! Fetches the ancestors of the latest block concurrently so that the block
//! ingestor does not have to wait for one RPC round trip after the other.
//!
//! This only changes where the ingestor gets block data from. The ingestor
//! still walks the parent hashes reported by the chain store and stores one
//! block at a time, in the same order as without prefetching. A prefetched
//! block is used only if its hash is exactly the one the walk asks for;
//! otherwise the walk fetches that hash itself.

use async_trait::async_trait;
use futures::stream::{self, StreamExt};
use graph::blockchain::BlockHash;
use graph::prelude::alloy::primitives::B256;
use graph::prelude::{BlockNumber, Error, EthereumBlock, Logger, debug, tokio};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

pub(crate) trait PrefetchedBlock: Send + 'static {
    fn hash(&self) -> B256;
    fn number(&self) -> BlockNumber;
}

impl PrefetchedBlock for EthereumBlock {
    fn hash(&self) -> B256 {
        self.block.hash()
    }

    fn number(&self) -> BlockNumber {
        self.block.number_u64() as BlockNumber
    }
}

/// Blocks fetched ahead of the parent walk, highest block number first.
pub(crate) struct AncestorPrefetch<B> {
    rx: mpsc::Receiver<B>,
    peeked: Option<B>,
    task: JoinHandle<()>,
}

impl<B: PrefetchedBlock> AncestorPrefetch<B> {
    /// Fetch the blocks in `numbers`, which must be in descending order, with
    /// at most `concurrency` fetches in flight. `fetch` returns `Ok(None)` for
    /// block numbers that do not have a block. After the first error no new
    /// fetches are started, so that a rate limited provider is not hit any
    /// harder; the walk then fetches the rest by itself with the usual retries.
    pub(crate) fn spawn<F, Fut>(
        logger: Logger,
        numbers: impl Iterator<Item = BlockNumber> + Send + 'static,
        concurrency: usize,
        fetch: F,
    ) -> Self
    where
        F: Fn(BlockNumber) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Option<B>, Error>> + Send + 'static,
    {
        // The buffered stream holds up to `concurrency` finished blocks; keep
        // the channel small so that memory use stays bounded
        let (tx, rx) = mpsc::channel(1);
        let failed = Arc::new(AtomicBool::new(false));

        let task = tokio::spawn(async move {
            let mut blocks = stream::iter(numbers)
                .map(move |number| {
                    let failed = failed.clone();
                    let logger = logger.clone();
                    let fetch = (!failed.load(Ordering::SeqCst)).then(|| fetch(number));
                    async move {
                        match fetch?.await {
                            Ok(block) => block,
                            Err(e) => {
                                failed.store(true, Ordering::SeqCst);
                                debug!(logger, "Failed to prefetch ancestor block";
                                    "block_number" => number, "error" => e.to_string());
                                None
                            }
                        }
                    }
                })
                .buffered(concurrency.max(1));

            while let Some(block) = blocks.next().await {
                if let Some(block) = block
                    && tx.send(block).await.is_err()
                {
                    break;
                }
            }
        });

        AncestorPrefetch {
            rx,
            peeked: None,
            task,
        }
    }

    /// Return the block with the given hash if it is the next one that was
    /// prefetched. Only blocks with a number less than `below` can still be
    /// asked for, all others are discarded.
    async fn take(&mut self, hash: B256, below: BlockNumber) -> Option<B> {
        loop {
            let block = match self.peeked.take() {
                Some(block) => block,
                None => self.rx.recv().await?,
            };
            if block.number() >= below {
                continue;
            }
            if block.hash() == hash {
                return Some(block);
            }
            self.peeked = Some(block);
            return None;
        }
    }
}

impl<B> Drop for AncestorPrefetch<B> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Stores the blocks that the parent walk asks for
#[async_trait]
pub(crate) trait IngestBlock<B>: Send {
    type Error;

    /// Store the block with the given hash, using `prefetched` if there is one
    /// and fetching the block otherwise. Return the number of that block
    /// together with the next missing hash.
    async fn ingest(
        &mut self,
        hash: BlockHash,
        prefetched: Option<B>,
    ) -> Result<(BlockNumber, Option<BlockHash>), Self::Error>;
}

/// Ingest missing parent blocks until there are none left, starting with
/// `missing`, an ancestor of the block with number `child_number`.
pub(crate) async fn walk_missing_parents<B, I>(
    mut missing: Option<BlockHash>,
    child_number: BlockNumber,
    mut prefetch: Option<AncestorPrefetch<B>>,
    ingester: &mut I,
) -> Result<(), I::Error>
where
    B: PrefetchedBlock,
    I: IngestBlock<B>,
{
    let mut below = child_number;
    while let Some(hash) = missing {
        let block = match prefetch.as_mut() {
            Some(prefetch) => {
                let hash = B256::from_slice(hash.as_slice());
                prefetch.take(hash, below).await
            }
            None => None,
        };
        (below, missing) = ingester.ingest(hash, block).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use graph::prelude::anyhow::anyhow;
    use graph::slog::{Discard, o};
    use std::collections::{BTreeMap, HashMap, HashSet};
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    #[derive(Clone, Debug, PartialEq)]
    struct Block {
        number: BlockNumber,
        hash: B256,
        parent: B256,
    }

    impl PrefetchedBlock for Block {
        fn hash(&self) -> B256 {
            self.hash
        }

        fn number(&self) -> BlockNumber {
            self.number
        }
    }

    const HEAD: BlockNumber = 20;

    fn hash(number: BlockNumber, fork: u8) -> B256 {
        let mut bytes = [fork; 32];
        bytes[28..].copy_from_slice(&number.to_be_bytes());
        B256::from(bytes)
    }

    /// A chain with blocks for all `numbers`, which must be ascending
    fn chain(numbers: impl IntoIterator<Item = BlockNumber>) -> Vec<Block> {
        let mut parent = B256::ZERO;
        numbers
            .into_iter()
            .map(|number| {
                let block = Block {
                    number,
                    hash: hash(number, 1),
                    parent,
                };
                parent = block.hash;
                block
            })
            .collect()
    }

    #[derive(Default)]
    struct Provider {
        /// Answers to requests by hash
        by_hash: HashMap<B256, Block>,
        /// Answers to requests by number
        by_number: BTreeMap<BlockNumber, Block>,
        /// Block numbers for which requests by number fail
        errors: HashSet<BlockNumber>,
        fetched_by_hash: Mutex<Vec<BlockNumber>>,
        requested_by_number: Mutex<Vec<BlockNumber>>,
        in_flight: AtomicUsize,
        max_in_flight: AtomicUsize,
    }

    impl Provider {
        fn new(chain: &[Block]) -> Self {
            Provider {
                by_hash: chain.iter().map(|b| (b.hash, b.clone())).collect(),
                by_number: chain.iter().map(|b| (b.number, b.clone())).collect(),
                ..Default::default()
            }
        }

        async fn by_number(&self, number: BlockNumber) -> Result<Option<Block>, Error> {
            self.requested_by_number.lock().unwrap().push(number);
            let in_flight = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_in_flight.fetch_max(in_flight, Ordering::SeqCst);
            // Finish out of order
            tokio::time::sleep(Duration::from_millis(1 + (number % 3) as u64)).await;
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            if self.errors.contains(&number) {
                return Err(anyhow!("429 Too Many Requests"));
            }
            Ok(self.by_number.get(&number).cloned())
        }
    }

    struct FakeStore {
        provider: Arc<Provider>,
        head: Block,
        blocks: HashMap<B256, Block>,
        /// The blocks in the order in which they were stored
        order: Vec<Block>,
    }

    impl FakeStore {
        fn missing_parent(&self) -> Option<BlockHash> {
            let mut block = &self.head;
            while block.number > HEAD - 10 && block.parent != B256::ZERO {
                match self.blocks.get(&block.parent) {
                    Some(parent) => block = parent,
                    None => return Some(BlockHash::from(block.parent.to_vec())),
                }
            }
            None
        }
    }

    #[async_trait]
    impl IngestBlock<Block> for FakeStore {
        type Error = B256;

        async fn ingest(
            &mut self,
            wanted: BlockHash,
            prefetched: Option<Block>,
        ) -> Result<(BlockNumber, Option<BlockHash>), B256> {
            let wanted = B256::from_slice(wanted.as_slice());
            let block = match prefetched {
                Some(block) => block,
                None => {
                    let block = self.provider.by_hash.get(&wanted).ok_or(wanted)?.clone();
                    self.provider
                        .fetched_by_hash
                        .lock()
                        .unwrap()
                        .push(block.number);
                    block
                }
            };
            assert_eq!(block.hash, wanted);
            self.order.push(block.clone());
            self.blocks.insert(block.hash, block.clone());
            Ok((block.number, self.missing_parent()))
        }
    }

    /// Walk down from the block `head`, the way the ingestor does, and return
    /// the blocks in the order they were stored, and the result of the walk
    async fn ingest(
        provider: &Arc<Provider>,
        head: &Block,
        stored: &[Block],
        concurrency: Option<usize>,
    ) -> (Vec<Block>, Result<(), B256>) {
        let mut store = FakeStore {
            provider: provider.clone(),
            head: head.clone(),
            blocks: stored.iter().map(|b| (b.hash, b.clone())).collect(),
            order: Vec::new(),
        };
        store.blocks.insert(head.hash, head.clone());

        let prefetch = concurrency.map(|concurrency| {
            let provider = provider.clone();
            AncestorPrefetch::spawn(
                Logger::root(Discard, o!()),
                (HEAD - 10..head.number).rev(),
                concurrency,
                move |number| {
                    let provider = provider.clone();
                    async move { provider.by_number(number).await }
                },
            )
        });

        let missing = store.missing_parent();
        let res = walk_missing_parents(missing, head.number, prefetch, &mut store).await;
        (store.order, res)
    }

    /// Check that prefetching stores the same blocks in the same order and
    /// with the same result as the serial walk, and return the numbers of the
    /// blocks that still had to be fetched by hash
    async fn same_as_serial(
        provider: Provider,
        head: &Block,
        stored: &[Block],
    ) -> Vec<BlockNumber> {
        let provider = Arc::new(provider);
        let serial = ingest(&provider, head, stored, None).await;
        provider.fetched_by_hash.lock().unwrap().clear();
        let prefetched = ingest(&provider, head, stored, Some(4)).await;
        assert_eq!(serial, prefetched);
        provider.fetched_by_hash.lock().unwrap().clone()
    }

    #[tokio::test]
    async fn contiguous_ancestors_are_not_fetched_by_hash() {
        let chain = chain(0..=HEAD);
        let by_hash = same_as_serial(Provider::new(&chain), chain.last().unwrap(), &[]).await;
        assert!(by_hash.is_empty(), "{by_hash:?}");
    }

    #[tokio::test]
    async fn skipped_block_numbers() {
        let chain = chain((0..=HEAD).filter(|n| ![12, 13, 17, 19].contains(n)));
        let by_hash = same_as_serial(Provider::new(&chain), chain.last().unwrap(), &[]).await;
        assert!(by_hash.is_empty(), "{by_hash:?}");
    }

    #[tokio::test]
    async fn parent_hash_mismatch_falls_back_to_hash() {
        let chain = chain(0..=HEAD);
        let mut provider = Provider::new(&chain);
        // A request by number returns a block from another fork
        provider.by_number.get_mut(&15).unwrap().hash = hash(15, 2);
        let by_hash = same_as_serial(provider, chain.last().unwrap(), &[]).await;
        assert_eq!(by_hash, vec![15]);
    }

    #[tokio::test]
    async fn unavailable_block_is_the_same_error() {
        let chain = chain(0..=HEAD);
        let mut provider = Provider::new(&chain);
        provider.by_hash.remove(&hash(15, 1));
        provider.by_number.remove(&15);
        let provider = Arc::new(provider);
        let head = chain.last().unwrap();

        let serial = ingest(&provider, head, &[], None).await;
        let prefetched = ingest(&provider, head, &[], Some(4)).await;
        assert_eq!(serial, prefetched);
        assert_eq!(prefetched.1, Err(hash(15, 1)));
        assert_eq!(prefetched.0.len(), 4);
    }

    #[tokio::test]
    async fn blocks_already_in_the_store() {
        let chain = chain(0..=HEAD);
        let stored = &chain[14..18];
        let by_hash = same_as_serial(Provider::new(&chain), chain.last().unwrap(), stored).await;
        // The first block below the stored ones resynchronizes the walk
        assert_eq!(by_hash, vec![13]);
    }

    #[tokio::test]
    async fn fetch_error_stops_prefetching() {
        let chain = chain(0..=HEAD);
        let mut provider = Provider::new(&chain);
        provider.errors.insert(18);
        let provider = Arc::new(provider);
        let head = chain.last().unwrap();

        let serial = ingest(&provider, head, &[], None).await;
        let prefetched = ingest(&provider, head, &[], Some(2)).await;
        assert_eq!(serial, prefetched);
        // At most the fetches already started when the error happened
        assert!(provider.requested_by_number.lock().unwrap().len() < 10);
    }

    #[tokio::test]
    async fn concurrency_is_bounded() {
        let chain = chain(0..=HEAD);
        let provider = Arc::new(Provider::new(&chain));
        let (order, res) = ingest(&provider, chain.last().unwrap(), &[], Some(4)).await;
        assert_eq!(res, Ok(()));
        assert_eq!(order.len(), 10);
        assert_eq!(provider.max_in_flight.load(Ordering::SeqCst), 4);
    }
}
