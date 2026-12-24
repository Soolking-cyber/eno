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

# The digest of a commit's image is the commit's letter, 64 times.
digest(){ local c=${1:0:1}; printf 'sha256:'; printf "$c%.0s" {1..64}; }

cat > "$T/bin/docker" <<'STUB'
#!/usr/bin/env bash
echo "docker $*" >> "$W/calls"
IMAGE=ghcr.io/soolking-cyber/eno-rs
commit_of(){ case $1 in *:sha-*) echo "${1##*:sha-}";; *@sha256:*) d=${1##*@sha256:}; echo "${d:0:40}";; esac; }
last=${!#}
case "$1 ${2:-}" in
  "pull "*) grep -x "$(commit_of "$last")" "$W/registry" >> "$W/local";;
  "image inspect")
    c=$(commit_of "$last")
    case $* in
      *RepoDigests*) echo "other.example/x@sha256:$(printf '0%.0s' {1..64})"; echo "$IMAGE@sha256:${c}${c:0:24}";;
      *Labels*) cat "$W/label" 2>/dev/null || echo "$c";;
    esac;;
  "inspect "*) [ -f "$W/slots/$last" ] || exit 1; c=$(cat "$W/slots/$last"); echo "true $IMAGE@sha256:$c${c:0:24}";;
  "ps "*) ls "$W/slots";;
  "images "*) sort -u "$W/local" | sed "s|^|$IMAGE:sha-|"; echo "$IMAGE:<none>";;
  "rmi "*) sed -i.old "/^$(commit_of "$last")\$/d" "$W/local";;
  "logs "*) echo "log line of $last";;
  "compose "*)
    [ -f "$ENO_RS_ENV_FILE" ] || exit 1
    case " $* " in
      *" up "*) [ ! -e "$W/up-fails" ] && commit_of "$ENO_RS_IMAGE" > "$W/slots/$last";;
      *" stop "*) rm "$W/slots/$last";;
      *) exit 64;;
    esac;;
  *) echo "unexpected: docker $*" >&2; exit 64;;
esac
STUB
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "gh $*" >> "$W/calls"
case "$1 $2" in
  "api "*) case $2 in
    *"/ci.yml/"*) cat "$W/ci";;
    *"/rust.yml/"*) cat "$W/rust";;
    *) exit 64;; esac;;
  "attestation verify") [ ! -e "$W/bad-attestation" ];;
  *) exit 64;;
esac
STUB
cat > "$T/bin/curl" <<'STUB'
#!/usr/bin/env bash
url=''; secret=''
for a in "$@"; do case $a in http://*) url=$a;; --config) read -r secret;; esac; done
case $url in http://127.0.0.1:3003/*) slot=eno-rs-a;; http://127.0.0.1:3013/*) slot=eno-rs-b;; *) exit 64;; esac
[ -f "$W/slots/$slot" ] || exit 7
sha=$(cat "$W/slots/$slot")
case $url in
  */readyz)
    [ "$sha" != "$(cat "$W/unready" 2>/dev/null)" ] || exit 22
    [ -e "$W/wrong-build" ] && sha=dev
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
[ ! -e "$W/no-switch" ]
STUB

fresh(){   # a server on which nothing has been deployed, and a registry with three green builds
  W=$T/$1; export W
  mkdir -p "$W/slots" "$W/state"
  : > "$W/calls"; echo EDGE_SECRET=s3cret > "$W/env"; : > "$W/local"
  printf '%s\n' "$A" "$B" "$C" > "$W/registry"
  echo "completed success" | tee "$W/ci" > "$W/rust"
  echo "· $1"
}
run(){ PATH="$T/bin:$PATH" ENO_DEPLOY_LOCK="$W/lock" ENO_RS_STATE_DIR="$W/state" ENO_RS_ENV_FILE="$W/env" ENO_RS_READY_TRIES=3 \
  ENO_ROUTE_MAP="$W/map" ENO_ROUTE_SCRIPT="$T/route.sh" \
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
called "attestation verify oci://ghcr.io/soolking-cyber/eno-rs@$(digest "$A") --repo Soolking-cyber/eno --signer-workflow Soolking-cyber/eno/.github/workflows/rust.yml --source-digest $A --source-ref refs/heads/main --deny-self-hosted-runners"
called "rust.yml/runs\?head_sha=$A&event=push&branch=main"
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

fresh "rollback starts a new container if the slot runs something else"
accepts --expect="$A"; accepts --expect="$B"; echo "$C" > "$W/slots/eno-rs-a"
accepts --rollback; slots "$A" "$B"

fresh "rollback without a previous release"
refuses "no previous release" --rollback
accepts --expect="$A"; refuses "no previous release" --rollback; slots "$A" -

fresh "CI that is not green refuses before anything is pulled"
for workflow in ci rust; do
  for result in "completed failure" "completed cancelled" "in_progress null" "null null" ""; do
    echo "$result" > "$W/$workflow"
    refuses "$workflow.yml is not green" --expect="$A"
  done
  echo "completed success" > "$W/$workflow"
done
not_called '^docker (pull|compose)'; slots - -; state ""

fresh "an image that is missing, not attested or from another commit never starts"
accepts --expect="$A"; : > "$W/calls"
touch "$W/bad-attestation"; refuses "attestation" --expect="$B"; rm "$W/bad-attestation"
echo "$C" > "$W/label"; refuses "built from $C" --expect="$B"; rm "$W/label"
echo "$A" > "$W/registry"; refuses "cannot pull" --expect="$B"
not_called '^docker compose'; slots "$A" -; state "$(active a "$A")"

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
