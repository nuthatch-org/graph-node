# Pass 2 combined indexing benchmark

**Measured source revisions.** Candidate `24da678cb` merges Stream 2 (`ce140c998`) into Streams 3 and 4 (`ff58924a8`) and disables timing by default. Pass 1 is `f7a5f122e`. Stock is `b87b4c0c3`.

**Measured artifact.** The candidate is 103,898,488 bytes. GNU readelf reports `x86-64-baseline`. SHA256 is `89798b3c7613d018f1166bc0ca23922221781d013bd1368113bfd1690c76d8ca`.

## Oracle method

[The repository oracle](../scripts/poi_oracle.sh) alternates baseline and candidate on the same Anvil chain, using a fresh database per run. Wall time starts at deployment and ends at the target head. CPU includes process startup. Peak RSS is Linux VmHWM in KiB. A stall means wall time over 45 seconds, following [Pass 1](bloodrust-pass1-baseline.md). The default workload uses 5,000 blocks with 20 transfers each.

**Inferred limitation.** The [mapping](../scripts/poi_oracle/mapping.ts) saves accounts, stats and transfers without explicit removals. The oracle checks end-to-end equivalence on this workload. It cannot establish a speedup for deletion-heavy subgraphs.

## Measured comparisons

**Decision.** Stream 2 was removed in `a6f091512`. The quiet S34 repeat had only this job running in tpq. Median candidate wall time exceeded S34 by 0.09 s (20.01 vs 19.92). The initial comparison favored the candidate, but host load rose during that baseline. The strict gate required no regression. **Inferred:** the difference is too small to attribute to batching alone. The fallback keeps the opt-in timing correction. It otherwise matches S34 in source.

**Measured.** S34 means Streams 3 and 4. P1 means Pass 1. Candidate means the rejected integration. Archive rows come from the earlier stock-vs-combined oracle log. Each row has three runs. Parentheses give minimum to maximum. The initial P1 baseline exceeded the stall threshold once. The repeated P1 comparison overlapped the fallback build and is included for parity only.

| Series | Binary | Wall samples (s) | Wall median (s) | CPU median (s) | Peak RSS median (KiB) | Stalls |
|---|---|---|---|---|---|---|
| Archive | Stock | 27.87, 28.26, 28.91 | 28.26 (27.87 to 28.91) | 33.34 (33.20 to 34.15) | 122332 (121876 to 124312) | 0 |
| Archive | S34 | 20.20, 20.09, 19.56 | 20.09 (19.56 to 20.20) | 22.60 (22.30 to 22.86) | 137304 (134484 to 138296) | 0 |
| Initial S34 | S34 | 38.49, 20.15, 20.08 | 20.15 (20.08 to 38.49) | 23.03 (22.69 to 23.90) | 137980 (132388 to 139792) | 0 |
| Initial S34 | Candidate | 19.62, 19.59, 20.00 | 19.62 (19.59 to 20.00) | 22.42 (22.29 to 22.55) | 131032 (125448 to 134280) | 0 |
| Initial P1 | Pass 1 | 21.84, 48.01, 22.83 | 22.83 (21.84 to 48.01) | 25.97 (24.74 to 53.16) | 133952 (132660 to 135568) | 1 |
| Initial P1 | Candidate | 21.53, 23.47, 20.28 | 21.53 (20.28 to 23.47) | 24.28 (23.08 to 26.46) | 130956 (130808 to 133068) | 0 |
| Repeat S34 | S34 | 30.87, 19.92, 19.55 | 19.92 (19.55 to 30.87) | 22.85 (22.30 to 33.82) | 134192 (133240 to 134292) | 0 |
| Repeat S34 | Candidate | 19.72, 20.01, 21.48 | 20.01 (19.72 to 21.48) | 22.41 (22.25 to 22.62) | 133348 (128900 to 136456) | 0 |
| Repeat P1 | Pass 1 | 21.29, 45.79, 68.89 | 45.79 (21.29 to 68.89) | 50.31 (23.86 to 62.29) | 137528 (132320 to 137884) | 2 |
| Repeat P1 | Candidate | 22.03, 70.31, 20.50 | 22.03 (20.50 to 70.31) | 24.67 (23.31 to 66.94) | 132756 (131228 to 133324) | 1 |

