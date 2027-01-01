# Graph-node fork quickstart and migration guide

I built my own fork of graph-node. It is unofficial and not endorsed by The Graph. The current release is [v0.45.0-bloodrust.3](https://github.com/nuthatch-org/graph-node/releases/tag/v0.45.0-bloodrust.3), a prerelease. Try it on a copy of your database first.

Requirements: Linux x86_64 with glibc 2.30 or newer. All commands below are for Bash.

## Download and verify the current prerelease

Start in a new, empty directory:

```bash
curl -fLO https://github.com/nuthatch-org/graph-node/releases/download/v0.45.0-bloodrust.3/graph-node-generic
curl -fLO https://github.com/nuthatch-org/graph-node/releases/download/v0.45.0-bloodrust.3/SHA256SUMS
sha256sum -c SHA256SUMS --ignore-missing
```

Continue only if the checksum check reports that graph-node-generic is OK. Then:

```bash
chmod +x graph-node-generic
./graph-node-generic --version
```

The recommended binary is graph-node-generic. This prerelease reports v0.45.0-bloodrust.2+14 because it was built before tagging. That output is expected for this release.

A quickstart demo is coming back once it's been rerun end to end.

## Move an existing installation from stock graph-node v0.45.0

The current prerelease is described as a drop-in replacement for upstream v0.45.0, with the same configuration, CLI, database schema and API, and compatible migrations in both directions. This guide starts from upstream v0.45.0.

1. Download and verify the current prerelease using the commands above.
2. Keep a copy of your current stock binary and configuration.
3. Make a separate copy of your database using your existing backup procedure. Start the fork with your existing settings, changing the database connection so that it points only to that separate copy.
4. Compare query results and proofs of indexing with stock graph-node.
5. After that test, stop stock graph-node and start the fork with the existing configuration if you decide to switch.

If you run graph-node directly, the [fork README](https://github.com/nuthatch-org/graph-node/blob/71835c72796209a7be1498e5957058759a9862ad/README.md) uses this configuration pattern. Replace the placeholders; do not include angle brackets.

```bash
export POSTGRES_URL=postgresql://graph:PASSWORD@localhost:5432/graph-node
./graph-node-generic --postgres-url $POSTGRES_URL --ethereum-rpc mainnet:archive:https://your-rpc.example --ipfs 127.0.0.1:5001
```

Do not create a new database for an existing installation. Leave GRAPH_STORE_LZ4_TOAST unset during the first test; lz4 compression is disabled by default. The release notes report peak RAM usage 4 to 7 percent above stock.

To roll back, stop the fork and start your saved stock binary with the same configuration. Do not delete the database.
