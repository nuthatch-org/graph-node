# graph-node v0.45.0 ablation | preflight only

> **Measured:** Zero completed indexing runs. There is no verified speedup or
> PoI match to quote for compiler flags, CPU targeting, Wasm host changes or
> Blood kernels. The requested branch lacks the kernel feature. Its comparison
> with stock would also include unrelated source and logging changes.

## Measured inputs and blockers

* Stock v0.45.0 is `5973cd995c235ff12fe1fc1b60ca21de589486b2`.
  Remote `bloodrust/main` is `b6b879453af64ea5da7cc3b34df7a40df2d4c5bb`.
  Cargo rejected Layer 4 with `the package 'graph-node' does not contain this feature: blood-kernels`.
* Between stock and the parent of pass 1 (`b87b4c0c303f662b3380fc80ee5286e05565254a`),
  155 files changed. Pass 1 also lowered the release slog ceiling from trace
  to info. PR #4 includes entity cache and BigDecimal changes alongside Wasm.
  The earlier [pass 1 timings](bloodrust-pass1-baseline.md) use a different baseline.
* The pops.one bundle for `uniswap-v4-base-3`
  (`Qmbsc6XQWbiv4DfLVfaNciScqYLyDWUYjWzrFBbzzmRsMB`) contains a manifest,
  schema, TypeScript, Wasm and notes. It lacks a captured Base chain range
  and RPC responses. The ERC-20 oracle generates its own Anvil chain.
  This worker lacked psql, IPFS, Anvil, Forge and Cast on PATH and a local
  node_modules/.bin/graph. The two runner fixtures below need their own
  test-chain inputs. Neither is exercised by the ERC-20 oracle.

## Measured coverage

Each cell gives completed runs and PoI status. All wall, CPU, peak RSS,
min-max ranges and deltas versus stock are unavailable. Zero denotes a
count only. No warm-cache comparison passed the three-run gate.

| Subgraph | 0 | 0.5 | 1 | 2 native | 3 | 4 |
|---|---|---|---|---|---|---|
| pops.one uniswap-v4-base-3 | 0 / untested | 0 / untested | 0 / untested | 0 / untested | 0 / untested | 0 / untested |
| ERC-20 Token Transfer oracle | 0 / untested | 0 / untested | 0 / untested | 0 / untested | 0 / untested | 0 / untested |
| runner-tests/block-handlers | 0 / untested | 0 / untested | 0 / untested | 0 / untested | 0 / untested | 0 / untested |
| runner-tests/end-block | 0 / untested | 0 / untested | 0 / untested | 0 / untested | 0 / untested | 0 / untested |

## Measured compiler support

Linux x86-64, Intel Core i9-13980HX (raptorlake), one socket, 24 cores,
32 logical CPUs, 32 MiB L2 and 36 MiB L3. Rustc 1.94.0
(4a4ef493e 2026-03-02). No AVX-512F in the host CPU flags.

| target-cpu | Rust object compiled | First vpaddd register | graph-node execution |
|---|---|---|---|
| native | yes | ymm | untested |
| x86-64-v3 | yes | ymm | untested |
| znver4 | yes | zmm | untested |
| znver5 | yes | zmm | untested |

**Inferred:** Both Zen targets can emit instructions unsupported here.
No graph-node SIGILL was observed or tested. Neither this Intel host nor
the optional Contabo EPYC VM without AVX-512 represents Zen 4 or Zen 5
silicon for this comparison. No Contabo runs were included.

```bash
lscpu
rustc --version
rustc --print target-cpus
for cpu in native x86-64-v3 znver4 znver5; do
  rustc --print cfg -C target-cpu="$cpu" | grep avx
  rustc -C target-cpu="$cpu" -O --crate-type lib --emit=obj -o "$TMPDIR/$cpu.o" - <<'RS'
#[unsafe(no_mangle)]
pub fn add(a: &mut [u32; 1024], b: &[u32; 1024]) {
    for (x,y) in a.iter_mut().zip(b) { *x = x.wrapping_add(*y); }
}
RS
  objdump -d "$TMPDIR/$cpu.o" | grep -m1 vpaddd
done
```

## Proposed build and comparison protocol

Use clean source trees at the SHAs above and the same shared Cargo target
directory. All profiles retain strip = "debuginfo". Start with no Cargo
profile overrides. Stock defaults leave LTO and codegen units unset.
Save each executable before the next build.

```bash
set -eu
out=$(mktemp -d)
build() {
  local name=$1 flags=$2
  shift 2
  RUSTFLAGS="$flags" cargo build --locked --release -p graph-node --bin graph-node "$@"
  cp "${CARGO_TARGET_DIR:?}/release/graph-node" "$out/$name"
}
# In the stock tree
unset CARGO_PROFILE_RELEASE_{OPT_LEVEL,LTO,CODEGEN_UNITS}
build stock ''
export CARGO_PROFILE_RELEASE_OPT_LEVEL=3
build marc '-C target-cpu=native'
export CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
build flags ''
for cpu in native x86-64-v3 znver4 znver5; do
  build "flags-$cpu" "-C target-cpu=$cpu"
done
# In the bloodrust tree, retaining the exported profile
build host '-C target-cpu=native'
build kernels '-C target-cpu=native' --features blood-kernels
```

**Inferred comparison limits.** Compare 1 to 0 for the combined profile,
2 to 1 for native targeting and 2 to 0.5 for fat LTO plus one codegen
unit. Layer 0.5 versus 0 combines opt-level and targeting. For the PR #4
bundle, rebuild its parent `f7a5f122e11f125cc0de6e79e9318a85fcc9e9c2`
with Layer 2 settings and compare to 3. Isolating Wasm alone requires
holding the cache and decimal changes fixed too. Compare 4 to 3 only at
one identical kernel-capable revision. PGO was skipped because no
representative training replay was ready for a train-and-rebuild cycle.

After provisioning the dependencies listed in scripts/poi_oracle.sh,
a paired ERC-20 parity check would use

```bash
STOCK_BIN="$out/stock" BLOOD_BIN="$out/flags-native" BLOCKS=5000 EVENTS=20 RUNS=3 bash scripts/poi_oracle.sh
```

Each invocation creates a new chain. For the full experiment, freeze one
chain snapshot and deployment per fixture, restore the same starting state
and use a fresh database for every run. Warm each binary once, then rotate
the order across at least three measured rounds. Record process wall time,
user plus system CPU and peak RSS for graph-node alone through the same
terminal block and shutdown. Require nonempty PoI digests and version rows
matching stock at the same head on every run. Retain failures. Report each
median with min and max, and compute wall delta as
`100 * (median / stock_median - 1)`.
