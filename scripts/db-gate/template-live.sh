#!/usr/bin/env bash
# Template database `eno_live_tpl`: the production structure, from a dump that is never committed.
#   ENO_DB_SCHEMA_FILE  default ~/eno-rust-private/schema-public.sql  (pg_dump --schema-only --schema=public)
# A file `prelude.sql` beside it, if present, runs first (roles the dump names and the repo does not).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
FILE="${ENO_DB_SCHEMA_FILE:-$HOME/eno-rust-private/schema-public.sql}"
[ -r "$FILE" ] || { echo "no structure file at $FILE" >&2; exit 1; }

load() {
  psql_gate "$1" < "$REPO/scripts/db-gate/supabase-stubs.sql"
  local prelude; prelude="$(dirname "$FILE")/prelude.sql"
  if [ -r "$prelude" ]; then psql_gate "$1" < "$prelude"; fi
  # template0 already has the empty schema the dump creates.
  local edit='s/^CREATE SCHEMA public;$/-- &/'
  if [ -n "$(psql_quick "$1" -Atc "select 1 from pg_available_extensions where name = 'vector'")" ]; then
    psql_quick "$1" -c 'create extension vector with schema public'
  else
    echo 'pgvector is not installed: the picture-hash index (ListingImageHash) is left out' >&2
    edit="$edit; / USING hnsw /s/^/-- /"
  fi
  sed "$edit" "$FILE" | psql_gate "$1" >/dev/null
}
build_template eno_live_tpl load
