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

# What somebody might do by hand → how to undo it. Tables that are not in the file: a REVOKE of the whole table takes its columns too.
planted() {
  psql_quick "$DB" -c "$1"
  if out="$(${CHECK:-role} --check 2>&1)"; then fail "not noticed: $1"; fi
  echo "ok  $(sed -n 3p <<< "$out" | xargs -0 printf '%s' | cut -c1-90)   ← $1"
  psql_quick "$DB" -c "$2"
}
planted 'grant select on "ForumComment" to eno_rust' 'revoke select on "ForumComment" from eno_rust'
planted 'grant select (body) on "ForumComment" to public' 'revoke select (body) on "ForumComment" from public'
planted 'grant select (email) on "Profile" to eno_rust' 'revoke select (email) on "Profile" from eno_rust'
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

# A condition: a policy without it is another one, and so is one with other words.
psql_quick "$DB" -c 'alter policy eno_rust_insert on "Report" with check (true)'
if role --check >/dev/null 2>&1; then fail 'a condition that is gone was not noticed'; fi
psql_quick "$DB" -c "alter policy eno_rust_insert on \"Report\" with check (status <> 'x')"
if role --check >/dev/null 2>&1; then fail 'another condition was not noticed'; fi
role --apply
role --check
sed "s/^insert_if = \"(status = 'open'::text)\"/insert_if = \"status = 'open'\"/" "$REPO/scripts/db-gate/grants.toml" > "$GATE_HOME/form.toml"
if out="$(role --apply --grants "$GATE_HOME/form.toml" 2>&1)"; then fail 'a condition in another form was accepted'; fi
grep -qF "(status = 'open'::text)" <<< "$out" || fail "the form is not shown: $out"
sed "/^insert_if = \"(status = /s/^insert_if/delete_if/" "$REPO/scripts/db-gate/grants.toml" > "$GATE_HOME/form.toml"
if out="$(role --check --grants "$GATE_HOME/form.toml" 2>&1)"; then fail 'a condition without its right was accepted'; fi
grep -qF 'Report: delete_if is a condition for delete' <<< "$out" || fail "refused for another reason: $out"
role --check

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

# From here on as an owner of the tables who is no superuser.
psql_quick "$DB" -c 'drop owned by eno_rust' -c 'drop role eno_rust' -c 'create role gate_admin login createrole createdb bypassrls' -c "alter database $DB owner to gate_admin"
psql_gate "$DB" -At <<'SQL' >/dev/null
select format('alter table %s owner to gate_admin', oid::regclass) from pg_class where relnamespace = 'public'::regnamespace and relkind in ('r', 'v', 'm') \gexec
select format('alter function %s owner to gate_admin', p.oid::regprocedure) from pg_proc p where pronamespace = 'public'::regnamespace
   and prorettype <> 'event_trigger'::regtype and not exists (select 1 from pg_depend d where d.objid = p.oid and d.deptype = 'e') \gexec
SQL
unset DIRECT_URL
OWNER="$GATE_HOME/owner"; TYPED="$GATE_HOME/typed"
install -m 600 /dev/null "$OWNER"; install -m 600 /dev/null "$TYPED"
gate_url "$DB" gate_admin > "$OWNER"
random() { od -An -tx1 -N24 /dev/urandom | tr -d ' \n'; }
random > "$TYPED"
role() { bun "$REPO/scripts/db-gate/role.mjs" --owner-file "$OWNER" "$@"; }
# Is this the password the server knows?
known() {
  STORED="$(psql_quick postgres -Atc "select rolpassword from pg_authid where rolname = 'eno_rust'")" bun -e '
    const { createHash, createHmac, pbkdf2Sync } = require("node:crypto")
    const [, rounds, salt, stored] = process.env.STORED.match(/^SCRAM-SHA-256\$(\d+):([^$]+)\$([^:]+):/)
    const key = pbkdf2Sync((await Bun.stdin.text()).trim(), Buffer.from(salt, "base64"), Number(rounds), 32, "sha256")
    process.exit(createHash("sha256").update(createHmac("sha256", key).update("Client Key").digest()).digest("base64") === stored ? 0 : 1)'
}
holds() { psql_quick "$DB" -Atc "select (select count(*) from pg_roles where rolname = 'eno_rust') + (select count(*) from pg_policies where policyname like 'eno\_rust\_%' and policyname not like 'eno\_rust\_bench%')"; }
says() { local want="$1" out; shift; if out="$("$@" 2>&1)"; then fail "accepted: $*"; fi; grep -qF -- "$want" <<< "$out" || fail "refused without saying '$want': $out"; }

