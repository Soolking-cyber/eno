#!/usr/bin/env bash
# ─────────────────────────────────────────────────────────────────────────────
# eno · which addresses the Rust service answers. Runs on the server; README.md beside it has the first installation.
#
#   bash eno-route.sh status          · what is on here, and what rust/routes.toml says
#   bash eno-route.sh on  <group>     · send one group to Rust. rust/routes.toml must have `on = true` for it already
#   bash eno-route.sh off <group>     · send it back to Next. Works at any time, also during a deploy
#   bash eno-route.sh all-off         · send everything back to Next. Needs neither python3, routes.toml nor a Rust server
#   bash eno-route.sh purge           · the edge purge that a switch said is still owed
#   bash eno-route.sh slot <a|b>      · called by eno-rs-deploy.sh: the same groups, the other container
#
# `on` asks the container for every route of the new map and for the probe's answer, installs the map, tests and reloads nginx, asks
# through nginx who answers now, waits until the old nginx workers have finished, and purges the addresses of the old and the new map
# at the edge. If nginx refuses the map or the wrong server answers, the previous map is put back. `off` and `all-off` never go back.
# If nginx cannot be told (a full disk, a mistake in another file of its configuration), `all-off` stops the Rust containers: nginx then
# asks Next for every GET and HEAD.
#
# Exit 0: done. 1: nothing changed, or put back; after `off` and `all-off`: not seen to work, the last line says what is true. 3: switched,
# but a purge is still owed, because it failed or an old worker outlived the wait. Then, and whenever it says so: `purge`, later.
# 4, from `all-off`: nginx still has the old map, but the containers are stopped and Next was seen to answer.
#
# Two locks. $LOCK is the deploy's: `on` refuses while somebody holds it, `slot` runs under its caller's, `off` does not ask for it.
# $ROUTE_LOCK is held only while the map changes, never while a purge waits. An `off` that waits for it says so with $OFF_LOCK; an `on`
# or `slot` that sees this puts the old map back and lets it go first.
#
# The map file is also the record of what is on. Only while an `off` is not proved there is a second one, $LOADED: the map that nginx may
# still run. It is in memory, so that it needs no disk, and eno-rs-watchdog.py, eno-rs-deploy.sh and eno-deploy-ci.py believe it first.
# ─────────────────────────────────────────────────────────────────────────────
set -euo pipefail
# A lost connection must not end a switch halfway: neither the next line that nobody reads, nor what else writes into the closed pipe.
trap '' PIPE

