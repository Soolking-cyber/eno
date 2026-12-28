#!/usr/bin/env bash
# The database tests: a fresh copy of a template, synthetic rows, the benchmark's role, then `cargo test`.
#   scripts/db-gate/test.sh [template]     default eno_public_tpl; eno_live_tpl where the private structure file exists
set -euo pipefail
. "$(dirname "$0")/lib.sh"
TPL="${1:-eno_public_tpl}"
DB=eno_gate_test
[ "${ENO_GATE_KEEP:-}" = 1 ] || "$REPO/scripts/db-gate/make-db.sh" "$TPL" "$DB"   # ENO_GATE_KEEP=1: the rows of the last run
cd "$REPO/rust/db-tests"
export ENO_GATE_TEST_DB; ENO_GATE_TEST_DB="$(gate_url "$DB")"
# The production login with the production list, for the tests of whole routes; those of the pool keep the benchmark's.
production() { DIRECT_URL="$ENO_GATE_TEST_DB" bun "$REPO/scripts/db-gate/role.mjs" "$@"; }
production --apply
trap 'production --undo >/dev/null' EXIT   # logins are the server's: role-test.sh makes the same one in another database
export NEXT_PUBLIC_ENO_EDITION=marketplace HIDDEN_DESK_OWNER_EMAILS=desk@l1.example.test   # the routes read these themselves
ENO_GATE_DATABASE_URL="$ENO_GATE_TEST_DB" cargo test -j4 --release -- --nocapture --test-threads=4
