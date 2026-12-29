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
cron(){ bash "$ENO_CRON_SH" "${1:-video-gc}" eno.vn 3001 900 > "$W/said" 2>&1; }
check(){ if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; sed 's/^/     /' "$W/said"; FAILED=1; fi; }
last(){ tail -1 "$W/calls" 2>/dev/null; }

fresh
check "without a word every job is Next's" 'cron && [ "$(last)" = "3001 video-gc" ]'
check "on without a comparison is refused" '! target on video-gc && [ ! -e "$W/rs/timers/video-gc" ]'
fresh
check "a comparison that fits" 'target compare video-gc && [ "$(grep -c rehearsal "$W/calls")" = 2 ]'
check "another release needs its own comparison" 'sed -i.old "s/sha256:0/sha256:1/" "$W/rs/state"; ! target on video-gc; sed -i.old "s/sha256:1/sha256:0/" "$W/rs/state"; [ ! -e "$W/rs/timers/video-gc" ]'
check "then on" 'target on video-gc'
check "a call with a query goes there too" 'cron "video-gc?x=1" && [ "$(last)" = "3013 video-gc?x=1" ]'
check "the run goes to the live container, and only there" ': > "$W/calls"; cron && [ "$(cat "$W/calls")" = "3013 video-gc" ]'
check "status names it" 'target status && grep -q "^video-gc: Rust" "$W/said"'
check "after a deploy it follows the live container" 'sed -i.old "s/active b/active a/" "$W/rs/state"; cron && [ "$(last)" = "3003 video-gc" ]'
check "with Rust away the run fails, and Next is not asked" 'touch "$W/gone-3003"; : > "$W/calls"; ! cron && [ "$(cat "$W/calls")" = "3003 video-gc" ]'
check "nothing began, so Next may at once" 'target off video-gc && cron && [ "$(last)" = "3001 video-gc" ]'
check "no live container: nothing is asked" 'touch "$W/rs/timers/video-gc"; : > "$W/rs/state"; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'
check "nor without any record of it, and it says so" 'rm "$W/rs/state"; ! cron && [ ! -s "$W/calls" ] && grep -q "names no live container" "$W/said"'

fresh; touch "$W/hang-3001"
check "a job never compared leaves no lock and no mark" '! cron && [ ! -e "$W/run" ] && rm "$W/hang-3001" && cron && [ ! -e "$W/run" ]'
if [ ! -e "$T/bin/flock" ]; then
  check "and two calls of it at once both run" 'mkdir "$W/run"; { flock "$W/run/video-gc.lock" sleep 2 & } ; sleep 0.5; cron && [ "$(last)" = "3001 video-gc" ]'
fi

fresh; mkdir "$W/rs/timers" "$W/rs/timers-compared"; touch "$W/rs/timers/video-gc" "$W/rs/timers-compared/video-gc" "$W/hang-3013"
check "a run without an answer fails" '! cron'
check "a second one begins the hour anew" 'touch -t "$(python3 -c "import time; print(time.strftime(\"%Y%m%d%H%M\", time.localtime(time.time() - 3000)))")" "$W/run/video-gc.open"; ! cron && [ -n "$(find "$W/run/video-gc.open" -mmin -5)" ]'
check "a second try that finds nobody does not free the other server" 'rm "$W/hang-3013"; touch "$W/gone-3013"; ! cron; rm "$W/gone-3013"; cron; [ -e "$W/run/video-gc.open" ]'
check "nor does it free the other container" 'sed -i.old "s/active b/active a/" "$W/rs/state"; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'
check "nor do good runs make the wait longer" 'touch -t "$(python3 -c "import time; print(time.strftime(\"%Y%m%d%H%M\", time.localtime(time.time() - 3000)))")" "$W/run/video-gc.open"; sed -i.old "s/active a/active b/" "$W/rs/state"; cron && [ -e "$W/run/video-gc.open" ] && [ -z "$(find "$W/run/video-gc.open" -mmin -40)" ]'
check "and the other server waits" 'target off video-gc; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'
check "a call with a query too" '! cron "video-gc?x=1" && [ ! -s "$W/calls" ]'
check "for an hour" 'touch -t 202001010000 "$W/run/video-gc.open"; cron && [ "$(last)" = "3001 video-gc" ]'
if [ ! -e "$T/bin/flock" ]; then
  check "two calls at once: the second is refused" ': > "$W/calls"; { flock "$W/run/video-gc.lock" sleep 2 & } ; sleep 0.5; ! cron && [ ! -s "$W/calls" ]'