HERE=$(cd "$(dirname "$0")" && pwd)
MAP=${ENO_ROUTE_MAP:-/etc/nginx/conf.d/eno-rs-map.conf}
STATE_DIR=${ENO_RS_STATE_DIR:-/opt/eno/rs}
LOCK=${ENO_DEPLOY_LOCK:-/var/lock/eno-deploy.lock}
ROUTE_LOCK=${LOCK%/*}/eno-route.lock
OFF_LOCK=$ROUTE_LOCK.off
RUN_DIR=${ENO_ROUTE_RUN_DIR:-/run/eno-route}
LOADED=$RUN_DIR/map-still-loaded
# nginx on loopback without TLS: the listener of the Cloudflare Tunnel (../cloudflared/eno-tunnel.conf).
THROUGH=${ENO_ROUTE_THROUGH:-http://127.0.0.1:8181}
NEXT=127.0.0.1:3001
ZONE=55e558b62f68a44f8177d7d98cb5369e   # eno.vn
ALL_TAGS='{"tags":["eno-public","eno-html"]}'
DRAIN=${ENO_ROUTE_DRAIN:-120}   # seconds to wait for the old workers
TOKEN_FILE=${CF_TOKEN_FILE:-/opt/eno/secrets/cf-token}
export ENO_RS_ENV_FILE=${ENO_RS_ENV_FILE:-/opt/eno/secrets/eno-rs.env}
# shellcheck source=infra/vn-node/rs/edge-curl.sh
. "$HERE/edge-curl.sh"

# In a subshell: bash keeps text that it could not write, and would put it into the next `$(…)`.
say(){  ( printf '  %s\n' "$*" ) 2>/dev/null || true; }
ok(){   say "[ok] $*"; }
warn(){ say "[!!] $*" >&2; }
die(){  say "[XX] $*" >&2; exit 1; }

routes(){ python3 "$HERE/eno-route-map.py" "$@"; }
port_of(){ case $1 in a) echo 3003;; b) echo 3013;; *) return 1;; esac; }
nginx_test(){ ${ENO_ROUTE_NGINX:-nginx} -t; }
nginx_reload(){ if [ -n "${ENO_ROUTE_NGINX:-}" ]; then $ENO_ROUTE_NGINX -s reload; else systemctl reload nginx; fi; }

# The record in the map file. Sets PORT and ON (names with commas).
read_map(){
  local line
  [ -f "$MAP" ] || die "$MAP is not installed: see $HERE/README.md"
  line=$(sed -n '2s/^# eno-route //p' "$MAP")
  [[ $line =~ ^port=(3003|3013)\ on=([a-z0-9,-]*)$ ]] || die "$MAP does not say what is on; 'all-off' starts again from nothing"
  PORT=${BASH_REMATCH[1]}; ON=${BASH_REMATCH[2]}
}
is_on(){ case ",$ON," in *",$1,"*) return 0;; esac; return 1; }

active_port(){
  local slot
  slot=$(awk '$1 == "active" { print $2 }' "$STATE_DIR/state" 2>/dev/null) || true
  port_of "$slot" || die "no Rust release is active ($STATE_DIR/state)"
}

# The locks, by descriptor: 9 the deploy's, 8 the map's, 7 "an off is under way" (shared, so that two of them do not wait for each other).
# All are the kernel's: a process that dies holds nothing.
GIVES_WAY=0
off_waits(){ [ "$GIVES_WAY" = 1 ] && ! ( flock -n 6 ) 6>"$OFF_LOCK"; }
lock_to_change(){   # $1 = refuse, or how many seconds to let an `off` go first
  local end=$((SECONDS + ${1/refuse/5}))
  GIVES_WAY=1
  exec 8>"$ROUTE_LOCK" || die "cannot open $ROUTE_LOCK"
  while :; do
    if off_waits; then
      [ "$1" != refuse ] || die "an 'off' is under way, and it goes first; nothing was changed"
    elif flock -n 8; then
      off_waits || return 0
      flock -u 8
    fi
    [ "$SECONDS" -lt "$end" ] || die "another switch is running (holding $ROUTE_LOCK); nothing was changed"
    sleep 0.1
  done
}
lock_for_off(){   # $1 = seconds; false if somebody still holds the lock then
  { exec 7>"$OFF_LOCK" && flock -s 7; } || warn "cannot lock $OFF_LOCK"
  { exec 8>"$ROUTE_LOCK" && flock -w "$1" 8; }
}

# `on = true` in rust/routes.toml turns a difference between the two from a warning into an error in CI, and so for the deploy gate. It has
# to be so for the Next that is live, not only for this checkout.
flag_is_set(){   # $1 = group
  local repo=${ENO_ROUTE_REPO:-$HERE/../../..} live
  routes may "$1" && live=$(cat "${ENO_DEPLOYED:-/opt/eno/last-deployed-sha}") && git -C "$repo" show "$live:rust/routes.toml" > "$WORK/routes-live" \
    && ENO_ROUTES=$WORK/routes-live routes may "$1" && return 0
  warn "$1 may only be switched on when rust/routes.toml says \`on = true\` for it, here and in the Next that is live. Commit that first, deploy Next, then switch it on"
  return 1
}

# Rust answers by a copy of Next's rules (rust/contract). Is the active release's copy that of the Next that is live, or newer?
# eno-deploy.sh asks the same before it replaces Next, but only while something is on.
fits_next(){   # $1 = the release
  local repo=${ENO_ROUTE_REPO:-$HERE/../../..} live last rc=0
  live=$(cat "${ENO_DEPLOYED:-/opt/eno/last-deployed-sha}") && last=$(git -C "$repo" log -1 --format=%H "$live" -- rust/contract) && [ -n "$last" ] \
    || { warn "cannot read the last change to rust/contract that is live"; return 1; }
  git -C "$repo" merge-base --is-ancestor "$last" "$1" 2>/dev/null || rc=$?
  case $rc in
    0) ;;
    1) warn "the Rust release ${1:0:9} lacks ${last:0:9}, the last change to rust/contract that is live: deploy Rust first (eno-rs-deploy.sh)"; return 1;;
    *) warn "git does not know the Rust release ${1:0:9} here: 'git fetch' in $repo, then again"; return 1;;
  esac
}

# Asks nginx for one address. Prints "<status> <who answered>"; the second is empty when nginx has not loaded the include.
# Leaves the answer in $WORK.
ASK_S=12   # longer than a route waits for an outside service
ask(){   # $1 = host, $2 = method, $3 = path, $4 = status that is wanted (403 and `any`: as a stranger, whom Rust and Next refuse under /api/ before a route runs)
  local curl=edge_curl pid
  local -a more=()
  [ "$2" != HEAD ] || more=(--head)   # curl would wait for a body otherwise
  if [ "$4" = 403 ] || [ "$4" = any ]; then curl=curl; more=(-H 'Origin: https://probe.invalid'); fi
  # A well-formed key that nobody has: only a service that may look keys up can say so.
  case $3 in /api/v1/*openapi.json | /api/v1/status) ;; /api/v1/*) more+=(-H "Authorization: Bearer eno_live_$(printf '%032d' 0)");; esac
  # In the background and without the locks, so that an `off` that comes meanwhile need not wait for the answer.
  $curl -sS -m "$ASK_S" -o "$WORK/body" -D "$WORK/head" -X "$2" -H "Host: $1" -H 'X-Eno-Probe: 1' ${more[@]+"${more[@]}"} "$THROUGH$3" \
    > /dev/null 7>&- 8>&- 9>&- &
  pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    ! off_waits || return 1
    sleep 0.1
  done
  wait "$pid" || return 1
  tr -d '\r' < "$WORK/head" \
    | awk 'NR == 1 { status = $2 } tolower($1) == "x-eno-served:" { $1 = ""; sub(/^ /, ""); who = $0 } END { print status, who }'
}
# Does a line of the last answer match the group's `probe_has`? Header lines with lower-case names, then the body.
answer_has(){   # $1 = the expression, or nothing
  [ -n "$1" ] || return 0
  awk '/^$/ { exit } { colon = index($0, ":"); print tolower(substr($0, 1, colon)) substr($0, colon + 1) }' <(tr -d '\r' < "$WORK/head") > "$WORK/answer" || return 1
  tr -d '\r' < "$WORK/body" >> "$WORK/answer" || return 1
  grep -aqE -e "$1" "$WORK/answer"
}

# A reload only signals: old workers may still take a connection for a moment.
SEEN=   # the last answer of `expect`
expect(){   # $1 = host, $2 = method, $3 = path, $4 = status, '-' or `any`, $5 = server (a pattern), $6 = what the answer must have, if anything
  local got='' n end=$((SECONDS + 30))
  for n in 1 2 3 4 5 6 7 8 9 10; do
    ! off_waits || { warn "an 'off' was asked for meanwhile"; return 1; }
    got=$(ask "$1" "$2" "$3" "$4") || got="no answer"
    SEEN=$got
    # shellcheck disable=SC2053 # a pattern, on purpose
    if [[ ${got#* } == $5 ]] && { [ "$4" = - ] || [ "$4" = any ] || [ "${got%% *}" = "$4" ]; }; then
      answer_has "${6:-}" && return 0
      got="$got, but no line of the answer matches probe_has: $6"
    fi
    # Twice at least: the first may have gone to a worker that still has the old map.
    [ "$SECONDS" -lt "$end" ] || [ "$n" = 1 ] || break
    sleep 0.5
  done
  warn "$2 $1$3: wanted $4 from $5, got: $got"
  return 1
}

# The map's own list of what it sends to Rust: PATTERN METHOD...
routes_of(){ sed -n 's/^  # route [^ ]* //p' "$1"; }
knows_its_routes(){ [ -n "$(routes_of "$1")" ] || ! grep -q '^  "~[\^]' "$1"; }

# Does the container have every route that this map sends to it? Asked directly, before any visitor is sent there, with a method no
# route has: the router answers 405 with the methods it knows, or 404, and no handler runs.
has_routes(){   # $1 = the map, $2 = port
  local path methods method said
  knows_its_routes "$1" || { warn "$1 does not list its routes"; return 1; }
  while read -r path methods; do
    ! off_waits || { warn "an 'off' was asked for meanwhile"; return 1; }
    path=$(sed -E 's/\{[a-z_]+\}/probe/g' <<<"$path")
    said=$(edge_curl -sS -m 5 -o /dev/null -D - -X PROBE -H 'Host: eno.vn' "http://127.0.0.1:$2$path" | tr -d '\r') || said='no answer'
    said=$(awk 'NR == 1 { print $2 } tolower($1) == "allow:" { $1 = ""; gsub(/ /, ""); print "," $0 "," }' <<<"$said" | paste -sd' ' -)
    for method in $methods; do
      case $said in '405 '*",$method,"*) ;; *) warn "127.0.0.1:$2 does not have $method $path (it said: $said)"; return 1;; esac
    done
  done <<<"$(routes_of "$1")"
}

# The probe's answer, from the container itself: a route can be there, say 200 and have nothing to give.
gives_answer(){   # $1 = group, $2 = port
  local method path status has got list
  list=$(routes probes "$1") || return 1
  while read -r method path status has; do
    [ -n "$has" ] || continue
    got=$(THROUGH=http://127.0.0.1:$2; ask eno.vn "$method" "$path" "$status") || got="no answer"
    [ "${got%% *}" = "$status" ] || { warn "127.0.0.1:$2 answers $method $path with: $got"; return 1; }
    answer_has "$has" || { warn "127.0.0.1:$2 answers $method $path with $status, but no line of it matches probe_has: $has"; return 1; }
  done <<<"$list"
}

# Rust hands some callers of these addresses on to Next. Without the location nginx answers them with 500, which no probe sees.
can_hand_on(){   # $1 = the map, $2 = the group
  grep -E "^  # route $2 /(ask |api/(v1/|mcp |conversations/[^ ]+/messages |conversations/\{id\}/sale-question |buy/\{id\} |conversations/\{id\} GET |conversations POST|listings/\{id\}(/(view|status|sold|goplus-link))? |concierge/config |saved-searches|profile/(digest-prefs|reminder-prefs|locale) |profile |seller |handle(/check)? |push/|blocks |disputes|schools/\{id\}/review (POST|DELETE)))" "$1" | grep -qvE 'openapi.json|/api/v1/status ' || return 0
  ${ENO_ROUTE_NGINX:-nginx} -T > "$WORK/nginx" 2>/dev/null && grep -q '^ *location @eno_rs_to_next {' "$WORK/nginx" \
    || { warn "nginx has no location @eno_rs_to_next: install eno-rs-location.conf first"; return 1; }
}

# A listing that Rust takes off the site leaves a note, and Next refreshes its pages (src/lib/core/listing-effects.ts). A Next without that address
# leaves the notes where they are, and a cached page shows the listing for weeks. So the Next that serves must have it, and the one that a rollback brings back.
# ⛔ Looked at before the map's lock is taken, for Docker may be slow and an `off` must not wait for it. The deploy's lock keeps the images as they are.
next_takes_notes(){   # $1 = the group
  local image which rc address=/api/internal/listing-notes/route
  routes map --port 3003 --on "$1" > "$WORK/alone" || return 1
  grep -qE "^  # route $1 /api/listings/\{id\}(/(status|sold) |( [A-Z]+)* DELETE)" "$WORK/alone" || return 0
  for which in 'the Next that serves' 'eno-vn:prev, which a rollback brings back,'; do
    image=eno-vn:prev
    [ "$which" != 'the Next that serves' ] || image=$(at_most 5 docker inspect -f '{{.Image}}' eno-vn-app) || { warn "cannot see which image serves (eno-vn-app)"; return 1; }
    rc=0
    # 4 is our own word for no. Anything else is a look that failed.
    at_most 30 docker run --rm --network none --entrypoint bun "$image" \
      -e "process.exit(require('./.next/server/app-paths-manifest.json')['$address'] ? 0 : 4)" > /dev/null 2>&1 || rc=$?
    case $rc in
      0) ;;
      4) warn "$which does not take the notes of $1 (it has no ${address%/route}): deploy eno.vn once more, then switch $1 on"; return 1;;
      *) warn "cannot look into $image (docker says $rc)"; return 1;;
    esac
  done
}
at_most(){ local s=$1; shift; if command -v timeout > /dev/null; then timeout -k 5 "$s" "$@"; else "$@"; fi; }

# An nginx without the location would treat such a GET as any other and let Next ask again.
can_ask_once(){   # $1 = the map
  grep -q '" eno_rs_once;' "$1" || return 0
  ${ENO_ROUTE_NGINX:-nginx} -T > "$WORK/nginx" 2>/dev/null && grep -q '^ *location @eno_rs_once {' "$WORK/nginx" && grep -q '^ *if ($eno_rs = eno_rs_once) {' "$WORK/nginx" \
    || { warn "nginx has no location @eno_rs_once: install eno-rs-location.conf and eno-rs-route.conf first"; return 1; }
}

prove_on(){   # $1 = the group that is being switched on, $2 = port
  local method path status has list
  list=$(routes probes "$1") || return 1
  while read -r method path status has; do
    expect eno.vn "$method" "$path" "$status" "127.0.0.1:$2" "$has" || return 1
    if [ "$method" = GET ]; then expect www.eno.vn GET "$path" - "$NEXT" || return 1; fi
  done <<<"$list"
}
# For what was on before and only moves to another container, so above all for a rollback: does nginx ask that container first? Not what
# it says, for an outside service or the database may be away, which is when somebody rolls back.
# From the map alone, without python3 and routes.toml. No query is sent, so of the routes that ask an outside service only /api/fx does.
prove_moved(){   # $1 = the map, $2 = port, $3 = a group to leave out
  local group path methods method asked=0 ASK_S=35   # longer than Rust's and Next's limit together (eno-rs-location.conf), so that there is an answer
  while read -r group path methods; do
    if [ -z "$group" ] || [ "$group" = "${3:-}" ]; then continue; fi
    path=$(sed -E 's/\{[a-z_]+\}/probe/g' <<<"$path")
    for method in $methods; do
      case $method in
        HEAD) ;;
        GET)
          expect eno.vn GET "$path" - "127.0.0.1:$2*" || return 1
          asked=1
          # Told and not refused, because this cannot tell a release's own fault from one that it shares with the release before.
          ! head -1 "$WORK/head" | grep -q ' 500' || warn "127.0.0.1:$2 answers GET $path with 500: look at it now";;
        # As a stranger, whom the guard refuses before any route runs.
        *)
          [[ $path == /api/* ]] || continue
          expect eno.vn "$method" "$path" 403 "127.0.0.1:$2*" || return 1
          asked=1;;
      esac
    done
  done <<<"$(sed -n 's/^  # route //p' "$1")"
  [ "$asked" = 1 ] || [ -n "${3:-}" ] || ! grep -q '^  # route ' "$1" || warn "no address of the map could be asked, so nothing proves that $2 answers"
}
# One address for each group that a map sends to Rust, as "METHOD PATH": a GET if there is one. nginx loads a map whole, but after an `off`
# that was not proved $LOADED may list a group that is off already, so one group says nothing about another.
one_of_each(){   # $1 = the map, $2 = a group, or `everything`
  sed -n 's/^  # route //p' "$1" | awk -v group="$2" '
    group != "everything" && $1 != group { next }
    { gsub(/[{][a-z_]+[}]/, "probe", $2)
      for (i = 3; i <= NF; i++) {
        if ($i == "GET" && got[$1] !~ /^GET /) got[$1] = "GET " $2
        else if ($i != "GET" && $i != "HEAD" && $2 ~ "^/api/" && got[$1] == "") got[$1] = $i " " $2
      } }
    END { for (g in got) print got[g] }' | sort   # DELETE, GET, OPTIONS, POST
}
prove_off(){   # $1 = what is off now
  local method path list='' ASK_S=35   # as in prove_moved: a Rust that hangs has to be seen as the one that was asked
  [ ! -f "$LOADED" ] || list=$(one_of_each "$LOADED" "$1")
  while read -r method path; do
    # Without a map that can be read: an address that would be Rust's if anything were.
    expect eno.vn "${method:-GET}" "${path:-/api/rs/healthz}" any "$NEXT" || return 1
  done <<<"$list"
}

cf_purge(){   # $1 = JSON
  local out='' _
  [ -r "$TOKEN_FILE" ] || { warn "no readable $TOKEN_FILE"; return 1; }
  for _ in 1 2 3; do
    out=$(printf 'header = "Authorization: Bearer %s"\n' "$(tr -d '\r\n' < "$TOKEN_FILE")" \
      | curl -sS -m 30 --config - -X POST "https://api.cloudflare.com/client/v4/zones/$ZONE/purge_cache" \
        -H 'Content-Type: application/json' --data "$1" 2>&1) || true
    if grep -q '"success":[[:space:]]*true' <<<"$out"; then ok "edge purged: $1"; return 0; fi
    sleep "${ENO_ROUTE_PURGE_WAIT:-20}"   # these purges share 5 a minute for the whole account
  done
  warn "edge purge failed: $(head -c 300 <<<"$out")"
  return 1
}
# What the edge may hold wrongly, one address prefix per line, or `tags` for everything. Written before nginx is told to reload and
# removed after a purge that no old worker can undo, so an interrupted or failed one is made good by the next.
OWED=$STATE_DIR/edge-purge-owed
OLD_WORKERS=$STATE_DIR/nginx-workers-old
# On a full disk both are kept in memory, until a later call can write them down.
find_notes(){
  local note
  if { echo room > "$STATE_DIR/room"; } 2>/dev/null; then
    rm -f "$STATE_DIR/room"
    for note in "$OWED" "$OLD_WORKERS"; do
      if [ -s "$RUN_DIR/${note##*/}" ]; then cat "$RUN_DIR/${note##*/}" >> "$note" && rm -f "$RUN_DIR/${note##*/}" || true; fi
    done
  else
    for note in "$OWED" "$OLD_WORKERS"; do if [ -s "$note" ]; then cat "$note" >> "$RUN_DIR/${note##*/}" || true; fi; done
    OWED=$RUN_DIR/${OWED##*/}; OLD_WORKERS=$RUN_DIR/${OLD_WORKERS##*/}
  fi
}
owe(){   # $@ = maps
  local map
  for map in "$@"; do
    if knows_its_routes "$map"; then routes_of "$map" | sed -E -e 's/ .*//' -e 's|[^/]*\{.*||' -e 's|/$||' -e 's/^/eno.vn/'; else echo tags; fi \
      >> "$OWED" || return 1
  done
}
purge_owed(){   # $1 = the list
  local rc=0 batch
  # The watchdog's: during an outage the edge's other pages are what visitors still get.
  if grep -qx tags "$1"; then
    if [ "${ENO_ROUTE_PURGE:-}" = mapped ]; then rc=1; else cf_purge "$ALL_TAGS" || rc=1; fi
  fi
  # Cloudflare takes 30 prefixes at once.
  while read -r batch; do
    [ -z "$batch" ] || cf_purge "{\"prefixes\":[\"${batch// /\",\"}\"]}" || rc=1
  done <<<"$(grep -vx tags "$1" | sort -u | xargs -n 30)"
  return "$rc"
}

workers(){ pgrep -P "$(cat "${ENO_ROUTE_NGINX_PID:-/run/nginx.pid}")"; }
# A worker that got the request before the reload can hand its answer to the edge after the purge. It has finished when it is gone, or
# when it no longer listens and holds no connection to Next or Rust: Realtime's websockets keep a worker for hours and are not cached.
# (proxy_buffering is off, so the connection to Next or Rust stays until the answer has been passed on.)
busy(){   # the workers listed in $1 that have not finished
  local pid held
  for pid in $(workers | grep -xFf "$1"); do
    held=$(lsof -nP -a -p "$pid" -iTCP 2>/dev/null) || true
    # Nothing seen is not proof: lsof may be missing, or the worker about to go.
    if [ -z "$held" ] || grep -qE '\(LISTEN\)|->[^ ]*:(3001|3003|3011|3013) ' <<<"$held"; then echo "$pid"; fi
  done
}
drain(){   # $1 = seconds, $2 = the list
  local end=$((SECONDS + $1)) quiet=0
  [ -s "$2" ] && workers >/dev/null || { warn "cannot see the nginx workers"; return 1; }
  while :; do
    # Twice in a row: the last bytes may still be on their way to the edge.
    if [ -z "$(busy "$2")" ]; then quiet=$((quiet + 1)); else quiet=0; fi
    [ "$quiet" -lt 2 ] || return 0
    [ "$SECONDS" -lt "$end" ] || return 1
    sleep 0.5
  done
}

# Without any lock: it may take minutes, and an `off` must not wait for it. So it works on a copy of the lists, and forgets them only if
# no other switch has added to them since; that one then settles them itself.
settle_edge(){   # waits, purges; false if a purge is still owed
  local late=0 owed=$WORK/owed old=$WORK/workers
  exec 7>&- 8>&- 9>&-
  [ -s "$OWED" ] || return 0
  # The switch is proved and the debt is on disk, so from here an interrupt does no harm.
  trap - HUP INT TERM
  # The workers last: a switch writes them after what it owes.
  if ! { cp "$OWED" "$owed" && { [ ! -f "$OLD_WORKERS" ] || cp "$OLD_WORKERS" "$old"; } && touch "$old"; }; then
    [ -s "$OWED" ] || return 0   # settled by another switch between the two lines above, and only after our workers too
    cf_purge "$ALL_TAGS" || true
    warn "A PURGE IS STILL OWED ($STATE_DIR cannot be written). In a few minutes: bash $HERE/eno-route.sh purge"
    return 1
  fi
  command -v lsof >/dev/null || warn "lsof is not installed, so an old worker counts as busy until it is gone"
  if ! drain "$((DRAIN < 5 ? DRAIN : 5))" "$old"; then
    # Not later than now for what is there already; what the old workers still hold needs the second one.
    purge_owed "$owed" || true
    say "waiting up to $DRAIN s for the old nginx workers (Ctrl-C is safe: the second purge stays owed)"
    drain "$DRAIN" "$old" || { late=1; warn "an nginx worker from before the switch is still answering after $DRAIN s"; }
  fi
  if purge_owed "$owed" && [ "$late" = 0 ]; then
    ( flock -w 5 8 && cmp -s "$OWED" "$owed" && cmp -s "$OLD_WORKERS" "$old" && rm -f "$OWED" "$OLD_WORKERS" ) 8>"$ROUTE_LOCK" || true
    return 0
  fi
  warn "A PURGE IS STILL OWED. In a few minutes: bash $HERE/eno-route.sh purge"
  return 1
}

PREVIOUS=$STATE_DIR/eno-rs-map.previous
put_map(){   # $1 = the new file; false if nginx would not take it
  local said
  # Same folder, so that the rename is one step; not *.conf, so that nginx never reads it half written.
  cp "$1" "$MAP.new.$$" && chmod 644 "$MAP.new.$$" && mv -f "$MAP.new.$$" "$MAP" || return 1
  said=$(nginx_test 2>&1) || { warn "nginx refuses its configuration: $said"; return 1; }
}
reload(){
  # Those of an earlier switch that is not settled stay in the list.
  workers >> "$OLD_WORKERS" || { warn "cannot list the nginx workers"; [ "${1:-}" = anyway ] || return 1; }
  nginx_reload || { warn "nginx did not reload"; return 1; }
}
RAN=0   # 1 once nginx was told to load $NEW
restore(){   # $1 = what went wrong
  # `all-off` does not wait for ever, so it may have been here.
  cmp -s "$MAP" "$NEW" || cmp -s "$MAP" "$PREVIOUS" || die "$1; an 'all-off' has replaced the map meanwhile, and that one stays"
  # $NEW is what nginx runs if it was loaded.
  [ "$RAN" = 0 ] || cp "$NEW" "$LOADED" || true
  { put_map "$PREVIOUS" && reload anyway && rm -f "$LOADED"; } || die "THE PREVIOUS MAP COULD NOT BE LOADED AGAIN. It is $PREVIOUS; run 'all-off'"
  settle_edge || die "$1; the previous map is back, but the edge may hold answers of the refused one"
  die "$1; the previous map is back"
}

# `all-off` waits only so long for the lock, and `on` looks at the images without it. So $NEW goes in only where the map of the beginning still is.
switch(){   # to $NEW
  # Without a good copy there would be nothing to go back to.
  cp "$READ" "$PREVIOUS.new" && mv -f "$PREVIOUS.new" "$PREVIOUS" || die "cannot save the present map; nothing was changed"
  # In this order: an `off` that is not seen by the first has either ended, and the second sees its map, or only now begins to wait for our lock.
  ! off_waits || die "an 'off' was asked for meanwhile; nothing was changed"
  [ "$(ls -di "$MAP")" = "$READ_AS" ] || die "the map is not the one of a moment ago: an 'off' went ahead, and it stays; nothing was changed"
  # From here to the end of the proof an interrupt would leave a map that nobody has checked.
  trap '' HUP INT TERM
  { put_map "$NEW" && owe "$PREVIOUS" "$NEW" && reload; } || restore "not switched"
  RAN=1
}
# Every `off` installs a new file, also where nothing was on and the text stays the same. Held open, the old one's number cannot be given to a new one.
READ='' READ_AS=''
remember_map(){ READ=$WORK/read; { exec 6<"$MAP" && READ_AS=$(ls -di "$MAP") && cp "$MAP" "$READ"; } || die "cannot copy $MAP; nothing was changed"; }
not_after_an_off(){ [ ! -f "$LOADED" ] || die "an 'off' before this one was not seen to work, and nginx may still run the map of before it: 'all-off' once more. Nothing was changed"; }

rules(){ grep -v '^  # ' "$1"; }

turn_on(){
  local port
  not_after_an_off
  read_map
  port=$(active_port)
  is_on "$1" && [ "$PORT" = "$port" ] && die "$1 is already on"
  flag_is_set "$1" || die "nothing was changed"
  fits_next "$(awk '$1 == "active" { print $3 }' "$STATE_DIR/state")" || die "nothing was changed"
  # A group that is on and has changed since would change here too, unasked and without a purge.
  routes map --port "$PORT" --on "$ON" > "$NEW" || die "nothing was changed"
  [ "$(rules "$NEW")" = "$(rules "$MAP")" ] || die "routes.toml has changed for a group that is on here ($ON): switch that one off and on first"
  is_on "$1" || ON=${ON:+$ON,}$1
  routes map --port "$port" --on "$ON" > "$NEW" || die "nothing was changed"
  can_hand_on "$NEW" "$1" && can_ask_once "$NEW" && has_routes "$NEW" "$port" && gives_answer "$1" "$port" || die "nothing was changed"
  switch
  # All of them: whatever is on moves to the active container too, if it was not there already.
  prove_on "$1" "$port" && prove_moved "$NEW" "$port" "$1" || restore "$1 was not switched on"
  ok "$1 is answered by Rust (127.0.0.1:$port)"
  settle_edge || exit 3
}

# The way back, for both of them: nothing here puts Rust on again, whatever is seen afterwards.
go_off(){   # $1 = the map to install, $2 = what is off then
  local proved=1 noted=1
  trap '' HUP INT TERM
  # That of an `off` before this one stays, if that was not proved: nginx may not have loaded anything since.
  [ -f "$LOADED" ] || cp "$MAP" "$LOADED" || warn "cannot write $LOADED"
  # Both: Rust may have answered for a group that the file has called off since.
  { owe "$MAP" && { [ ! -f "$LOADED" ] || owe "$LOADED"; } && { [ "$2" != everything ] || [ -n "${ENO_ROUTE_PURGE:-}" ] || echo tags >> "$OWED"; }; } || noted=0
  { put_map "$1" && reload anyway; } || not_loaded "$2"
  exec 8>&-   # the map is done; a second `off` need not wait for the proof
  prove_off "$2" || proved=0
  # Told, but it goes on as before.
  case $proved$SEEN in 0*127.0.0.1:3003*|0*127.0.0.1:3013*) not_loaded "$2";; esac
  if [ "$proved" = 1 ]; then
    ok "$2 is answered by Next"
    # Not if another `off` has begun since: it still needs the file, and removes it itself.
    ( flock -w 2 8 && cmp -s "$MAP" "$1" && rm -f "$LOADED" ) 8>"$ROUTE_LOCK" || true
  fi
  if [ "$noted" = 0 ]; then
    exec 7>&-
    [ ! -s "$OLD_WORKERS" ] || drain "$DRAIN" "$OLD_WORKERS" || true
    # Everything, whatever the old map listed: it may be what is broken.
    [ -n "${ENO_ROUTE_PURGE:-}" ] || cf_purge "$ALL_TAGS" || true
    die "$2 is off, but $OWED cannot be written, so a purge that is still owed would be forgotten: purge the edge by hand in a few minutes"
  fi
  # The watchdog purges in a call of its own, so that Cloudflare cannot hold up what it has to know and to tell.
  if [ -n "${ENO_ROUTE_PURGE:-}" ]; then [ "$proved" = 0 ] || exit 3; else settle_edge || [ "$proved" = 0 ] || exit 3; fi
  [ "$proved" != 0 ] || die "$2 is off in $MAP and nginx was told to load it, but Next was not seen to answer. A deploy may be replacing it just now: give the same command again. Otherwise look at nginx's error log"
}

