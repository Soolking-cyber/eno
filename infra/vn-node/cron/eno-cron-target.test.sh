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
  echo '{"ok":true,"expired":4,"erased":2,"reviews":0,"voteEvents":0}' | tee "$W/would" > "$W/did"
  echo '{"ok":true,"expired":0,"erased":0,"reviews":0,"voteEvents":0}' > "$W/left"
}
target(){ bash "$HERE/eno-cron-target.sh" "$@" > "$W/said" 2>&1; }
cron(){ bash "$ENO_CRON_SH" "${1:-school-proof-retention}" eno.vn 3001 900 > "$W/said" 2>&1; }
check(){ if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; sed 's/^/     /' "$W/said"; FAILED=1; fi; }
last(){ tail -1 "$W/calls" 2>/dev/null; }

fresh
check "without a word every job is Next's" 'cron && [ "$(last)" = "3001 school-proof-retention" ]'
check "on without a comparison is refused" '! target on school-proof-retention && [ ! -e "$W/rs/timers/school-proof-retention" ]'
fresh
check "a comparison that fits" 'target compare school-proof-retention && [ "$(grep -c rehearsal "$W/calls")" = 2 ]'
check "another release needs its own comparison" 'sed -i.old "s/sha256:0/sha256:1/" "$W/rs/state"; ! target on school-proof-retention; sed -i.old "s/sha256:1/sha256:0/" "$W/rs/state"; [ ! -e "$W/rs/timers/school-proof-retention" ]'
check "then on" 'target on school-proof-retention'
check "a call with a query goes there too" 'cron "school-proof-retention?x=1" && [ "$(last)" = "3013 school-proof-retention?x=1" ]'
check "the run goes to the live container, and only there" ': > "$W/calls"; cron && [ "$(cat "$W/calls")" = "3013 school-proof-retention" ]'
check "status names it" 'target status && grep -q "^school-proof-retention: Rust" "$W/said"'
check "after a deploy it follows the live container" 'sed -i.old "s/active b/active a/" "$W/rs/state"; cron && [ "$(last)" = "3003 school-proof-retention" ]'
check "with Rust away the run fails, and Next is not asked" 'touch "$W/gone-3003"; : > "$W/calls"; ! cron && [ "$(cat "$W/calls")" = "3003 school-proof-retention" ]'
check "nothing began, so Next may at once" 'target off school-proof-retention && cron && [ "$(last)" = "3001 school-proof-retention" ]'
check "no live container: nothing is asked" 'touch "$W/rs/timers/school-proof-retention"; : > "$W/rs/state"; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'
check "nor without any record of it, and it says so" 'rm "$W/rs/state"; ! cron && [ ! -s "$W/calls" ] && grep -q "names no live container" "$W/said"'

fresh; touch "$W/hang-3001"
check "a job never compared leaves no lock and no mark" '! cron && [ ! -e "$W/run" ] && rm "$W/hang-3001" && cron && [ ! -e "$W/run" ]'
if [ ! -e "$T/bin/flock" ]; then
  check "and two calls of it at once both run" 'mkdir "$W/run"; { flock "$W/run/school-proof-retention.lock" sleep 2 & } ; sleep 0.5; cron && [ "$(last)" = "3001 school-proof-retention" ]'
fi

fresh; mkdir "$W/rs/timers" "$W/rs/timers-compared"; touch "$W/rs/timers/school-proof-retention" "$W/rs/timers-compared/school-proof-retention" "$W/hang-3013"
check "a run without an answer fails" '! cron'
check "a second one begins the hour anew" 'touch -t "$(python3 -c "import time; print(time.strftime(\"%Y%m%d%H%M\", time.localtime(time.time() - 3000)))")" "$W/run/school-proof-retention.open"; ! cron && [ -n "$(find "$W/run/school-proof-retention.open" -mmin -5)" ]'
check "a second try that finds nobody does not free the other server" 'rm "$W/hang-3013"; touch "$W/gone-3013"; ! cron; rm "$W/gone-3013"; cron; [ -e "$W/run/school-proof-retention.open" ]'
check "nor does it free the other container" 'sed -i.old "s/active b/active a/" "$W/rs/state"; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'
check "nor do good runs make the wait longer" 'touch -t "$(python3 -c "import time; print(time.strftime(\"%Y%m%d%H%M\", time.localtime(time.time() - 3000)))")" "$W/run/school-proof-retention.open"; sed -i.old "s/active a/active b/" "$W/rs/state"; cron && [ -e "$W/run/school-proof-retention.open" ] && [ -z "$(find "$W/run/school-proof-retention.open" -mmin -40)" ]'
check "and the other server waits" 'target off school-proof-retention; : > "$W/calls"; ! cron && [ ! -s "$W/calls" ]'
check "a call with a query too" '! cron "school-proof-retention?x=1" && [ ! -s "$W/calls" ]'
check "for an hour" 'touch -t 202001010000 "$W/run/school-proof-retention.open"; cron && [ "$(last)" = "3001 school-proof-retention" ]'
if [ ! -e "$T/bin/flock" ]; then
  check "two calls at once: the second is refused" ': > "$W/calls"; { flock "$W/run/school-proof-retention.lock" sleep 2 & } ; sleep 0.5; ! cron && [ ! -s "$W/calls" ]'
