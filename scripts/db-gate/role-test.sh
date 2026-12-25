#!/usr/bin/env bash
# `role.mjs` against its own promises: production's grants.toml applies cleanly to an empty copy of the structure, and
# `--check` finds each way the login could gain or lose a right.
#   scripts/db-gate/role-test.sh [template]
set -euo pipefail
. "$(dirname "$0")/lib.sh"
DB=eno_gate_role
psql_quick postgres -c "drop database if exists $DB" -c "create database $DB template ${1:-eno_public_tpl}" -c 'drop role if exists gate_admin' 2>/dev/null
export DIRECT_URL; DIRECT_URL="$(gate_url "$DB")"
role() { bun "$REPO/scripts/db-gate/role.mjs" "$@"; }
fail() { echo "FAIL $1" >&2; exit 1; }

! ENO_RUST_PASSWORD=short role --apply >/dev/null 2>&1 || fail 'a short password was accepted'
ENO_RUST_PASSWORD="$(od -An -tx1 -N24 /dev/urandom | tr -d ' \n')" role --apply
role --apply >/dev/null || fail 'the second run differs'
role --check
[ "$(psql_quick postgres -Atc "select left(rolpassword, 14) from pg_authid where rolname = 'eno_rust'")" = 'SCRAM-SHA-256$' ] || fail 'password form'

# What somebody might do by hand → how to undo it.
planted() {
  psql_quick "$DB" -c "$1"
  if out="$(${CHECK:-role} --check 2>&1)"; then fail "not noticed: $1"; fi
  echo "ok  $(sed -n 2p <<< "$out" | xargs -0 printf '%s' | cut -c1-90)   ← $1"
  psql_quick "$DB" -c "$2"
}
planted 'grant select on "Profile" to eno_rust' 'revoke select on "Profile" from eno_rust'
planted 'grant select (email) on "Profile" to public' 'revoke select (email) on "Profile" from public'
planted 'grant truncate on "Listing" to eno_rust' 'revoke truncate on "Listing" from eno_rust'
planted 'alter role eno_rust bypassrls' 'alter role eno_rust nobypassrls'
planted 'alter role eno_rust set statement_timeout = 0' "alter role eno_rust set statement_timeout = '30s'"
planted 'grant service_role to eno_rust' 'revoke service_role from eno_rust'
planted 'create function public.gate_x() returns int language sql security definer as $$select 1$$; grant execute on function public.gate_x() to public' 'drop function public.gate_x()'
planted 'revoke execute on function kv_get(text) from eno_rust' 'grant execute on function kv_get(text) to eno_rust'
planted 'grant usage on schema auth to eno_rust; grant select on auth.users to eno_rust' 'revoke all on auth.users from eno_rust; revoke usage on schema auth from eno_rust'
planted 'create policy eno_rust_select on "Order" for select to eno_rust using (true)' 'drop policy eno_rust_select on "Order"'
planted 'create policy eno_rust_x on "Listing" as restrictive for select to eno_rust using (false)' 'drop policy eno_rust_x on "Listing"'
planted 'create policy eno_rust_old on "Listing" for select to public using (true)' 'drop policy eno_rust_old on "Listing"'
planted 'grant select on sequence social_posts_id_seq to eno_rust' 'revoke select on sequence social_posts_id_seq from eno_rust'
planted 'alter role eno_rust set search_path = auth' 'alter role eno_rust set search_path = public'
planted 'grant create on schema public to public' 'revoke create on schema public from public'
planted 'grant usage on sequence social_posts_id_seq to eno_rust' 'revoke usage on sequence social_posts_id_seq from eno_rust'
role --check

# With tables in the file: a policy somebody changed is as wrong as a missing one, and --apply repairs it.
TABLES="$REPO/scripts/db-gate/bench/grants.toml"
bench() { role --grants "$TABLES" "$@"; }
bench --apply
psql_quick "$DB" -c 'alter policy eno_rust_bench_select on "Listing" using (false)'
if bench --check >/dev/null 2>&1; then fail 'a changed policy was not noticed'; fi
bench --apply
bench --check

# A sequence in the file, and a policy of somebody else that hides rows from everybody.
sed 's/^sequences = .*/sequences = ["social_posts_id_seq"]/' "$TABLES" > "$GATE_HOME/sequence.toml"
TABLES="$GATE_HOME/sequence.toml"
bench --apply
CHECK=bench
planted 'revoke usage on sequence social_posts_id_seq from eno_rust_bench; grant select on sequence social_posts_id_seq to eno_rust_bench' 'revoke select on sequence social_posts_id_seq from eno_rust_bench; grant usage on sequence social_posts_id_seq to eno_rust_bench'
planted 'create policy everybody on "Listing" as restrictive for select to public using (false)' 'drop policy everybody on "Listing"'
CHECK=role
TABLES="$REPO/scripts/db-gate/bench/grants.toml"
bench --apply

# Two logins in one database: applying the shorter name leaves the longer one's policies alone.
role --apply
bench --check

# Production's own login is no superuser: it owns the tables and may create roles, and that has to be enough.
psql_quick "$DB" -c 'drop owned by eno_rust' -c 'drop role eno_rust' -c 'create role gate_admin login createrole createdb bypassrls' -c "alter database $DB owner to gate_admin"
psql_gate "$DB" -At <<'SQL' >/dev/null
select format('alter table %s owner to gate_admin', oid::regclass) from pg_class where relnamespace = 'public'::regnamespace and relkind in ('r', 'v', 'm') \gexec
select format('alter function %s owner to gate_admin', p.oid::regprocedure) from pg_proc p where pronamespace = 'public'::regnamespace
   and prorettype <> 'event_trigger'::regtype and not exists (select 1 from pg_depend d where d.objid = p.oid and d.deptype = 'e') \gexec
SQL
DIRECT_URL="$(gate_url "$DB" gate_admin)"
ENO_RUST_PASSWORD="$(od -An -tx1 -N24 /dev/urandom | tr -d ' \n')" role --apply
role --check

psql_quick postgres -c "drop database $DB" -c 'drop role eno_rust' -c 'drop role gate_admin'
echo 'role-test: done'
