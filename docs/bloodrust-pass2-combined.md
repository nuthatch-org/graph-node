# Pass 2 combined indexing benchmark

**Measured source revisions.** Candidate `24da678cb` merges Stream 2 (`ce140c998`) into Streams 3 and 4 (`ff58924a8`) and disables timing by default. Pass 1 is `f7a5f122e`. Stock is `b87b4c0c3`.

**Measured artifact.** The candidate is 103,898,488 bytes. GNU readelf reports `x86-64-baseline`. SHA256 is `89798b3c7613d018f1166bc0ca23922221781d013bd1368113bfd1690c76d8ca`.

## Oracle method

[The repository oracle](../scripts/poi_oracle.sh) alternates baseline and candidate on the same Anvil chain, using a fresh database per run. Wall time starts at deployment and ends at the target head. CPU includes process startup. Peak RSS is Linux VmHWM in KiB. A stall means wall time over 45 seconds, following [Pass 1](bloodrust-pass1-baseline.md). The default workload uses 5,000 blocks with 20 transfers each.

**Inferred limitation.** The [mapping](../scripts/poi_oracle/mapping.ts) saves accounts, stats and transfers without explicit removals. The oracle checks end-to-end equivalence on this workload. It cannot establish a speedup for deletion-heavy subgraphs.

## Stage timing smoke test

**Measured.** With `BLOCKS=1100 RUNS=1 GRAPH_STAGE_TIMING_BLOCKS=1000`, the candidate matched the saved Streams 3 and 4 binary on all seven checks. Both logs had zero ERRO lines. This run took place under load and is excluded from performance results.

```text
Dec 29 02:09:17.260 INFO Stage timing, poi: 29.45ms (0.17%), store_write: 2415.14ms (14.05%), entity_cache: 281.01ms (1.64%), eth_call: 0.00ms (0.00%), store_read: 2042.45ms (11.89%), wasm: 11849.51ms (68.95%), triggers: 488.17ms (2.84%), triggers_per_sec: 1163.82, blocks_per_sec: 58.19, wall_ms: 17184, blocks: 2..1001, deployment_id: 1, runner_index: 0, sgd: 1, subgraph_id: QmeqNMFfSLWj3yw9YBqvv4MVYy6s9Nxqm5y8niqTVbj1Dg, component: SubgraphInstanceManager
```

## Quickstart for pops.one and other indexers

**Inferred deployment procedure.** Allow about five minutes for a staged swap with a prebuilt binary and oracle prerequisites already installed. Build time and production catch-up are excluded. This example assumes a Linux x86_64 systemd service named `graph-node` using a regular executable at `/usr/local/bin/graph-node`. Check the service path first. Keep your existing arguments, database, RPC and IPFS settings. Use a disposable local Postgres and IPFS for the oracle, never the live indexer database.

**Measured build command** from the repository root

```bash
cargo build --release --locked -p graph-node --bin graph-node
```

**Inferred preflight.** For the measured artifact, compare against the SHA256 below. Independently built executables may differ. Use a trusted build checksum for those. Set the oracle's PG variables, IPFS_URL and NODE_MODULES as described in [the oracle](../scripts/poi_oracle.sh). Have Foundry, solc 0.8.28, graph-cli and graph-ts installed.

```bash
set -eu
bin=/usr/local/bin/graph-node
candidate="${CARGO_TARGET_DIR:-$PWD/target}/release/graph-node"
echo "89798b3c7613d018f1166bc0ca23922221781d013bd1368113bfd1690c76d8ca  $candidate" | sha256sum -c -
ldd "$candidate"
OUT=$(mktemp -d)
mkdir -p "$OUT/contract"
touch "$OUT/contract/foundry.toml"
OUT="$OUT" RUNS=1 STOCK_BIN="$bin" BLOOD_BIN="$candidate" \
  GRAPH_STAGE_TIMING_BLOCKS=1000 bash scripts/poi_oracle.sh
grep -m1 'Stage timing' "$OUT/blood-1/graph-node.log"
```

Continue only after all seven checks pass and all libraries resolve. Save the original once and replace the executable atomically.

```bash
test ! -e "$bin.stock"
sudo cp -p "$bin" "$bin.stock"
sudo install -m 755 "$candidate" "$bin.next"
sudo mv -T "$bin.next" "$bin"
sudo systemctl restart graph-node
```

**Inferred rollback** in one command, using the same database

```bash
sudo mv -T /usr/local/bin/graph-node.stock /usr/local/bin/graph-node && sudo systemctl restart graph-node
```

**Measured from source.** ABI and PoI changes apply automatically. Unset, invalid or zero `GRAPH_STAGE_TIMING_BLOCKS` disables timing. Set it to `1000` in the service environment and restart for ongoing samples. Read them with `journalctl -u graph-node -g 'Stage timing' -n 5`. Leave `GRAPH_NATIVE_HANDLERS` unset. This branch has no native handler switch or implementation.

**Inferred compatibility.** The diff adds no migrations or schema changes relative to the base. Use the matching upstream version for rollback. The build uses the default release target without host-specific CPU flags. Check shared library compatibility before moving it to another host. Cross-host execution and a live rollback were not tested.
