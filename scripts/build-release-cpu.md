# Linux x86-64 release builds

Run from a clean checkout with the pinned Rust toolchain, normal graph-node
build dependencies, Python 3 and GNU binutils. Use a fresh output directory
without spaces. Keep the same checkout, system libraries and compiler for
all variants. These commands reuse Cargo's target directory sequentially.

```bash
export OUT="$PWD/dist/$(git rev-parse HEAD)"
scripts/build-release-cpu.sh
scripts/build-release-cpu.sh x86-64-v3
scripts/build-release-cpu.sh znver4
(cd "$OUT" && sha256sum -c ./*.sha256)
```

Published binaries must run on glibc 2.30. A plain build links against the
host's glibc, so for a release install zig and cargo-zigbuild and set the
baseline, then check the highest version each binary needs:

```bash
GLIBC=2.30 scripts/build-release-cpu.sh
objdump -T "$OUT/graph-node-generic" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1
```

The default is baseline x86-64. The script replaces ambient Rust flags and
uses the locked release profile. CPU flags apply to Rust target code.
Do not set host-specific CFLAGS or CXXFLAGS. Each binary has a checksum
and ELF notes. The script checks PIE and unwind sections without running
the binaries. GNU property notes can report only baseline even when code
uses wider vectors. Inspect the znver4 `.avx512` disassembly sample too.
Run v3 only on v3-capable hosts and znver4 only on compatible Zen 4 hosts.

## Optional Rust PGO on a compatible build and replay host

Install the pinned toolchain's llvm-tools-preview component. Keep profiles
separate per CPU and revision. Use a new directory for each training run.

```bash
training=$(mktemp -d)
PGO_GENERATE="$training/raw" scripts/build-release-cpu.sh znver4
export LLVM_PROFILE_FILE="$training/raw/node-%m-%p.profraw"
```

Point the replay harness at `$OUT/graph-node-znver4-instrumented` and pass
LLVM_PROFILE_FILE to the node. Replay an authorized local dense subgraph
snapshot against an isolated empty Postgres cluster and offline IPFS.
For example, use the ungrafted Base Uniswap v4 deployment over blocks
25350988 through 25352987 with cached RPC responses. Cover sync and
representative GraphQL queries. Check the final block and PoI against
the baseline. Stop on mismatch or a cache miss.

LLVM writes counters on normal exit. If the harness kills the node,
pause before teardown and flush the isolated process with GDB
(`call (int)__llvm_profile_write_file()`, expect zero, then detach).
Do not use empty or incomplete profiles.

```bash
unset LLVM_PROFILE_FILE
llvm="$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin"
"$llvm/llvm-profdata" merge -o "$training/node.profdata" "$training"/raw/*.profraw
"$llvm/llvm-profdata" show "$training/node.profdata"
PGO_USE="$training/node.profdata" scripts/build-release-cpu.sh znver4
```

Replay the resulting `graph-node-znver4-pgo` from fresh state. Compare PoI,
ordered entity dumps and GraphQL responses with stock and generic builds
before considering deployment.
