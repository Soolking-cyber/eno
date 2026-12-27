#!/bin/bash
# The database login of the Rust service (eno_rust): made once on the server, by the owner's command. Shows no password and prints none.
#   run.sh --look   compares only (reads)          run.sh   makes the login and writes it into the Rust service's settings file
# The password is random, made here, and lives in one place: /opt/eno/secrets/eno-rs.env (root only). The running service is not touched.
set -euo pipefail
umask 077
HERE=$(cd "$(dirname "$0")" && pwd)
APP=${ENO_APP:-/opt/eno/app}; NEXT_ENV=${ENO_NEXT_ENV:-/opt/eno/secrets/eno-vn.env}; RS_ENV=${ENO_RS_ENV_FILE:-/opt/eno/secrets/eno-rs.env}
DB_HERE=${ENO_DB_HERE:-127.0.0.1:5433}; DB_THERE=${ENO_DB_THERE:-supabase-db:5432}
die(){ echo "[XX] $*" >&2; exit 1; }
[ -f "$RS_ENV" ] || die "$RS_ENV is missing"
exec 9>"${ENO_DEPLOY_LOCK:-/var/lock/eno-deploy.lock}"; flock -n 9 || die "a deploy is running: nothing was changed, try again later"
W=$(mktemp -d "${ENO_WORK:-/dev/shm}/eno-rs-login.XXXXXX"); trap 'cd /; rm -rf "$W"' EXIT
cp "$HERE/package.json" "$HERE/bun.lock" "$APP/scripts/db-gate/role.mjs" "$APP/scripts/db-gate/grants.toml" "$W/"
cd "$W"; bun install --frozen-lockfile --ignore-scripts >/dev/null 2>"$W/install.log" || { tail -3 "$W/install.log" >&2; die "the database driver could not be installed; nothing was changed"; }
# The owner's address as the site has it, reached from this machine. It stays in a file only root can read, in memory.
line=$(grep -E '^DIRECT_URL=' "$NEXT_ENV" | tail -1 | cut -d= -f2- | tr -d "\"'" || true); [ -n "$line" ] || die "no DIRECT_URL in the site's settings"
printf '%s\n' "$line" | sed -E "s#@[^/@]+/#@$DB_HERE/#" > "$W/owner"; unset line
role(){ bun --no-env-file role.mjs "$@" --owner-file "$W/owner"; }
if [ "${1:-}" = --look ]; then
  role --print > "$W/sql" || die "the database could not be asked"
  role --check || true; echo "--- what would be run:"; sed -E "s/(PASSWORD )'[^']*'/\1'***'/I" "$W/sql"; echo "[ok] looked only, nothing was changed"; exit 0
fi
[ $# = 0 ] || die "usage: run.sh [--look]"
# Once: a new password would lock out the service that runs with the old one.
! grep -qE '^ENO_RS_DATABASE_URL=' "$RS_ENV" || die "$RS_ENV has a database address already; nothing was changed"
od -An -N24 -tx1 /dev/urandom | tr -d ' \n' > "$W/password"; [ "$(wc -c < "$W/password" | tr -d ' ')" = 48 ] || die "no random password; nothing was changed"
# The new settings file is complete and beside the old one before the database learns the password.
NEW=$RS_ENV.new; trap 'cd /; rm -rf "$W"; rm -f "$NEW"' EXIT
[ -z "$(tail -c 1 "$RS_ENV")" ] || die "$RS_ENV does not end with a line break; nothing was changed"
install -m 600 "$RS_ENV" "$NEW" || die "cannot write beside $RS_ENV; nothing was changed"
printf 'ENO_RS_DATABASE_URL=postgres://eno_rust:%s@%s/postgres\n' "$(cat "$W/password")" "$DB_THERE" >> "$NEW" || die "cannot write $NEW; nothing was changed"
role --apply --password-file "$W/password" || die "the login was not made. The settings file is as it was; run this again"
role --check || die "the login has other rights than the list. Nothing uses it: the settings file is as it was. Run this again, or role.mjs --undo"
mv "$NEW" "$RS_ENV" || die "the login exists, but the settings file is as it was, so nothing uses it. Run this again"
echo "[ok] the login eno_rust exists with exactly the listed rights, and its address is in $RS_ENV"
echo "[ok] the running service was not touched. It takes the login with its next start (eno-rs-deploy.sh --again)."