# nginx could not be told, so it still sends to Rust what $LOADED lists. Without a Rust that listens it asks Next instead (`backup`).
not_loaded(){   # $1 = what should be off
  local port method path writes rc=0
  if [ -f "$LOADED" ] && knows_its_routes "$LOADED" && [ -z "$(routes_of "$LOADED")" ]; then
    rm -f "$LOADED"
    die "nothing was on, so nothing changes for visitors. But nginx has NOT loaded its configuration: mend what it says above"
  fi
  [ "$1" = everything ] \
    || die "$1 IS NOT OFF: nginx still runs the map of before and sends its visitors to Rust. Mend what it says above and give the same command again, or 'all-off', which stops Rust where nginx cannot be told"
  warn "nginx still runs the map of before, so Rust itself is stopped (eno-rs-a and eno-rs-b)"
  # A Docker that hangs must not keep the lines below from being said.
  $(command -v timeout >/dev/null && echo timeout -k 5 60) docker stop -t 5 eno-rs-a eno-rs-b >/dev/null || true   # one of them may not exist; what counts is asked now
  read -r method path <<<"$(one_of_each "$LOADED" everything | grep '^GET ')" || true
  # 7: nobody listens. Anything else, silence too, is a Rust that still takes visitors.
  for port in 3003 3013; do
    rc=0
    curl -s -m 5 -o /dev/null "http://127.0.0.1:$port/healthz" || rc=$?
    [ "$rc" = 7 ] || break
  done
  if [ "$rc" != 7 ]; then
    die "NOTHING IS OFF: nginx still runs the map of before, and Rust could not be stopped. Run 'docker stop eno-rs-a eno-rs-b', mend what nginx says above, then 'all-off' again"
  fi
  if [ "$method" = GET ] && ! expect eno.vn GET "$path" any "*$NEXT"; then
    die "Rust is stopped, but nginx still runs the map of before, and Next was not seen to answer. Mend what it says above, then 'all-off' again"
  fi
  writes=$(sed -n 's/^  # route //p' "$LOADED" | awk '{ for (i = 3; i <= NF; i++) if ($i != "GET" && $i != "HEAD") print $i, $2 }' | paste -sd, - | sed 's/,/, /g') || true
  warn "Rust is stopped, and Next answers every GET and HEAD. nginx still runs the map of before: mend what it says above, then 'all-off' again. Do not start Rust before that"
  if [ -n "$writes" ]; then warn "Next gets these too, unless nginx still has an eno-rs-location.conf without @eno_rs_refused: then they end with a 502 and nothing is saved: $writes"; else warn "no address on Rust saves anything, so no visitor sees a difference"; fi
  if [ -z "${ENO_ROUTE_PURGE:-}" ]; then
    [ -s "$OLD_WORKERS" ] || echo none > "$OLD_WORKERS" || true
    settle_edge || true
  fi
  exit 4
}

