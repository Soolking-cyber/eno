#!/usr/bin/env bash
# What `eno_live_tpl` has and `eno_public_tpl` lacks, and the reverse. ⛔ The answer describes production, so it is written
# next to the private structure file and never printed.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
OUT="$(dirname "${ENO_DB_SCHEMA_FILE:-$HOME/eno-rust-private/schema-public.sql}")/template-differences.md"
case "$OUT" in "$REPO"/*) echo "the note must stay outside the repo" >&2; exit 1 ;; esac
DIR="$(mktemp -d)"; trap 'rm -rf "$DIR"' EXIT

list() {
  psql_gate "$1" -At <<'SQL'
select 'table ' || relname || case when relpersistence = 'u' then ' (unlogged)' else '' end || case when relrowsecurity then '' else ' (no row security)' end from pg_class where relnamespace = 'public'::regnamespace and relkind = 'r'
union all select 'column ' || c.relname || '.' || a.attname || ' ' || format_type(a.atttypid, a.atttypmod) || case when a.attnotnull then ' not null' else '' end || coalesce(' default ' || pg_get_expr(d.adbin, d.adrelid), '')
  from pg_attribute a join pg_class c on c.oid = a.attrelid left join pg_attrdef d on d.adrelid = c.oid and d.adnum = a.attnum where c.relnamespace = 'public'::regnamespace and c.relkind = 'r' and a.attnum > 0 and not a.attisdropped
union all select 'index ' || pg_get_indexdef(indexrelid) from pg_index i join pg_class c on c.oid = i.indrelid where c.relnamespace = 'public'::regnamespace
union all select 'constraint ' || c.relname || ' ' || k.conname || ' ' || pg_get_constraintdef(k.oid) from pg_constraint k join pg_class c on c.oid = k.conrelid where c.relnamespace = 'public'::regnamespace
union all select 'trigger ' || pg_get_triggerdef(t.oid) from pg_trigger t join pg_class c on c.oid = t.tgrelid where c.relnamespace = 'public'::regnamespace and not t.tgisinternal
union all select 'function ' || p.oid::regprocedure || ' ' || case when prosecdef then 'definer' else 'invoker' end || ' ' || md5(regexp_replace(prosrc, '\s+', ' ', 'g')) from pg_proc p where pronamespace = 'public'::regnamespace and not exists (select 1 from pg_depend d where d.objid = p.oid and d.deptype = 'e')
union all select 'policy ' || tablename || ' ' || policyname || ' ' || cmd || ' ' || roles::text || ' ' || coalesce(qual, '') || ' ' || coalesce(with_check, '') from pg_policies where schemaname = 'public'
SQL
}
list eno_live_tpl | LC_ALL=C sort > "$DIR/live"
list eno_public_tpl | LC_ALL=C sort > "$DIR/public"
umask 077
{
  echo "# Live structure against the public CI template"
  echo "Written by scripts/db-gate/diff-templates.sh. PRIVATE: never copy into the repo."
  for kind in table column index constraint trigger function policy; do
    echo; echo "## $kind: $(grep -c "^$kind " "$DIR/live") live, $(grep -c "^$kind " "$DIR/public") public"
    echo; echo "Only live:"; LC_ALL=C comm -23 "$DIR/live" "$DIR/public" | grep "^$kind " | sed 's/^/- /' || true
    echo; echo "Only public:"; LC_ALL=C comm -13 "$DIR/live" "$DIR/public" | grep "^$kind " | sed 's/^/- /' || true
  done
} > "$OUT"
for kind in table column index constraint trigger function policy; do
  echo "$kind: $(LC_ALL=C comm -23 "$DIR/live" "$DIR/public" | grep -c "^$kind ") only live, $(LC_ALL=C comm -13 "$DIR/live" "$DIR/public" | grep -c "^$kind ") only public"
done
echo "details: $OUT"
