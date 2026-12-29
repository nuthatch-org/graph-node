//! Execute the IPFS mappings from the target manifest against an empty store.
use async_trait::async_trait;
use graph::prelude::alloy::{
    primitives::{Address, B256, U256},
    rpc::types::Log,
};
use graph::{
    abi::{DynSolParam, DynSolValue},
    blockchain::BlockTime,
    components::{
        link_resolver::FileLinkResolver,
        metrics::gas::GasMetrics,
        store::{DerivedEntityQuery, EnsLookup, ReadStore, SeqGenerator},
        subgraph::{ProofOfIndexingFinisher, ProofOfIndexingVersion, SharedProofOfIndexing},
    },
    data_source::{
        CausalityRegion, EntityTypeAccess, MappingTrigger as Trigger, TriggerWithHandler,
    },
    prelude::*,
    schema::{EntityKey, InputSchema},
};
use graph_chain_ethereum::{Chain, trigger::MappingTrigger};
use graph_runtime_wasm::{
    ExperimentalFeatures, HostExports, MappingContext, ValidModule, WasmInstance,
    host_exports::DataSourceDetails,
    module::ToAscPtr,
    native_handlers::{self, TARGET_DEPLOYMENT},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct Empty(InputSchema);

#[async_trait]
impl ReadStore for Empty {
    async fn get(&self, _: &EntityKey) -> Result<Option<Entity>, StoreError> {
        Ok(None)
    }
    async fn get_many(
        &self,
        _: BTreeSet<EntityKey>,
    ) -> Result<BTreeMap<EntityKey, Entity>, StoreError> {
        Ok(BTreeMap::new())
    }
    async fn get_derived(
        &self,
        _: &DerivedEntityQuery,
    ) -> Result<BTreeMap<EntityKey, Entity>, StoreError> {
        unreachable!()
    }
    fn input_schema(&self) -> InputSchema {
        self.0.clone()
    }
}

#[async_trait]
impl EnsLookup for Empty {
    async fn find_name(&self, _: &str) -> Result<Option<String>, StoreError> {
        unreachable!()
    }
    async fn is_table_empty(&self) -> Result<bool, StoreError> {
        unreachable!()
    }
}

fn log_event(handler: &str, index: u64) -> MappingTrigger {
    let addr = |n| DynSolValue::Address(Address::repeat_byte(n));
    let token = DynSolValue::Uint(
        match index % 4 {
            0 => U256::ZERO,
            1 => U256::MAX,
            2 => U256::from(257),
            _ => U256::from(15),
        },
        256,
    );
    let params = match handler {
        "handleTransfer" => vec![("from", addr(10)), ("to", addr(index as u8)), ("id", token)],
        "handleArrakisHookDeployed" => vec![
            ("hook", addr(12)),
            ("module", addr(13)),
            ("salt", DynSolValue::FixedBytes(B256::repeat_byte(14), 32)),
        ],
        _ => vec![("tokenId", token), ("subscriber", addr(15))],
    };
    let hash = B256::repeat_byte(33);
    MappingTrigger::Log {
        block: Arc::new(LightEthereumBlock::new(create_minimal_block_for_test(
            12, hash,
        ))),
        transaction: Arc::new(create_dummy_transaction(
            12,
            hash,
            Some(0),
            B256::repeat_byte(0xab),
        )),
        log: Arc::new(Log {
            log_index: Some(index),
            ..Default::default()
        }),
        params: params
            .into_iter()
            .map(|(name, value)| DynSolParam {
                name: name.into(),
                value,
            })
            .collect(),
        receipt: None,
        calls: vec![],
    }
}

fn rss_kib() -> Option<i64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find(|line| line.starts_with("VmRSS:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

#[tokio::test]
async fn native_handlers_match_deployed_wasm() {
    let logger = Logger::root(slog::Discard, o!());
    let id = DeploymentHash::new(TARGET_DEPLOYMENT).unwrap();
    let empty = Empty(
        InputSchema::parse_latest(include_str!("native/schema.graphql"), id.clone()).unwrap(),
    );
    let registry = Arc::new(MetricsRegistry::new(logger.clone(), Default::default()));
    let sw = StopwatchMetrics::new(
        logger.clone(),
        id.clone(),
        "test",
        registry.clone(),
        "test".into(),
    );
    let metrics = Arc::new(HostMetrics::new(
        registry.clone(),
        id.as_str(),
        sw.cheap_clone(),
        GasMetrics::new(id.clone(), registry),
    ));
    let exports = Arc::new(HostExports::new(
        id.clone(),
        "base".into(),
        DataSourceDetails {
            api_version: semver::Version::new(0, 0, 7),
            name: "fixture".into(),
            address: vec![0; 20],
            context: Arc::new(None),
            entity_type_access: EntityTypeAccess::Any,
            templates: Arc::new(vec![]),
            causality_region: CausalityRegion::ONCHAIN,
        },
        Arc::new(FileLinkResolver::default()),
        Arc::new(empty.clone()),
    ));
    let ptr = BlockPtr::new(B256::repeat_byte(33).into(), 12);
    let position = include_bytes!("native/QmeoqsF1YGVTpVitSqiC7zQ1L8GqceQ5QviSm8Dp1gG2Ba.wasm");
    let arrakis = include_bytes!("native/Qmaa6uXvHHjA2gAtPYSZSN12iAKd6Ru7tqm4Ju7KoiU1yW.wasm");
    for handler in [
        "handleTransfer",
        "handleSubscription",
        "handleUnsubscription",
        "handleArrakisHookDeployed",
    ] {
        let bytes: &[u8] = if handler == "handleArrakisHookDeployed" {
            arrakis
        } else {
            position
        };
        let module = Arc::new(ValidModule::new(&logger, bytes, None).unwrap());
        for version in [ProofOfIndexingVersion::Legacy, ProofOfIndexingVersion::Fast] {
            let mut results = Vec::new();
            for native in [false, true] {
                let poi = SharedProofOfIndexing::new(12, version);
                let mut state =
                    BlockState::new(empty.clone(), Default::default(), SeqGenerator::new(12));
                let mut elapsed = std::time::Duration::ZERO;
                let count = 32;
                let before = rss_kib();
                for index in 10..10 + count {
                    let trigger = log_event(handler, index);
                    poi.start_handler("ethereum/base");
                    let ctx = MappingContext {
                        logger: logger.clone(),
                        mapping_logger: logger.clone(),
                        block_ptr: ptr.clone(),
                        timestamp: BlockTime::NONE,
                        state,
                        proof_of_indexing: poi.clone(),
                        host_exports: exports.clone(),
                        host_fns: Arc::new(vec![]),
                        debug_fork: None,
                        instrument: false,
                    };
                    let start = std::time::Instant::now();
                    state = if native {
                        native_handlers::process(
                            ctx,
                            handler,
                            trigger.native_event().unwrap(),
                            &metrics,
                        )
                        .await
                        .unwrap()
                        .0
                    } else {
                        WasmInstance::from_valid_module_with_ctx(
                            module.clone(),
                            ctx,
                            metrics.clone(),
                            ExperimentalFeatures {
                                allow_non_deterministic_ipfs: false,
                            },
                        )
                        .await
                        .unwrap()
                        .handle_trigger(TriggerWithHandler::new(
                            Trigger::<Chain>::Onchain(trigger),
                            handler.into(),
                            ptr.clone(),
                            BlockTime::NONE,
                        ))
                        .await
                        .unwrap()
                        .0
                    };
                    elapsed += start.elapsed();
                    assert!(
                        state.deterministic_errors.is_empty(),
                        "{:?}",
                        state.deterministic_errors
                    );
                }
                let delta = before.zip(rss_kib()).map(|(before, after)| after - before);
                eprintln!(
                    "{handler} {version:?} native={native} {} ns/event RSS delta {delta:?} KiB",
                    elapsed.as_nanos() / u128::from(count)
                );
                let mut writes = state
                    .entity_cache
                    .as_modifications(12, &sw)
                    .await
                    .unwrap()
                    .modifications;
                writes.sort_by(|a, b| a.key().cmp(b.key()));
                assert!(!writes.is_empty());
                let mut finisher = ProofOfIndexingFinisher::new(&ptr, &id, &None, version);
                for (region, stream) in poi.into_inner().unwrap().take() {
                    finisher.add_causality_region(&region, &stream.pause(None));
                }
                results.push((writes, finisher.finish()));
            }
            assert_eq!(results[0].0, results[1].0, "{handler} writes");
            assert_eq!(results[0].1, results[1].1, "{handler} PoI");
        }
    }
}
