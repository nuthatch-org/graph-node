#!/usr/bin/env bash
# Template databases for graph-node runs: migrate once, then copy with
# CREATE DATABASE ... TEMPLATE for every run.
#
# Usage: pg_template.sh ensure GRAPH_NODE_BIN   print the template's name,
#                                               building it first if needed
# Sourced, it provides pgt_ensure.
#
# Needs a Postgres superuser via PGHOST/PGPORT/PGUSER/PGPASSWORD (set PGPASSWORD
# even with trust auth) and IPFS at IPFS_URL. Single shard only: a sharded
# setup stores database names in its foreign servers.
#
# The name hashes the graph-node binary (it embeds the migrations), the
# Postgres and extension versions and the settings below, so a change to any
# of them builds a new template. Old ones stay until you drop them.

PGT_EXTENSIONS="pg_trgm btree_gist postgres_fdw pg_stat_statements"

pgt_sql() { psql -X -At -v ON_ERROR_STOP=1 -d "${2:-postgres}" -c "$1"; }

pgt_name() {
  local bin state
  bin=$(sha256sum <"$1") || return 1
  state=$(pgt_sql "
    select name || '=' || setting from pg_settings where name in (
      'server_version_num', 'server_encoding', 'shared_preload_libraries',
      'default_table_access_method', 'default_toast_compression',
      'standard_conforming_strings')
    union all
    select name || '=' || default_version from pg_available_extensions
    where name = any(string_to_array('$PGT_EXTENSIONS', ' '))
    order by 1") || return 1
  printf 'gn_tpl_%s\n' "$(printf '%s\n%s\n' "$bin" "$state" | sha256sum | cut -c1-16)"
}

# Start graph-node on an empty database until it has migrated it, then stop it.
pgt_migrate() (
  bin=$1 db=$2 port=${PGT_ADMIN_PORT:-18720}
  work=$(mktemp -d "${TMPDIR:-/tmp}/pg-template.XXXXXX")
  log=$work/log
  pid=
  trap 'if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
    rm -f "$log" "$work/config.toml"; rmdir "$work"' EXIT
  # No chains: the template must not hold any chain's rows.
  printf '%s\n' '[store.primary]' \
    "connection = \"postgresql://$PGUSER${PGPASSWORD:+:$PGPASSWORD}@${PGHOST:-127.0.0.1}:${PGPORT:-5432}/$db\"" \
    'pool_size = 10' \
    '[deployment]' '[[deployment.rule]]' 'indexers = ["default"]' \
    '[chains]' 'ingestor = "default"' >"$work/config.toml"
  if curl -s -o /dev/null "http://127.0.0.1:$port"; then echo "port $port is already in use" >&2; exit 1; fi
  "$bin" --config "$work/config.toml" \
    --ipfs "${IPFS_URL:-http://127.0.0.1:5001}" --admin-port "$port" \
    --http-port $((port + 1)) --index-node-port $((port + 2)) --metrics-port $((port + 3)) \
    >"$log" 2>&1 &
  pid=$!
  # The servers only start once the store has been set up.
  for _ in $(seq 600); do
    curl -s -o /dev/null "http://127.0.0.1:$port" && exit 0
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
  done
  tail -20 "$log" >&2
  echo "graph-node did not finish migrating $db" >&2
  exit 1
)

pgt_exists() { [ "$(pgt_sql "select 1 from pg_database where datname = '$1'")" = 1 ]; }

# Print the name of the migrated template for the given graph-node binary.
# Every step exits on failure itself: a caller testing the result would turn
# `set -e` off, and a half-migrated database must never become a template.
pgt_ensure() (
  tpl=$(pgt_name "$1") || exit 1
  if pgt_exists "$tpl"; then echo "$tpl"; exit 0; fi
  # Build under a private name and rename, so a half-built or concurrently
  # built template is never visible.
  tmp=${tpl}_build_$BASHPID
  trap 'dropdb --if-exists --force "$tmp" >&2' EXIT
  createdb -T template0 -E UTF8 --lc-collate=C --lc-ctype=C "$tmp" || exit 1
  for ext in $PGT_EXTENSIONS; do pgt_sql "create extension $ext" "$tmp" >/dev/null || exit 1; done
  pgt_migrate "$1" "$tmp" || exit 1
  # graph-node starts its servers even if it could not reach the database.
  [ "$(pgt_sql 'select count(*) > 0 from __diesel_schema_migrations' "$tmp")" = t ] || exit 1
  # No new connections, and none left over: copying needs an idle source.
  pgt_sql "alter database $tmp allow_connections false" >/dev/null || exit 1
  pgt_sql "select pg_terminate_backend(pid, 10000) from pg_stat_activity where datname = '$tmp'" >/dev/null || exit 1
  if pgt_sql "alter database $tmp rename to $tpl" >/dev/null; then
    trap - EXIT # nothing left to drop
  else
    pgt_exists "$tpl" || exit 1 # someone else built it first; the trap drops ours
  fi
  echo "$tpl"
)

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  set -euo pipefail
  if [ $# != 2 ] || [ "$1" != ensure ]; then
    echo "usage: $0 ensure GRAPH_NODE_BIN" >&2
    exit 2
  fi
  pgt_ensure "$2"
fi
