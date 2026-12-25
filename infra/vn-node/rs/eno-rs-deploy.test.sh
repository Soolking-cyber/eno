#!/usr/bin/env bash
# Runs eno-rs-deploy.sh against stand-ins for docker, gh and curl: no daemon, no network, no server paths.
#   bash infra/vn-node/rs/eno-rs-deploy.test.sh
# The stand-ins keep the running slots as files, so a test can see which slot runs which image afterwards.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
SCRIPT=${ENO_RS_DEPLOY_SCRIPT:-$HERE/eno-rs-deploy.sh}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir "$T/bin"
FAILED=0
A=$(printf 'a%.0s' {1..40}); B=$(printf 'b%.0s' {1..40}); C=$(printf 'c%.0s' {1..40})

# The digest of a commit's image is the checksum of its manifest, as in a registry.
sum(){ if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi | cut -c1-64; }
digest(){ printf 'sha256:%s' "$(printf 'manifest of %s' "$1" | sum)"; }
export DIGESTS=$T/digests
for c in "$A" "$B" "$C"; do echo "$(digest "$c") $c"; done > "$DIGESTS"

cat > "$T/bin/docker" <<'STUB'
#!/usr/bin/env bash
echo "docker $*" >> "$W/calls"
IMAGE=ghcr.io/soolking-cyber/eno-rs
commit_of(){ case $1 in *:sha-*) echo "${1##*:sha-}";; *@sha256:*) sed -n "s/^${1##*@} //p" "$DIGESTS";; esac; }
last=${!#}
case "$1 ${2:-}" in
  "tag "*) ;;
  "pull "*) grep -x "$(commit_of "$last")" "$W/registry" >> "$W/local";;
  "image inspect")
    c=$(commit_of "$last")
    case $* in
      *Labels*) cat "$W/label" 2>/dev/null || echo "$c";;
    esac;;
  "inspect "*) [ -f "$W/slots/$last" ] || exit 1; c=$(cat "$W/slots/$last"); echo "true $IMAGE@$(sed -n "s/ $c\$//p" "$DIGESTS")";;
  "ps "*) ls "$W/slots";;
  "images "*) sort -u "$W/local" | sed "s|^|$IMAGE:sha-|"; echo "$IMAGE:<none>";;
  "rmi "*) sed -i.old "/^$(commit_of "$last")\$/d" "$W/local";;
  "logs "*) echo "log line of $last";;
  "compose "*)
    [ -f "$ENO_RS_ENV_FILE" ] || exit 1
    case " $* " in
      *" up "*) [ ! -e "$W/new-login" ] || rm "$W/no-database" "$W/new-login"; [ ! -e "$W/up-fails" ] && commit_of "$ENO_RS_IMAGE" > "$W/slots/$last";;
      *" stop "*) rm "$W/slots/$last";;
      *) exit 64;;
    esac;;
  *) echo "unexpected: docker $*" >&2; exit 64;;
esac
STUB
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "gh $*" >> "$W/calls"
case "$*" in
  --version) echo "gh version $(cat "$W/gh-version") (2026-01-01)"; exit;;
  "attestation verify --help") [ -e "$W/gh-options" ] && cat "$W/gh-options" || echo "--bundle --source-digest --source-ref --signer-workflow --deny-self-hosted-runners"; exit;;
  "attestation verify "*) ;;
  *) exit 64;;
