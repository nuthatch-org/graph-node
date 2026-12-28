# Combined Pass 2 for Graph indexers

## Five-minute swap with prebuilt binaries

For pops.one and other Linux x86_64 operators using systemd, stage the
candidate as ./graph-node and obtain its expected SHA256 independently
from your build or release channel. Adjust the binary path and unit if
needed. Run on a canary with the same upstream revision and existing
configuration. Allow additional time for syncing and parity checks.

```bash
set -eu
bin=/usr/local/bin/graph-node
unit=graph-node.service
read -r -p 'Expected SHA256: ' sha
printf '%s  ./graph-node\n' "$sha" | sha256sum -c -
ldd ./graph-node
./graph-node --version
sudo test ! -e "$bin.stock"
sudo cp -p "$bin" "$bin.stock"
sudo install -m755 ./graph-node "$bin.new"
sudo mv "$bin.new" "$bin"
sudo systemctl restart "$unit"
```

Measured from source and diff against stock b87b4c0c3, the default release
profile adds no host-specific CPU flags and this patch adds no migration.
ABI, scalar, PoI and clamp optimizations run automatically. Stage timing
is off by default. Leave GRAPH_NATIVE_HANDLERS unset. This branch has no
native handler switch. Inferred compatibility requires matching Linux
shared libraries and an upstream-compatible database.

Compare a synced stock node and the canary for the same deployment,
finalized block hash, block number and indexer address. Set STOCK and
CANARY to their index-node GraphQL URLs and DEPLOYMENT, HASH, NUMBER
and INDEXER to the common inputs.

```bash
query="{proofOfIndexing(subgraph:\"$DEPLOYMENT\",blockNumber:$NUMBER,blockHash:\"$HASH\",indexer:\"$INDEXER\")}"
proof() {
  curl -fsS -H 'Content-Type: application/json' --data "$(jq -nc --arg query "$query" '{query:$query}')" "$1" |
    jq -er 'select(.errors == null) | .data.proofOfIndexing | strings | select(length > 0)'
}
stock=$(proof "$STOCK")
candidate=$(proof "$CANARY")
test "$stock" = "$candidate" || { echo "PoI mismatch" >&2; exit 1; }
echo "PoI match"
```

For a temporary timing sample, run the following and wait for enough
new blocks. Remove the runtime override before rolling back.

```bash
override=/run/systemd/system/$unit.d/stage-timing.conf
sudo mkdir -p "$(dirname "$override")"
printf '[Service]\nEnvironment=GRAPH_STAGE_TIMING_BLOCKS=1000\n' | sudo tee "$override"
sudo systemctl daemon-reload && sudo systemctl restart "$unit"
sudo journalctl -u "$unit" -g 'Stage timing' -n 3
sudo rm -f "$override" && sudo systemctl daemon-reload && sudo systemctl restart "$unit"
```

Rollback in the same shell

```bash
sudo mv "$bin.stock" "$bin" && sudo systemctl restart "$unit"
```

## Oracle evidence

Measured in the earlier Stream 2 experiment (d5a02c7de), median Account
clamp calls fell from 3,415 to 14 and median server execution time fell
from 1,560 to 702 ms before network latency. That experiment used a
shared host. It does not measure the combined binary.

## Stage timing smoke test

**Measured.** A separate 1,200-block run with
`GRAPH_STAGE_TIMING_BLOCKS=1000` passed 7/7 checks with zero ERRO lines
and zero subgraph errors. The contract did not require an eth_call.

```text
Dec 28 23:28:15.262 INFO Stage timing, poi: 19.20ms (0.20%), store_write: 1484.96ms (15.70%), entity_cache: 186.28ms (1.97%), eth_call: 0.00ms (0.00%), store_read: 1283.33ms (13.57%), wasm: 6200.14ms (65.55%), triggers: 240.90ms (2.55%), triggers_per_sec: 2114.38, blocks_per_sec: 105.72, wall_ms: 9459, blocks: 2..1001, deployment_id: 1, runner_index: 0, sgd: 1, subgraph_id: QmTJQBWeaTnkVcopLiaMWdD4s8NqQybDtwGYQo7YDSfsmZ, component: SubgraphInstanceManager
```
