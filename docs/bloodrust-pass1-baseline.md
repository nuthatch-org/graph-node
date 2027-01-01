# bloodrust pass 1: baseline

Stock `master` (b87b4c0c3, `opt-level = 's'`) against the pass 1 build. Every
number here is **measured** unless it says **inferred** or **guessed**.

## Verdict: ship without `tikv-jemallocator`

Pass 1 originally enabled four release changes together: `opt-level = 3`, thin
LTO, `tikv-jemallocator`, and `slog` `release_max_level_info`. On the original
shared host, 6 of 10 full-size oracle runs with **all four** stalled (73 s to
>270 s wall clock with near-normal CPU). Stock showed 0 of 10 stalls.

**Bisect (this VM, Postgres 16, Anvil 1.11.0, 5,000 blocks / 100,000 logs):**

| Build | What differs from stock | 10 consecutive blood runs (wall s) | Stalls (>45 s wall) |
| --- | --- | --- | --- |
| Stock | baseline | 45.5–66.2 (median 59.9) | 0 |
| Pass 1 (all four) | on shared host (prior work) | 23–>270 | **6 / 10** |
| Pass 1 (all four) | 16× `stress-ng` CPU on verification VM | 202–211 s wall, ~34 s CPU (run 1) | **yes** (severe) |
| Fixed (no jemalloc) | 16× `stress-ng` CPU | did not finish within 400 s (block 3315); host saturated | inconclusive |
| **Fixed (no jemalloc)** | opt 3 + thin LTO + slog info; glibc allocator | **35.8–48.4** (median **42.4**) | **0 / 10** |

**Root cause:** `tikv-jemallocator` as the `graph-node` global allocator. The
other three changes alone are stable here (10/10 under 49 s) and keep most of the
win. Stalled runs on the original host spent wall time in thread park /
`parking_lot` condvar waits (gdb sampling in this doc’s profile section) between
`Applying … entity operation(s)` and `Scanned blocks`, with normal CPU—consistent
with the Postgres async writer and Tokio blocking pool waiting rather than
indexing. **Inferred mechanism:** jemalloc’s per-arena locks and dirty-page
retention (also seen as higher peak RSS, up to 417 MiB vs ~120 MiB stock on the
shared host) amplify those waits under CPU or allocator pressure; removing
jemalloc restores glibc while keeping the codegen and logging changes.

**Fix in PR #1:** drop `tikv-jemallocator` from the workspace and `graph-node`
binary; keep `opt-level = 3`, `lto = "thin"`, and `release_max_level_info`.

`mimalloc` was not substituted: on a quiet host, fixed glibc builds already meet
the stall and latency bar; swapping allocators can be a follow-up if needed.

## What changed (after fix)

| Setting | Stock | bloodrust (fixed) |
| --- | --- | --- |
| `opt-level` | `'s'` | `3` |
| LTO | off | `thin` |
| Allocator (`graph-node` binary only) | glibc | glibc |
| `slog` compile-time ceiling in release | `trace` | `info` |

No indexing code changed. No Blood FFI.

The last row has a user-visible cost: a release build no longer emits `DEBUG` or
`TRACE` lines, whatever `GRAPH_LOG` says.

## Setup

- CPU: cloud VM (verification), and original 13th Gen Intel Core i9-13980HX host
- OS: Debian / Ubuntu 24.04, glibc 2.39–2.41
- `rustc 1.94.0 (4a4ef493e 2026-03-02)`
- Build: `cargo build --release --locked -p graph-node --bin graph-node`
- Postgres 16–17, defaults; Kubo/IPFS; Anvil 1.11.0
- Dataset: **local Anvil chain, not Base**. One contract, blocks 1..5001, one
  transaction and 20 `Transfer` logs per block (100,000 logs), 500 accounts.
  Fixture in `scripts/poi_oracle/`.
- `ETHEREUM_REORG_THRESHOLD=50`, `GRAPH_LOG=info`

## Results (10-run verification, fixed bloodrust vs stock)

Wall clock from `subgraph_deploy` until `subgraphs.head` reaches the end block.
CPU is user+system time of the `graph-node` process. Peak RSS is `VmHWM`.

| | Stock (10 runs) | Fixed bloodrust (10 runs) | Stock median | Fixed median | Change |
| --- | --- | --- | --- | --- | --- |
| Wall clock (s) | 45.54–66.18 | 35.84–48.42 | 59.9 | 42.4 | **-29%** |
| CPU (s) | 45.2–47.3 | 27.8–37.1 | 46.0 | 30.0 | **-35%** |
| Peak RSS (MiB) | 111–116 | 125–132 | 113 | 128 | +13% |
| Binary (bytes) | 93,194,712 | 102,820,448 | | | +10% |

PoI oracle: **7/7 checks** on the 10-run batch (bit-for-bit parity with stock on
the same chain).

Prior single-host numbers (3-run, shared load) remain in git history for
context; do not quote their -27% median without the stall caveat.

## PoI oracle

```bash
# Postgres (superuser) and IPFS running; anvil, forge, cast, psql on PATH.
# NODE_MODULES holds @graphprotocol/graph-cli 0.98.1 and graph-ts 0.38.1.
PGPORT=5432 PGPASSWORD=$PGPASSWORD IPFS_URL=http://127.0.0.1:5001 \
  NODE_MODULES=/path/to/node_modules RUNS=10 \
  STOCK_BIN=target-stock/release/graph-node \
  BLOOD_BIN=target-blood/release/graph-node \
  scripts/poi_oracle.sh
```

- Check 4 compares entity rows **without `vid`**, sorted by content. A stock
  against stock control showed that stock `graph-node` assigns entity-table
  `vid`s in a different order within a block from run to run. `poi2$` `vid`s are
  stable and are compared as they are (check 3).
- Digests differ between oracle invocations because each one builds a new chain.
  Within one invocation every run indexes the same chain.

## CPU profile (pass 1 with jemalloc, prior host)

`perf` and `samply` could not run: the host has `perf_event_paranoid=3`. The
substitute is `scripts/poi_oracle/gdb_sample.sh`, which stops the process about
every 50 ms plus gdb overhead and records the leaf symbol of each thread that was
running. It is coarse, it covers `graph-node` only (not Postgres), and it is not
a flamegraph.

Top 10 leaf symbols, bloodrust build **with jemalloc**, 573 samples:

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

Under heavier load on the jemalloc build, the largest callers entering `syscall`
were `parking_lot` condvar waits (25% of samples), `futures` `ThreadNotify::park`
(16%), and `std` thread park (3%).

## Not proven yet

- Nothing on a real chain: no Base data, no real RPC latency, no reorgs, no
  dynamic data sources, `eth_call`s, block handlers, aggregations or grafting.
- Whether jemalloc stalls reproduce on every host at load (intermittent on the
  original shared machine; 0/10 stalls on the quiet verification VM without
  jemalloc).
- arm64/macOS release builds (jemalloc removed; page-size concerns moot for pass 1).