esac
# A login must reach gh neither from the environment nor from this machine's own settings.
[ -z "${GH_TOKEN:-}${GITHUB_TOKEN:-}" ] && [ -n "$GH_CONFIG_DIR" ] && [ ! -e "$GH_CONFIG_DIR" ] || exit 65
for ((i = 1; i < $#; i++)); do n=$((i + 1)); case ${!i} in --source-digest) sha=${!n};; --bundle) bundle=${!n};; esac; done
[ "$(cat "$3")" = "manifest of $sha" ] && grep -qF "\"of\": \"$sha\"" "$bundle"
STUB
cat > "$T/bin/curl" <<'STUB'
#!/usr/bin/env bash
url=''; secret=''
for a in "$@"; do case $a in http://*|https://*) url=$a;; --config) read -r secret;; esac; done
# GitHub and the registry: the answer, then its status, as eno-rs-image.py asks for it.
case $url in https://*)
  echo "curl $url" >> "$W/calls"
  case " $* " in *[Aa]uthorization:*api.github.com*) exit 64;; esac
  [ ! -e "$W/github-code" ] || { printf 'sorry\n%s' "$(cat "$W/github-code")"; exit; }
  case $url in
    https://api.github.com/*/workflows/*)
      file=${url##*/workflows/}; file=${file%%/*}; sha=${url##*head_sha=}; sha=${sha%%&*}; read -r status conclusion < "$W/${file%.yml}"
      [ "$status" = none ] && printf '{"workflow_runs":[]}' || printf '{"workflow_runs":[{"head_sha":"%s","head_branch":"main","event":"push","path":".github/workflows/%s","run_number":1,"status":"%s","conclusion":"%s","html_url":"x"}]}' "$sha" "$file" "$status" "$conclusion";;
    https://ghcr.io/token*) printf '{"token":"anonymous"}';;
    https://ghcr.io/v2/soolking-cyber/eno-rs/manifests/*)
      c=${url##*/}; case $c in sha-*) c=${c#sha-};; *) c=$(sed -n "s/^$c //p" "$DIGESTS");; esac
      grep -qx "$c" "$W/registry" || { printf 'no\n404'; exit; }
      printf 'manifest of %s' "$c"; case $url in *sha256:*) cat "$W/tampered" 2>/dev/null;; esac;;
    https://api.github.com/repos/Soolking-cyber/eno/attestations/sha256:*)
      c=$(sed -n "s/^${url##*/} //p" "$DIGESTS"); if [ -e "$W/bundles" ]; then cat "$W/bundles"; else printf '{"attestations":[{"bundle":{"of":"%s"}}]}' "$c"; fi;;
    *) exit 64;;
  esac
  printf '\n200'; exit;;
esac
# nginx on loopback: which port it asks first.
case $url in http://127.0.0.1:8181/api/geo) [ -s "$W/nginx" ] || exit 7; printf 'HTTP/1.1 403 Forbidden\r\nX-Eno-Served: 127.0.0.1:%s\r\n\r\n' "$(cat "$W/nginx")"; exit;; esac
case $url in http://127.0.0.1:3003/*) slot=eno-rs-a;; http://127.0.0.1:3013/*) slot=eno-rs-b;; *) exit 64;; esac
[ -f "$W/slots/$slot" ] || exit 7
sha=$(cat "$W/slots/$slot")
case $url in
  */readyz)
    [ "$sha" != "$(cat "$W/unready" 2>/dev/null)" ] || exit 22
    [ -e "$W/wrong-build" ] && sha=dev
    # no-database: the slots that do not reach it. Real curl prints a 503 only without -f.
    if grep -qx "$slot" "$W/no-database" 2>/dev/null; then
      for a in "$@"; do case $a in --*) ;; -*f*) exit 22;; esac; done
      echo "$slot" >> "$W/asked"
      # comes-up: how often a slot has to be asked until it reaches the database.
      [ "$(grep -cx "$slot" "$W/asked")" -le "$(cat "$W/comes-up" 2>/dev/null || echo 999)" ] || { echo "{\"ok\":true,\"sha\":\"$sha\",\"failing\":[]}"; exit 0; }
      echo "{\"ok\":false,\"sha\":\"$sha\",\"failing\":[\"database\"]}"; exit 0
    fi
    echo "{\"ok\":true,\"sha\":\"$sha\",\"failing\":[]}";;
  # As the guard answers: `-w` prints the status, and only the secret of the env file gets in.
  */api/rs/*)
    [ "$secret" = 'header = "x-eno-edge: s3cret"' ] && [ ! -e "$W/other-secret" ] || { [ -e "$W/no-guard" ] && printf 200 || printf 403; exit; }
    case $url in */healthz) if [ -e "$W/bad-probe" ]; then echo '{"ok":false}'; else echo '{"ok":true}'; fi;; *) printf 404;; esac;;
  *) exit 64;;
