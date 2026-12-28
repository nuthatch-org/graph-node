//! Opt-in native handlers for the deployed Uniswap v4 Base subgraph.
//!
//! Entity operations go through `HostExports`, so native and WASM execution share
//! schema checks, entity-cache behavior, metrics, and proof-of-indexing events.

use std::{collections::HashMap, sync::Arc};

use graph::{
    blockchain::BlockTime,
    components::{store::GetScope, subgraph::SharedProofOfIndexing},
    data::{store::Value, value::Word},
    prelude::{BigInt, BlockState, DeploymentHash, Entity, Logger},
    prelude::{HostMetrics, StopwatchMetrics},
    runtime::gas::{Gas, GasCounter},
};

use crate::host_exports::HostExports;
use graph::data::store::scalar::Bytes;

pub const TARGET_DEPLOYMENT: &str = "Qmbsc6XQWbiv4DfLVfaNciScqYLyDWUYjWzrFBbzzmRsMB";
pub const ENV_VAR: &str = "GRAPH_NATIVE_HANDLERS";

#[derive(Clone, Debug, PartialEq)]
pub struct NativeEvent {
    pub params: HashMap<String, Value>,
    pub transaction_hash: String,
    pub transaction_from: Bytes,
    pub gas_price: BigInt,
    pub block_number: i64,
    pub block_timestamp: i64,
    pub log_index: u64,
}

impl NativeEvent {
    fn param(&self, name: &str) -> anyhow::Result<&Value> {
        self.params
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("missing native event parameter `{name}`"))
    }

    fn bigint(&self, name: &str) -> anyhow::Result<BigInt> {
        match self.param(name)? {
            Value::BigInt(value) => Ok(value.clone()),
            value => Err(anyhow::anyhow!(
                "event parameter `{name}` is not a BigInt: {value:?}"
            )),
        }
    }

    fn bytes(&self, name: &str) -> anyhow::Result<Bytes> {
        match self.param(name)? {
            Value::Bytes(value) => Ok(value.clone()),
            value => Err(anyhow::anyhow!(
                "event parameter `{name}` is not Bytes: {value:?}"
            )),
        }
    }

    fn event_id(&self) -> String {
        format!("{}-{}", self.transaction_hash, self.log_index)
    }

    fn timestamp(&self) -> BigInt {
        BigInt::from(self.block_timestamp)
    }
}

pub(crate) fn enabled(deployment: &DeploymentHash, selection: Option<&str>) -> bool {
    deployment.as_str() == TARGET_DEPLOYMENT
        && selection.is_some_and(|s| {
            s.split(',')
                .map(str::trim)
                .any(|v| matches!(v, "1" | TARGET_DEPLOYMENT))
        })
}

pub fn supports(handler: &str) -> bool {
    matches!(
        handler,
        "handleTransfer"
            | "handleSubscription"
            | "handleUnsubscription"
            | "handleArrakisHookDeployed"
    )
}

fn position_id(token_id: &BigInt) -> String {
    let (sign, bytes) = token_id.to_bytes_be();
    if sign != graph::prelude::BigIntSign::Plus {
        return "0x0".to_string();
    }
    format!("0x{}", hex::encode(bytes).trim_start_matches('0'))
}

fn fields<const N: usize>(fields: [(&str, Value); N]) -> HashMap<Word, Value> {
    fields
        .into_iter()
        .map(|(name, value)| (Word::from(name), value))
        .collect()
}

struct Context<'a> {
    exports: &'a HostExports,
    logger: &'a Logger,
    state: &'a mut BlockState,
    poi: &'a SharedProofOfIndexing,
    block_time: BlockTime,
    stopwatch: &'a StopwatchMetrics,
    gas: GasCounter,
}

impl Context<'_> {
    async fn get(&mut self, entity_type: &str, id: &str) -> anyhow::Result<Option<Arc<Entity>>> {
        self.exports
            .store_get(self.state, entity_type, id, &self.gas, GetScope::Store)
            .await
    }

    async fn set(
        &mut self,
        entity_type: &str,
        id: &str,
        data: HashMap<Word, Value>,
    ) -> anyhow::Result<()> {
        self.exports
            .store_set(
                self.logger,
                self.state,
                self.poi,
                self.block_time,
                entity_type.to_string(),
                id.to_string(),
                data,
                self.stopwatch,
                &self.gas,
            )
            .await?;
        Ok(())
    }

    async fn load_transaction(&mut self, event: &NativeEvent) -> anyhow::Result<()> {
        self.get("Transaction", &event.transaction_hash).await?;
        self.set(
            "Transaction",
            &event.transaction_hash,
            fields([
                ("id", Value::String(event.transaction_hash.clone())),
                (
                    "blockNumber",
                    Value::BigInt(BigInt::from(event.block_number)),
                ),
                ("timestamp", Value::BigInt(event.timestamp())),
                ("gasUsed", Value::BigInt(BigInt::from(0))),
                ("gasPrice", Value::BigInt(event.gas_price.clone())),
            ]),
        )
        .await
    }
}

