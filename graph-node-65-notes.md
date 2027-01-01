# Drop-in risk #65

Status: investigation only; no production fix or regression test added.

## Checked

- `chain/ethereum/src/ethereum_adapter.rs:459` implements `logs_with_sigs`.
  Successful RPC responses bypass retries. Errors other than oversized-result
  errors use the existing `request_retries` limit.
- `chain/ethereum/src/adapter.rs:161` constructs a filtered query, including
  addresses, event signatures and optional positional topics. A block can have
  a non-empty bloom and legitimately return no matching logs. Comparing the
  filtered response's bloom directly with the whole block bloom would reject
  valid responses. Bloom membership also cannot prove completeness or count
  omitted logs.

## Validation blocker

The prescribed fleet configuration was not installed in this clone.
`cargo bloodrust worktree status` reports `shared=false`, `sccache: no`, and
zero cache bytes. `.cargo/config.toml` only configures the registry protocol;
the root manifest defines `release`, but not `release-dev`.

Command attempted:

```text
cargo test --profile release-dev -p graph-chain-ethereum --lib logs_with_sigs
error: profile `release-dev` is not defined
```

No tests ran. This is a build setup failure, not the requested failing
regression. No ten-run verification was performed. Worktree init was not run,
as instructed. No private target directory was created.

## Remaining work

Restore the fleet's shared-cache and release-dev configuration. Add a mock RPC
regression that demonstrates omitted matching logs, and first run it against
the existing implementation. The validation needs to distinguish unrelated
block logs and bloom false positives from omission, for example by consulting
complete receipts when bloom evidence is inconclusive. Route confirmed
incompleteness through bounded retries and test exhaustion, legitimate empty
matches, and recovery. Run the regression ten times after the fix.

No push or PR was attempted.
