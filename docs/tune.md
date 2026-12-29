# Tune a self-hosted Bloodrust node

Use Linux, Python 3.10+, PyYAML, lsblk, ionice and the
[quickstart prerequisites](quickstart-self-host.md). Put PostgreSQL server
and client tools on PATH. Use a private working directory.

```bash
repo=/path/to/graph-node
tune="$repo/scripts/tune.sh"
bash "$repo/scripts/quickstart.sh" start
"$tune" scan > profile.json
"$tune" decide profile.json > plan.json
bash "$repo/scripts/quickstart.sh" prepare-rollback
"$tune" bench --binary ./graph-node --stock ./graph-node.stock --output trial
"$tune" bench --binary ./graph-node --stock ./graph-node.stock --output vm --vm
```

Terminals show a summary. Use `--json` after any action for JSON only.
Redirected scan, decide and rollback retain JSON. Redirected bench prints
stage names unless asked for JSON. NO_COLOR disables terminal styling.
Scripts, agents and other noninteractive callers should pass `--json` or
redirect output. A nonempty CI variable also turns off the summary.

## Scan an existing node

Use `"$tune" scan --external --binary /path/to/graph-node > profile.json`.
Supply the store through standard libpq variables (PGHOST, PGPORT, PGUSER,
PGDATABASE and your existing authentication configuration). Set
TUNE_METRICS_URL to the node's Prometheus metrics URL and TUNE_RPC_URL to the
chain endpoint in the environment. Both are optional. Omit the binary to
disable native recommendations. The scanner uses read-only SQL with a five
second statement timeout against one primary store. It emits no connection
strings, raw manifests or response bodies.

The profile counts handler declarations, static IPFS links and file sources
including templates. Dynamic mapping requests may be invisible. Schema write
rates include internal rows and PostgreSQL statistics can lag. Host function
counts estimate the ethereum_call fraction. Without that label the scanner
uses separate call and host histograms if available. Missing counts remain
unknown. The isolated benchmark instead counts RPC requests including
ingestion. Two spaced eth_chainId probes sample latency and numeric rate
headers. A 429 or zero remaining budget ends probing. No headers means
unknown quota.

## Decisions and optional advice

Scan reports physical cores, usable threads, ISA and a release to download.
Scan and decide recommend the generic release. Pass `--cpu-specific` to get the
CPU-specific build for the scanned host instead, which is reported as
`host.release_build` in the profile. Tune checks the Linux flags shared
by all processors. Zen 4 needs the additional znver4 features. Other v4 hosts
use x86-64-v3, as do v3 hosts. Older or unverified CPUs get generic. If
/proc/cpuinfo is unavailable, lscpu can supply topology and model information
but cannot establish per-processor feature support.

With known topology, tune recommends one Tokio runtime worker per physical
core, limited by affinity and CPU quota. The store pool starts at two
connections per worker with a floor of five, capped at 32 and one quarter of
max_connections. Profiles without topology keep the previous thread-based
pool sizing and runtime defaults. These are starting points for the proof gate.

Block ranges default to at most 1000, or 500 for a slow RPC or heavy handlers.
Providers cap eth_getLogs ranges: the quickstart's keyless endpoint rejects
more than 1500 blocks. If you know your provider accepts 2000 or more, set
TUNE_RPC_MAX_BLOCK_RANGE to that limit before `scan` or `bench`. Light NVMe
workloads then use 2000. A smaller limit caps the recommendation. Do not reuse
such a plan with a different provider.

