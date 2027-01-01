# Upstream v0.45.0 CLI compatibility

The production definition in `node/src/opt.rs` is identical to
`v0.45.0:node/src/opt.rs`. The graphman definition, launcher and main
also have no diff against that tag. No other CLI flags or environment
bindings were missing in these definitions.

Restored the Amp implementation removed by f03d83578, including clients,
subgraph processing, environment configuration and graphman wiring.
The flag has no default and uses GRAPH_AMP_FLIGHT_SERVICE_ADDRESS.

The fixture in node/tests/fixtures/upstream_v0_45_0_opt.rs is copied verbatim
from the tag. Tests compare rendered help, environment bindings and defaults,
and parse stock configuration-file and database/RPC invocations.
Rendered help comparison and runtime behaviour remain unverified.

Validation command:

```text
cargo test --profile release-dev -p graph-node --lib opt::tests --config 'profile.release-dev.inherits="release"' --config 'build.target-dir="/Users/pepe/.cache/bloodrust-worktree-target/bc85f6fae6f1c6e8"'
```

Build stopped before compilation:

```text
error: failed to open Cargo registry cache lazy-regex-proc_macros-3.6.0.crate
Caused by: Operation not permitted (os error 1)
```

Full command output: /tmp/q-c56-test.log. No retry around the permission
failure was attempted. git diff --check passed.