pub async fn process(
    mapping: crate::MappingContext,
    handler: &str,
    event: NativeEvent,
    metrics: &HostMetrics,
) -> Result<(BlockState, Gas), graph::components::subgraph::MappingError> {
    let mut state = mapping.state;
    state.enter_handler();
    let mut ctx = Context {
        exports: &mapping.host_exports,
        logger: &mapping.logger,
        state: &mut state,
        poi: &mapping.proof_of_indexing,
        block_time: mapping.timestamp,
        stopwatch: &metrics.stopwatch,
        gas: GasCounter::new(metrics.gas_metrics.clone()),
    };
    let result = match handler {
        "handleTransfer" => transfer(&mut ctx, &event).await,
        "handleSubscription" => subscription(&mut ctx, &event, true).await,
        "handleUnsubscription" => subscription(&mut ctx, &event, false).await,
        "handleArrakisHookDeployed" => arrakis(&mut ctx, &event).await,
        _ => Err(anyhow::anyhow!("unsupported native handler `{handler}`")),
    };
    result.map_err(graph::components::subgraph::MappingError::Unknown)?;
    let gas = ctx.gas.get();
    state.exit_handler();
    Ok((state, gas))
}

async fn transfer(ctx: &mut Context<'_>, event: &NativeEvent) -> anyhow::Result<()> {
    let token_id = event.bigint("id")?;
    let position_id = position_id(&token_id);
    let to = event.bytes("to")?;
    let from = event.bytes("from")?;
    let mut position = match ctx.get("Position", &position_id).await? {
        Some(entity) => entity
            .sorted_ref()
            .into_iter()
            .map(|(k, v)| (Word::from(k), v.clone()))
            .collect(),
        None => fields([
            ("id", Value::String(position_id.clone())),
            ("tokenId", Value::BigInt(token_id.clone())),
            ("origin", Value::String(event.transaction_from.to_string())),
            ("createdAtTimestamp", Value::BigInt(event.timestamp())),
        ]),
    };
    position.insert(Word::from("owner"), Value::String(to.to_string()));
    ctx.load_transaction(event).await?;
    ctx.set("Position", &position_id, position).await?;
    ctx.set(
        "Transfer",
        &event.event_id(),
        fields([
            ("id", Value::String(event.event_id())),
            ("tokenId", Value::BigInt(token_id)),
            ("from", Value::String(from.to_string())),
            ("to", Value::String(to.to_string())),
            ("origin", Value::String(event.transaction_from.to_string())),
            ("transaction", Value::String(event.transaction_hash.clone())),
            ("logIndex", Value::BigInt(BigInt::from(event.log_index))),
            ("timestamp", Value::BigInt(event.timestamp())),
            ("position", Value::String(position_id)),
        ]),
    )
    .await
}

async fn subscription(
    ctx: &mut Context<'_>,
    event: &NativeEvent,
    subscribe: bool,
) -> anyhow::Result<()> {
    let token_id = event.bigint("tokenId")?;
    let subscriber = event.bytes("subscriber")?;
    let entity_type = if subscribe {
        "Subscribe"
    } else {
        "Unsubscribe"
    };
    ctx.load_transaction(event).await?;
    ctx.set(
        entity_type,
        &event.event_id(),
        fields([
            ("id", Value::String(event.event_id())),
            ("tokenId", Value::BigInt(token_id.clone())),
            ("address", Value::String(subscriber.to_string())),
            ("origin", Value::String(event.transaction_from.to_string())),
            ("transaction", Value::String(event.transaction_hash.clone())),
            ("logIndex", Value::BigInt(BigInt::from(event.log_index))),
            ("timestamp", Value::BigInt(event.timestamp())),
            ("position", Value::String(position_id(&token_id))),
        ]),
    )
    .await
}

async fn arrakis(ctx: &mut Context<'_>, event: &NativeEvent) -> anyhow::Result<()> {
    let hook = event.bytes("hook")?.to_string();
    ctx.set(
        "ArrakisHook",
        &hook,
        fields([
            ("id", Value::String(hook.clone())),
            ("module", event.param("module")?.clone()),
            ("salt", event.param("salt")?.clone()),
            ("createdAtTimestamp", Value::BigInt(event.timestamp())),
            (
                "createdAtBlockNumber",
                Value::BigInt(BigInt::from(event.block_number)),
            ),
        ]),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn opt_in_is_exact_and_off_by_default() {
        let deployment = DeploymentHash::new(TARGET_DEPLOYMENT).unwrap();
        assert!(!enabled(&deployment, None));
        assert!(!enabled(&deployment, Some("0")));
        assert!(!enabled(&deployment, Some("QmOther")));
        assert!(enabled(&deployment, Some(TARGET_DEPLOYMENT)));
        assert!(enabled(&deployment, Some("1")));
        assert!(!enabled(
            &DeploymentHash::new("QmOther").unwrap(),
            Some("1")
        ));
    }

    #[test]
    fn position_ids_match_assembly_script_hex() {
        assert_eq!(position_id(&BigInt::from(0)), "0x0");
        assert_eq!(position_id(&BigInt::from(15)), "0xf");
        assert_eq!(position_id(&BigInt::from(256)), "0x100");
        assert_eq!(
            position_id(&BigInt::from_str("12345678901234567890").unwrap()),
            "0xab54a98ceb1f0ad2"
        );
    }
}
