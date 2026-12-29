# Pass 2 combined indexing benchmark

**Measured source revisions.** The final source `e0e22fac8` keeps Streams 3 and 4
from `ff58924a8` and disables stage timing by default (`24da678cb`).
Stream 2 was integrated and then removed. Pass 1 is `f7a5f122e`.
Stock is `b87b4c0c3`.

## Oracle method

[The repository oracle](../scripts/poi_oracle.sh) alternates baseline and candidate on the same Anvil chain, using a fresh database per run. Wall time starts at deployment and ends at the target head. CPU includes process startup. Peak RSS is Linux VmHWM in KiB. A stall means wall time over 45 seconds, following [Pass 1](bloodrust-pass1-baseline.md). The default workload uses 5,000 blocks with 20 transfers each.

**Inferred limitation.** The [mapping](../scripts/poi_oracle/mapping.ts) saves accounts, stats and transfers without explicit removals. The oracle checks end-to-end equivalence on this workload. It cannot establish a speedup for deletion-heavy subgraphs.

## Final binary results

**Measured.** The final release binary was built from `e0e22fac8`.
It is 103,856,280 bytes and requires `x86-64-baseline`.
SHA256: `7a4652b08c084cecf9d4c6cc46dc620d0e9681dc3539b0a3b331e47f7a0a13fe`.
Relative to `ff58924a8`, only this document and the default of
`GRAPH_STAGE_TIMING_BLOCKS` changed.

**Measured.** Both series used the default 5,000 blocks and 100,000 Transfer
logs, with `RUNS=3`, on an Intel Core i9-13980HX with 32 logical CPUs,
PostgreSQL 17 and offline IPFS. Each result cell shows the median, followed
by minimum to maximum and the spread (maximum minus minimum). The first
series overlapped with another benchmark job. The second series started on a
quieter host, but load rose during it. Neither series was fully quiet, so
these are final correctness results and shared-host performance measurements.

### Stock versus final `e0e22fac8`, second series

**Measured.** Load average (1, 5, 15 minutes): 1.77, 3.58, 4.51 at start,
2.69, 3.65, 4.40 at end. PoI parity: 7/7. Subgraph head MD5:
`813517d51c554ec8ef6dd7b5bd3403a5`.

| Build | Wall samples (s) | Wall (s) | CPU (s) | Peak RSS (KiB) | Stalls | Binary bytes |
|---|---|---|---|---|---:|---:|
| Stock `b87b4c0c3` | 29.10, 29.54, 36.43 | 29.54 (29.10 to 36.43; 7.33) | 34.54 (34.33 to 42.09; 7.76) | 124,020 (122,860 to 124,736; 1,876) | 0 | 99,234,848 |
| Final `e0e22fac8` | 20.14, 19.83, 20.69 | 20.14 (19.83 to 20.69; 0.86) | 22.97 (22.33 to 23.20; 0.87) | 132,524 (131,060 to 139,208; 8,148) | 0 | 103,856,280 |

**Measured change in medians:** wall time -31.82%, CPU time -33.50%, peak RSS +6.86%.

### Pass 1 versus final `e0e22fac8`, second series

**Measured.** Load average (1, 5, 15 minutes): 2.69, 3.65, 4.40 at start,
4.25, 4.14, 4.45 at end. PoI parity: 7/7. Subgraph head MD5:
`c60d38f80d00e9db4d12e5e8259ab3a1`.

| Build | Wall samples (s) | Wall (s) | CPU (s) | Peak RSS (KiB) | Stalls | Binary bytes |
|---|---|---|---|---|---:|---:|
| Pass 1 `f7a5f122e` | 22.11, 29.54, 30.30 | 29.54 (22.11 to 30.30; 8.19) | 33.36 (24.93 to 34.12; 9.19) | 135,608 (135,524 to 136,496; 972) | 0 | 103,999,696 |
| Final `e0e22fac8` | 29.13, 31.07, 20.04 | 29.13 (20.04 to 31.07; 11.03) | 32.75 (22.73 to 35.08; 12.35) | 136,300 (133,352 to 137,672; 4,320) | 0 | 103,856,280 |

**Measured change in medians:** wall time -1.39%, CPU time -1.83%, peak RSS +0.51%.

**Measured load log.** Samples every 10 seconds during the second series
showed a one-minute load average between 1.77 and 5.59.

### Stock versus final `e0e22fac8`, first series

**Measured.** Load average (1, 5, 15 minutes): 3.63, 3.48, 4.70 at start,
5.10, 5.07, 5.13 at end. PoI parity: 7/7. Subgraph head MD5:
`6b9d3e5639fc9bd6fbfae7c5c8d302bc`.