esac
STUB
printf '#!/bin/sh\nexit 0\n' > "$T/bin/sleep"
# macOS has no flock; perl takes the same kind of lock on the same descriptor.
command -v flock >/dev/null || cat > "$T/bin/flock" <<'STUB'
#!/usr/bin/env perl
use Fcntl ':flock';
open(my $fd, '>&=', $ARGV[1]) or exit 1;
exit(flock($fd, LOCK_EX | LOCK_NB) ? 0 : 1);
STUB
chmod +x "$T"/bin/*
# eno-route.sh has its own test, with a real nginx (test_route.py). Here: is it called, with the lock, and is its answer believed?
cat > "$T/route.sh" <<'STUB'
flock -n "$ENO_ROUTE_LOCK_FD" || exit 1
echo "route $*" >> "$W/calls"
[ ! -e "$W/purge-owed" ] || exit 3
port=3003; [ "$2" = b ] && port=3013
# What the real one leaves: nginx is switched when the whole deploy, or only this script, is killed.
[ ! -e "$W/killed" ] || { printf '# map\n# eno-route port=%s on=geo\n  # route geo /api/geo GET HEAD\n' "$port" > "$W/map"; echo "$port" > "$W/nginx"; rm "$W/killed"; kill -9 "$PPID"; exit 1; }
[ ! -e "$W/killed-alone" ] || { printf '# map\n# eno-route port=%s on=geo\n  # route geo /api/geo GET HEAD\n' "$port" > "$W/map"; echo "$port" > "$W/nginx"; rm "$W/killed-alone"; kill -9 "$$"; }
[ ! -e "$W/no-switch" ]
STUB

fresh(){   # a server on which nothing has been deployed, and a registry with three green builds
  W=$T/$1; export W
  mkdir -p "$W/slots" "$W/state"
  : > "$W/calls"; echo EDGE_SECRET=s3cret > "$W/env"; : > "$W/local"
  printf '%s\n' "$A" "$B" "$C" > "$W/registry"; echo 2.88.1 > "$W/gh-version"
  echo "completed success" | tee "$W/ci" > "$W/rust"
  echo "· $1"
}
run(){ PATH="$T/bin:$PATH" ENO_DEPLOY_LOCK="$W/lock" ENO_RS_STATE_DIR="$W/state" ENO_RS_ENV_FILE="$W/env" ENO_RS_READY_TRIES="${TRIES:-3}" \
  ENO_ROUTE_RUN_DIR="$W/run" ENO_ROUTE_MAP="$W/map" ENO_ROUTE_SCRIPT="$T/route.sh" \
  bash "$SCRIPT" "$@" > "$W/out" 2>&1; }
wrong(){ echo "  FAILED: $*"; sed 's/^/    | /' "$W/out"; FAILED=1; }
accepts(){ run "$@" || wrong "refused: $*"; }
refuses(){ local why=$1; shift
  CODE=0; run "$@" || CODE=$?
  if [ "$CODE" = 0 ]; then wrong "accepted: $*"; elif ! grep -qF -- "$why" "$W/out"; then wrong "refused without saying '$why'"; fi; }
slots(){   # $1 = commit in slot a, $2 = in slot b; '-' = stopped
  local s want have
  for s in a b; do
    want=$1; [ "$s" = b ] && want=$2
    have=$(cat "$W/slots/eno-rs-$s" 2>/dev/null || echo -)
    [ "$have" = "$want" ] || wrong "slot $s runs $have, expected $want"
  done; }
state(){ [ "$(cat "$W/state/state" 2>/dev/null)" = "$1" ] || wrong "the record is: $(cat "$W/state/state" 2>/dev/null)"; }
called(){ grep -qE -- "$1" "$W/calls" || wrong "never called: $1"; }
not_called(){ ! grep -qE -- "$1" "$W/calls" || wrong "called: $1"; }
active(){ printf 'active %s %s %s' "$1" "$2" "$(digest "$2")"; }
previous(){ printf '\nprevious %s %s %s' "$1" "$2" "$(digest "$2")"; }

fresh "deploys alternate between the slots and keep one release to go back to"
accepts --expect="$A"; slots "$A" -; state "$(active a "$A")"
called "attestation verify .*/manifest --bundle .*/bundle.jsonl --repo Soolking-cyber/eno --signer-workflow Soolking-cyber/eno/.github/workflows/rust.yml --source-digest $A --source-ref refs/heads/main --deny-self-hosted-runners"
called "rust.yml/runs\?head_sha=$A&branch=main&event=push"
called "docker pull --quiet ghcr.io/soolking-cyber/eno-rs@$(digest "$A")"; not_called "docker (pull|compose).*:sha-"
accepts --expect="$B"; slots "$A" "$B"; state "$(active b "$B")$(previous a "$A")"
accepts --expect="$C"; slots "$C" "$B"; state "$(active a "$C")$(previous b "$B")"
[ "$(sort -u "$W/local" | xargs)" = "$B $C" ] || wrong "the images kept are: $(sort -u "$W/local" | xargs)"
[ "$(grep -c ' deploy slot=' "$W/state/deploys.log")" = 3 ] || wrong "the history does not hold three deploys"

