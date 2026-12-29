# Pass 3 | Native handlers for uniswap-v4-base-3

## Five-minute canary setup for pops.one and other indexers

**Inferred operating procedure.** Start with a Linux x86_64 canary on the same
Graph Node revision and schema as stock, with its own database. Keep a stock
reference indexing Base. Budget extra time for sync. These commands assume
systemd runs /usr/local/bin/graph-node, the candidate is ./graph-node and
you have its independently trusted SHA256. Run in Bash.

```bash
set -eu
read -rp 'Expected SHA256: ' sha
printf '%s  graph-node\n' "$sha" | sha256sum --check -
bin=/usr/local/bin/graph-node
test ! -e "$bin.stock"
sudo cp -p "$bin" "$bin.stock"
sudo install -m755 ./graph-node "$bin.new"
sudo mv "$bin.new" "$bin"
id=Qmbsc6XQWbiv4DfLVfaNciScqYLyDWUYjWzrFBbzzmRsMB
drop=/etc/systemd/system/graph-node.service.d/90-bloodrust.conf
sudo mkdir -p "$(dirname "$drop")"
test ! -e "$drop"
printf '[Service]\nEnvironment=GRAPH_NATIVE_HANDLERS=%s\nEnvironment=GRAPH_STAGE_TIMING_BLOCKS=1000\n' "$id" | sudo tee "$drop"
sudo systemctl daemon-reload && sudo systemctl restart graph-node
sudo journalctl -u graph-node -n 5000 --no-pager | grep 'Stage timing' || true
```

Compare a finalized Base block processed **after** the swap by both nodes.
Use their private status endpoints, with the same block hash and no indexer
argument. Stop on errors, absent proofs or disagreement.

```bash
read -rp 'Stock status URL including /graphql: ' stock
read -rp 'Finalized Base block number and 0x hash: ' n hash
poi() {
  curl -fsS -H 'Content-Type: application/json' --data "$(jq -nc \
    --arg id "$id" --argjson n "$n" --arg h "$hash" \
    '{query:"query($id:String!,$n:Int!,$h:Bytes!){proofOfIndexing(subgraph:$id,blockNumber:$n,blockHash:$h)}",variables:{id:$id,n:$n,h:$h}}')" "$1" |
    jq -er 'select(.errors == null) | .data.proofOfIndexing | strings | select(length > 2)'
}
a=$(poi "$stock")
b=$(poi http://localhost:8030/graphql)
test "$a" = "$b" && echo 'PoI matches'
```

Rollback in one command from the same shell (restores the binary and flags,
does not rewind any blocks). If proofs differ, isolate the canary for replay.

```bash
sudo mv "$bin.stock" "$bin" && sudo rm "$drop" && sudo systemctl daemon-reload && sudo systemctl restart graph-node
```

## Dispatch boundary

**Measured by source inspection.** Both variables default off. Set
GRAPH_NATIVE_HANDLERS to the exact deployment above or 1. Neither selects
any other deployment. GRAPH_STAGE_TIMING_BLOCKS=1000 logs one window per
1,000 processed blocks. wasm_inclusive includes native execution, store
reads and RPC time. It does not isolate RPC latency. Existing general runtime
optimizations remain enabled without flags.

The deployed PositionManager exports handleTransfer, handleSubscription
and handleUnsubscription. ArrakisHookFactory exports handleArrakisHookDeployed.
These are the manifest names for the four requested operations. Only decoded
Ethereum logs without a receipt or declared calls qualify. Debug forks,
instrumentation and unsupported triggers stay on Wasm. Native errors propagate
without replaying partially written operations. Gas covers host calls only.

All PoolManager events use Wasm. handleInitialize can fetch ERC20 metadata
(symbol, name, decimals and total supply). handleSwap and handleModifyLiquidity
can call AggregatorHook.try_pseudoTotalValueLocked for configured stable pools.
The hook decision depends on stored pool state. Non-hook paths also remain
on Wasm because the pricing, rounding, tick and interval writes have no
verified native equivalent. No speculative reads or additional RPCs are made.

## Reproduction

```bash
cargo test -p graph-runtime-wasm --lib native_handlers
cargo test -p graph-chain-ethereum --test native_handlers -- --nocapture
cargo fmt --all -- --check
cargo build --release --bin graph-node
```

## Fast to sync

**Measured** with `cargo test --release -p graph-chain-ethereum --test native_handlers -- --nocapture`
on Linux x86_64. One run, arithmetic mean ns/event for 32 synthetic logs per
cell, using the manifest's Wasm files and schema in chain/ethereum/tests/native.
Each pair starts with an empty store and repeats writes within one block.
The fixture includes zero and maximum uint256 IDs and changing owners.
It compares sorted final entity modifications including VIDs and the complete
32-byte PoI digest. All eight comparisons passed. Position IDs are decimal.

| Handler | Legacy Wasm | Legacy native | Fast Wasm | Fast native |
|---|---:|---:|---:|---:|
| Transfer | 995356 | 367601 | 625270 | 22412 |
| Subscription | 885496 | 274478 | 964674 | 23985 |
| Unsubscription | 1398607 | 415952 | 994455 | 23739 |
| ArrakisHookDeployed | 394892 | 179623 | 190013 | 10312 |

The timer includes Wasm instantiation and trigger conversion or native log
conversion, handler execution, cache operations and PoI event recording.
It excludes module compilation, queueing, final digest computation, PostgreSQL,
RPC and block ingestion. Wasm ran first. No production sync rate or live
chain parity was measured.

## Lightweight to keep

**Measured** Linux VmRSS change across each 32-event batch was +828 KiB
for Legacy Wasm Transfer, +4 KiB for Legacy native Subscription and 0 KiB
for the other 14 batches. These are endpoint differences in one process
with allocator reuse, not peaks or allocation counts. No allocation profiler
was used. The runtime still compiles the fallback module.

**Inferred** from the unchanged schema, cache and persistence paths, switching
engines requires no migrations, additional tables or persistent indexes.
No physical database size comparison was run.

## Fast to serve

**Measured** the same writes were ready for persistence after each pair of
batches. **Inferred** faster mapping execution can bring a block to the
writer sooner when mapping is the bottleneck. Query visibility still depends
on commit and replication. The GraphQL path is unchanged. Query latency,
replica lag and time until a live block is queryable were not measured.

**Measured by inspection** the release profile uses opt-level 3 and thin LTO
without a target-cpu=native override. Build on a compatible Linux distribution
without host-specific RUSTFLAGS. Dynamic library and glibc compatibility
still apply. No cross-host execution or live rollback was tested.