| Build | Wall samples (s) | Wall (s) | CPU (s) | Peak RSS (KiB) | Stalls | Binary bytes |
|---|---|---|---|---|---:|---:|
| Stock `b87b4c0c3` | 40.06, 35.77, 35.00 | 35.77 (35.00 to 40.06; 5.06) | 42.20 (41.16 to 45.99; 4.83) | 124,732 (121,820 to 126,156; 4,336) | 0 | 99,234,848 |
| Final `e0e22fac8` | 28.46, 26.51, 28.74 | 28.46 (26.51 to 28.74; 2.23) | 31.76 (29.66 to 31.78; 2.12) | 135,724 (133,788 to 135,924; 2,136) | 0 | 103,856,280 |

**Measured change in medians:** wall time -20.44%, CPU time -24.74%, peak RSS +8.81%.

### Pass 1 versus final `e0e22fac8`, first series

**Measured.** Load average (1, 5, 15 minutes): 5.10, 5.07, 5.13 at start,
4.97, 5.06, 5.11 at end. PoI parity: 7/7. Subgraph head MD5:
`e8c9bc1b47287f4d737491ca5e54cf02`.

| Build | Wall samples (s) | Wall (s) | CPU (s) | Peak RSS (KiB) | Stalls | Binary bytes |
|---|---|---|---|---|---:|---:|
| Pass 1 `f7a5f122e` | 24.46, 28.59, 26.93 | 26.93 (24.46 to 28.59; 4.13) | 30.24 (26.99 to 32.30; 5.31) | 136,268 (131,288 to 139,120; 7,832) | 0 | 103,999,696 |
| Final `e0e22fac8` | 25.63, 26.02, 26.29 | 26.02 (25.63 to 26.29; 0.66) | 29.41 (28.99 to 29.57; 0.58) | 134,964 (134,912 to 136,796; 1,884) | 0 | 103,856,280 |

**Measured change in medians:** wall time -3.38%, CPU time -2.74%, peak RSS -0.96%.

**Measured load log.** Samples every 10 seconds during the first series
showed a one-minute load average between 3.63 and 8.05.

**Measured parity.** All four comparisons passed 7/7 checks, with zero
subgraph errors and zero ERRO lines. The first five MD5 values matched the
parity table below. Checks are made within each Anvil chain.
With `GRAPH_STAGE_TIMING_BLOCKS` unset, none of the final binary's runs
printed a `Stage timing` line.

**Inferred.** The final build is faster than stock under these conditions.
The improvement over Pass 1 is smaller and varies with host load; these two
series do not establish a quiet-host speedup over Pass 1. In the earlier
quieter run, Streams 3 and 4 (`ff58924a8`) had a median wall time of 19.98 s
against 21.65 s for Pass 1, with stage timing still enabled by default.

## Dropped Stream 2 batched clamps

**Measured.** Stream 2 batched `Layout::delete` clamps were tried twice and
dropped both times, although both attempts passed 7/7 PoI checks.

1. The first attempt (`d5a02c7de`) ran five times on a busy host. Median
   Account clamp statements fell from 3,415 to 14 (99.59%), and median server
   execution time for those statements fell from 1,560 ms to 702 ms.
   End-to-end median wall time was 72.89 s for Pass 1 and 72.29 s for the
   candidate (0.82% lower). Median CPU time rose from 73.14 s to 76.45 s.
   All five runs of each build exceeded 45 seconds on that host, where the
   one-minute load average was 63.71 at the start and 20.35 at the end.
2. The second attempt (`ce140c998`) was integrated into `ff58924a8`.
   The initial comparison gave median wall times of 19.62 s for the candidate
   and 20.15 s for Streams 3 and 4. The repeat gave 20.01 s for the candidate
   and 19.92 s for Streams 3 and 4, 0.09 s slower, so the strict gate removed
   Stream 2 in `a6f091512`. Samples are in the historical tables below.

**Inferred.** Reducing SQL statements did not produce a consistent
end-to-end improvement on this local-database fixture.

## Historical Stream 2 integration trials

**Historical candidate.** Candidate `24da678cb` merged Stream 2 (`ce140c998`) into `ff58924a8` and disabled timing by default. Its binary was 103,898,488 bytes, `x86-64-baseline`, SHA256 `89798b3c7613d018f1166bc0ca23922221781d013bd1368113bfd1690c76d8ca`.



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
| Archive | `56800986f06cd62753788bce05c0b596` | 1.38, 3.55, 3.63 to 2.71, 3.06, 3.41 |
| Initial S34 | `d3b8ffbe6c465b3ee8010d8b383cdb60` | 3.87, 13.32, 15.70 to 3.72, 10.05, 14.12 |
| Initial P1 | `0e62a494175e0da086419265a2ae24a3` | 3.50, 9.90, 14.05 to 7.38, 8.68, 12.76 |
| Repeat S34 | `166c7fae0feba47ca00557a487599242` | 6.93, 8.54, 12.67 to 2.37, 5.83, 10.98 |
| Repeat P1 | `6eafc88f7c41dacba937871111fa6c96` | 2.37, 5.83, 10.98 to 17.90, 14.86, 13.27 |