fi

fresh; echo '{"ok":true,"expired":4,"erased":3,"reviews":0,"voteEvents":0}' > "$W/would"
check "other numbers do not fit" '! target compare school-proof-retention && ! target on school-proof-retention'
fresh; echo '{"ok":true,"expired":0,"erased":1,"reviews":0,"voteEvents":0}' > "$W/left"
check "something left does not fit" '! target compare school-proof-retention && ! target on school-proof-retention && [ ! -e "$W/rs/timers/school-proof-retention" ]'
fresh
printf '#!/bin/sh\nexit 1\n' > "$T/bin/docker"
check "Next's container away: nothing began, no mark" '! cron && [ ! -e "$W/run/school-proof-retention.open" ] && [ ! -e "$W/calls" ]'
printf '#!/bin/sh\necho "se\\"cret"\n' > "$T/bin/docker"
words(){ echo "{\"ok\":true,\"totalMissing\":$1,\"report\":{\"vi\":{\"missing\":$1,\"healed\":0}}}"; }
# Rust's own counts are beside the night: one listing it would put back is not put back, as a person marked it sold.
goods(){ echo "{\"sold\":$1,\"back\":0,\"hidden\":0,\"priced\":$2,\"before\":\"$3\",\"after\":\"$4\",\"night\":$5}"; }
apple(){ echo "{\"results\":[{\"shop\":\"a\",\"priced\":$1,\"retired\":1,\"restored\":$2,\"staleSold\":1,\"retireHeld\":0,\"trusted\":true},{\"shop\":\"b\",\"priced\":1,\"retired\":0,\"restored\":0,\"staleSold\":0,\"retireHeld\":0,\"trusted\":true}]}"; }
fresh; goods 2 3 x y "$(apple 2 1)" > "$W/would"; apple 2 0 > "$W/did"; goods 0 0 y y "$(apple 0 1)" > "$W/left"
check "the night of the new goods" 'target compare new-apple'
fresh; goods 2 3 x y "$(apple 2 1)" > "$W/would"; apple 1 0 > "$W/did"; goods 0 0 y y "$(apple 0 1)" > "$W/left"
check "another number of prices does not fit" '! target compare new-apple'
fresh; goods 2 3 x y "$(apple 2 1)" > "$W/would"; apple 2 0 > "$W/did"; goods 0 0 z z "$(apple 0 1)" > "$W/left"
check "the same numbers with other rows do not fit" '! target compare new-apple && ! target on new-apple'
fresh; goods 2 3 x y "$(apple 2 1)" > "$W/would"; apple 2 0 > "$W/did"; goods 1 0 y z "$(apple 0 1)" > "$W/left"
check "nor do rows that Rust would change again" '! target compare new-apple'
shelf(){ echo "{\"ok\":true,\"apply\":false,\"stamp\":\"$1\",\"totals\":{\"live\":0,\"capTrim\":1},\"shops\":[],\"caps\":[{\"shelf\":\"esim\",\"live\":11,\"trim\":[{\"id\":\"$2\"}],\"notes\":[]}],\"journal\":[{\"action\":\"trim\",\"listingId\":\"$2\",\"toStatus\":\"hidden\",\"toPrice\":0,\"fromUpdatedAt\":\"x\",\"reason\":\"esim cap\"}]}"; }
fresh; shelf 1 a > "$W/would"; shelf 2 a > "$W/did"; shelf 3 a > "$W/left"
check "the shelves: Next is asked for a dry run, and only for that" 'target compare secondhand-showcase && [ "$(grep ^3001 "$W/calls")" = "3001 secondhand-showcase?dryRun=1" ]'
check "it says that both would hide the same" 'grep -qx "✓ secondhand-showcase: the same" "$W/said"'
fresh; shelf 1 a | sed 's/"capTrim":1/"capTrim":0/; s/"trim":\[[^]]*\]/"trim":[]/; s/"journal":.*/"journal":[]}/' | tee "$W/would" "$W/left" > "$W/did"
check "with nothing to hide it says that instead" 'target compare secondhand-showcase && grep -qx "✓ secondhand-showcase: nothing to hide on either side" "$W/said" && ! grep -q "the same" "$W/said"'
fresh; shelf 1 a > "$W/would"; shelf 2 b > "$W/did"; shelf 3 a > "$W/left"
check "another listing on the list does not fit" '! target compare secondhand-showcase && ! target on secondhand-showcase'
fresh; shelf 1 a | sed 's/"ok":true/"ok":false,"refused":"x"/' | tee "$W/would" "$W/left" > "$W/did"
check "nor does the same refusal on both sides" '! target compare secondhand-showcase'
fresh; words 5 | tee "$W/would" "$W/left" > "$W/did"
check "translations of which none succeeded do not fit" '! target compare warm-translations'
fresh; words 5 | tee "$W/would" > "$W/did"; words 1 > "$W/left"
check "most of them do" 'target compare warm-translations'
check "a comparison says so and ends with 0" 'grep -qx "✓ warm-translations: the same" "$W/said"'
fresh; echo '{"ok":true,"referenced":4,"removed":2}' | tee "$W/would" > "$W/did"; echo '{"ok":true,"referenced":4,"removed":0}' > "$W/left"
check "the clips stay with Next, whatever the comparison says" 'target compare video-gc && ! target on video-gc && grep -q "stays with Next" "$W/said" && [ ! -e "$W/rs/timers/video-gc" ]'
fresh; words 5 | tee "$W/would" > "$W/did"; words 1 > "$W/left"; target compare warm-translations
check "the translations stay with Next all the same" '! target on warm-translations && [ ! -e "$W/rs/timers/warm-translations" ]'
fresh; echo 404 > "$W/code-3013"
check "a job Rust does not have: nothing runs, and nothing changes for it" '! target compare school-proof-retention && ! grep -q "^3001" "$W/calls" && [ ! -e "$W/rs/timers-compared/school-proof-retention" ]'
fresh; rm "$W/rs/state"
check "without a record of the live container it says so" '! target compare school-proof-retention && grep -q "names no live container" "$W/said"'
fresh; echo 500 > "$W/code-3001"
check "a run that fails in Next is no comparison" '! target compare school-proof-retention && ! target on school-proof-retention && [ ! -e "$W/rs/timers/school-proof-retention" ]'
check "a name that is a path is refused" '! target off ../state && [ -e "$W/rs/state" ]'

# The installer's own lines for eno-cron.sh, with another folder, while an old one is at work.
fresh; mkdir "$W/bin"
{ echo 'set -e'; sed -n '/^install -d .*eno\/bin$/,/^for job in/p' "$HERE/install-cron-timers.sh" | sed '$d'; } | sed "s#/opt/eno/bin#$W/bin#g" > "$W/install.sh"
printf '#!/usr/bin/env bash\nsleep 1\n%s\necho "the old one to its end"\n' "$(printf '# %.0s\n' {1..300})" > "$W/bin/eno-cron.sh"
bash "$W/bin/eno-cron.sh" > "$W/said" 2>&1 &
# shellcheck disable=SC2034 # the check below reads it
OLD=$!
sleep 0.3
check "a run goes on to its end while the installer replaces its script" 'bash "$W/install.sh" && wait "$OLD" && [ "$(cat "$W/said")" = "the old one to its end" ]'
check "and the new one is whole, may be started, and nothing else is left" 'cmp -s "$T/eno-cron.sh" "$W/bin/eno-cron.sh" && [ -x "$W/bin/eno-cron.sh" ] && [ "$(ls -A "$W/bin")" = eno-cron.sh ]'
exit "$FAILED"
