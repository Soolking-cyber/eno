#!/usr/bin/env bash
# Which server does one timer's job: Next, or the live container of the Rust service (a = 3003, b = 3013).
#   bash eno-cron-target.sh status           which jobs are with Rust
#   bash eno-cron-target.sh compare <job>    Rust says what it would do, Next does it, Rust says what is left; only numbers are shown
#   bash eno-cron-target.sh on <job>         from the next run on Rust does it; needs a comparison that fitted, with this release and not older than three days
#   bash eno-cron-target.sh off <job>        back to Next from the next run on
#
# The timers call past nginx, so eno-route.sh moves none of them. `on` is one empty file, /opt/eno/rs/timers/<job>, that eno-cron.sh (written
# by install-cron-timers.sh) looks for at each start; `off` takes it away. eno-cron.sh also keeps the two servers from doing one job at once.
# ⚠️ `compare` is a real run in Next, out of turn. That is what the timer does every night, and for these jobs a second run finds little left. Only
# for secondhand-showcase it is a dry run, and writes nothing.
set -euo pipefail
RS=${ENO_RS_STATE_DIR:-/opt/eno/rs}
CRON=${ENO_CRON_SH:-/opt/eno/bin/eno-cron.sh}
SENT=$RS/timers; FITTED=$RS/timers-compared
USAGE="usage: eno-cron-target.sh status | compare <job> | on <job> | off <job>"
die(){ echo "✗ $1" >&2; exit 1; }

COMMAND=${1:-}; JOB=${2:-}
# Seconds for a run in Next, as its unit has it, and for a rehearsal: that of new-apple reads the shops first, as slowly as a night does.
RUN=900; REHEARSAL=120
[ "$JOB" != new-apple ] || { RUN=1200; REHEARSAL=1200; }
# Its two sides are compared by what they would do, so Next is asked for its dry run and nothing is written. Long, should a second-hand shop be live again.
ASK=$JOB
[ "$JOB" != secondhand-showcase ] || { ASK="$JOB?dryRun=1"; RUN=1800; REHEARSAL=1800; }
[ "$COMMAND" = status ] || [[ $JOB =~ ^[a-z]+(-[a-z]+)*$ ]] || die "$USAGE"

port(){
  case $(awk '$1 == "active" { print $2 }' "$RS/state" 2>/dev/null) in
    a) echo 3003;; b) echo 3013;; *) die "$RS/state names no live container";;
  esac
}

# The release a comparison holds for: slot, commit and digest of the live container.
release(){ awk '$1 == "active" { print $2, $3, $4 }' "$RS/state" 2>/dev/null || true; }

# What Rust would do now. The secret goes in on stdin, as in eno-cron.sh.
rehearse(){   # $1 = file for the answer
  local secret port code
  port=$(port) || exit 1
  secret=$(docker exec eno-vn-app printenv CRON_SECRET) || die "the container of Next does not answer"
  [ -n "$secret" ] || die "no CRON_SECRET in the container of Next"
  secret=${secret//\\/\\\\}; secret=${secret//\"/\\\"}
  code=$(curl -s --config - -o "$1" -w '%{http_code}' --max-time "$REHEARSAL" -H "Host: eno.vn" \
    "http://127.0.0.1:$port/api/cron/$JOB/rehearsal" <<<"header = \"Authorization: Bearer ${secret}\"") || die "Rust did not answer (port $port)"
  case $code in
    200) ;;
    401) die "Rust has another CRON_SECRET than Next";;
    404) die "Rust does not have $JOB: name it in ENO_RS_TIMERS (its log says what else is missing)";;
    *) die "Rust answers the rehearsal of $JOB with $code; its log says why";;
  esac
}

case $COMMAND in
status)
  [ -n "$(ls -A "$SENT" 2>/dev/null)" ] || { echo "every job is with Next"; exit 0; }
  for f in "$SENT"/*; do echo "${f##*/}: Rust, since $(date -u -r "$f" +%Y-%m-%dT%H:%MZ)"; done;;
compare)
  [ ! -e "$SENT/$JOB" ] || die "$JOB is with Rust already"
  DIR=$(mktemp -d); trap 'rm -rf "${DIR:?}"' EXIT
  mkdir -p "$FITTED"; [ ! -e "$FITTED/$JOB" ] || : > "$FITTED/$JOB"
  RELEASE=$(release)
  rehearse "$DIR/would"
  # Empty: it fits nothing yet, and from here on eno-cron.sh lets one call of this job in at a time.
  : > "$FITTED/$JOB"
  "$CRON" "$ASK" eno.vn 3001 "$RUN" >/dev/null || die "the run in Next failed; its answer is in /tmp/eno-cron-$ASK.out"
  cp "/tmp/eno-cron-$ASK.out" "$DIR/did"
  rehearse "$DIR/left"
  python3 - "$JOB" "$DIR" <<'PY' || die "$JOB: not the same. Rows may have changed in between; once more, then look for the reason"
