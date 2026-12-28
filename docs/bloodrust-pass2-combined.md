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

## Release binaries

**Measured.** The stock and combined binaries matched the saved build
hashes. Pass 1 was compiled from a fresh archive with all local Rust
sources refreshed to prevent Cargo from reusing newer Pass 2 objects.
The build command was `cargo build --release --locked -p graph-node --bin graph-node`.
The combined binary reports revision 8a2391403 and x86-64-baseline in
its ELF notes. All shared libraries resolved on this host. These checks
do not establish compatibility with every Linux distribution.

| Build | Bytes | SHA256 |
| --- | ---: | --- |
| Stock b87b4c0c3 | 99234848 | `78511f44fdb92edcb0426a672d865260001a4c14b70fd6ede3fa8c73a113a177` |
| Pass 1 f7a5f122e | 103999696 | `3b6ce540d78a7428906ead3520ab4f585442adbb1c1063eff6847a6bec033a76` |
| Pass 2 8a2391403 | 103851992 | `2562cbf0c3a7a9b01da847da0cc756cb4026671c74749afcee4ce82c9e07fabf` |

## Shared-host oracle measurements

**Measured.** Each `RUNS=3 bash scripts/poi_oracle.sh` comparison used
prebuilt binaries, a fresh Anvil chain, 5,000 blocks, 100,000 Transfer
logs, local PostgreSQL 17.12 and offline Kubo. Timing instrumentation was
unset. Each row lists runs in order. CPU is process time and RSS is
VmHWM. The Pass 1 report's stall threshold counts wall times over 45 s.
That threshold alone cannot identify allocator stalls under load.

**Inferred.** This shared 32-CPU host was busy. The comparisons cannot
isolate the clamp change or establish a quiet-host speedup. Compare hashes
within each chain. The seventh oracle check counts errors and has no MD5.

### Stock versus Pass 2

**Measured.** One-minute load average rose from 18.25 to 22.75.
All six runs matched on 7/7 checks.

| Build | Wall s | CPU s | Peak RSS KiB | Stalls |
| --- | --- | --- | --- | ---: |
| Stock | 101.55, 81.93, 86.53 | 113.92, 92.71, 94.23 | 120348, 123928, 125788 | 3/3 |
| Pass 2 | 59.20, 59.22, 73.86 | 63.76, 62.91, 74.69 | 133744, 132224, 136900 | 3/3 |

| Check | Stock and Pass 2 |
| --- | --- |
| Live PoI | `488da28b1d9158b76b9fcbe082b875b1` |
| PoI version rows | `3acf6bcc3791c9f1712f37c6678963fe` |
| PoI vids | `0f591c041f18aca62922eedcbb37cc94` |
| Entities | `2bc172e651fee5bb3a77ea4de742c415` |
| Entity count | `d2241270d3b2a7924bc10d215333d03a` |
| Head | `163339c1e533f6563cb32003c882dc4b` |
| Error rows and ERRO lines | 0 |

### Pass 1 versus Pass 2

**Measured.** One-minute load average fell from 22.75 to 17.72.
All six runs matched on 7/7 checks. Median wall time fell from 24.91 s
to 20.20 s, but the third Pass 2 run took 60.13 s.

| Build | Wall s | CPU s | Peak RSS KiB | Stalls |
| --- | --- | --- | --- | ---: |
| Pass 1 | 30.88, 24.72, 24.91 | 34.62, 28.02, 26.87 | 132676, 133540, 135328 | 0/3 |
| Pass 2 | 20.06, 20.20, 60.13 | 22.75, 22.62, 62.48 | 134880, 135408, 132628 | 1/3 |

| Check | Pass 1 and Pass 2 |
| --- | --- |
| Live PoI | `488da28b1d9158b76b9fcbe082b875b1` |
| PoI version rows | `3acf6bcc3791c9f1712f37c6678963fe` |
| PoI vids | `0f591c041f18aca62922eedcbb37cc94` |
| Entities | `2bc172e651fee5bb3a77ea4de742c415` |
| Entity count | `d2241270d3b2a7924bc10d215333d03a` |
| Head | `56e4d90abc493f93708835f57c7c7137` |
| Error rows and ERRO lines | 0 |