# From the map itself, not from routes.toml: that may have changed, or have lost the group.
turn_off(){
  read_map
  # Off in the file is not off in nginx, if the `off` before this one did not get through.
  is_on "$1" || grep -q "^  # route $1 " "$LOADED" 2>/dev/null || die "$1 is not on"
  ON=$(tr ',' '\n' <<<"$ON" | { grep -vxF -- "$1" || true; } | paste -sd, -)
  sed -e "/;   # $1\$/d" -e "/^  # route $1 /d" -e "2s/ on=.*/ on=$ON/" "$MAP" > "$NEW"
  go_off "$NEW" "$1"
}

all_off(){
  [ -f "$MAP" ] || die "$MAP is not installed, so nothing is on"
  go_off "$HERE/eno-rs-map.off.conf" everything
}

to_slot(){
  local port
  port=$(port_of "$1") || die "slot a or b"
  not_after_an_off
  [ ! -f "$MAP" ] || remember_map
  read_map
  # Only said: a rollback must work whatever the reason for it is. eno-rs-deploy.sh has written its record to be there already.
  [ -z "$ON" ] || fits_next "$(cat "$STATE_DIR/state.new" "$STATE_DIR/state" 2>/dev/null | awk -v slot="$1" '$2 == slot && !seen++ { print $3 }')" \
    || warn "slot $1 may answer $ON by other rules than Next"
  has_routes "$MAP" "$port" || die "slot $1 cannot take over; nothing was changed"
  # The same rules with the other port: a deploy must not switch anything on that was not.
  sed -e "2s/port=$PORT /port=$port /" -e "s/server 127\.0\.0\.1:$PORT /server 127.0.0.1:$port /" "$MAP" > "$NEW"
  switch
  prove_moved "$NEW" "$port" || restore "$ON is not answered by slot $1"
  ok "nginx sends ${ON:-nothing yet} to slot $1"
  # 3, not 1: the traffic has moved, so the caller must not stop this slot.
  settle_edge || exit 3
}