import hashlib, json, sys
job, folder = sys.argv[1:]
would, did, left = (json.load(open(f"{folder}/{name}")) for name in ("would", "did", "left"))
some = lambda *names: lambda a: {name: a[name] for name in names}
missing = lambda a: {"totalMissing": a["totalMissing"], **{lang: n["missing"] for lang, n in a["report"].items()}}
numbers = lambda a: [n for v in a.values() for n in (numbers(v) if isinstance(v, dict) else [v])]
nothing = lambda pick: not any(numbers(pick(left)))
sweep = some("expired", "erased", "reviews", "voteEvents")
# Three reads of the shops, minutes apart. What counts is that Next left exactly the goods Rust foresaw, and that Rust finds them right.
same = lambda: would["after"] == left["before"] == left["after"]
# The rows written: Rust says them beside the night, as the database counted them; in the answer of Next they are the sums over its shops.
def goods(a):
    results = a.get("night", a)["results"]
    total = lambda *names: sum(r.get(n) or 0 for r in results for n in names)
    rows = {
        "sold": total("retired", "staleSold"),
        "back": total("restored"),
        "hidden": sum((r.get("restockScreen") or {}).get("hidden", 0) for r in results),
        "priced": total("priced"),
    }
    said = {r.get("shop"): [r.get(n) for n in ("error", "skipped", "trusted", "retireHeld")] for r in results}
    return {**({name: a[name] for name in rows} if "night" in a else rows), "shops": said}
# What a run would do, in its order: which listing, to which status and price, and why. The two minutes and the stamps of the runs are not in it.
def shelves(a):
    plan = [[e["action"], e["listingId"], e["toStatus"], e["toPrice"], e["fromUpdatedAt"], e["reason"]] for e in a["journal"]]
    caps = {c["shelf"]: [c["live"], len(c["trim"]), c["notes"]] for c in a["caps"]}
    shops = [[s["store"], s.get("skipped"), s["live"], s["notes"]] for s in a["shops"]]
    return {"ok": a["ok"], "refused": a.get("refused"), **a["totals"], "caps": caps, "shops": shops, "plan": hashlib.sha256(json.dumps(plan).encode()).hexdigest()[:16]}
drafts = some("deleted", "outcomeSessionsPurged", "signInRecordsPurged", "zalo")
# What both must say, and what Rust must find once Next is through: nothing, or for the translations less than before, as some never succeed.
jobs = {
    "new-apple": (goods, same),
    "price-stats": (some("segments", "fallback", "pruned", "positioned"), lambda: left["before"] == left["after"]),
    "school-proof-retention": (sweep, lambda: nothing(sweep)),
    "secondhand-showcase": (shelves, lambda: would["ok"] is True and shelves(left) == shelves(would)),
    "teacher-draft-retention": (drafts, lambda: nothing(drafts)),
    "video-gc": (some("referenced", "removed"), lambda: left["removed"] == 0),
    "warm-translations": (missing, lambda: left["totalMissing"] < max(1, did["totalMissing"])),
}
if job not in jobs:
    sys.exit(f"{job}: nobody has said yet what to compare")
pick, through = jobs[job]
print("Rust would:", json.dumps(pick(would)))
print("Next did:  ", json.dumps(pick(did)))
print("Rust after:", json.dumps(pick(left)), "as it should be" if through() else "not done")
if "night" in would and job == "new-apple":
    # Shown, not asked for: one read may miss a page that another one got.
    print("Links confirmed: Rust", would.get("confirmed"), "Next", sum(r.get("stamped") or 0 for r in did["results"]))
if job == "secondhand-showcase" and not would["journal"] and not did["journal"]:
    open(f"{folder}/nothing", "w").close()
sys.exit(0 if pick(would) == pick(did) and through() else 1)
PY
  [ "$(release)" = "$RELEASE" ] || die "the Rust service was deployed meanwhile; once more"
  echo "$RELEASE" > "$FITTED/$JOB"
  if [ -e "$DIR/nothing" ]; then echo "✓ $JOB: nothing to hide on either side"; else echo "✓ $JOB: the same"; fi;;
on)
  case $JOB in
    video-gc) die "$JOB stays with Next: the login of Rust for files deletes only clips of the last two hours (README.md)";;
    warm-translations) die "$JOB stays with Next: it works from the texts in the image, and those of Rust may be older (README.md)";;
  esac
  [ -n "$(find "$FITTED/$JOB" -size +0 -mtime -3 2>/dev/null)" ] || die "first: eno-cron-target.sh compare $JOB"
  [ "$(cat "$FITTED/$JOB")" = "$(release)" ] || die "the comparison was with another release of the Rust service: eno-cron-target.sh compare $JOB"
  grep -q 'RS_DIR/timers-compared' "$CRON" || die "$CRON is of an earlier time: ENO_CRON_ONLY=$JOB bash install-cron-timers.sh"
  rehearse /dev/null
  mkdir -p "$SENT"; touch "$SENT/$JOB"; echo "✓ $JOB: Rust, from the next run on";;
off)
  rm -f "${SENT:?}/${JOB:?}"; echo "✓ $JOB: Next, from the next run on";;
*) die "$USAGE";;
esac