fresh "rollback returns to the previous release, and a second one undoes it"
accepts --expect="$A"; accepts --expect="$B"; : > "$W/calls"
refuses "the previous release is $A, not $C" --rollback --expect="$C"; slots "$A" "$B"
accepts --rollback --expect="$A"; slots "$A" "$B"; state "$(active a "$A")$(previous b "$B")"
not_called '^gh '; not_called ' up '
accepts --rollback; state "$(active b "$B")$(previous a "$A")"; not_called ' up '
rm "$W/slots/eno-rs-a"; echo 2.45.0 > "$W/gh-version"; : > "$W/gh-options"; echo 500 > "$W/github-code"; : > "$W/registry"
accepts --rollback; slots "$A" "$B"; not_called '^gh '; not_called '^curl https'; not_called '^docker pull'

fresh "the active commit again only with --again; a rollback then returns to the container that was running"
accepts --expect="$A"; accepts --expect="$B"
refuses "already active in slot b" --expect="$B"; slots "$A" "$B"; state "$(active b "$B")$(previous a "$A")"
accepts --expect="$B" --again; slots "$B" "$B"; state "$(active a "$B")$(previous b "$B")"
: > "$W/calls"; accepts --rollback; not_called ' up '; state "$(active b "$B")$(previous a "$B")"

fresh "rollback starts a slot that has stopped, and stops it again if it is not ready"
accepts --expect="$A"; accepts --expect="$B"; rm "$W/slots/eno-rs-a"
echo "$A" > "$W/unready"
refuses "not ready" --rollback; slots - "$B"; state "$(active b "$B")$(previous a "$A")"
rm "$W/unready"
accepts --rollback; slots "$A" "$B"; state "$(active a "$A")$(previous b "$B")"

