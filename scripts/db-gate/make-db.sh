#!/usr/bin/env bash
# make-db.sh <template> <name>: a copy of the template with the synthetic rows and the benchmark's role.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
TPL="$1"; NAME="$2"
case "$NAME" in eno_gate_*) ;; *) echo "the name must start with eno_gate_" >&2; exit 1 ;; esac
psql_quick postgres -c "drop database if exists $NAME" -c "create database $NAME template $TPL"
psql_gate "$NAME" < "$REPO/scripts/db-gate/bench/seed.sql"
DIRECT_URL="$(gate_url "$NAME")" bun "$REPO/scripts/db-gate/role.mjs" --grants "$REPO/scripts/db-gate/bench/grants.toml" --apply
