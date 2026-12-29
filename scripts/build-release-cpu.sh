#!/usr/bin/env bash
# Build from the repository root. See build-release-cpu.md for replay PGO.
set -euo pipefail
export LC_ALL=C
cpu=${1:-generic}
case "$cpu" in
    generic) target=x86-64 ;;
    x86-64-v3|znver4) target=$cpu ;;
    *) echo "usage: $0 [generic|x86-64-v3|znver4]" >&2; exit 2 ;;
esac
triple=x86_64-unknown-linux-gnu
out=${OUT:-dist}
name=graph-node-$cpu
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS="-Ctarget-cpu=$target -Crelocation-model=pic -Cforce-unwind-tables=yes"
if [[ -n ${PGO_GENERATE:-} ]]; then
    [[ -z ${PGO_USE:-} ]] || { echo "Choose one PGO mode" >&2; exit 2; }
    mkdir -p "$PGO_GENERATE"
    RUSTFLAGS+=" -Cprofile-generate=$(realpath "$PGO_GENERATE")"
    name+=-instrumented
elif [[ -n ${PGO_USE:-} ]]; then
    profile=$(realpath -e "$PGO_USE")
    RUSTFLAGS+=" -Cprofile-use=$profile"
    name+=-pgo
fi

# Explicit target keeps CPU flags off host build scripts and proc macros.
dir=$(cargo metadata --locked --format-version 1 --no-deps |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
# GLIBC=2.30 links against that glibc baseline with cargo-zigbuild.
if [[ -n ${GLIBC:-} ]]; then
    cargo zigbuild --locked --release --target "$triple.$GLIBC" -p graph-node --bin graph-node
else
    cargo build --locked --release --target "$triple" -p graph-node --bin graph-node
fi
bin=$dir/$triple/release/graph-node
mkdir -p "$out"
install -m755 "$bin" "$out/$name"
cd "$out"
readelf -hW "$name" | grep 'Type:.*DYN'
readelf -dW "$name" | grep 'FLAGS_1.*PIE'
readelf -SW "$name" | grep ' \.eh_frame '
readelf -nW "$name" > "$name.notes"
if [[ $cpu == znver4 ]]; then
    # Consume the full stream so pipefail also catches objdump errors.
    objdump -d -M intel "$name" | awk '/zmm[0-9]+/ {if (++n <= 5) print} END {exit !n}' > "$name.avx512"
fi
sha256sum "$name" > "$name.sha256"
cat "$name.sha256"