fi

fresh; echo '{"ok":true,"referenced":4,"removed":3}' > "$W/would"
check "other numbers do not fit" '! target compare video-gc && ! target on video-gc'
fresh; echo '{"ok":true,"referenced":4,"removed":1}' > "$W/left"
check "something left does not fit" '! target compare video-gc && ! target on video-gc && [ ! -e "$W/rs/timers/video-gc" ]'
fresh
printf '#!/bin/sh\nexit 1\n' > "$T/bin/docker"
check "Next's container away: nothing began, no mark" '! cron && [ ! -e "$W/run/video-gc.open" ] && [ ! -e "$W/calls" ]'
printf '#!/bin/sh\necho "se\\"cret"\n' > "$T/bin/docker"
words(){ echo "{\"ok\":true,\"totalMissing\":$1,\"report\":{\"vi\":{\"missing\":$1,\"healed\":0}}}"; }
fresh; words 5 | tee "$W/would" "$W/left" > "$W/did"
check "translations of which none succeeded do not fit" '! target compare warm-translations'
fresh; words 5 | tee "$W/would" > "$W/did"; words 1 > "$W/left"
check "most of them do" 'target compare warm-translations'
check "the translations stay with Next all the same" '! target on warm-translations && [ ! -e "$W/rs/timers/warm-translations" ]'
fresh; echo 404 > "$W/code-3013"
check "a job Rust does not have: nothing runs, and nothing changes for it" '! target compare video-gc && ! grep -q "^3001" "$W/calls" && [ ! -e "$W/rs/timers-compared/video-gc" ]'
fresh; rm "$W/rs/state"
check "without a record of the live container it says so" '! target compare video-gc && grep -q "names no live container" "$W/said"'
fresh; echo 500 > "$W/code-3001"
check "a run that fails in Next is no comparison" '! target compare video-gc && ! target on video-gc && [ ! -e "$W/rs/timers/video-gc" ]'
check "a name that is a path is refused" '! target off ../state && [ -e "$W/rs/state" ]'

# The installer's own lines for eno-cron.sh, with another folder, while an old one is at work.
fresh; mkdir "$W/bin"
{ echo 'set -e'; sed -n '/^install -d .*eno\/bin$/,/^for job in/p' "$HERE/install-cron-timers.sh" | sed '$d'; } | sed "s#/opt/eno/bin#$W/bin#g" > "$W/install.sh"
printf '#!/usr/bin/env bash\nsleep 1\n%s\necho "the old one to its end"\n' "$(printf '# %.0s\n' {1..300})" > "$W/bin/eno-cron.sh"
# shellcheck disable=SC2034 # the check below reads it
bash "$W/bin/eno-cron.sh" > "$W/said" 2>&1 & OLD=$!
sleep 0.3
check "a run goes on to its end while the installer replaces its script" 'bash "$W/install.sh" && wait "$OLD" && [ "$(cat "$W/said")" = "the old one to its end" ]'
check "and the new one is whole, may be started, and nothing else is left" 'cmp -s "$T/eno-cron.sh" "$W/bin/eno-cron.sh" && [ -x "$W/bin/eno-cron.sh" ] && [ "$(ls -A "$W/bin")" = eno-cron.sh ]'
exit "$FAILED"