fresh "a rollback works while the database is away; a new release does not"
accepts --expect="$A"; accepts --expect="$B"; : > "$W/calls"; : > "$W/map"; printf 'eno-rs-a\neno-rs-b\n' > "$W/no-database"
refuses "not ready after 3 tries" --expect="$C"; slots - "$B"
echo "$A" > "$W/slots/eno-rs-a"; : > "$W/calls"
accepts --rollback; slots "$A" "$B"; called '^route slot a$'; state "$(active a "$A")$(previous b "$B")"
grep -q "the database does not answer it" "$W/out" || wrong "the database was not mentioned"
# The active slot has crashed.
rm "$W/slots/eno-rs-a"; : > "$W/calls"
accepts --rollback; called ' up '; state "$(active b "$B")$(previous a "$A")"

fresh "how long a rollback waits for the database"
accepts --expect="$A"; accepts --expect="$B"; printf 'eno-rs-a\neno-rs-b\n' > "$W/no-database"
TRIES=20; accepts --rollback
grep -q "the database does not answer it" "$W/out" || wrong "the database was not mentioned"
# One look at the running container, then ten.
[ "$(grep -cx eno-rs-a "$W/asked")" = 11 ] || wrong "slot a was asked $(grep -cx eno-rs-a "$W/asked") times, expected 11"
# The other slot has crashed and says nothing: this one gets all its tries, and needs 15.
rm "$W/slots/eno-rs-a" "$W/asked"; echo 15 > "$W/comes-up"
accepts --rollback; unset TRIES
if grep -q "the database does not answer it" "$W/out"; then wrong "the container was not waited for"; fi

fresh "a login that changed: a rollback makes a new container and waits until that is ready"
accepts --expect="$A"; accepts --expect="$B"; printf 'eno-rs-a\neno-rs-b\n' > "$W/no-database"; touch "$W/new-login"; : > "$W/calls"
accepts --rollback; called ' up '; state "$(active a "$A")$(previous b "$B")"
if grep -q "the database does not answer it" "$W/out"; then wrong "the new container was not waited for"; fi

fresh "a rollback to a slot that alone does not reach the database"
accepts --expect="$A"; accepts --expect="$B"; : > "$W/map"; echo eno-rs-a > "$W/no-database"; touch "$W/new-login"; : > "$W/calls"
accepts --rollback; called ' up '; state "$(active a "$A")$(previous b "$B")"
if grep -q "the database does not answer it" "$W/out"; then wrong "the new container was not waited for"; fi
echo eno-rs-b > "$W/no-database"
refuses "not ready after 3 tries" --rollback; state "$(active a "$A")$(previous b "$B")"

fresh "rollback starts a new container if the slot runs something else"
accepts --expect="$A"; accepts --expect="$B"; echo "$C" > "$W/slots/eno-rs-a"
accepts --rollback; slots "$A" "$B"

fresh "rollback without a previous release"
refuses "no previous release" --rollback
accepts --expect="$A"; refuses "no previous release" --rollback; slots "$A" -

fresh "CI that is not green refuses before anything is pulled"
for workflow in ci rust; do
  for result in "completed failure" "completed cancelled" "in_progress null" "null null" "none" ""; do
    echo "$result" > "$W/$workflow"
    refuses "$workflow.yml is not green" --expect="$A"
  done
  echo "completed success" > "$W/$workflow"
done
not_called '^docker (pull|compose)'; slots - -; state ""

fresh "an image that is missing, not attested or from another commit never starts"
accepts --expect="$A"; : > "$W/calls"
printf '{"attestations":[{"bundle":{"of":"%s"}}]}' "$C" > "$W/bundles"; refuses "does not match" --expect="$B"
for none in '{"attestations":[]}' '{"attestations":[{"bundle":null}]}' '{}' 'not JSON'; do echo "$none" > "$W/bundles"; refuses "cannot be checked" --expect="$B"; done
rm "$W/bundles"
echo ' and more' > "$W/tampered"; refuses "the registry's manifest is not $(digest "$B")" --expect="$B"; rm "$W/tampered"
not_called "^docker pull"
echo "$C" > "$W/label"; refuses "built from $C" --expect="$B"; rm "$W/label"
echo "$A" > "$W/registry"; refuses "HTTP 404" --expect="$B"
not_called '^docker compose'; slots "$A" -; state "$(active a "$A")"