| Binary | Measured bytes |
|---|---:|
| Stock | 99234848 |
| Pass 1 | 103999696 |
| S34 | 103856664 |
| Candidate | 103898488 |

**Measured parity.** All listed series passed 7/7. The oracle compares every run within its series. Check 7 counts errors directly and has no MD5. Check 6 includes the chain head, which changes between Anvil launches.

| Check | MD5 or count |
|---|---|
| Live PoI | `488da28b1d9158b76b9fcbe082b875b1` |
| PoI versions | `3acf6bcc3791c9f1712f37c6678963fe` |
| PoI vids | `0f591c041f18aca62922eedcbb37cc94` |
| Entity tables | `2bc172e651fee5bb3a77ea4de742c415` |
| Entity count | `d2241270d3b2a7924bc10d215333d03a` |
| Errors | 0 |

| Series | Head MD5 | Load averages at start and end (1, 5, 15 minutes) |
|---|---|---|
| Archive | `56800986f06cd62753788bce05c0b596` | Unavailable |
| Initial S34 | `d3b8ffbe6c465b3ee8010d8b383cdb60` | 3.87, 13.32, 15.70 to 3.72, 10.05, 14.12 |
| Initial P1 | `0e62a494175e0da086419265a2ae24a3` | 3.50, 9.90, 14.05 to 7.38, 8.68, 12.76 |
| Repeat S34 | `166c7fae0feba47ca00557a487599242` | 6.93, 8.54, 12.67 to 2.37, 5.83, 10.98 |
| Repeat P1 | `6eafc88f7c41dacba937871111fa6c96` | 2.37, 5.83, 10.98 to 17.90, 14.86, 13.27 |

**Measured fallback.** The final executable from `a6f091512` is 103,890,720 bytes. SHA256 is `c25bbd5f6e988510307fd40f5c706adeccbef217b9352bd144c2c92e5319da4f`. The two full three-pair series for this fallback remain unmeasured. The rejected candidate's numbers do not describe the fallback.

## Rejected candidate stage timing smoke test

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

**Inferred preflight.** For the measured artifact, compare against the fallback SHA256 above. Independently built executables may differ. Use a trusted build checksum for those. Set the oracle's PG variables, IPFS_URL and NODE_MODULES as described in [the oracle](../scripts/poi_oracle.sh). Have Foundry, solc 0.8.28, graph-cli and graph-ts installed.

```bash
set -eu
bin=/usr/local/bin/graph-node
candidate="${CARGO_TARGET_DIR:-$PWD/target}/release/graph-node"
echo "c25bbd5f6e988510307fd40f5c706adeccbef217b9352bd144c2c92e5319da4f  $candidate" | sha256sum -c -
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

## Measured fallback smoke test

S34 vs fallback passed 7/7 with zero errors at 1,100 blocks and a timing interval of 1,000.

~~~text
Dec 29 02:43:44.713 INFO Stage timing, poi: 7.26ms (0.19%), store_write: 491.54ms (13.06%), entity_cache: 77.20ms (2.05%), eth_call: 0.00ms (0.00%), store_read: 571.97ms (15.20%), wasm: 2502.29ms (66.48%), triggers: 99.79ms (2.65%), triggers_per_sec: 5313.86, blocks_per_sec: 265.69, wall_ms: 3763, blocks: 2..1001, deployment_id: 1, runner_index: 0, sgd: 1, subgraph_id: QmeqNMFfSLWj3yw9YBqvv4MVYy6s9Nxqm5y8niqTVbj1Dg, component: SubgraphInstanceManager
~~~
