#!/usr/bin/env bash
# ─────────────────────────────────────────────────────────────────────────────
# eno · deploy the Rust service. Runs on the server; compiles nothing.
#
#   bash eno-rs-deploy.sh --expect=<commit>              · put the image CI built from this commit into the idle slot
#   bash eno-rs-deploy.sh --expect=<commit> --again      · the active commit once more, for a changed env file
#   bash eno-rs-deploy.sh --rollback [--expect=<commit>] · go back to the previous one (which must be <commit>, if given)
#
# <commit> is the full sha of a push to main that changed rust/ or infra/vn-node/{rs,nginx}/; other commits have no image.
# The running slot is never touched: a new image is checked in the idle slot first, and a refused one is stopped there.
# Which addresses nginx sends here is eno-route.sh's business; this script only tells it which slot is the active one.
# This script does not update the checkout. The compose file is the one beside it, from the last eno-deploy.sh.
#
# Needs: docker with compose, curl, flock, python3 and the current `gh` from GitHub's own release, without a login. A rollback
# needs neither gh nor python3, and no network while the image is still here.
# Once, by hand: `install -m 600 /dev/null /opt/eno/secrets/eno-rs.env`, then the lines README.md names.
# ─────────────────────────────────────────────────────────────────────────────
set -euo pipefail
# A lost connection must not end a release between nginx's switch and the record.
trap '' PIPE

REPO=Soolking-cyber/eno
IMAGE=ghcr.io/soolking-cyber/eno-rs
HERE=$(cd "$(dirname "$0")" && pwd)
COMPOSE=$HERE/rs.compose.yml
# The same lock as eno-deploy.sh, apply-apple-signin.sh and the docker prune: one change to this server at a time.
LOCK=${ENO_DEPLOY_LOCK:-/var/lock/eno-deploy.lock}
STATE_DIR=${ENO_RS_STATE_DIR:-/opt/eno/rs}
STATE=$STATE_DIR/state          # two lines: active|previous <slot> <commit> <digest>
HISTORY=$STATE_DIR/deploys.log
export ENO_RS_ENV_FILE=${ENO_RS_ENV_FILE:-/opt/eno/secrets/eno-rs.env}
READY_TRIES=${ENO_RS_READY_TRIES:-60}
LOADED=${ENO_ROUTE_RUN_DIR:-/run/eno-route}/map-still-loaded   # see eno-route.sh
THROUGH=${ENO_ROUTE_THROUGH:-http://127.0.0.1:8181}
export ENO_ROUTE_MAP=${ENO_ROUTE_MAP:-/etc/nginx/conf.d/eno-rs-map.conf}
# shellcheck source=infra/vn-node/rs/edge-curl.sh
. "$HERE/edge-curl.sh"

# In a subshell: bash keeps text that it could not write, and would put it into the next `$(…)`.
print(){ ( printf '%s\n' "$1" ) 2>/dev/null || true; }
say(){  print "
== $*"; }
ok(){   print "  [ok] $*"; }
warn(){ print "  [!!] $*" >&2; }
die(){  print "  [XX] $*" >&2; exit 1; }

is_sha(){ [[ $1 =~ ^[0-9a-f]{40}$ ]]; }
port_of(){ case $1 in a) echo 3003;; b) echo 3013;; *) return 1;; esac; }
other_slot(){ case $1 in a) echo b;; b) echo a;; *) return 1;; esac; }

# Prints "<slot> <commit> <digest>" of the active or previous release, or nothing if there is none.
read_state(){
  [ -f "$STATE" ] || return 0
  local which slot sha digest
  while read -r which slot sha digest; do
    [ "$which" = "$1" ] || continue
    if ! [[ $slot =~ ^[ab]$ && $digest =~ ^sha256:[0-9a-f]{64}$ ]] || ! is_sha "$sha"; then
      die "$STATE is damaged: fix its '$1' line first"
    fi
    printf '%s %s %s\n' "$slot" "$sha" "$digest"
  done < "$STATE"
}

# gh learned `attestation` in 2.49 and some of these options later. Ubuntu's own package has none of it.
new_enough_gh(){
  local help option
  help=$(gh attestation verify --help 2>/dev/null) || help=
  for option in --bundle --source-digest --source-ref --signer-workflow --deny-self-hosted-runners; do
    grep -qwF -- "$option" <<<"$help" \
      || die "$(gh --version 2>/dev/null | head -1) is too old: it does not know 'attestation verify $option'. Install the current one from https://github.com/cli/cli/releases"
  done
}

