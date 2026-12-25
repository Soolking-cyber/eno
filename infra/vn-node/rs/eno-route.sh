#!/usr/bin/env bash
# ─────────────────────────────────────────────────────────────────────────────
# eno · which addresses the Rust service answers. Runs on the server; README.md beside it has the first installation.
#
#   bash eno-route.sh status          · what is on here, and what rust/routes.toml says
#   bash eno-route.sh on  <group>     · send one group to Rust
#   bash eno-route.sh off <group>     · send it back to Next
#   bash eno-route.sh all-off         · send everything back to Next. Needs neither python3, routes.toml nor a Rust server
#   bash eno-route.sh purge           · the edge purge that a switch said is still owed
#   bash eno-route.sh slot <a|b>      · called by eno-rs-deploy.sh: the same groups, the other container
#
# A switch asks the container for every route of the new map, installs the map, tests and reloads nginx, asks through nginx who
# answers now, waits until the old nginx workers have finished, and purges the addresses of the old and the new map at the edge.
# If nginx refuses the map or the wrong server answers, the previous map is put back (after all-off never: off is the safe side).
#
# Exit 0: done. 1: nothing changed, or put back; after all-off: the map is off, but not proved to be loaded. 3: switched, but a
# purge is still owed, because it failed or an old worker outlived the wait. Then, and whenever it says so: `purge`, later.
#
# The map file is also the record of what is on, so there is no second one to disagree with it.
# ─────────────────────────────────────────────────────────────────────────────
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
MAP=${ENO_ROUTE_MAP:-/etc/nginx/conf.d/eno-rs-map.conf}
STATE_DIR=${ENO_RS_STATE_DIR:-/opt/eno/rs}
LOCK=${ENO_DEPLOY_LOCK:-/var/lock/eno-deploy.lock}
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

ok(){   printf '  [ok] %s\n' "$*"; }
warn(){ printf '  [!!] %s\n' "$*" >&2; }
die(){  printf '  [XX] %s\n' "$*" >&2; exit 1; }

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

# Asks nginx for one address. Prints "<status> <who answered>"; the second is empty when nginx has not loaded the include.
ask(){   # $1 = host, $2 = method, $3 = path, $4 = status that is wanted (403: as a stranger, see eno-route-map.py)
  local curl=edge_curl
  local -a more=()
  if [ "$4" = 403 ]; then curl=curl; more=(-H 'Origin: https://probe.invalid'); fi
  $curl -sS -m 10 -o /dev/null -D - -X "$2" -H "Host: $1" -H 'X-Eno-Probe: 1' ${more[@]+"${more[@]}"} "$THROUGH$3" | tr -d '\r' \
    | awk 'NR == 1 { status = $2 } tolower($1) == "x-eno-served:" { $1 = ""; sub(/^ /, ""); who = $0 } END { print status, who }'
}

# A reload only signals: old workers may still take a connection for a moment.
expect(){   # $1 = host, $2 = method, $3 = path, $4 = status or '-', $5 = server
  local got='' _
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    got=$(ask "$1" "$2" "$3" "$4") || got="no answer"
    if [ "${got#* }" = "$5" ] && { [ "$4" = - ] || [ "${got%% *}" = "$4" ]; }; then return 0; fi
    sleep 0.5
  done
  warn "$2 $1$3: wanted $4 from $5, got: $got"
  return 1
}

# The map's own list of what it sends to Rust: PATTERN METHOD...
routes_of(){ sed -n 's/^  # route [^ ]* //p' "$1"; }
knows_its_routes(){ [ -n "$(routes_of "$1")" ] || ! grep -q '^  "~' "$1"; }

