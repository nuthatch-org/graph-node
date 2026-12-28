//! Opt-in native handlers for the deployed Uniswap v4 Base subgraph.
//!
//! Entity operations go through `HostExports`, so native and WASM execution share
//! schema checks, entity-cache behavior, metrics, and proof-of-indexing events.

use std::{collections::HashMap, env, str::FromStr, sync::Arc};

use graph::{
    blockchain::BlockTime,
    components::{store::GetScope, subgraph::SharedProofOfIndexing},
    data::{store::Value, value::Word},
    prelude::{BigInt, BlockState, Bytes, DeploymentHash, Entity, Logger},
    runtime::gas::GasCounter,
    slog,
};

use crate::host_exports::HostExports;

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

pub fn enabled(deployment: &DeploymentHash) -> bool {
    let Ok(selection) = env::var(ENV_VAR) else {
        return false;
    };
    selection.trim() == "1"
        || selection
            .split(',')
            .map(str::trim)
            .any(|selected| selected == deployment.to_string())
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
    if sign == graph::prelude::BigIntSign::Minus || bytes.is_empty() {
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
    gas: GasCounter,
}

impl Context<'_> {
    async fn get(&mut self, entity_type: &str, id: &str) -> anyhow::Result<Option<Arc<Entity>>> {
        self.exports
            .store_get(
                self.state,
                entity_type.to_string(),
                id.to_string(),
                &self.gas,
                GetScope::Store,
            )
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
                &self.exports_stopwatch(),
                &self.gas,
            )
            .await?;
        Ok(())
    }

    fn exports_stopwatch(&self) -> graph::prelude::StopwatchMetrics {
        // Replaced by the caller's host stopwatch in `process`.
        self.exports.native_stopwatch()
    }

    async fn load_transaction(&mut self, event: &NativeEvent) -> anyhow::Result<()> {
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
    exports: &HostExports,
    logger: &Logger,
    mut state: BlockState,
    poi: SharedProofOfIndexing,
    handler: &str,
    event: NativeEvent,
    block_time: BlockTime,
    gas_metrics: graph::prelude::GasMetrics,
) -> Result<BlockState, graph::components::subgraph::MappingError> {
    state.enter_handler();
    let gas = GasCounter::new(gas_metrics);
    let mut ctx = Context {
        exports,
        logger,
        state: &mut state,
        poi: &poi,
        block_time,
        gas,
    };
    let result = match handler {
        "handleTransfer" => transfer(&mut ctx, &event).await,
        "handleSubscription" => subscription(&mut ctx, &event, true).await,
        "handleUnsubscription" => subscription(&mut ctx, &event, false).await,
        "handleArrakisHookDeployed" => arrakis(&mut ctx, &event).await,
        _ => Err(anyhow::anyhow!("unsupported native handler `{handler}`")),
    };
    result.map_err(graph::components::subgraph::MappingError::Unknown)?;
    state.exit_handler();
    Ok(state)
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
            ("origin", Value::Bytes(event.transaction_from.clone())),
            ("createdAtTimestamp", Value::BigInt(event.timestamp())),
        ]),
    };
    position.insert(Word::from("owner"), Value::Bytes(to.clone()));
    ctx.load_transaction(event).await?;
    ctx.set("Position", &position_id, position).await?;
    ctx.set(
        "Transfer",
        &event.event_id(),
        fields([
            ("id", Value::String(event.event_id())),
            ("tokenId", Value::BigInt(token_id)),
            ("from", Value::Bytes(from)),
            ("to", Value::Bytes(to)),
            ("origin", Value::Bytes(event.transaction_from.clone())),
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
            ("address", Value::Bytes(subscriber)),
            ("origin", Value::Bytes(event.transaction_from.clone())),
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
            ("id", Value::String(hook)),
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

    #[test]
    fn opt_in_is_exact_and_off_by_default() {
        let deployment = DeploymentHash::new(TARGET_DEPLOYMENT).unwrap();
        unsafe { env::remove_var(ENV_VAR) };
        assert!(!enabled(&deployment));
        unsafe { env::set_var(ENV_VAR, "QmOther") };
        assert!(!enabled(&deployment));
        unsafe { env::set_var(ENV_VAR, format!("QmOther,{TARGET_DEPLOYMENT}")) };
        assert!(enabled(&deployment));
        unsafe { env::set_var(ENV_VAR, "1") };
        assert!(enabled(&deployment));
        unsafe { env::remove_var(ENV_VAR) };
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