# Sets DIGEST to an image that this repository's rust.yml built on GitHub from this commit on main, and pulls exactly that.
# GitHub and the registry are read without a login, and gh gets none, even if this machine has one.
fetch_verified_image(){
  local revision
  EVIDENCE=$(mktemp -d)
  DIGEST=$(python3 -B "$HERE/eno-rs-image.py" evidence "$SHA" "$EVIDENCE") || die "$IMAGE for $SHA cannot be checked"
  [[ $DIGEST =~ ^sha256:[0-9a-f]{64}$ ]] || die "the registry gave no digest for $SHA"
  env -u GH_TOKEN -u GITHUB_TOKEN -u GH_ENTERPRISE_TOKEN -u GITHUB_ENTERPRISE_TOKEN GH_CONFIG_DIR="$EVIDENCE/gh" \
    gh attestation verify "$EVIDENCE/manifest" --bundle "$EVIDENCE/bundle.jsonl" --repo "$REPO" \
    --signer-workflow "$REPO/.github/workflows/rust.yml" --source-digest "$SHA" --source-ref refs/heads/main --deny-self-hosted-runners >/dev/null \
    || die "the attestation of $DIGEST does not match $REPO, rust.yml and $SHA"
  docker pull --quiet "$IMAGE@$DIGEST" >/dev/null || die "cannot pull $IMAGE@$DIGEST"
  revision=$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$IMAGE@$DIGEST")
  [ "$revision" = "$SHA" ] || die "the image says it was built from ${revision:-nothing}"
  # Only a name on this machine, for the nightly prune and drop_old_images; what runs is named by its digest.
  docker tag "$IMAGE@$DIGEST" "$IMAGE:sha-$SHA" || die "cannot name the image"
  ok "$DIGEST is attested"
}

compose(){ ENO_RS_IMAGE="$IMAGE@$DIGEST" docker compose -f "$COMPOSE" "$@"; }

# A slot this run started and did not make active is stopped again, however the run ends.
STARTED=
EVIDENCE=
cleanup(){
  [ -z "$EVIDENCE" ] || rm -rf "$EVIDENCE"
  [ -n "$STARTED" ] || return 0
  warn "stopping the refused slot $STARTED; its last log lines:"
  docker logs --tail 20 "eno-rs-$STARTED" >&2 || true
  compose stop "eno-rs-$STARTED" >&2 || warn "eno-rs-$STARTED is still running: stop it by hand"
}
trap cleanup EXIT

start_slot(){   # $1 = slot
  STARTED=$1
  compose up -d --no-deps --force-recreate "eno-rs-$1" || die "slot $1 did not start"
}

ready_says(){ curl -sS -m 5 "http://127.0.0.1:$(port_of "$1")/readyz" 2>/dev/null; }   # $1 = slot

# A rollback must work while the database is away, which may be why somebody rolls back. A new release needs it: only so is its login proved.
# If the other slot is ready, the database is there, and it is this slot's login or pool that is broken.
only_the_database_is_away(){   # $1 = slot, $2 = what it says. Sets SURE if the other slot says the same.
  local other=a
  SURE=
  [ "$1" = b ] || other=b
  [ "$MODE" = rollback ] && [ "$2" = "{\"ok\":false,\"sha\":\"$SHA\",\"failing\":[\"database\"]}" ] || return 1
  case $(ready_says "$other") in
    '{"ok":true,'*) return 1;;
    '{"ok":false,'*'"failing":["database"]}') SURE=yes;;
  esac
}

# True if this slot already runs the wanted image and says it is ready. If not, a new container may help: it reads today's login.
runs_already(){   # $1 = slot
  local body
  [ "$(docker inspect --format '{{.State.Running}} {{.Config.Image}}' "eno-rs-$1" 2>/dev/null)" = "true $IMAGE@$DIGEST" ] || return 1
  body=$(ready_says "$1") || return 1
  [[ $body == "{\"ok\":true,\"sha\":\"$SHA\","* ]]
}

# Ready means: this slot answers, says it is ready, and is the build we asked for.
wait_ready(){   # $1 = slot
  local body='' n away=0
  for n in $(seq 1 "$READY_TRIES"); do
    body=$(ready_says "$1") || body=
    case $body in
      "{\"ok\":true,\"sha\":\"$SHA\","*) ok "slot $1 is ready"; return 0;;
      '{"ok":true,'*) die "slot $1 answers as another build: $body";;
    esac
    # A container that has just started may only not have reached it yet. So ten times in a row if the other slot says the same, and
    # if the other slot says nothing, to the end.
    if only_the_database_is_away "$1" "$body"; then away=$((away + 1)); else away=0; fi
    if { [ "$away" -ge 10 ] && [ -n "$SURE" ]; } || { [ "$away" -gt 0 ] && [ "$n" = "$READY_TRIES" ]; }; then
      warn "slot $1 runs, but the database does not answer it"
      return 0
    fi
    sleep 1
  done
  die "slot $1 was not ready after $READY_TRIES tries"
}

