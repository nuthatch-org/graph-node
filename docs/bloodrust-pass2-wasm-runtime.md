# bloodrust pass 2 stream 1: Wasm runtime hot paths

Baseline: `bloodrust/main` at `f7a5f122e` (pass 1). Candidate adds
allocation and arithmetic fast paths in the Wasm host boundary, `BigDecimal`
normalization, and the in-memory entity cache. Every number below is
**measured** unless it says **inferred** or **guessed**.

## What changed

- **Single-buffer Asc serialization.** `AscType::write_asc_bytes` writes an
  object directly into one buffer, with overrides for primitive values,
  `AscPtr`, `ArrayBuffer`, `AscString`, and derived structs and enums. The
  derive macro emits `write_asc_bytes` alongside `to_asc_bytes`.
  `AscPtr::alloc_obj` builds the 20-byte AssemblyScript header and aligned
  payload in one `Vec` instead of allocating `to_asc_bytes`, a header `Vec`,
  and a `[header, payload].concat()` `Vec` per allocation.
- **Packed array serialization and UTF-16 strings.** `AscType::slice_to_asc_bytes`
  preallocates and packs values directly instead of allocating a temporary
  `Vec` per element. `AscString::new` takes an owned boxed slice, and string
  reading/writing reserves exact capacities.
- **`BigDecimal::normalized`.** Zero detection uses the sign instead of
  constructing a zero and comparing with scale alignment. Values with at most
  34 decimal digits skip `with_prec`'s pad-and-strip round trip, and results
  without trailing zeros avoid re-parsing decimal digits into a new `BigInt`.
- **Entity cache updates.** `Entity::apply_update` starts from the update and
  copies only base fields missing from the update, instead of cloning the base
  and the update and overwriting base values. `EntityOp::apply_to` borrows the
  stored operation instead of cloning it before applying.
- **Store host call.** `store_get` borrows entity type and id strings instead
  of cloning them on every call for debug logging that is normally disabled.

## Benchmark

`scripts/poi_oracle.sh` with `RUNS=2`, local Anvil chain (blocks 1..5001,
100,000 Transfer logs), Postgres 17, Kubo 0.30.0, release build of
`graph-node --release --locked`. Baseline and candidate binaries were built
with the same profile. Wall clock is from `subgraph_deploy` until the head
reaches block 5001; CPU is user+system of the `graph-node` process; peak RSS is
`VmHWM`.

| Run | Stock wall (s) | Blood wall (s) | Stock CPU (s) | Blood CPU (s) | Stock peak RSS (KB) | Blood peak RSS (KB) |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 21.29 | 21.23 | 24.02 | 24.07 | 136492 | 134556 |
| 2 | 21.62 | 20.72 | 24.32 | 23.33 | 132128 | 136456 |
| median | 21.455 | 20.975 | 24.17 | 23.70 | 134310 | 135506 |
| change | | **-2.2%** | | **-1.9%** | | +0.9% |

- Binary size: stock 104,016,336 bytes, candidate 103,833,856 bytes (-0.18%).
- Stalls: 0 across all 6 indexing runs in two oracle invocations (2 candidate
  runs in the quiet batch, 1 candidate run in an earlier batch during host
  load; none exceeded the 600 s timeout or showed a stall).
- An earlier 1-run invocation during heavy unrelated host load measured
  29.31 s stock and 37.80 s candidate; the host load average was above 11 and
  a rerun in a quiet window showed the two binaries within 2% of each other.
  That noisy pair is **inferred** to reflect host contention, not the change.

## PoI parity

`scripts/poi_oracle.sh` reports **7/7 PASS** on both invocations (bit-for-bit
parity with the pass 1 baseline binary):

```
PASS 1/7 poi2$ live digest  md5=7983aaca3b1ddac9b33a37090f75f546
PASS 2/7 poi2$ version rows  md5=f09094c87d52ec0f27d262efcd47dff6
PASS 3/7 poi2$ vids  md5=0f591c041f18aca62922eedcbb37cc94
PASS 4/7 entity table content and row counts  md5=f279fa60688ec118db17a2f876b919ff
PASS 5/7 entity_count  md5=d2241270d3b2a7924bc10d215333d03a
PASS 6/7 subgraphs.head  md5=1dd1a3912e31a6d133eecdfbac1831a5
PASS 7/7 no subgraph_error rows, no ERRO log lines
```

## Checks

- `cargo test -p graph --lib data::store` (26 passed)
- `cargo test -p graph-runtime-wasm --lib asc_abi` (2 passed)
- `cargo fmt --all -- --check`
- Release build: `cargo build --release --locked -p graph-node --bin graph-node`

The benchmark fixture is the local Anvil chain from `scripts/poi_oracle/`, not
the Base `uniswap-v4-base-3` workload; the Base effect is **guessed** to follow
the same direction because the changed host-call and entity cache paths are
shared, but it was not measured here.