status(){
  local name wanted owner
  read_map
  say "Rust is 127.0.0.1:$PORT; on here: ${ON:-nothing}"
  [ ! -f "$LOADED" ] || warn "an 'off' was not seen to work, and nginx may still run the map of before it ($(sed -n '2s/^# eno-route //p' "$LOADED")): give it once more"
  { [ ! -s "$OWED" ] && [ ! -s "$RUN_DIR/${OWED##*/}" ]; } || warn "a purge is still owed: bash $HERE/eno-route.sh purge"
  while read -r name wanted owner; do
    printf '  %-20s here %-4s routes.toml %-4s (%s)\n' "$name" "$(is_on "$name" && echo on || echo off)" "$wanted" "$owner"
  done <<<"$(routes list)"
}

case "${1:-} $#" in
  'status 1') status; exit;;
  'on 2'|'off 2'|'slot 2'|'all-off 1'|'purge 1') ;;
  *) sed -n '5,10p' "$0"; exit 1;;
esac
mkdir -p "$STATE_DIR" || [ "$1" = all-off ] || die "cannot write in $STATE_DIR"
# For the way back in memory, so that a full disk does not stop it; and any folder will do, and none is no reason to stop.
mkdir -p "$RUN_DIR" || true
case $1 in
  off|all-off) WORK=$(mktemp -d "$RUN_DIR/work.XXXXXX") || WORK=$(mktemp -d) || WORK=/nowhere;;
  *) WORK=$(mktemp -d "$STATE_DIR/work.XXXXXX") || die "cannot write in $STATE_DIR";;
