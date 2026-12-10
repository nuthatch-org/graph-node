//! A `WritableStore` that fails on demand, to stand in for a short database outage.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use graph::blockchain::BlockTime;
use graph::blockchain::block_stream::FirehoseCursor;
use graph::components::store::{
    DeploymentCursorTracker, DerivedEntityQuery, ReadStore, StoreError, StoredDynamicDataSource,
    WritableStore,
};
use graph::components::subgraph::Entity;
use graph::data::subgraph::schema::{SubgraphError, SubgraphHealth};
use graph::data_source::CausalityRegion;
use graph::prelude::{BlockPtr, EntityModification, StopwatchMetrics, UnfailOutcome, anyhow};
use graph::schema::{EntityKey, InputSchema};
use graph::slog::Logger;

/// Each counter is the number of calls that still have to fail.
#[derive(Default)]
pub struct Faults {
    pub transact: AtomicUsize,
    pub health: AtomicUsize,
    pub fail_subgraph: AtomicUsize,
    pub unfail_non_deterministic: AtomicUsize,
    pub restart: AtomicUsize,
    /// A failed transaction poisons the writer: it fails until `restart` replaces it.
    pub poisons: AtomicBool,
    /// Runs once, after the first transaction that succeeds.
    pub after_transact: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

fn trip(counter: &AtomicUsize) -> Result<(), StoreError> {
    match counter.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)) {
        Ok(_) => Err(StoreError::Unknown(anyhow!("injected store outage"))),
        Err(_) => Ok(()),
    }
}

pub struct FaultyStore {
    inner: Arc<dyn WritableStore>,
    faults: Arc<Faults>,
    poisoned: AtomicBool,
}

impl FaultyStore {
    pub fn wrap(inner: Arc<dyn WritableStore>, faults: Arc<Faults>) -> Arc<dyn WritableStore> {
        Arc::new(Self {
            inner,
            faults,
            poisoned: AtomicBool::new(false),
        })
    }
}

#[async_trait]
impl ReadStore for FaultyStore {
    async fn get(&self, key: &EntityKey) -> Result<Option<Entity>, StoreError> {
        self.inner.get(key).await
    }

    async fn get_many(
        &self,
        keys: BTreeSet<EntityKey>,
    ) -> Result<BTreeMap<EntityKey, Entity>, StoreError> {
        self.inner.get_many(keys).await
    }

    async fn get_derived(
        &self,
        query: &DerivedEntityQuery,
    ) -> Result<BTreeMap<EntityKey, Entity>, StoreError> {
        self.inner.get_derived(query).await
    }

    fn input_schema(&self) -> InputSchema {
        ReadStore::input_schema(&self.inner)
    }
}

impl DeploymentCursorTracker for FaultyStore {
    fn input_schema(&self) -> InputSchema {
        DeploymentCursorTracker::input_schema(&self.inner)
    }

    fn block_ptr(&self) -> Option<BlockPtr> {
        self.inner.block_ptr()
    }

    fn firehose_cursor(&self) -> FirehoseCursor {
        self.inner.firehose_cursor()
    }
}

#[async_trait]
impl WritableStore for FaultyStore {
    async fn start_subgraph_deployment(&self, logger: &Logger) -> Result<(), StoreError> {
        self.inner.start_subgraph_deployment(logger).await
    }

    async fn revert_block_operations(
        &self,
        block_ptr_to: BlockPtr,
        firehose_cursor: FirehoseCursor,
    ) -> Result<(), StoreError> {
        self.inner
            .revert_block_operations(block_ptr_to, firehose_cursor)
            .await
    }

    async fn unfail_deterministic_error(
        &self,
        current_ptr: &BlockPtr,
        parent_ptr: &BlockPtr,
    ) -> Result<UnfailOutcome, StoreError> {
        self.inner
            .unfail_deterministic_error(current_ptr, parent_ptr)
            .await
    }

    async fn unfail_non_deterministic_error(
        &self,
        current_ptr: &BlockPtr,
    ) -> Result<UnfailOutcome, StoreError> {
        trip(&self.faults.unfail_non_deterministic)?;
        self.inner.unfail_non_deterministic_error(current_ptr).await
    }

    async fn fail_subgraph(&self, error: SubgraphError) -> Result<(), StoreError> {
        trip(&self.faults.fail_subgraph)?;
        self.inner.fail_subgraph(error).await
    }

    async fn transact_block_operations(
        &self,
        block_ptr_to: BlockPtr,
        block_time: BlockTime,
        firehose_cursor: FirehoseCursor,
        mods: Vec<EntityModification>,
        stopwatch: &StopwatchMetrics,
        data_sources: Vec<StoredDynamicDataSource>,
        deterministic_errors: Vec<SubgraphError>,
        offchain_to_remove: Vec<StoredDynamicDataSource>,
        is_non_fatal_errors_active: bool,
        is_caught_up_with_chain_head: bool,
    ) -> Result<(), StoreError> {
        if self.poisoned.load(Ordering::SeqCst) {
            return Err(StoreError::Poisoned);
        }
        if let Err(e) = trip(&self.faults.transact) {
            self.poisoned
                .store(self.faults.poisons.load(Ordering::SeqCst), Ordering::SeqCst);
            return Err(e);
        }
        let res = self
            .inner
            .transact_block_operations(
                block_ptr_to,
                block_time,
                firehose_cursor,
                mods,
                stopwatch,
                data_sources,
                deterministic_errors,
                offchain_to_remove,
                is_non_fatal_errors_active,
                is_caught_up_with_chain_head,
            )
            .await;
        if res.is_ok()
            && let Some(hook) = self.faults.after_transact.lock().unwrap().take()
        {
            hook();
        }
        res
    }

    async fn deployment_synced(&self, block_ptr: BlockPtr) -> Result<(), StoreError> {
        self.inner.deployment_synced(block_ptr).await
    }

    fn is_deployment_synced(&self) -> bool {
        self.inner.is_deployment_synced()
    }

    async fn pause_subgraph(&self) -> Result<(), StoreError> {
        self.inner.pause_subgraph().await
    }

    async fn load_dynamic_data_sources(
        &self,
        manifest_idx_and_name: Vec<(u32, String)>,
    ) -> Result<Vec<StoredDynamicDataSource>, StoreError> {
        self.inner
            .load_dynamic_data_sources(manifest_idx_and_name)
            .await
    }

    async fn causality_region_curr_val(&self) -> Result<Option<CausalityRegion>, StoreError> {
        self.inner.causality_region_curr_val().await
    }

    fn shard(&self) -> &str {
        self.inner.shard()
    }

    async fn health(&self) -> Result<SubgraphHealth, StoreError> {
        trip(&self.faults.health)?;
        self.inner.health().await
    }

    async fn create_postponed_indexes(&self) -> Result<(), StoreError> {
        self.inner.create_postponed_indexes().await
    }

    async fn flush(&self) -> Result<(), StoreError> {
        self.inner.flush().await
    }

    async fn restart(self: Arc<Self>) -> Result<Option<Arc<dyn WritableStore>>, StoreError> {
        trip(&self.faults.restart)?;
        if self.poisoned.load(Ordering::SeqCst) {
            return Ok(Some(self.inner.clone()));
        }
        self.inner.clone().restart().await
    }
}