chmod 640 "$TYPED"; says 'chmod 600' role --apply --password-file "$TYPED"; chmod 600 "$TYPED"
chmod 644 "$OWNER"; says 'chmod 600' role --check; chmod 600 "$OWNER"
for wrong in postgres:hunter2@nowhere postgres://admin:1/hunter2@nowhere/x hunter2; do
  install -m 600 /dev/null "$GATE_HOME/wrong"; echo "$wrong" > "$GATE_HOME/wrong"
  if out="$(bun "$REPO/scripts/db-gate/role.mjs" --check --owner-file "$GATE_HOME/wrong" 2>&1)"; then fail "accepted $wrong"; fi
  [ "$out" = "the owner's login is not an address postgres://user:password@host:port/database" ] || fail "said about $wrong: $out"
done
says usage bun "$REPO/scripts/db-gate/role.mjs" --check </dev/null
says usage role --undo --aply
says 'needs a terminal' env ENO_RUST_PASSWORD="$(random)" bun "$REPO/scripts/db-gate/role.mjs" --owner-file "$OWNER" --apply --ask-password </dev/null

role --apply --password-file "$TYPED"
role --check
known < "$TYPED" || fail 'not the password of the file'

# A change: another list, and back.
sed -E -e 's/"found", "fetchedAt"\]/"found"]/' -e '/^update(_if|_to)? = /d' "$REPO/scripts/db-gate/grants.toml" > "$GATE_HOME/less.toml"
role --apply --grants "$GATE_HOME/less.toml"
if role --check >/dev/null 2>&1; then fail 'the change was not noticed'; fi
role --apply
role --check
known < "$TYPED" || fail 'a change of rights changed the password'

# The undo: nothing by halves, not under a running service, everything it gave, and nobody else's.
# The login itself and one policy for each command of the list.
all=$((1 + $(grep -cE '^(select|insert|update|delete) = ' "$REPO/scripts/db-gate/grants.toml")))
[ "$(holds)" = "$all" ] || fail "not one policy for each command: $(holds) instead of $all"
role --undo --print | grep -q '^DROP ROLE "eno_rust";$' || fail 'undo --print'
[ "$(holds)" = "$all" ] || fail "undo --print changed something: $(holds)"
psql "$(gate_url "$DB" eno_rust)" -Xqc 'select pg_sleep(20)' >/dev/null 2>&1 & sleeper=$!
for _ in $(seq 50); do [ "$(psql_quick postgres -Atc "select count(*) from pg_stat_activity where usename = 'eno_rust'")" = 1 ] && break; sleep 0.1; done
says 'open connection' role --undo
psql_quick postgres -Atc "select pg_terminate_backend(pid) from pg_stat_activity where usename = 'eno_rust'" >/dev/null; wait "$sleeper" || true
psql_quick "$DB" -c 'create table auth.gate_x (a int)' -c 'create policy x on auth.gate_x to eno_rust'
says 'policy x on table auth.gate_x' role --undo
[ "$(holds)" = "$all" ] || fail "a refused undo changed something: $(holds)"
psql_quick "$DB" -c 'drop table auth.gate_x'
role --undo
[ "$(holds)" = 0 ] || fail 'the undo left something'
role --undo | grep -q 'nothing to undo' || fail 'a second undo'
DIRECT_URL="$(gate_url "$DB")" bun "$REPO/scripts/db-gate/role.mjs" --grants "$TABLES" --check

# Typed on a terminal: the owner's login, then the password twice. Nothing of it is shown.
random > "$TYPED"
python3 - "$OWNER" "$TYPED" bun "$REPO/scripts/db-gate/role.mjs" --apply <<'PY' || fail 'typing the secrets'
import os, pty, sys
owner, secret = (open(f).read().strip() for f in sys.argv[1:3])
pid, fd = pty.fork()
if pid == 0:
    os.execvp(sys.argv[3], sys.argv[3:])
said, answers = b"", [(b"(not shown): ", owner), (b"(not shown): ", secret + "x\x7f"), (b"again: ", secret)]
while True:
    try:
        new = os.read(fd, 4096)
    except OSError:
        new = b""
    if not new:
        break
    said += new
    if answers and said.endswith(answers[0][0]):
        os.write(fd, answers.pop(0)[1].encode() + b"\r")
code = os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1])
shown = owner.encode() in said or secret.encode() in said
if code or shown or answers:
    sys.exit(f"exit {code}, shown {shown}, {len(answers)} not asked: {said if not shown else ''}")
PY
known < "$TYPED" || fail 'not the password that was typed'
role --check
role --undo

rm -f "$OWNER" "$TYPED" "$GATE_HOME/wrong"
psql_quick postgres -c "drop database $DB" -c 'drop role gate_admin'
echo 'role-test: done'