Review the explanations alongside each plan, especially memory across
concurrent operations. The native selector requires both the feature and
audited deployment strings in the executable and only the exact deployment
from [PR 12](https://github.com/nuthatch-org/graph-node/pull/12) in the store.
This static check is a capability hint. Never apply a plan to an unverified
binary. Bench pins both executables by digest.

Advice is off by default. For a running local Ollama instance set
TUNE_ADVISER=ollama and TUNE_MODEL to an already installed model. Alternatively
set TUNE_ADVISER to a trusted offline executable or pass `--adviser /path/to/adapter`.
Only an unavailable or inconclusive RPC response triggers advice. The input
contains a task, thread count and RAM budget. An adapter reads stdin and emits
only `{"polling_ms":15000}` or `{"polling_ms":10000}`. Errors or extra fields
retain the conservative default. Explicit throttling always follows rules.
No remote model credentials are required.

## Replay and proof gate

Each trial uses new loopback clusters on port 56441 and node ports 46400,
46420, 46430, 46440, 46450 and 46470. Keep the output directory private.
Share only profile.json, plan.json and receipt.json. Scratch databases,
local credentials and logs remain there after shutdown. The proxy pins the
head. Baseline and stock use unmodified PostgreSQL settings. Only the tuned
scratch cluster restarts with the plan. Receipts report effective shared
buffers in 8 KiB pages, work memory in KiB, I/O concurrency, node peak RSS,
elapsed time, WAL insert bytes, load and both exclusive markers. WAL volume
is a write proxy. The caller must own every present marker: its `token=` line
must match BENCH_EXCLUSIVE_TOKEN exactly. Tune never removes another job's
marker. When a quickstart step fails, the error includes its last message and
the last node warning, with URLs and credentials redacted. Review it before
sharing.

Gravatar uses mainnet blocks 6175295 through 6179190. For the Base field
window, supply TUNE_RPC_URL for a Base archive endpoint and a directory
with the original manifest and linked files named by CIDv0.

```bash
"$tune" bench --binary ./graph-node --stock ./graph-node.stock \
  --base-fixture /path/to/ipfs --output base
```

The original Qmbsc6XQWbiv4DfLVfaNciScqYLyDWUYjWzrFBbzzmRsMB grafts at
26990278, after the 25350988 through 25352987 field window. Following the
field race, tune checks single-chunk UnixFS CIDs and removes the later graft
and grafting feature from a copy. That creates
QmYwDhdMP3XXMzkR1igihFJFqhNoeyNBG6eqTo7w5WEadh, which is outside the native
allowlist. All three end hashes and nonempty proofs must match. Base also
requires 0xfa2aa85b59c8fecdd6b4873512ab44582b069b7093f23b987a9869c4b58c99a0.
Only a successful trial and rollback produce verified.env. Proof parity
does not establish a speedup or cover a different workload.

The VM option runs in a user systemd scope with CPUQuota=400% and
MemoryMax=8G. It checks aggregate cgroup v2 limits and fails if missing.
The scope inherits idle I/O priority via ionice. This host delegates no I/O
controller, so there is no SATA bandwidth or latency guarantee. Physical
transport remains visible in the profile.

## Apply and undo

From a running normal Gravatar quickstart, after reviewing the trial, use
`"$tune" apply trial` to restart with the verified graph-node settings.
Apply reconstructs the deterministic plan and requires a matching verified.env.
It leaves the operator's PostgreSQL configuration alone. Keep the quickstart
and stock binary in place. To revert in one command, run

```bash
"$tune" rollback
```

Tune prepares stock if missing and calls quickstart rollback, clears the tune
environment and verifies the stock digest, pinned proof and sorted Gravatar
query. A normal installation uses its own RPC and needs no benchmark proxy.
Bench also performs this check, restoring and checking its scratch PostgreSQL
settings. Base checks head, entity count and proof. External scan never edits
service files or manages external processes.

Run `python3 -m unittest discover -s scripts -p test_tune.py` from the checkout.

## Gravatar measurements

Measured on 2026-12-29 with PostgreSQL 17.12 and v0.45.0-bloodrust.2, one run
per cell, with the exclusive marker owned by the benchmark. The constrained
profile ran in the `--vm` scope. Each receipt includes wall time, peak RSS, WAL
bytes, load averages and rollback snapshots. The host was not idle: the
1 minute load was 9.4 to 12.0 on 32 threads. All six proofs matched at 6179190.

| Profile | Baseline blocks/s | Tuned blocks/s | Stock blocks/s | Rollback seconds |
| --- | ---: | ---: | ---: | ---: |
| [ThinkPad](tune/thinkpad/receipt.json) | 435.12 | 434.93 | 432.71 | 1.168 |
| [Constrained](tune/constrained/receipt.json) | 409.80 | 407.70 | 403.54 | 1.468 |

Inferred from single loaded runs with differences near 1%, there is no speedup
here. The [ThinkPad plan](tune/thinkpad/plan.json) has a larger pool and cache
than the [constrained plan](tune/constrained/plan.json).
