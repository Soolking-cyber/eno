#!/usr/bin/env bash
# Runs eno-cron-target.sh and the eno-cron.sh inside install-cron-timers.sh against stand-ins for curl and docker: no server is asked.
#   bash infra/vn-node/cron/eno-cron-target.test.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d); trap 'rm -rf "${T:?}"' EXIT
mkdir "$T/bin"; FAILED=0
sed -n "/<<'RUN'\$/,/^RUN\$/p" "$HERE/install-cron-timers.sh" | sed '1d;$d' > "$T/eno-cron.sh"; chmod +x "$T/eno-cron.sh"
export PATH="$T/bin:$PATH" ENO_CRON_SH="$T/eno-cron.sh"

printf '#!/bin/sh\necho "se\\"cret"\n' > "$T/bin/docker"
cat > "$T/bin/curl" <<'STUB'
#!/usr/bin/env bash
url=${!#}; port=${url#http://127.0.0.1:}; port=${port%%/*}
for ((i = 1; i < $#; i++)); do [ "${!i}" != -o ] || { n=$((i + 1)); out=${!n}; }; done
[ "$(cat)" = 'header = "Authorization: Bearer se\"cret"' ] || { printf 401; exit 0; }
echo "$port ${url##*/api/cron/}" >> "$W/calls"
[ ! -e "$W/hang-$port" ] || exit 28
[ ! -e "$W/gone-$port" ] || exit 7
case $url in */rehearsal) kind=would; [ ! -e "$W/ran" ] || kind=left;; *) kind=did; touch "$W/ran";; esac
cat "$W/$kind" > "$out"
printf '%s' "$(cat "$W/code-$port" 2>/dev/null || echo 200)"
STUB
# A Mac has none; there the lock itself is not tested.
command -v flock >/dev/null || printf '#!/bin/sh\nexit 0\n' > "$T/bin/flock"
chmod +x "$T/bin/"*

fresh(){
  W=$(mktemp -d "$T/w.XXXX"); export W ENO_RS_STATE_DIR=$W/rs ENO_CRON_RUN_DIR=$W/run; mkdir "$W/rs"
  echo "active b $(printf 'a%.0s' {1..40}) sha256:0" > "$W/rs/state"
  echo '{"ok":true,"referenced":4,"removed":2}' | tee "$W/would" > "$W/did"
  echo '{"ok":true,"referenced":4,"removed":0}' > "$W/left"
}
target(){ bash "$HERE/eno-cron-target.sh" "$@" > "$W/said" 2>&1; }
cron(){ bash "$ENO_CRON_SH" video-gc eno.vn 3001 900 > "$W/said" 2>&1; }
check(){ if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; sed 's/^/     /' "$W/said"; FAILED=1; fi; }
last(){ tail -1 "$W/calls" 2>/dev/null; }

fresh
check "without a word every job is Next's" 'cron && [ "$(last)" = "3001 video-gc" ]'
check "on without a comparison is refused" '! target on video-gc && [ ! -e "$W/rs/timers/video-gc" ]'
fresh
check "a comparison that fits" 'target compare video-gc && [ "$(grep -c rehearsal "$W/calls")" = 2 ]'
check "another release needs its own comparison" 'sed -i.old "s/sha256:0/sha256:1/" "$W/rs/state"; ! target on video-gc; sed -i.old "s/sha256:1/sha256:0/" "$W/rs/state"; [ ! -e "$W/rs/timers/video-gc" ]'
check "then on" 'target on video-gc'
check "the run goes to the live container, and only there" ': > "$W/calls"; cron && [ "$(cat "$W/calls")" = "3013 video-gc" ]'
check "status names it" 'target status && grep -q "^video-gc: Rust" "$W/said"'
check "after a deploy it follows the live container" 'sed -i.old "s/active b/active a/" "$W/rs/state"; cron && [ "$(last)" = "3003 video-gc" ]'
check "with Rust away the run fails, and Next is not asked" 'touch "$W/gone-3003"; : > "$W/calls"; ! cron && [ "$(cat "$W/calls")" = "3003 video-gc" ]'
check "nothing began, so Next may at once" 'target off video-gc && cron && [ "$(last)" = "3001 video-gc" ]'
check "no live container: nothing is asked" 'touch "$W/rs/timers/video-gc"; : > "$W/rs/state"; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'

fresh; mkdir "$W/rs/timers"; touch "$W/rs/timers/video-gc" "$W/hang-3013"
check "a run without an answer fails" '! cron'
check "a second one begins the hour anew" 'touch -t "$(python3 -c "import time; print(time.strftime(\"%Y%m%d%H%M\", time.localtime(time.time() - 3000)))")" "$W/run/video-gc.open"; ! cron && [ -n "$(find "$W/run/video-gc.open" -mmin -5)" ]'
check "a second try that finds nobody does not free the other server" 'rm "$W/hang-3013"; touch "$W/gone-3013"; ! cron; rm "$W/gone-3013"; cron; [ -e "$W/run/video-gc.open" ]'
check "nor does it free the other container" 'sed -i.old "s/active b/active a/" "$W/rs/state"; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'
check "nor do good runs make the wait longer" 'touch -t "$(python3 -c "import time; print(time.strftime(\"%Y%m%d%H%M\", time.localtime(time.time() - 3000)))")" "$W/run/video-gc.open"; sed -i.old "s/active a/active b/" "$W/rs/state"; cron && [ -e "$W/run/video-gc.open" ] && [ -z "$(find "$W/run/video-gc.open" -mmin -40)" ]'
check "and the other server waits" 'target off video-gc; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'
check "for an hour" 'touch -t 202001010000 "$W/run/video-gc.open"; cron && [ "$(last)" = "3001 video-gc" ]'
if [ ! -e "$T/bin/flock" ]; then
  check "two calls at once: the second is refused" ': > "$W/calls"; { flock "$W/run/video-gc.lock" sleep 2 & } ; sleep 0.5; ! cron && [ ! -s "$W/calls" ]'
fi

fresh; echo '{"ok":true,"referenced":4,"removed":3}' > "$W/would"
check "other numbers do not fit" '! target compare video-gc && ! target on video-gc'
fresh; echo '{"ok":true,"referenced":4,"removed":1}' > "$W/left"
check "something left does not fit" '! target compare video-gc && [ ! -e "$W/rs/timers-compared/video-gc" ]'
fresh
printf '#!/bin/sh\nexit 1\n' > "$T/bin/docker"
check "Next's container away: nothing began, no mark" '! cron && [ ! -e "$W/run/video-gc.open" ] && [ ! -e "$W/calls" ]'
printf '#!/bin/sh\necho "se\\"cret"\n' > "$T/bin/docker"
words(){ echo "{\"ok\":true,\"totalMissing\":$1,\"report\":{\"vi\":{\"missing\":$1,\"healed\":0}}}"; }
fresh; words 5 | tee "$W/would" "$W/left" > "$W/did"
check "translations of which none succeeded do not fit" '! target compare warm-translations'
fresh; words 5 | tee "$W/would" > "$W/did"; words 1 > "$W/left"
check "most of them do" 'target compare warm-translations'
fresh; echo 404 > "$W/code-3013"
check "a job Rust does not have: nothing runs" '! target compare video-gc && ! grep -q "^3001" "$W/calls"'
fresh; rm "$W/rs/state"
check "without a record of the live container it says so" '! target compare video-gc && grep -q "names no live container" "$W/said"'
fresh; echo 500 > "$W/code-3001"
check "a run that fails in Next is no comparison" '! target compare video-gc && [ ! -e "$W/rs/timers-compared/video-gc" ]'
check "a name that is a path is refused" '! target off ../state && [ -e "$W/rs/state" ]'
exit "$FAILED"
