#!/usr/bin/env bash
# Checks the SQL of `eno-db` against the public template and rewrites its `.sqlx` files, which let everybody else (and the
# image build) compile without a database. With --check it only fails when the committed files are out of date.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
CRATE="$REPO/rust/crates/eno-db"
OUT="$(mktemp -d)"; trap 'rm -rf "$OUT"' EXIT
cd "$CRATE"
touch src/lib.rs
SQLX_OFFLINE=false SQLX_OFFLINE_DIR="$OUT" ENO_GATE_DATABASE_URL="$(gate_url eno_public_tpl)" cargo check -j4 --target-dir "$REPO/rust/target/prepare"
[ -n "$(ls "$OUT")" ] || { echo 'no query was compiled' >&2; exit 1; }
if [ "${1:-}" = --check ]; then
  diff -r "$OUT" .sqlx || { echo 'the .sqlx files are out of date: run scripts/db-gate/prepare.sh' >&2; exit 1; }
else
  rm -rf .sqlx && mkdir .sqlx && cp "$OUT"/*.json .sqlx/
fi
echo "$(ls "$OUT" | wc -l | tr -d ' ') queries checked"