esac
trap 'rm -rf "$WORK"' EXIT
NEW=$WORK/map
case $1 in
  on)
    exec 9>"$LOCK" || die "cannot open $LOCK"
    flock -n 9 || die "a deploy is running (holding $LOCK)"
    [ ! -f "$MAP" ] || remember_map   # before the look: an `off` that ends while it lasts wins too
    next_takes_notes "$2" || die "nothing was changed"
    lock_to_change refuse;;
  slot)
    # Inherited from eno-rs-deploy.sh, which holds the deploy's lock: the same open file, so this succeeds for it and for nobody else.
    # The map's lock is this script's own business, so that it can be free again while the caller still waits for the purge.
    if [ -n "${ENO_ROUTE_LOCK_FD:-}" ]; then flock -n "$ENO_ROUTE_LOCK_FD" || die "the caller does not hold $LOCK"
    else { exec 9>"$LOCK" && flock -n 9; } || die "a deploy is running (holding $LOCK)"; fi
    lock_to_change 60;;
  off) lock_for_off 30 || die "another switch has not finished after 30 s; 'all-off' does not wait for it";;
  all-off) lock_for_off "${ENO_ROUTE_OFF_WAIT:-10}" || warn "another switch does not finish; going on without its lock";;
esac
find_notes
case $1 in
  on) turn_on "$2";;
  off) turn_off "$2";;
  all-off) all_off;;
  slot) to_slot "$2";;
  purge)
    [ -s "$OWED" ] || ok "no purge is owed"
    # No list: the workers could not be seen at the time, and this later purge is the second one.
    [ -s "$OLD_WORKERS" ] || echo none > "$OLD_WORKERS"
    settle_edge || exit 3;;
esac
