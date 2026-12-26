# bloodrust pass 1: baseline

Stock `master` (b87b4c0c3, `opt-level = 's'`) against the pass 1 build. Every
number here is **measured** unless it says **inferred** or **guessed**.

## Verdict: do not merge the build changes yet

The bloodrust build **stalls intermittently**, and stock did not. In the
`graph-node` logs of ten full-size runs per binary:

| | Runs | Runs that stalled | Silent gaps over 0.5 s in a run |
| --- | --- | --- | --- |
| Stock | 10 | 0 | 1 to 5 |
| bloodrust | 10 | 6 | stalled: 17, 42, 45, 70, 82, 235; others: 2 |

A stalled run takes 73 s to more than 270 s where a normal one takes 23 to 30 s.
In the cases where CPU time was recorded it mostly stayed normal (for example
120 s wall, 37 s CPU), so the process was waiting. The gaps are 1 to 2 s, and the
largest ones follow `Applying ... entity operation(s)` and end at the next
`Scanned blocks`.

Running bloodrust before stock did not remove it: that run had 235 gaps and hit
a 300 s limit (the host load also rose to about 35 during it). The cause is
**unknown**. **Guessed** suspects are jemalloc and thin LTO; the four changes
have not been built separately. PoI output was identical in every run that
finished.

## What changed

| Setting | Stock | bloodrust |
| --- | --- | --- |
| `opt-level` | `'s'` | `3` |
| LTO | off | `thin` |
| Allocator (`graph-node` binary only) | glibc | `tikv-jemallocator` 0.6.1 |
| `slog` compile-time ceiling in release | `trace` | `info` |

No indexing code changed. No Blood FFI.

The last row has a user-visible cost: a release build no longer emits `DEBUG` or
`TRACE` lines, whatever `GRAPH_LOG` says.

## Setup

- CPU: 13th Gen Intel Core i9-13980HX, 32 threads; 62 GiB RAM
- OS: Debian 13, kernel 6.12.94, glibc 2.41
- `rustc 1.94.0 (4a4ef493e 2026-03-02)`
- Build, both binaries: `cargo build --release --locked -p graph-node --bin graph-node`
- Postgres 17.12, `shared_buffers=1GB`, otherwise defaults; Kubo 0.43.2; Anvil 1.11.0
- Dataset: **local Anvil chain, not Base**. One contract, blocks 1..5001, one
  transaction and 20 `Transfer` logs per block (100,000 logs), 500 accounts.
  Fixture in `scripts/poi_oracle/`.
- `ETHEREUM_REORG_THRESHOLD=50`, `GRAPH_LOG=info`
- The host is shared and other builds ran during the measurements.

## Results

Wall clock is from `subgraph_deploy` until `subgraphs.head` reaches the end
block. CPU is user plus system time of the `graph-node` process. Peak RSS is
`VmHWM`. Three runs per binary, alternating, 1-minute load between about 6 and 13.

| | Stock runs | bloodrust runs | Stock median | bloodrust median | Change |
| --- | --- | --- | --- | --- | --- |
| Wall clock (s) | 31.07, 38.73, 35.11 | 22.63, 73.38, 25.67 | 35.11 | 25.67 | -27% |
| CPU (s) | 36.50, 45.14, 35.02 | 24.93, 24.38, 26.44 | 36.50 | 24.93 | -32% |
| Peak RSS (MiB) | 119, 122, 121 | 417, 149, 144 | 121 | 149 | +22% |
| Binary (bytes) | | | 99,234,288 | 106,797,664 | +7.6% |

A second set ran with load between about 14 and 26. It was cut off by a time
limit after three pairs, and wall clock was not usable:

| | Stock | bloodrust |
| --- | --- | --- |
| Wall clock (s) | 55.59, 72.17, 59.48 | 29.48, 129.72, 100.89 |
| CPU (s) | 64.00, 67.35, 67.97 | 32.75, 51.65, 84.16 |