probe_slot(){   # $1 = slot
  local base body code
  base=http://127.0.0.1:$(port_of "$1")
  # With the secret from the env file: a container that holds another one would refuse every visitor.
  body=$(edge_curl -fsS -m 5 "$base/api/rs/healthz") || die "slot $1 does not answer /api/rs/healthz"
  [ "$body" = '{"ok":true}' ] || die "slot $1 answers /api/rs/healthz with: $body"
  code=$(edge_curl -sS -m 5 -o /dev/null -w '%{http_code}' "$base/api/rs/no-such-route") || die "slot $1 stopped answering"
  [ "$code" = 404 ] || die "slot $1 answers an unknown path with $code"
  code=$(curl -sS -m 5 -o /dev/null -w '%{http_code}' "$base/api/rs/healthz") || die "slot $1 stopped answering"
  [ "$code" = 403 ] || die "slot $1 answers a caller without the edge secret with $code"
  ok "slot $1 passed the probes"
}

# Points nginx at this slot and proves it. On a failure eno-route.sh has put the old slot back; the caller then stops the new one.
switch_nginx_to_slot(){   # $1 = slot, $2 = port
  if [ ! -f "$ENO_ROUTE_MAP" ]; then
    ok "nginx has no route map yet, so nothing is sent to the Rust service (slot $1, port $2)"
    return 0
  fi
  local rc=0
  ENO_ROUTE_LOCK_FD=9 bash "${ENO_ROUTE_SCRIPT:-$HERE/eno-route.sh}" slot "$1" || rc=$?
  # Switched, but the edge purge is still owed: the deploy stands, and this script ends with the same code.
  [ "$rc" != 3 ] || { PURGE_OWED=1; rc=0; }
  return "$rc"
}

# The port that the map names, or nothing while no group is on.
port_in_map(){ [ ! -f "$ENO_ROUTE_MAP" ] || sed -n '2s/^# eno-route port=\([0-9]*\) on=..*$/\1/p' "$ENO_ROUTE_MAP"; }

# The port that nginx asks first, in its own words, or nothing if it cannot be told. As a stranger, whom no route answers.
port_in_nginx(){
  local path
  path=$(awk '$1 == "#" && $2 == "route" && / GET( |$)/ && !seen++ { gsub(/[{][a-z_]+[}]/, "probe", $4); print $4 }' "$ENO_ROUTE_MAP") || return 0
  [ -n "$path" ] || return 0
  # Longer than Rust's and Next's limit together.
  { curl -sS -m 35 -o /dev/null -D - -H 'Host: eno.vn' -H 'X-Eno-Probe: 1' -H 'Origin: https://probe.invalid' "$THROUGH$path" 2>/dev/null || true; } \
    | tr -d '\r' | sed -n 's/^[Xx]-[Ee]no-[Ss]erved: 127\.0\.0\.1:\([0-9]*\).*/\1/p'
}

# A run that was killed between nginx's switch and the record leaves them disagreeing. The next one would then take the slot that visitors
# are using for the idle one.
record_fits(){   # false, with the command that mends it
  local active map next
  map=$(port_in_map); active=$(read_state active) || exit 1
  { [ -n "$map" ] && [ -n "$active" ] && [ "$(port_of "${active%% *}")" != "$map" ]; } || return 0
  next=$(awk '$1 == "active" { print $2 }' "$STATE.new" 2>/dev/null) || true
  warn "nginx's map names port $map, but $STATE says that slot ${active%% *} is active: an earlier run ended in between"
  # Only if nginx has loaded that map: it may have been killed before the reload, too.
  if [ "$(port_of "${next:-none}")" = "$map" ] && [ "$(port_in_nginx)" = "$map" ]; then
    warn "nginx has switched already, so only the record is missing. To mend it: mv $STATE.new $STATE"
  else warn "To mend it, send everything back to Next: bash $HERE/eno-route.sh all-off"; fi
  return 1
}

# The new state is on disk before nginx moves, so the record only needs a rename once it has.
make_active(){   # $1 = slot, $2 = what happened, $3 = the "previous" record or empty
  { printf 'active %s %s %s\n' "$1" "$SHA" "$DIGEST"
    if [ -n "$3" ]; then printf 'previous %s\n' "$3"; fi; } > "$STATE.new"
  # An interrupt between the switch and the record would leave them disagreeing.
  trap '' HUP INT TERM
  if ! switch_nginx_to_slot "$1" "$(port_of "$1")"; then
    [ "$(port_in_map)" != "$(port_of "$1")" ] || { STARTED=; record_fits || die "the switch ended halfway, so slot $1 keeps running"; }
    die "nginx was not switched"
  fi
  STARTED=
  mv -f "$STATE.new" "$STATE"
  trap - HUP INT TERM
  printf '%s %s slot=%s commit=%s digest=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$2" "$1" "$SHA" "$DIGEST" >> "$HISTORY"
}

