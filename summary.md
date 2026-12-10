# gn-6752 test rerun: BLOCKED, tests not run
- Postgres :5432 and IPFS :5001: connection refused (measured, /dev/tcp probe).
- `docker ps`: "permission denied while trying to connect to the docker API at unix:///var/run/docker.sock" (measured).
- No postgres/initdb/ipfs binaries installed; `sudo -n` needs a password. Per ground rules I stopped rather than work around it.
- Branch already based on upstream master head b87b4c0c3 (merge-base == upstream/master, measured), so no rebase was needed.
- Pushed unchanged commit 73c78913f to origin as pete/gn-6752-restore-unused-race (measured via ls-remote).
- Regression test (store/test-store/tests/postgres/subgraph.rs) NOT run before or after: no output to paste.
- Needed from human: `nix run .#unit`, then `just test-unit` / the subgraph test on master and on the branch.
