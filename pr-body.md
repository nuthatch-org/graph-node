fix(store): Do not drop a deployment while it is being restored (#6752)

Test status: NOT RUN (Postgres/IPFS unavailable in worker; docker denied). Claim is unverified (guessed).
Check command to run once services are up: `just test-unit` (regression test in store/test-store/tests/postgres/subgraph.rs), plus `just lint`, `just check --release`.
CI: no PR.
