#!/usr/bin/env bash
# Template database `eno_public_tpl`: the same structure as far as this public repo describes it (schema.prisma plus our
# own DDL scripts). CI has nothing else. `diff-templates.sh` says what it misses.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$REPO"

# In order: a script may need the tables of an earlier one.
DDL="$(sed -e 's/#.*//' -e '/^[[:space:]]*$/d' scripts/db-gate/public-ddl.txt)"

load() {
  local url log; url="$(gate_url "$1")"; log="$GATE_HOME/template-public.log"; : > "$log"
  psql_gate "$1" < scripts/db-gate/supabase-stubs.sql
  # `migrate diff` never connects; prisma.config.ts only wants the variable set.
  DATABASE_URL="$url" DIRECT_URL="$url" bunx prisma migrate diff --from-empty --to-schema prisma/schema.prisma --script > "$GATE_HOME/prisma.sql"
  if grep -qiE '^[[:space:]]*(DROP|TRUNCATE)[[:space:]]' "$GATE_HOME/prisma.sql"; then
    echo 'migrate diff printed a destructive statement' >&2; exit 1
  fi
  psql_gate "$1" < "$GATE_HOME/prisma.sql" >/dev/null
  local step
  while read -r step; do
    echo "== $step" >> "$log"
    if [[ "$step" == drop:* ]]; then
      psql_gate "$1" -v names="$(cut -d' ' -f1 <<< "${step#drop:}")" >> "$log" 2>&1 <<'SQL'
select format('drop table %s cascade', oid::regclass) from pg_class
 where relnamespace = 'public'::regnamespace and relkind = 'r' and relname like any (string_to_array(:'names', ',')) \gexec
SQL
      step="${step#* }"
    fi
    # shellcheck disable=SC2086 — a line may carry arguments.
    case "$step" in
      *.sql) psql_gate "$1" < "$step" ;;
      *) env DATABASE_URL="$url" DIRECT_URL="$url" bun --preload ./scripts/db-gate/plain-postgres.mjs $step < /dev/null ;;
    esac >> "$log" 2>&1 || { echo "FAILED: $step (see $log)" >&2; tail -5 "$log" >&2; exit 1; }
  done <<< "$DDL"
  # Production switches it on for every new table (rls-guard.sql, an event trigger); the tables above are older than it here.
  psql_gate "$1" -At <<'SQL' >> "$log"
select format('alter table %s enable row level security', oid::regclass) from pg_class
 where relnamespace = 'public'::regnamespace and relkind = 'r' and not relrowsecurity \gexec
SQL
}
build_template eno_public_tpl load