The medians above include a stalled run and understate the problem. Do not quote
the -27% without the verdict at the top. The last run on the committed head was
stock 34.58 s and bloodrust 120.09 s (stalled).

## PoI oracle

```bash
# Postgres (superuser) and IPFS running; anvil, forge, cast, psql on PATH.
# NODE_MODULES holds @graphprotocol/graph-cli 0.98.1 and graph-ts 0.38.1.
PGPORT=15432 PGPASSWORD=$PGPASSWORD IPFS_URL=http://127.0.0.1:15001 \
  NODE_MODULES=/path/to/node_modules RUNS=3 scripts/poi_oracle.sh
```

All seven checks passed on all six runs of the first set, and again on the
profiling runs.

- Check 4 compares entity rows **without `vid`**, sorted by content. A stock
  against stock control showed that stock `graph-node` assigns entity-table
  `vid`s in a different order within a block from run to run. `poi2$` `vid`s are
  stable and are compared as they are (check 3).
- Digests differ between oracle invocations because each one builds a new chain.
  Within one invocation every run indexes the same chain.

## CPU profile

`perf` and `samply` could not run: the host has `perf_event_paranoid=3`. The
substitute is `scripts/poi_oracle/gdb_sample.sh`, which stops the process about
every 50 ms plus gdb overhead and records the leaf symbol of each thread that was
running. It is coarse, it covers `graph-node` only (not Postgres), and it is not
a flamegraph.

```bash
PROFILE_HOOK=$PWD/scripts/poi_oracle/gdb_sample.sh scripts/poi_oracle.sh  # plus the settings above
```

Top 10 leaf symbols, bloodrust build, 573 samples:

| % | Symbol |
| --- | --- |
| 38.92 | `syscall` |
| 15.01 | `alloc::sync::Arc<T,A>::drop_slow` |
| 9.25 | wasmtime `OnDemandInstanceAllocator::deallocate_fiber_stack` |
| 6.46 | `wasmtime_internal_fiber::Fiber::new` |
| 5.93 | `__syscall_cancel_arch` |
| 1.92 | `__memcpy_avx_unaligned_erms` |
| 1.40 | `_rjem_sdallocx` |
| 1.40 | `_rjem_malloc` |
| 1.05 | `??` |
| 0.87 | `graph::runtime::gas::GasCounter::consume_host_fn_inner` |

Stock build, 639 samples, same method: `syscall` 44.44, wasmtime `Mmap::drop`
14.08, `__syscall_cancel_arch` 4.23, `memcpy` 1.88, `_int_malloc` 1.41.

A later run under heavier load recorded who entered `syscall`. In the bloodrust
build the largest callers were `parking_lot` condvar waits (25% of all samples),
`futures` `ThreadNotify::park` (16%), and `std` thread park (3%).

## Reading for pass 2

- **Inferred:** WASM instance and fiber setup and teardown is a large cost in
  `graph-node` itself. The three wasmtime-related rows add up to about 31%, on the
  assumption that `Arc::drop_slow` is the inlined form of stock's `Mmap::drop`.
- **Inferred:** thread parking and wake-up is the other large cost.
- **Not measured:** Postgres time. The profile cannot say how much of the wall
  clock `COPY` or deferred indexes would recover.

## Not proven yet

- Nothing on a real chain: no Base data, no real RPC latency, no reorgs, no
  dynamic data sources, `eth_call`s, block handlers, aggregations or grafting.
- Which of the four changes gives the gain. They were not measured separately.
- The cause of the stalls, and whether they happen on a quiet host.
- The higher RSS. One run peaked at 417 MiB against about 120 MiB for stock.
  **Guessed:** jemalloc keeping freed pages in per-thread arenas. Not tuned.
- arm64 and macOS builds with jemalloc. Only x86_64 Linux was built. **Guessed**
  risk: jemalloc fixes the page size at build time, which matters for arm64
  hosts with 64 KiB pages.