fresh "a GitHub that cannot be read refuses, and so does a gh that is too old"
for code in 000 403 429 500; do echo "$code" > "$W/github-code"; refuses "is not green" --expect="$A"; done; rm "$W/github-code"
: > "$W/gh-options"; refuses "gh version 2.88.1 (2026-01-01) is too old" --expect="$A"
echo "--bundle --source-ref --signer-workflow --deny-self-hosted-runners" > "$W/gh-options"; refuses "does not know 'attestation verify --source-digest'" --expect="$A"
rm "$W/gh-options"; not_called '^docker (pull|compose)'; slots - -; state ""
GH_TOKEN=x GITHUB_TOKEN=y accepts --expect="$A"; slots "$A" -

fresh "a slot that fails its checks is stopped; the active one stays, and rollback still works"
accepts --expect="$A"; accepts --expect="$B"
want="$(active b "$B")$(previous a "$A")"
echo "$C" > "$W/unready"; refuses "not ready after 3 tries" --expect="$C"; slots - "$B"; state "$want"; rm "$W/unready"
grep -q "log line of eno-rs-a" "$W/out" || wrong "the refused slot's log was not shown"
touch "$W/wrong-build"; refuses "answers as another build" --expect="$C"; slots - "$B"; state "$want"; rm "$W/wrong-build"
touch "$W/bad-probe"; refuses "answers /api/rs/healthz with" --expect="$C"; slots - "$B"; state "$want"; rm "$W/bad-probe"
accepts --rollback; slots "$A" "$B"; state "$(active a "$A")$(previous b "$B")"

fresh "nginx is told the slot once there is a map; a failed switch stops the new slot and keeps the record"
accepts --expect="$A"; not_called '^route'
: > "$W/map"
accepts --expect="$B"; called '^route slot b$'
touch "$W/no-switch"; refuses "nginx was not switched" --expect="$C"; slots - "$B"; called '^route slot a$'
state "$(active b "$B")$(previous a "$A")"
rm "$W/no-switch"; accepts --rollback; slots "$A" "$B"

on(){ printf '# map\n# eno-route port=%s on=geo\n  # route geo /api/geo GET HEAD\n' "$1" > "$W/map"; }
fresh "killed between nginx's switch and the record: the next run refuses and names the command that mends it"
accepts --expect="$A"; accepts --expect="$B"; on 3013; touch "$W/killed"
run --expect="$C"; slots "$C" "$B"; state "$(active b "$B")$(previous a "$A")"
: > "$W/calls"
for args in "--expect=$A" --rollback; do refuses "nginx's map names port 3003" $args; done
slots "$C" "$B"; not_called ' (up|stop) '
# The map is written, but nginx has not loaded it, or does not say: then the record is right, and the file is what has to go.
for port in 3013 ''; do echo "$port" > "$W/nginx"; refuses "To mend it, send everything back to Next: bash " --rollback; done
echo 3003 > "$W/nginx"; refuses "nginx has switched already" --rollback
mend=$(sed -n 's/.*To mend it: //p' "$W/out"); [ "$mend" = "mv $W/state/state.new $W/state/state" ] || wrong "the command is: $mend"
mv "$W/state/state.new" "$W/state/state"; state "$(active a "$C")$(previous b "$B")"; accepts --rollback; slots "$C" "$B"
on 3003; refuses "To mend it, send everything back to Next: bash " --rollback
printf '# map\n# eno-route port=3003 on=\n' > "$W/map"; accepts --rollback   # as all-off leaves it: the port means nothing

fresh "only the switch was killed: visitors are on the new slot, so it keeps running"
accepts --expect="$A"; on 3003; touch "$W/killed-alone"
refuses "slot b keeps running" --expect="$B"; slots "$A" "$B"; state "$(active a "$A")"
grep -q "mv $W/state/state.new" "$W/out" || wrong "the command was not named"