# Pulled images are tagged, so the nightly prune keeps them for ever. Only the active and the previous one are needed.
drop_old_images(){
  local ref keep
  keep=$(awk '{print $3}' "$STATE")
  while read -r ref; do
    case $ref in "$IMAGE:sha-"*) ;; *) continue;; esac
    grep -qxF -- "${ref#"$IMAGE:sha-"}" <<<"$keep" || docker rmi "$ref" >/dev/null || warn "could not remove $ref"
  done < <(docker images --format '{{.Repository}}:{{.Tag}}' "$IMAGE")
}

deploy(){
  local active slot said
  active=$(read_state active)
  # It would replace the earlier release in the idle slot, so never by accident. A rollback then returns to the container
  # that runs now, with the env file it was started with.
  if [ "$(cut -d' ' -f2 <<<"$active")" = "$SHA" ] && [ "$AGAIN" = 0 ]; then
    die "$SHA is already active in slot ${active%% *}; --again deploys it once more and gives up the release before it"
  fi
  if [ -n "$active" ]; then
    slot=$(other_slot "${active%% *}")
  else
    # Without a record, a running slot may be the live one, and starting over it would cut it off.
    [ -z "$(docker ps --quiet --filter 'name=^eno-rs-[ab]$')" ] || die "a slot is running but $STATE does not say which is active"
    slot=a
  fi
  say "CI for $SHA"
  said=$(python3 -B "$HERE/eno-rs-image.py" ci "$SHA") || die "CI is not known to be green for $SHA"
  print "$said"
  say "image"
  fetch_verified_image
  say "slot $slot"
  start_slot "$slot"
  wait_ready "$slot"
  probe_slot "$slot"
  make_active "$slot" deploy "$active"
  drop_old_images
  say "$SHA is active in slot $slot${active:+; slot ${active%% *} keeps running}"
}

rollback(){
  local active previous slot target
  active=$(read_state active); previous=$(read_state previous)
  if [ -z "$active" ] || [ -z "$previous" ]; then die "there is no previous release to go back to"; fi
  read -r slot target DIGEST <<<"$previous"
  [ -z "$SHA" ] || [ "$SHA" = "$target" ] || die "the previous release is $target, not $SHA"
  SHA=$target
  [ "$slot" != "${active%% *}" ] || die "$STATE is damaged: both releases are in slot $slot"
  say "back to $SHA in slot $slot"
  # Normally that slot still runs. It is left as it is: a new container would read today's env file, which may be the fault.
  if runs_already "$slot"; then
    ok "slot $slot still runs it"
  else
    # Verified when it was deployed, and a digest cannot change; so a rollback does not depend on GitHub's API.
    docker image inspect "$IMAGE@$DIGEST" >/dev/null 2>&1 || docker pull --quiet "$IMAGE@$DIGEST" >/dev/null \
      || die "the previous image is neither here nor in the registry"
    start_slot "$slot"
  fi
  wait_ready "$slot"
  probe_slot "$slot"
  make_active "$slot" rollback "$active"
  say "$SHA is active again in slot $slot"
}

SHA=''; DIGEST=''; MODE=deploy; AGAIN=0; PURGE_OWED=0
for arg in "$@"; do case $arg in
  --expect=*) SHA=${arg#--expect=};;
  --rollback) MODE=rollback;;
  --again) AGAIN=1;;
  *) die "unknown argument $arg";;
esac; done
if [ "$MODE" = deploy ] || [ -n "$SHA" ]; then
  is_sha "$SHA" || die "--expect needs the full 40-character commit"
fi
tools='docker curl flock'
[ "$MODE" = rollback ] || tools="$tools gh python3"
for tool in $tools; do command -v "$tool" >/dev/null || die "$tool is not installed"; done
[ "$MODE" = rollback ] || new_enough_gh
[ -f "$ENO_RS_ENV_FILE" ] || die "$ENO_RS_ENV_FILE is missing (see the header)"
mkdir -p "$STATE_DIR"
exec 9>"$LOCK" || die "cannot open $LOCK"
flock -n 9 || die "another deploy is running (holding $LOCK)"
[ ! -f "$LOADED" ] || die "an 'off' was not seen to work, and nginx may still run the map of before it. Nothing is started before that is mended: bash $HERE/eno-route.sh all-off"
record_fits || die "nothing was changed"
"$MODE"
if [ "$PURGE_OWED" = 1 ]; then
  warn "the release is active, but the edge may hold answers of the one before. In a few minutes: bash $HERE/eno-route.sh purge"
  exit 3
fi