# Does the container have every route that this map sends to it? Asked directly, before any visitor is sent there, with a method no
# route has: the router answers 405 with the methods it knows, or 404, and no handler runs.
has_routes(){   # $1 = the map, $2 = port
  local path methods method said
  knows_its_routes "$1" || { warn "$1 does not list its routes"; return 1; }
  while read -r path methods; do
    path=$(sed -E 's/\{[a-z_]+\}/probe/g' <<<"$path")
    said=$(edge_curl -sS -m 10 -o /dev/null -D - -X PROBE -H 'Host: eno.vn' "http://127.0.0.1:$2$path" | tr -d '\r') || said='no answer'
    said=$(awk 'NR == 1 { print $2 } tolower($1) == "allow:" { $1 = ""; gsub(/ /, ""); print "," $0 "," }' <<<"$said" | paste -sd' ' -)
    for method in $methods; do
      case $said in '405 '*",$method,"*) ;; *) warn "127.0.0.1:$2 does not have $method $path (it said: $said)"; return 1;; esac
    done
  done <<<"$(routes_of "$1")"
}

prove_on(){   # $1 = group, $2 = port
  local method path status list
  list=$(routes probes "$1") || return 1
  while read -r method path status; do
    expect eno.vn "$method" "$path" "$status" "127.0.0.1:$2" || return 1
    if [ "$method" = GET ]; then expect www.eno.vn GET "$path" - "$NEXT" || return 1; fi
  done <<<"$list"
}
prove_off(){   # $1 = group
  local method path status list
  list=$(routes probes "$1") || return 1
  while read -r method path status; do
    [ "$method" = GET ] && status=-
    expect eno.vn "$method" "$path" "$status" "$NEXT" || return 1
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
owe(){   # $@ = maps
  local map
  for map in "$@"; do
    if knows_its_routes "$map"; then routes_of "$map" | sed -E -e 's/ .*//' -e 's/\{.*//' -e 's|/$||' -e 's/^/eno.vn/'; else echo tags; fi \
      >> "$OWED" || return 1
  done
}
purge_owed(){
  local rc=0 batch
  if grep -qx tags "$OWED"; then cf_purge "$ALL_TAGS" || rc=1; fi
  # Cloudflare takes 30 prefixes at once.
  while read -r batch; do
    [ -z "$batch" ] || cf_purge "{\"prefixes\":[\"${batch// /\",\"}\"]}" || rc=1
  done <<<"$(grep -vx tags "$OWED" | sort -u | xargs -n 30)"
  return "$rc"
}

workers(){ pgrep -P "$(cat "${ENO_ROUTE_NGINX_PID:-/run/nginx.pid}")"; }
# A worker that got the request before the reload can hand its answer to the edge after the purge. It has finished when it is gone, or
# when it no longer listens and holds no connection to Next or Rust: Realtime's websockets keep a worker for hours and are not cached.
# (proxy_buffering is off, so the connection to Next or Rust stays until the answer has been passed on.)
busy(){   # the workers of $OLD_WORKERS that have not finished
  local pid held
  for pid in $(workers | grep -xFf "$OLD_WORKERS"); do
    held=$(lsof -nP -a -p "$pid" -iTCP 2>/dev/null) || true
    # Nothing seen is not proof: lsof may be missing, or the worker about to go.
    if [ -z "$held" ] || grep -qE '\(LISTEN\)|->[^ ]*:(3001|3003|3011|3013) ' <<<"$held"; then echo "$pid"; fi
  done
}
drain(){   # $1 = seconds
  local end=$((SECONDS + $1)) quiet=0
  [ -s "$OLD_WORKERS" ] && workers >/dev/null || { warn "cannot see the nginx workers"; return 1; }
  while :; do
    # Twice in a row: the last bytes may still be on their way to the edge.
    if [ -z "$(busy)" ]; then quiet=$((quiet + 1)); else quiet=0; fi
    [ "$quiet" -lt 2 ] || return 0
    [ "$SECONDS" -lt "$end" ] || return 1
    sleep 0.5
  done
}

settle_edge(){   # waits, purges; false if a purge is still owed
  local late=0
  [ -s "$OWED" ] || { rm -f "$OWED" "$OLD_WORKERS"; return 0; }
  # The switch is proved and the debt is on disk, so from here an interrupt does no harm.
  trap - HUP INT TERM
  command -v lsof >/dev/null || warn "lsof is not installed, so an old worker counts as busy until it is gone"
  if ! drain "$((DRAIN < 5 ? DRAIN : 5))"; then
    # Not later than now for what is there already; what the old workers still hold needs the second one.
    purge_owed || true
    echo "  waiting up to $DRAIN s for the old nginx workers (Ctrl-C is safe: the second purge stays owed)"
    drain "$DRAIN" || { late=1; warn "an nginx worker from before the switch is still answering after $DRAIN s"; }
  fi
  if purge_owed && [ "$late" = 0 ]; then rm -f "$OWED" "$OLD_WORKERS"; return 0; fi
  warn "A PURGE IS STILL OWED. In a few minutes: bash $HERE/eno-route.sh purge"
  return 1
}

PREVIOUS=$STATE_DIR/eno-rs-map.previous
put_map(){   # $1 = the new file; false if nginx would not take it
  local said
  # Same folder, so that the rename is one step; not *.conf, so that nginx never reads it half written.
  cp "$1" "$MAP.new" && chmod 644 "$MAP.new" && mv -f "$MAP.new" "$MAP" || return 1
  said=$(nginx_test 2>&1) || { warn "nginx refuses its configuration: $said"; return 1; }
}
reload(){
  # Those of an earlier switch that is not settled stay in the list.
  workers >> "$OLD_WORKERS" || { warn "cannot list the nginx workers"; [ "${1:-}" = anyway ] || return 1; }
  nginx_reload || { warn "nginx did not reload"; return 1; }
}
restore(){   # $1 = what went wrong
  { put_map "$PREVIOUS" && reload anyway; } || die "THE PREVIOUS MAP COULD NOT BE LOADED AGAIN. It is $PREVIOUS; run 'all-off'"
  settle_edge || die "$1; the previous map is back, but the edge may hold answers of the refused one"
  die "$1; the previous map is back"
}

switch(){   # $1 = the new file, a temporary one
  # Without a good copy there would be nothing to go back to.
  cp "$MAP" "$PREVIOUS.new" && mv -f "$PREVIOUS.new" "$PREVIOUS" || die "cannot save the present map; nothing was changed"
  # From here to the end of the proof an interrupt would leave a map that nobody has checked.
  trap '' HUP INT TERM
  { put_map "$1" && owe "$PREVIOUS" "$1" && reload; } || restore "not switched"
}

new_file(){ NEW=$(mktemp "$STATE_DIR/map.XXXXXX"); trap 'rm -f "$NEW"' EXIT; }
rules(){ grep -v '^  # ' "$1"; }

turn_on(){
  local port group
  read_map
  port=$(active_port)
  is_on "$1" && [ "$PORT" = "$port" ] && die "$1 is already on"
  new_file
  # A group that is on and has changed since would change here too, unasked and without a purge.
  routes map --port "$PORT" --on "$ON" > "$NEW" || die "nothing was changed"
  [ "$(rules "$NEW")" = "$(rules "$MAP")" ] || die "routes.toml has changed for a group that is on here ($ON): switch that one off and on first"
  is_on "$1" || ON=${ON:+$ON,}$1
  routes map --port "$port" --on "$ON" > "$NEW" || die "nothing was changed"
  has_routes "$NEW" "$port" || die "nothing was changed"
  switch "$NEW"
  # All of them: whatever is on moves to the active container too, if it was not there already.
  for group in ${ON//,/ }; do prove_on "$group" "$port" || restore "$1 was not switched on"; done
  ok "$1 is answered by Rust (127.0.0.1:$port)"
  settle_edge || exit 3
}

# From the map itself, not from routes.toml: that may have changed, or have lost the group.
turn_off(){
  read_map
  is_on "$1" || die "$1 is not on"
  ON=$(tr ',' '\n' <<<"$ON" | { grep -vxF -- "$1" || true; } | paste -sd, -)
  new_file
  sed -e "/;   # $1\$/d" -e "/^  # route $1 /d" -e "2s/ on=.*/ on=$ON/" "$MAP" > "$NEW"
  switch "$NEW"
  if routes probes "$1" >/dev/null; then
    prove_off "$1" || restore "$1 was not switched off"
    ok "$1 is answered by Next"
  else
    warn "$1 is off, but routes.toml cannot say how to prove it"
  fi
  settle_edge || exit 3
}

all_off(){
  local proved=1 noted=1
  [ -f "$MAP" ] || die "$MAP is not installed, so nothing is on"
  trap '' HUP INT TERM
  # Its own addresses as well as the tags, though every answer from `location /` carries one.
  { owe "$MAP" && echo tags >> "$OWED"; } || noted=0
  put_map "$HERE/eno-rs-map.off.conf" && reload anyway \
    || die "the map in $MAP is off, but nginx has NOT loaded it and still runs the old one. Fix what it says above, then: nginx -t && systemctl reload nginx"
  # Without the secret on purpose: the env file may be what is broken. Next refuses such a caller, and says who refused.
  expect eno.vn GET /api/rs/healthz 403 "$NEXT" || proved=0
  # Everything, whatever the old map listed: it may be what is broken.
  if [ "$noted" = 0 ]; then
    drain "$DRAIN" || true
    cf_purge "$ALL_TAGS" || true
    die "everything is off, but $OWED cannot be written, so a purge that is still owed would be forgotten: purge the edge by hand in a few minutes"
  fi
  settle_edge || [ "$proved" = 0 ] || exit 3
  [ "$proved" = 1 ] || die "the map in $MAP is off and nginx was told to load it, but Next was not seen to answer: look at its error log"
  ok "everything is answered by Next"
}

to_slot(){
  local port group
  port=$(port_of "$1") || die "slot a or b"
  read_map
  has_routes "$MAP" "$port" || die "slot $1 cannot take over; nothing was changed"
  new_file
  # The same rules with the other port: a deploy must not switch anything on that was not.
  sed -e "2s/port=$PORT /port=$port /" -e "s/server 127\.0\.0\.1:$PORT /server 127.0.0.1:$port /" "$MAP" > "$NEW"
  switch "$NEW"
  for group in ${ON//,/ }; do prove_on "$group" "$port" || restore "$group is not answered by slot $1"; done
  ok "nginx sends ${ON:-nothing yet} to slot $1"
  # 3, not 1: the traffic has moved, so the caller must not stop this slot.
  settle_edge || exit 3
}

status(){
  local name wanted owner
  read_map
  echo "  Rust is 127.0.0.1:$PORT; on here: ${ON:-nothing}"
  [ ! -s "$OWED" ] || warn "a purge is still owed: bash $HERE/eno-route.sh purge"
  while read -r name wanted owner; do
    printf '  %-20s here %-4s routes.toml %-4s (%s)\n' "$name" "$(is_on "$name" && echo on || echo off)" "$wanted" "$owner"
  done <<<"$(routes list)"
}

case "${1:-} $#" in
  'status 1') status; exit;;
  'on 2'|'off 2'|'slot 2'|'all-off 1'|'purge 1') ;;
  *) sed -n '5,10p' "$0"; exit 1;;
esac
if [ -n "${ENO_ROUTE_LOCK_FD:-}" ]; then
  # Inherited from eno-rs-deploy.sh, which holds it: the same open file, so this succeeds for it and for nobody else.
  flock -n "$ENO_ROUTE_LOCK_FD" || die "the caller does not hold $LOCK"
else
  exec 9>"$LOCK" || die "cannot open $LOCK"
  flock -n 9 || die "a deploy or another switch is running (holding $LOCK)"
fi
mkdir -p "$STATE_DIR"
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
