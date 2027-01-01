# Startup wait port

Source: https://github.com/graphprotocol/graph-node/pull/6867.diff
Local tracking issue: https://github.com/nuthatch-org/graph-node/issues/57

Applied the upstream diff to `store/postgres/src/pool/coordinator.rs` and
`store/postgres/src/notification_listener.rs`. Startup retries database setup
while the primary is unavailable. The listener releases its startup barrier
once and honours termination during connection retries.
No changes from upstream #6730 were included.

Added `startup_waits_for_unavailable_primary` in the coordinator tests. It uses
a nonexistent Unix socket directory, verifies DatabaseUnavailable from setup,
and checks that the actual startup setup_all path remains pending for two
seconds without panicking. This tests the node startup component, not a full
node subprocess or recovery after PostgreSQL returns.

## Validation

The initial prescribed command failed: `error: profile `release-dev` is not defined`.
`cargo bloodrust worktree status` reported shared=false, sccache=no and zero
local target bytes. No worktree init was run. Used a temporary shared target
and an explicit dev-inheriting release-dev profile without changing repo config.

Command:
```sh
cargo --config 'profile.release-dev.inherits="dev"' --config 'build.target-dir="/tmp/graph-startup-shared-target"' test --profile release-dev -p graph-store-postgres startup_waits_for_unavailable_primary
```

Test output (build dependency lines omitted):
```text
    Finished `release-dev` profile [unoptimized + debuginfo] target(s) in 3m 00s
     Running unittests src/lib.rs (/tmp/graph-startup-shared-target/release-dev/deps/graph_store_postgres-dcbb41c4adbe90bc)

running 1 test
test pool::coordinator::tests::startup_waits_for_unavailable_primary ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 65 filtered out; finished in 2.01s

```

`cargo fmt --all -- --check` and `git diff --check` both exited 0.
Full build/test output: `/tmp/startup-wait-test.log`.
