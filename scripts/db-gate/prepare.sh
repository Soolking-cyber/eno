#!/usr/bin/env bash
# Checks the SQL of the crates that ask Postgres against the public template and rewrites their `.sqlx` files, which let everybody
# else (and the image build) compile without a database. With --check it only fails when the committed files are out of date.
# A crate is one of them when it has a `sqlx.toml`.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
OUT="$(mktemp -d)"; trap 'rm -rf "$OUT"' EXIT
export SQLX_OFFLINE=false ENO_GATE_DATABASE_URL; ENO_GATE_DATABASE_URL="$(gate_url eno_public_tpl)"
export SQLX_OFFLINE_DIR="$OUT/now"
check() { cargo check -j4 --target-dir "$REPO/rust/target/prepare"; }
count=0
for toml in "$REPO"/rust/crates/*/sqlx.toml; do
  crate="$(dirname "$toml")"; name="$(basename "$crate")"
  cd "$crate"
  # Twice: the crates it is built on write their queries into the same folder when they are compiled, so only the second run counts.
  mkdir -p "$OUT/now"; check
  rm -rf "$OUT/now"; mkdir "$OUT/now"; touch src/lib.rs; check
  mv "$OUT/now" "$OUT/$name"
  [ -n "$(ls "$OUT/$name")" ] || { echo "$name: no query was compiled" >&2; exit 1; }
  if [ "${1:-}" = --check ]; then
    diff -r "$OUT/$name" .sqlx || { echo "$name: the .sqlx files are out of date: run scripts/db-gate/prepare.sh" >&2; exit 1; }
  else
    rm -rf .sqlx && mkdir .sqlx && cp "$OUT/$name"/*.json .sqlx/
  fi
  count=$((count + $(ls "$OUT/$name" | wc -l)))
done
[ "$count" -gt 0 ] || { echo 'no crate with queries was found' >&2; exit 1; }
echo "$count queries checked"