fresh "an off that was not seen to work: nothing is started"
accepts --expect="$A"; accepts --expect="$B"; mkdir "$W/run"; on 3013; mv "$W/map" "$W/run/map-still-loaded"; : > "$W/calls"
for args in "--expect=$C" --rollback; do refuses "eno-route.sh all-off" $args; done; not_called ' (up|stop) '

fresh "nobody reads what it prints any more"
accepts --expect="$A"; : > "$W/map"
gone(){ PATH="$T/bin:$PATH" ENO_DEPLOY_LOCK="$W/lock" ENO_RS_STATE_DIR="$W/state" ENO_RS_ENV_FILE="$W/env" ENO_RS_READY_TRIES=3 ENO_ROUTE_RUN_DIR="$W/run" \
  ENO_ROUTE_MAP="$W/map" ENO_ROUTE_SCRIPT="$T/route.sh" python3 - "$SCRIPT" "$@" <<'PY'
import os, subprocess, sys
read, write = os.pipe()
os.close(read)
sys.exit(subprocess.run(["bash", *sys.argv[1:]], stdin=subprocess.DEVNULL, stdout=write, stderr=write).returncode)
PY
}
gone --expect="$B" || wrong "a deploy ended with $?"
slots "$A" "$B"; state "$(active b "$B")$(previous a "$A")"; called '^route slot b$'
gone --rollback || wrong "a rollback ended with $?"
state "$(active a "$A")$(previous b "$B")"

fresh "a purge that is still owed: the release stands, and the exit code says so"
: > "$W/map"; touch "$W/purge-owed"
refuses "eno-route.sh purge" --expect="$A"; [ "$CODE" = 3 ] || wrong "exit code $CODE, not 3"
slots "$A" -; state "$(active a "$A")"

fresh "a slot with another edge secret, or that lets a stranger in, never becomes active"
touch "$W/other-secret"; refuses "answers /api/rs/healthz with: 403" --expect="$A"; rm "$W/other-secret"
touch "$W/no-guard"; refuses "without the edge secret with 200" --expect="$A"; rm "$W/no-guard"
: > "$W/env"; refuses "EDGE_SECRET is not set" --expect="$A"; slots - -; state ""

fresh "a lost or damaged record refuses instead of guessing"
accepts --expect="$A"; mv "$W/state/state" "$W/kept"
refuses "does not say which is active" --expect="$B"; slots "$A" -
sed 's/sha256:/sha256;/' "$W/kept" > "$W/state/state"
refuses "is damaged" --expect="$B"; slots "$A" -

fresh "bad arguments, a missing env file and a held lock refuse"
refuses "40-character" ; refuses "40-character" --expect=main; refuses "40-character" --expect="${A:0:12}"
refuses "unknown argument" --expect="$A" --force
rm "$W/env"; refuses "is missing" --expect="$A"; echo EDGE_SECRET=s3cret > "$W/env"
exec 8>"$W/lock"; if command -v flock >/dev/null; then flock -n 8; else "$T/bin/flock" -n 8; fi
refuses "another deploy is running" --expect="$A"; exec 8>&-
accepts --expect="$A"

echo "· the service stops itself before Docker does"
drain=$(sed -n 's/^pub const DRAIN_LIMIT: Duration = Duration::from_secs(\([0-9]*\));$/\1/p' "$HERE/../../../rust/crates/eno-server/src/serve.rs")
grace=$(sed -n 's/^  stop_grace_period: \([0-9]*\)s$/\1/p' "$HERE/rs.compose.yml")
if ! [ "${drain:-99}" -lt "${grace:-0}" ]; then echo "  FAILED: drain ${drain:-?}s, grace ${grace:-?}s"; FAILED=1; fi

[ "$FAILED" = 0 ] && echo "all passed"
exit "$FAILED"