**Measured fallback.** The final executable from `a6f091512` is 103,890,720 bytes. SHA256 is `c25bbd5f6e988510307fd40f5c706adeccbef217b9352bd144c2c92e5319da4f`. The rejected candidate's numbers do not describe the final binary; see the final binary results above.

## Rejected candidate stage timing smoke test

**Measured.** With `BLOCKS=1100 RUNS=1 GRAPH_STAGE_TIMING_BLOCKS=1000`, the candidate matched the saved Streams 3 and 4 binary on all seven checks. Both logs had zero ERRO lines. This run took place under load and is excluded from performance results.

```text
Dec 29 02:09:17.260 INFO Stage timing, poi: 29.45ms (0.17%), store_write: 2415.14ms (14.05%), entity_cache: 281.01ms (1.64%), eth_call: 0.00ms (0.00%), store_read: 2042.45ms (11.89%), wasm: 11849.51ms (68.95%), triggers: 488.17ms (2.84%), triggers_per_sec: 1163.82, blocks_per_sec: 58.19, wall_ms: 17184, blocks: 2..1001, deployment_id: 1, runner_index: 0, sgd: 1, subgraph_id: QmeqNMFfSLWj3yw9YBqvv4MVYy6s9Nxqm5y8niqTVbj1Dg, component: SubgraphInstanceManager
```

## Quickstart for pops.one and other indexers

**Measured.** Downloading the release, verifying its checksum, starting disposable Postgres and IPFS, and running the full default oracle took about 63 seconds. Required tools such as Foundry and graph-cli were already installed. This excludes building from source and production catch-up. This example assumes a Linux x86_64 systemd service named `graph-node` using a regular executable at `/usr/local/bin/graph-node`. Check the service path first. Keep your existing arguments, database, RPC and IPFS settings. Use a disposable local Postgres and IPFS for the oracle, never the live indexer database.

**Measured compatibility.** The released Linux x86_64 binary requires glibc 2.30 or newer. It was built for baseline x86-64 and does not require a separate libpq installation.

Start in an empty directory. The clone provides the oracle scripts.

```bash
set -eu
git clone --depth 1 --branch v0.45.0-bloodrust.2 https://github.com/nuthatch-org/graph-node.git
cd graph-node
bin=/usr/local/bin/graph-node
asset=graph-node-v0.45.0-bloodrust.2-linux-x86_64
release=https://github.com/nuthatch-org/graph-node/releases/download/v0.45.0-bloodrust.2
mkdir -p ../release
curl -fsSL -o "../release/$asset" "$release/$asset"
curl -fsSL -o "../release/$asset.sha256" "$release/$asset.sha256"
candidate=$(cd ../release && pwd)/$asset
(cd ../release && sha256sum -c "$asset.sha256")
chmod +x "$candidate"
"$candidate" --version
ldd "$candidate"
```

The published checksum is `ff74de99bc41725fb730f2f33648f93e048569b29e65012c2563058c2ff34389`. Continue only if the checksum passes and all libraries resolve.

For a new installation without an existing binary, set `bin` to a previously downloaded graph-node binary to use as the comparison baseline. Set the oracle's PG variables, IPFS_URL and NODE_MODULES for disposable services as described in [the oracle](../scripts/poi_oracle.sh). Have Foundry, solc 0.8.28, graph-cli and graph-ts installed.

```bash
OUT=$(mktemp -d)
mkdir -p "$OUT/contract"
touch "$OUT/contract/foundry.toml"
OUT="$OUT" RUNS=1 STOCK_BIN="$bin" BLOOD_BIN="$candidate" \
  GRAPH_STAGE_TIMING_BLOCKS=1000 bash scripts/poi_oracle.sh
grep -m1 'Stage timing' "$OUT/blood-1/graph-node.log"
```

To build from source instead, run this from the repository root. Independently built executables may have different checksums, and the required glibc version depends on the build host.

```bash
cargo build --release --locked -p graph-node --bin graph-node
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

**Inferred compatibility.** The diff adds no migrations or schema changes relative to the base. Use the matching upstream version for rollback. The build uses the default release target without host-specific CPU flags. The released Linux x86_64 binary requires glibc 2.30 or newer. Check shared library compatibility before moving it to another host. Live rollback was not tested.

## Measured fallback smoke test

S34 vs fallback passed 7/7 with zero errors at 1,100 blocks and a timing interval of 1,000.

~~~text
Dec 29 02:43:44.713 INFO Stage timing, poi: 7.26ms (0.19%), store_write: 491.54ms (13.06%), entity_cache: 77.20ms (2.05%), eth_call: 0.00ms (0.00%), store_read: 571.97ms (15.20%), wasm: 2502.29ms (66.48%), triggers: 99.79ms (2.65%), triggers_per_sec: 5313.86, blocks_per_sec: 265.69, wall_ms: 3763, blocks: 2..1001, deployment_id: 1, runner_index: 0, sgd: 1, subgraph_id: QmeqNMFfSLWj3yw9YBqvv4MVYy6s9Nxqm5y8niqTVbj1Dg, component: SubgraphInstanceManager
~~~
