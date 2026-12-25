#!/usr/bin/env bash
# ─────────────────────────────────────────────────────────────────────────────
# eno · THE deploy. Since 2026-08-22 this is the only path from git to users.
#
#   bash eno-deploy.sh              · pull, build the marketplace, verify, swap, health-check
#   bash eno-deploy.sh --no-pull    · rebuild what is already checked out
#   bash eno-deploy.sh --rollback   · put the previously-SERVING eno-vn image back, now
#   … --override-gates="why"        · emergency: go past step 2c (CI, nightly crawl); written to /opt/eno/deploy-overrides.log
#
# ⛔ ONE EDITION SINCE 2026-11-26 (owner: "make it clean distinction eno.vn marketplace eno.forum reach app"). Only the
# marketplace (eno-vn:local → eno-vn-app, 127.0.0.1:3001, eno.vn) is built, swapped, verified, rolled back and purged.
# The services edition (eno-forum:local → eno-forum-app, :3002) is no longer built: eno.forum is the Reach app (its own
# repo, nginx reach.conf on the box, since 2026-11-04), so nothing public reached that container, and the crons only it
# used to answer (storage-tombstones, visa-retention) run on eno.vn :3001. The IS_SERVICES code and the `.svc.` files
# stay in the tree; no services image is built. A leftover eno-forum-app / eno-forum:prev on the box is ignored here and
# removed by hand once (apps.compose.yml's header has the commands). ⚠️ THAT REMOVAL IS ONE-WAY: the deploy script before this
# change refuses without eno-forum:prev and builds a services edition, so "revert to the last known-good commit" no longer
# applies to this file once the forum images are gone — fix forward instead.
#
# ⛔ A PUSH IS NO LONGER A DEPLOY. Cloud Build was removed on 2026-08-22 (owner:
# "remove cloud build entirely we preview locally and deploy on box from now on").
# Nothing ships until this runs ON THE BOX.
#
# ⚠️ WHY EVERY STEP HERE LOOKS PARANOID: production drifted FOURTEEN COMMITS behind,
# including seven security fixes, because eno-build.sh ended its docker build with
# `|| true` and printed the size of the image it had NOT replaced. Each check below
# replaced a cheaper one that had already failed in production at least once.
set -uo pipefail
# ⛔ The route-name prune switch is read by BOTH eno-build.sh (Dockerfile) and the leak checks below; any
# value but 0/1 would mean "on" in one place and "advisory" in the other. Refuse before anything runs.
case "${ENO_PRUNE_FORUM_ROUTE_DIRS:-1}" in 0|1) ;; *) echo "ENO_PRUNE_FORUM_ROUTE_DIRS must be 0 or 1 (got '${ENO_PRUNE_FORUM_ROUTE_DIRS}')"; exit 1 ;; esac

APP=/opt/eno/app
# ⛔ RUN FROM A COPY, BECAUSE STEP 1 REWRITES THIS FILE. agy's catch, and it is a genuine
# corruption bug rather than a style point: bash reads a script INCREMENTALLY, by byte
# offset. `git merge --ff-only` below replaces eno-deploy.sh on disk mid-execution, so
# bash resumes at an offset that now lands in the middle of a different line. The symptom
# is not a clean failure — it is arbitrary fragments of shell executing during a deploy.
if [ "${ENO_DEPLOY_REEXEC:-}" != "1" ]; then
  ENO_DEPLOY_SELF=$(mktemp /tmp/eno-deploy.XXXXXX.sh) || exit 1
  cat "$0" > "$ENO_DEPLOY_SELF" && chmod +x "$ENO_DEPLOY_SELF" || exit 1
  # ⚠️ ABSOLUTE, BECAUSE STEP 1 `cd`s. `$0` is whatever was typed — `bash app/infra/…`
  # from /opt/eno resolves fine now and not at all after the cd, so the self-update check
  # below would abort the deploy mid-run with "No such file or directory".
  ENO_DEPLOY_ORIGIN=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
  export ENO_DEPLOY_REEXEC=1 ENO_DEPLOY_SELF ENO_DEPLOY_ORIGIN
  # ⚠️ NO `trap … EXIT` HERE. Traps do not survive `exec` — the handler is discarded with
  # the process image, so a trap set on this side never runs and every deploy would leak
  # an executable script into /tmp. The CHILD cleans up instead; that is why the path is
  # exported rather than kept local.
  exec "$ENO_DEPLOY_SELF" "$@"
fi
# ⚠️ `$MAN_ERR` IS CLEANED UP HERE TOO. It is created much later (the manifest reads), and every
# refusal path between here and there calls `exit 1` — a reviewer pointed out that without this a
# failed deploy leaves a temp file behind each time. `:-` because it does not exist yet at this
# point, and never exists at all on the paths that exit before the gates.
# ⚠️ AND THE SWAP BRIDGE, IF THIS RUN STARTED ONE (bridge_up): an early `return 1`, a kill or an ssh drop between bridge_up
# and bridge_down would otherwise leave the old build answering nginx's 502s indefinitely. Only THIS run's: a run refused
# by the lock must never remove the bridge of the deploy that holds it.
trap 'rm -f "${ENO_DEPLOY_SELF:-}" "${MAN_ERR:-}"; [ "${BRIDGE_MINE:-0}" = 1 ] && bridge_down' EXIT
COMPOSE=$APP/infra/vn-node/apps.compose.yml
LOCK=/var/lock/eno-deploy.lock
PULL=1; ROLLBACK=0; SKIP_PURGE=0; PURGE_ALL=0; NO_STATIC=0; EXPECT=""; OVERRIDE=""; ONLY_IF=""
for a in "$@"; do case "$a" in
  --no-pull) PULL=0;; --rollback) ROLLBACK=1;; --skip-purge) SKIP_PURGE=1;;
  # ⚠️ EMERGENCY ONLY: the pre-2026-10-16 behaviour, evicting every chunk, font and image variant too.
  --purge-everything) PURGE_ALL=1;;
  # Skips step 6b (old builds' static on disk). Without those files old HTML cannot hydrate, so it
  # implies --purge-everything — exactly the old behaviour, never less safe than it.
  --no-static) NO_STATIC=1; PURGE_ALL=1;;
  --expect=*) EXPECT="${a#--expect=}";;
  --override-gates=*) OVERRIDE="${a#*=}"; OVERRIDE="${OVERRIDE//[![:print:]]/ }";;
  # With --rollback, for the watch after a deploy (deploy-gate/eno-deploy-watch.py): only while that commit is the deployed one.
  --only-if-deployed=*) ONLY_IF="${a#*=}";;
esac; done
say(){ printf '\n\033[1;36m== %s\033[0m\n' "$*"; }
ok(){  printf '  \033[32m[ok]\033[0m %s\n' "$*"; }
bad(){ printf '  \033[31m[XX]\033[0m %s\n' "$*"; }
# ⚠️ FOR ADVISORY MISSES ONLY. `bad` counts nothing either (failures are counted by probe()'s and
# purge_edge()'s return codes and by explicit `exit 1`), but it prints exactly like a real failure.
warn(){ printf '  \033[33m[!!]\033[0m %s\n' "$*"; }
# (forum_public(), which asked nginx whether eno.forum still reached the services container, went with that edition on
# 2026-11-26 — owner: eno.forum is Reach, and storage-tombstones / visa-retention run on eno.vn. See the header.)

# ⛔ ONE DEPLOY AT A TIME. Two concurrent runs share the :local and :prev tags and a
# single checkout: they can build from a moving tree, overwrite each other's rollback
# images, and leave the two editions on DIFFERENT commits — which for this repo means
# the licensed marketplace and the services edition disagreeing about the boundary.
exec 9>"$LOCK" || { bad "cannot open $LOCK"; exit 1; }
flock -n 9 || { bad "another deploy is running (holding $LOCK) — refusing"; exit 1; }

# ⛔ THE `/vi` PILOT STATE THIS CHECKOUT SHIPS (SEO wave B, V5; src/lib/lang-pinned.ts VI_PREFIX_PATHS):
# `on` — eno.vn's plain `/` (and /c/furniture-appliances) is ENGLISH FOR EVERYONE and `/vi` is its
# Vietnamese twin for everyone (decision V-a: no language redirect; a one-tap banner instead). It moves
# with VI_PREFIX_PATHS and the Worker's PINNED_EN_PATHS, never alone. Rollback V-R sets `retired`.
PILOT_EXPECT=on
# ⛔ THE PHASE-1 `/vi` FAMILIES THIS CHECKOUT SHIPS (owner, 2026-11-19; lang-pinned.ts VI_TWIN_FAMILIES): `on` —
# `/vi/c/<cat>`, `/vi/c/<cat>/<district>`, `/vi/help…` and `/vi/schools…` are VIETNAMESE FOR EVERYONE, while their
# plain URLs keep negotiating (cookie, then Accept-Language — not V-a), and every app page under `/vi` still 404s.
# It moves with VI_TWIN_FAMILIES, never alone; withdrawing them (V-R: VI_RETIRED_FAMILIES) sets `off` here.
FAMILIES_EXPECT=on

# ⛔ THROUGH CLOUDFLARE, NOT LOOPBACK. Since Authenticated Origin Pulls was enforced the
# origin answers 400 to anything without our client certificate, so a loopback curl is
# now guaranteed to fail and proves nothing. The edge is the only honest vantage point,
# and it exercises nginx routing too.
probe(){
  # `probe rollback` (restore() only) probes what the RESTORED images serve; see the pilot block below.
  local fail=0 got mode=${1:-deploy}
  check(){ got=$(curl -s -o /dev/null -w '%{http_code}' --max-time 25 "$1?d=$RANDOM$$")
           if [ "$got" = "$2" ]; then printf '  %-38s %s\n' "$1" "$got"
           else printf '  %-38s %s (want %s) ⛔\n' "$1" "$got" "$2"; fail=1; fi; }
  # ⛔ A REDIRECT IS A PASS, AND FOLLOWING IT WOULD BE WORSE THAN FAILING. www.eno.vn 308s to the
  # apex (measured), so a plain read finds no `<html lang>` and would roll back a healthy deploy —
  # but `curl -L` is not the fix: it would read the APEX's response for the `www` probe, and the two
  # hostnames would stop being separate evidence. That is exactly the apex-vs-www divergence the
  # loop below exists to catch (CLAUDE.md, 2026-08-02). So: a 3xx is recorded and skipped — the host
  # it redirects to is probed on its own line — and only a 200 is language-checked.
  # ⛔ THE ONLY REDIRECT EITHER PROBE MAY EXCUSE: same page, same site, `www.` added or removed.
  # An allow-LIST of the four hostnames would pass eno.vn → eno.forum (across the licensing boundary)
  # and /privacy → / (a different page). Stripping only `www.` is also wrong: the two editions
  # canonicalise in OPPOSITE directions — eno.vn is www→apex, and the services edition's
  # NEXT_PUBLIC_APP_URL is https://www.eno.forum, i.e. apex→www — so a one-way rule would fail a
  # healthy forum deploy (a reviewer's catch; today neither forum host redirects at all).
  # ⚠️ IT STILL CANNOT SILENCE THE PROBE: if the apex ever 308s `/` → `/vi/`, the paths differ and
  # this returns false, so the deploy fails — which is the regression the probe exists for.
  canonical_pair(){ local a b
                    case "$2" in https://*) ;; *) return 1 ;; esac   # never excuse a downgrade or a blank
                    a=${1#https://}; a=${a#www.}
                    b=${2#https://}; b=${b#www.}
                    [ "$a" = "$b" ]; }
  # (hostcheck, the services edition's apex-308-to-www check, and every probe of eno.forum's copy went with that edition on
  # 2026-11-26 — owner: eno.forum is Reach; storage-tombstones and visa-retention run on eno.vn.)
  check https://eno.vn/             200
  # eno.forum is eno Reach (owner 2026-11-19: "dont redirect eno.forum to eno.vn we have reach app on eno.forum now"): every
  # path is the app's, which answers with its own sign-in, and www.eno.forum goes to the apex. Box nginx reach.conf owns that
  # routing, not this deploy, so a mismatch is a warning, never a reason to roll back a healthy eno.vn deploy.
  got=$(curl -s -o /dev/null --max-time 15 -w '%{http_code} %{redirect_url}' https://eno.forum/privacy) || got="no answer"
  case "$got" in
    "307 https://eno.forum/signin"*|"200 "*) ok "https://eno.forum/privacy is answered by Reach" ;;
    *) warn "https://eno.forum/privacy should be Reach's (its sign-in); it answered: $got" ;;
  esac
  got=$(curl -s -o /dev/null --max-time 15 -w '%{http_code} %{redirect_url}' https://www.eno.forum/privacy) || got="no answer"
  [ "$got" = "301 https://eno.forum/privacy" ] && ok "https://www.eno.forum/privacy goes to eno.forum" \
    || warn "https://www.eno.forum/privacy should 301 to https://eno.forum/privacy; it answered: $got"
  # ⛔ THE LICENSING CHECK. eno.vn is a licensed sàn TMĐT and may not serve these at
  # all. A 200 here is a compliance failure, not a bug.
  check https://eno.vn/visa         404
  check https://eno.vn/itinerary    404
  # ⛔ THE SAME URL IN TWO LANGUAGES, WITH NO CACHE-BUSTER. Pages render in the visitor's language
  # at one public URL (src/proxy.ts), so a shared cache keyed on the URL alone would hand the first
  # visitor's language to everyone. `check` above appends ?d=… and can never see that; this cannot miss it.
  langcheck(){ local url="$1" al="$2" want="$3" got code
               code=$(curl -s -o /dev/null --max-time 25 -H "Accept-Language: $al" -w '%{http_code} %{redirect_url}' "$url")
               case "$code" in
                 30*)
                   # ⛔ WHERE IT GOES IS THE WHOLE QUESTION. An unconditional pass on any 3xx would let
                   # the regression this probe exists to catch switch the probe off: if the apex ever
                   # 308s `/` → `/vi/`, every line would print "redirect" and certify the deploy while
                   # serving Vietnamese to everyone. Only a redirect to one of OUR hostnames, at the
                   # same path, is a canonical redirect; anything else fails.
                   local target=${code#* }
                   if canonical_pair "$url" "$target"; then
                     printf '  %-38s %s → %s (language checked at that host)\n' "$url" "${code%% *}" "$target"
                   else
                     printf '  %-38s %s → %s ⛔ not the canonical host for this page\n' "$url" "${code%% *}" "${target:-none}"; fail=1
                   fi
                   return 0 ;;
               esac
               got=$(curl -s --max-time 25 -H "Accept-Language: $al" "$url" | grep -o '<html[^>]*lang="[a-z]*"' | head -1 | grep -o 'lang="[a-z]*"' | cut -d'"' -f2)
               if [ "$got" = "$want" ]; then printf '  %-38s lang=%s (%s)\n' "$url" "$got" "$al"
               else printf '  %-38s lang=%s for %s (want %s) ⛔ edge or proxy serving the wrong language\n' "$url" "${got:-none}" "$al" "$want"; fail=1; fi; }
  # ⚠️ EVERY HOSTNAME, NOT ONE PER ZONE. The documented past failure was apex-vs-www divergence: a
  # cache rule left on `www.eno.vn` or on the `eno.forum` apex would pass a one-host probe and break
  # real traffic (CLAUDE.md, 2026-08-02).
  # ⛔ THE `/vi` PILOT (V5). On eno.vn, `/` is pinned: a Vietnamese browser gets ENGLISH (with the
  # banner), and `/vi` is Vietnamese even for an English browser. `/privacy` is the adaptive eno.vn page.
  # Besides the two piloted `/vi` URLs only the phase-1
  # families' `/vi…` exist (FAMILIES_EXPECT); every other `/vi…` (an app page) is the old 404.
  # ⚠️ A ROLLBACK PROBES WHAT THE RESTORED IMAGES SERVE, NOT WHAT THIS SCRIPT SHIPS: restore() puts back
  # `:prev`, which may predate the pilot, and failing that rollback for being pre-pilot would report a
  # healthy restore as "DID NOT RESTORE SERVICE". So `probe rollback` reads the state from `/vi`'s own
  # status (200 on, 404 off) and then holds every other probe to THAT state — a half-switched site
  # (say `/vi` up but `/` still adapting) still fails.
  # ⛔ en-US BEFORE vi-VN ON eno.vn, SO THE vi-VN PROBE READS THE EDGE, NOT ONLY THE ORIGIN. These
  # carry no cache-buster: the en-US request stores `/` under the Worker's `en` key, and the vi-VN
  # request then shows which key the Worker gives a Vietnamese browser. That is how a WORKER STILL
  # PINNING `/` in front of origin images that no longer pin it (restore() past V5, or V-R deployed
  # before the Worker was unpinned) is caught: vi-VN gets the stored English copy and the probe fails,
  # instead of passing on an empty cache. The fix is the Worker, not the app (V5 switch-on runbook).
  # ⚠️ THE FAMILIES THE SAME WAY: a restore may put back images from before them, so `probe rollback` reads their
  # state from `/vi/c/rentals` (200 on, 404 off) and holds the family probes to it.
  local pilot=$PILOT_EXPECT families=$FAMILIES_EXPECT vcode fcode
  if [ "$mode" = rollback ]; then
    fcode=$(curl -s -o /dev/null --max-time 25 -w '%{http_code}' "https://eno.vn/vi/c/rentals?d=$RANDOM$$")
    case "$fcode" in
      200) families=on ;;
      404) families=off ;;
      *) printf '  %-38s %s ⛔ not a family state this script knows\n' https://eno.vn/vi/c/rentals "$fcode"; fail=1; families=off ;;
    esac
    printf '  %-38s probing the restored images as families=%s\n' https://eno.vn/vi/c/rentals "$families"
    vcode=$(curl -s -o /dev/null --max-time 25 -w '%{http_code}' "https://eno.vn/vi?d=$RANDOM$$")
    case "$vcode" in
      200) pilot=on ;;
      404) pilot=off ;;
      *) printf '  %-38s %s ⛔ not a pilot state this script knows\n' https://eno.vn/vi "$vcode"; fail=1; pilot=off ;;
    esac
    printf '  %-38s probing the restored images as pilot=%s\n' https://eno.vn/vi "$pilot"
  fi
  local before p
  for h in https://eno.vn https://www.eno.vn; do
    for p in / /c/furniture-appliances; do
      langcheck "$h$p" en-US en
      if [ "$pilot" = on ]; then
        langcheck "$h$p" vi-VN en
        # …and once past the edge (cache-busted): a pinned Worker serving its stored `en` copy would
        # otherwise hide an ORIGIN that stopped pinning, which every cache MISS would then expose.
        langcheck "$h$p?d=$RANDOM$$" vi-VN en
        langcheck "$h/vi${p%/}" en-US vi
      else
        before=$fail
        langcheck "$h$p" vi-VN vi
        [ "$fail" != "$before" ] && printf '  %-38s ⚠️ an edge Worker still pinning this path to en? redeploy the unpinned Worker (V5 runbook)\n' "$h$p"
      fi
    done
  done
  langcheck https://eno.vn/privacy vi-VN vi
  langcheck https://eno.vn/privacy en-US en
  # ⛔ THE PHASE-1 FAMILIES: `/vi/c/rentals` is Vietnamese for an English browser; the plain `/c/rentals` still
  # negotiates (en-US first, so the vi-VN line reads the edge's entry, as for `/` above); an app page is still 404.
  if [ "$families" = on ]; then
    check https://eno.vn/vi/c/rentals 200
    langcheck https://eno.vn/vi/c/rentals en-US vi
    langcheck https://eno.vn/c/rentals en-US en
    langcheck https://eno.vn/c/rentals vi-VN vi
  else
    check https://eno.vn/vi/c/rentals 404
  fi
  check https://eno.vn/vi/dashboard 404
  # ⚠️ AND THE COOKIE PATH, WHICH THE HEADER PROBES ABOVE NEVER EXERCISE: a returning visitor carries
  # `lang`, the proxy prefers it over Accept-Language, and the box's micro-cache keys on it. An English
  # browser holding a Vietnamese cookie must get Vietnamese.
  # `cookiecheck URL [COOKIE WANT]` — default: cookie `vi`, want `vi`. On the pilot's `/vi` the PATH wins:
  # a stored English choice must still get Vietnamese there (and the Worker keys it `vi`, V4).
  cookiecheck(){ local url=$1 cookie=${2:-vi} want=${3:-vi} got code target
                 # Same rule as langcheck: a canonical www↔apex redirect is fine, anything else is not —
                 # a cookie-dependent redirect somewhere else is precisely what this probe must catch.
                 code=$(curl -s -o /dev/null --max-time 25 -H 'Accept-Language: en-US' -H "Cookie: lang=$cookie" -w '%{http_code} %{redirect_url}' "$url")
                 case "$code" in
                   30*) target=${code#* }
                        if canonical_pair "$url" "$target"; then printf '  %-38s %s → %s (cookie checked at that host)\n' "$url" "${code%% *}" "$target"
                        else printf '  %-38s %s → %s ⛔ cookie-dependent redirect\n' "$url" "${code%% *}" "${target:-none}"; fail=1; fi
                        return 0 ;;
                 esac
                 got=$(curl -s --max-time 25 -H 'Accept-Language: en-US' -H "Cookie: lang=$cookie" "$url" | grep -o '<html[^>]*lang="[a-z]*"' | head -1 | grep -o 'lang="[a-z]*"' | cut -d'"' -f2)
                 if [ "$got" = "$want" ]; then printf '  %-38s lang=%s (cookie lang=%s)\n' "$url" "$got" "$cookie"
                 else printf '  %-38s lang=%s with lang=%s cookie (want %s) ⛔\n' "$url" "${got:-none}" "$cookie" "$want"; fail=1; fi; }
  # ⚠️ eno.vn's cookie check reads /privacy, not `/`: the pinned `/` ignores the cookie by design (V-a),
  # so only an adaptive page can show the cookie path working.
  cookiecheck https://eno.vn/privacy
  if [ "$pilot" = on ]; then
    cookiecheck https://eno.vn/vi en vi   # the twin stays Vietnamese for a stored English choice
    cookiecheck https://eno.vn/ vi en     # and the pinned `/` stays English for a stored Vietnamese one
  fi
  if [ "$families" = on ]; then
    cookiecheck https://eno.vn/vi/c/rentals en vi   # a family's twin: the PATH wins over a stored English choice
  fi
  return $fail
}

# ⛔ THE SERVED 404 MUST NOT NAME eno.forum's ROUTES (2026-10-01). Step 6 reads the IMAGE; this reads
# what VISITORS get through Cloudflare, because the leak was found there and nowhere else: a random
# one-segment path renders `[handle]`, a two-segment one `[...rest]`, and both responses carried the
# whole `src/app/[lang]` directory list — `itinerary` and `vietnam-evisa` included — in their RSC
# payload. Each probe path is unique, so no cache can answer it, and the sibling list is located by
# that unique value (`"<path>","d",[…]` once the flight data's \" escapes are removed), which cannot
# match page copy by accident. The whole page is also scanned for the two names as exact JSON tokens,
# so a Next format change that moves the list does not turn this into a silent pass.
# ⚠️ NOT PART OF probe(), ON PURPOSE: restore() re-runs probe() after a rollback, and the images it
# rolls back to may predate the prune — a rollback must not fail for a leak the rollback did not add.
# ⚠️ ENO_PRUNE_FORUM_ROUTE_DIRS=0 makes it advisory, matching step 6 and the Dockerfile.
route_name_leak_live(){
  local path slug url raw code norm sib fail=0 attempt tokens leaks
  for path in "eno-route-probe-$RANDOM$$" "eno-route-probe-$RANDOM$$/x"; do
    slug=$path; url="https://eno.vn/$path"
    for attempt in 1 2; do
      raw=$(curl -s --compressed --max-time 25 -H 'Accept-Language: en-US' -w '
__HTTP_CODE__%{http_code}' "$url")
      code=${raw##*__HTTP_CODE__}
      [ "$code" = 404 ] && grep -q '__next_f' <<<"$raw" && break
      [ "$attempt" = 1 ] && sleep 3
    done
    if [ "$code" != 404 ] || ! grep -q '__next_f' <<<"$raw"; then
      printf '  %-38s %s ⛔ not a readable Next 404 page — cannot check the route tree\n' "/$path" "${code:-none}"; fail=1; continue
    fi
    norm=$(tr -d '\\' <<<"$raw")
    sib=$(grep -oE "\"${slug}\",\"[a-z]+\",\\[[^]]*\\]" <<<"$norm" | head -1)
    leaks=$(grep -oiE '"[^"]*(visa|itinerar|paypal)[^"]*"' <<<"$sib" | sort -u | tr '\n' ' ')
    tokens=$(grep -oE '"(itinerary|vietnam-evisa)"' <<<"$norm" | sort -u | tr '\n' ' ')
    if [ -n "$leaks$tokens" ]; then
      printf '  %-38s 404 ⛔ ships services route names: %s\n' "/$path" "${leaks:-$tokens}"; fail=1
    elif [ -z "$sib" ]; then
      printf '  %-38s 404 clean (no sibling list found next to the probe value — whole page scanned)\n' "/$path"
    else
      printf '  %-38s 404 clean (%s route siblings checked)\n' "/$path" "$(grep -o '"[^"]*"' <<<"${sib#*[}" | wc -l | tr -d ' ')"
    fi
  done
  if [ "$fail" = 1 ] && [ "${ENO_PRUNE_FORUM_ROUTE_DIRS:-1}" != 1 ]; then
    warn "route-name leak check failed, but ENO_PRUNE_FORUM_ROUTE_DIRS=0 — advisory only"; return 0
  fi
  return $fail
}

# ⚠️ PIN FROM THE RUNNING CONTAINER, NOT FROM THE :local TAG. Tagging whatever :local
# currently points at looks equivalent and is not: if a previous run built a new image
# and then failed before serving it, :local is an image that has NEVER served, and
# pinning that as :prev destroys the last known-good rollback. The image the container
# is actually running is the only thing known to work.
pin_prev(){
  local c t id
  # ⛔ codex's catch: if the previous run swapped but failed before verifying, the RUNNING
  # containers are an unverified build. Pinning those as :prev destroys the last known-good
  # rollback and replaces it with something that never passed a probe.
  if [ -f /opt/eno/deploy-incomplete ]; then
    bad "the last deploy did not complete (see /opt/eno/deploy-incomplete)."
    bad "The running containers are UNVERIFIED, so pinning them as :prev would destroy the"
    bad "only good rollback. Resolve that deploy first, then remove the marker."
    exit 1
  fi
  # eno-vn only: the services edition (eno-forum-app) stopped being built on 2026-11-26 (owner — eno.forum is Reach, and its
  # crons run on eno.vn), so a leftover eno-forum-app is neither pinned nor required, and a stopped or removed one refuses nothing.
  for pair in eno-vn-app:eno-vn; do
    c=${pair%%:*}; t=${pair##*:}
    id=$(docker inspect -f '{{.Image}}' "$c" 2>/dev/null)
    if [ -n "$id" ] && docker tag "$id" "$t:prev" 2>/dev/null; then
       ok "$t:prev = the image $c is serving"
    elif [ -n "$id" ]; then
      # ⛔ THE RUNNING IMAGE CAN BE GONE WHILE THE CONTAINER STILL RUNS, and it happened on
      # the very first real deploy (2026-08-22). Docker keeps a started container alive from
      # layers already unpacked, but once the image is untagged and garbage-collected the
      # content is gone: `docker tag` says "No such image" and even `docker commit` fails
      # with "content digest not found". The code serving production is then UNREPRODUCIBLE
      # — and, worse, if that container ever stops it cannot start again.
      # There is no local rollback to construct in that state, so do not pretend: say so,
      # and require the operator to name the fallback they are relying on instead.
      bad "$c is running an image that NO LONGER EXISTS ($(printf '%s' "$id" | cut -c8-19))."
      bad "It cannot be tagged or committed — the running code is unreproducible, and this"
      bad "container could not be restarted if it stopped. No local rollback is possible."
      # ⛔ THE CLOUD RUN ESCAPE HATCH IS GONE. This branch used to accept
      # ENO_ROLLBACK_IS_CLOUDRUN=1, on the grounds that a DNS flip to the Cloud Run
      # services was a real way back. The owner DELETED those services on 2026-08-23
      # (verified: `gcloud run services list` is empty; the load balancer forwarding
      # rules survive on 8.232.86.0 but now point at NO BACKEND, so flipping DNS back
      # would serve errors, not the old app). Leaving the flag would be worse than not
      # having one: it names a recovery route that no longer exists, and the person
      # reading it is by definition already in trouble.
      #
      # There is no automatic way through this state any more. Build a rollback first:
      #   git -C /opt/eno/app worktree add /tmp/rb <last-good-sha>
      #   … build that tree and tag it $t:prev …
      # or accept the risk deliberately and consciously with ENO_NO_ROLLBACK=1.
      if [ "${ENO_NO_ROLLBACK:-}" = "1" ]; then
        bad "ENO_NO_ROLLBACK=1 — proceeding with NO WAY BACK. If this deploy is bad, the"
        bad "only recovery is building a previous commit from source, which takes ~20min"
        bad "per edition while the site stays broken."
        docker tag "$t:local" "$t:prev" 2>/dev/null || true
      else
        bad "Cloud Run was deleted 2026-08-23, so there is no DNS-flip fallback either."
        bad "Build a rollback image from the last good commit, or set ENO_NO_ROLLBACK=1"
        bad "to proceed knowing a bad deploy cannot be undone quickly."
        exit 1
      fi
    else bad "$c is not running — no rollback pinned for $t"; exit 1; fi
  done
  # The schema gate's base commit has to roll back with the images, or it describes a
  # build that is no longer running.
  cp -f /opt/eno/last-deployed-sha /opt/eno/last-deployed-sha.prev 2>/dev/null || true
}

# Put :local back to the last known-good so that a reboot, or compose's
# restart:unless-stopped, cannot bring up an image we just refused.
untag_bad(){
  # eno-vn only since 2026-11-26 (owner): no services image is built, so there is no eno-forum:local to put back.
  docker image inspect eno-vn:prev >/dev/null 2>&1 && docker tag eno-vn:prev eno-vn:local
  bad ":local restored to :prev so nothing can start the rejected image"
}

# ⛔ A DEPLOY PURGES TAGS, NOT EVERYTHING (speed plan item 2, 2026-10-16). purge_everything also evicted
# every content-hashed chunk, font and /_next/image variant on both zones several times a day (static miss
# ratio 70–94% after a deploy, human image edge-hit 48%, measured 2026-10-15). What actually changes with a
# deploy is tagged instead (the tag table at the top of nginx/eno.conf):
#   eno-html    every document AND RSC payload the Worker stores (the Worker sets it: Cloudflare strips origin
#               tags a Worker sees) — purge-by-URL can never match its `__k=` keys, a tag purge does (Cache API
#               honours it). ⚠️ Between step 7's swap and this purge a new-build tab can still be handed a stored
#               old-build payload; the Worker caches only navigations (an old one makes Next reload the page) and
#               route trees (no modules), never segment prefetches, so the window costs a reload at worst.
#   eno-public  everything an app `location /` answers through nginx: public/ files, robots, cached APIs, 404s
# NOT purged: eno-static (content-hashed; step 6b keeps every recent build's files on disk, so old HTML still
# hydrates) and eno-img (purged nightly by eno-edge-nightly-purge.sh — the erasure bound for photos).
# ⚠️ Cloudflare answers success:true without proving eviction; step 8 reads `/` back to check.
EDGE_DEPLOY_TAGS="eno-html,eno-public"
cf_purge(){   # $1 = JSON body, $2 = what it is, for the log
  local z out fail=0 try
  [ -n "${CF_TOKEN:-}" ] || { bad "CF_TOKEN unset"; return 1; }
  # ⛔ eno.vn's zone ONLY since 2026-11-26 (owner): the eno.forum zone (cc81e3ff…) is the Reach app's, which this deploy does
  # not build — a rollback's purge_everything there would empty Reach's cache for nothing. No services edition is built.
  for z in 55e558b62f68a44f8177d7d98cb5369e; do
    # One retry: tag/host/everything purges share a 5-per-minute account bucket on Free, so a deploy right
    # after a rollback (or a data script's purge) can briefly hit it.
    for try in 1 2; do
      # ⛔ The token via a config on stdin, never argv (security review 2026-10-22, item 26): `-H "…$CF_TOKEN"` was readable
      # by any local process in /proc/<pid>/cmdline for the life of the call. A here-string — no writer process.
      out=$(curl -sS --config - -X POST "https://api.cloudflare.com/client/v4/zones/$z/purge_cache" \
        -H "Content-Type: application/json" \
        --data "$1" 2>&1 <<<"header = \"Authorization: Bearer ${CF_TOKEN//\"/\\\"}\"")
      grep -q '"success":[[:space:]]*true' <<<"$out" && break
      [ "$try" = 1 ] && sleep 15
    done
    if grep -q '"success":[[:space:]]*true' <<<"$out"; then ok "purged $2 on $z"
    else bad "purge ($2) rejected for $z: $(printf '%s' "$out" | head -c 200)"; fail=1; fi
  done
  return $fail
}
purge_edge(){
  if [ "$PURGE_ALL" = 1 ]; then cf_purge '{"purge_everything":true}' "EVERYTHING"; return; fi
  cf_purge "{\"tags\":[\"${EDGE_DEPLOY_TAGS//,/\",\"}\"]}" "tags $EDGE_DEPLOY_TAGS"
}
# Read-back: does `/` (en, through the edge, NO cache-buster) now carry the NEW build's id? Next embeds the BUILD_ID in
# every document's RSC payload (`"b":"<id>"`, measured on both sites 2026-10-16), so this is exact — no timing guess
# (both reviewers refuted an age-based version). Only one data centre is visible from here.
edge_html_fresh(){
  local host=$1 bid=$2 body i
  [ -n "$bid" ] || { warn "no BUILD_ID to compare for $host — edge freshness not checked"; return 0; }
  for i in 1 2 3 4; do
    body=$(curl -sS --max-time 20 -H 'accept-language: en' -A 'eno-deploy/edge-check' "https://$host/" 2>/dev/null) || body=
    if grep -qF -- "$bid" <<<"$body"; then ok "$host/ at the edge is the new build ($bid)"; return 0; fi
    sleep 5
  done
  bad "$host/ at the edge still does not carry the new build id $bid"
  return 1
}

# Files ONLY the refused build(s) shipped leave the disk tree (eno-static-sync.sh drop keeps anything another
# retained build lists). No-op before step 6b or when the new build IS the previous one (a redeploy).
drop_new_static(){
  [ -n "${SS:-}" ] || return 0
  if [ -n "${NEWBID_VN:-}" ] && [ "$NEWBID_VN" != "${PREVBID_VN:-}" ]; then "$SS" drop marketplace "$NEWBID_VN" || bad "could not drop $NEWBID_VN from disk"; fi
  # (no services build to drop: that edition stopped being built on 2026-11-26 — owner, eno.forum is Reach)
  return 0
}

# ⛔ THE SWAP BRIDGE (apps.compose.yml eno-vn-bridge, nginx/eno.conf @eno_vn_bridge). `up -d --force-recreate eno-vn` stops
# the old container before the new one listens, and every request in that gap was a 502: 2-35 a day in aop.log, all at
# deploy times, and the 21 listings Google filed under "Server error (5xx)" (its validation failed on new ones). For the
# swap only, the PREVIOUS build answers on :3011 and nginx sends there what it could not pass to :3001.
# ⚠️ NEVER FATAL: without a bridge the swap is what it always was. ⛔ DOWN BEFORE THE PURGE AND THE PROBE, so a new build
# that stops answering can never hide behind the old one (the probe would read the old build through nginx).
bridge_up(){
  bridge_down || return 0
  docker image inspect eno-vn:prev >/dev/null 2>&1 || { bad "no eno-vn:prev, so no swap bridge: the swap may 502 for a few seconds"; return 0; }
  # --no-deps: start the bridge and nothing else, whatever eno-vn may come to depend on.
  BRIDGE_MINE=1
  docker compose -f "$COMPOSE" --profile bridge up -d --no-deps --force-recreate eno-vn-bridge >/dev/null 2>&1 \
    || { bad "the swap bridge did not start: the swap may 502 for a few seconds"; bridge_down; return 0; }
  local _ code
  for _ in $(seq 1 30); do
    code=$(curl -s -o /dev/null -m 5 -H "Host: eno.vn" -w "%{http_code}" http://127.0.0.1:3011/api/v1/status 2>/dev/null)
    if [ "$code" = 200 ]; then ok "swap bridge: the previous build answers on :3011"; return 0; fi
    sleep 2
  done
  bad "the swap bridge never answered on :3011 (last HTTP ${code:-none}): the swap may 502 for a few seconds"; bridge_down; return 0
}
# Idempotent, and a no-op when no bridge exists. Once the new eno-vn listens, nginx sends the bridge nothing new (it only
# takes nginx's own 502s), so it first waits up to 30 s for the requests it took during the gap to finish: nginx holds
# no keepalive to it, so an established connection to :3011 is a request in flight. Returns 1 if it is still there.
bridge_down(){
  docker inspect eno-vn-bridge >/dev/null 2>&1 || { BRIDGE_MINE=0; return 0; }
  local _
  for _ in $(seq 1 30); do
    [ "$(ss -Htn state established '( dport = :3011 )' 2>/dev/null | wc -l)" -eq 0 ] && break
    sleep 1
  done
  docker compose -f "$COMPOSE" --profile bridge rm -sf eno-vn-bridge >/dev/null 2>&1 || docker rm -f eno-vn-bridge >/dev/null 2>&1
  if docker inspect eno-vn-bridge >/dev/null 2>&1; then
    bad "eno-vn-bridge is STILL RUNNING: it would answer for a dead eno-vn (docker rm -f eno-vn-bridge)"; return 1
  fi
  BRIDGE_MINE=0
}

restore(){
  bad "rolling back to the previously-serving images"
  # ⛔ A ROLLBACK PURGES EVERYTHING AND DROPS THE REFUSED BUILD'S FILES (codex, gate round 2). A refused build may
  # have been refused for WHAT it serves (probe() checks the licensing routes too); its chunks must stop being
  # servable from disk, and any edge copy of them must go. Rollbacks are rare; the full refill is the right price.
  PURGE_ALL=1
  drop_new_static
  # ⛔ eno-vn ALONE. This was "both or neither" while two editions shipped; the services edition stopped being built on
  # 2026-11-26 (owner — eno.forum is Reach; storage-tombstones and visa-retention run on eno.vn). A leftover
  # eno-forum:prev on the box is ignored: it can neither refuse this rollback nor be restored by it.
  docker image inspect eno-vn:prev >/dev/null 2>&1 || { bad "eno-vn:prev MISSING — nothing to roll back to"; return 1; }
  docker tag eno-vn:prev eno-vn:local
  docker compose -f "$COMPOSE" up -d --force-recreate eno-vn || { bad "compose failed during rollback"; return 1; }
  sleep 10
  bridge_down || return 1   # it covered the rollback's own swap; it must never answer the probe below
  # ⚠️ RETURN THE PROBE'S STATUS. This used to end `probe && ok … || bad …`, and the
  # `bad` branch is a printf, which succeeds — so `--rollback` exited 0 while the site
  # was down, and anything scripting it saw success.
  # ⛔ PURGE ON ROLLBACK, OR THE ROLLBACK IS COSMETIC. The bad build served the edge for
  # the swap + 12s sleep + probe, so `/` is now cached from it for up to six hours. Putting
  # the old containers back does nothing about that, and probe() structurally cannot see it
  # — every check appends ?d=$RANDOM, which bypasses the cache rule by design. Without this
  # the script prints "rolled back and serving" while visitors keep the broken page.
  local purged=1
  if [ "$SKIP_PURGE" = 1 ]; then bad "--skip-purge: the rejected build may stay CACHED for 6h"; purged=0
  elif ! purge_edge; then bad "ROLLBACK PURGE FAILED — visitors may still see the bad build"; purged=0; fi
  if probe rollback; then
    # ⛔ CLEAR THE MARKER AND RESYNC THE SHA. Both were missing for one revision and both
    # deadlock the next run: pin_prev refuses while deploy-incomplete exists, and the
    # schema gate would diff against the commit we just rolled BACK from, so a real
    # migration reads as already-applied. A rollback that blocks all future deploys is
    # not a recovery path.
    [ -f /opt/eno/last-deployed-sha.prev ] && mv -f /opt/eno/last-deployed-sha.prev /opt/eno/last-deployed-sha
    # ⛔ ONLY A PURGED ROLLBACK IS A FINISHED ROLLBACK. probe() cannot see this: every check
    # appends ?d=$RANDOM and bypasses the cache rule by design, so it passes on the restored
    # origin while visitors keep the rejected build. Returning 0 here told automation the
    # site was fine when it was not.
    if [ "$purged" = 1 ]; then rm -f /opt/eno/deploy-incomplete; ok "rolled back and serving"; return 0
    else bad "origin restored but the EDGE WAS NOT PURGED — purge by hand, then remove"
         bad "/opt/eno/deploy-incomplete once you have confirmed the site."; return 1; fi
  else bad "ROLLBACK DID NOT RESTORE SERVICE — look now"; return 1; fi
}

# ⛔ THE GATE COVERS ROLLBACK TOO. It used to sit BELOW the rollback branch, so
# `--rollback` from a laptop with no CF_TOKEN printed "rolled back and serving" and exited
# 0 while visitors kept the rejected build from the edge for six hours — the precise
# fail-open the deploy path had just been hardened against, left in the recovery path.
# ⛔ REFUSE AT THE START, NOT AFTER THE SWAP. The purge used to be best-effort at the end:
# no CF_TOKEN meant a printed warning and `exit 0` — a "successful" deploy that visitors
# could not see for six hours, which is the exact failure this file was written to prevent.
# Checking here means the deploy either can finish properly or does not begin.
# ⛔ THE BOX PURGES ITSELF NOW. Until 2026-08-23 every deploy ran --skip-purge because the
# token lived only on a laptop, so the cache was emptied by hand afterwards. That worked
# only while one person was driving: the script's warning is a line of red text in a long
# log, and the failure it describes — visitors served the pre-deploy page for six hours —
# looks exactly like a deploy that did not happen. Automating it removes the step that was
# most likely to be skipped by whoever deploys next.
#
# ⚠️ FILE, NOT ENVIRONMENT, BY DEFAULT. An exported CF_TOKEN still wins so a one-off deploy
# can override it, but the normal path reads a root-owned 0600 file the app containers
# never see. Install it with infra/vn-node/install-cf-token.sh, which takes the token on
# stdin and refuses to store one that cannot actually purge both zones.
CF_TOKEN_FILE=/opt/eno/secrets/cf-token
if [ -z "${CF_TOKEN:-}" ] && [ -r "$CF_TOKEN_FILE" ]; then
  CF_TOKEN=$(tr -d '\r\n' < "$CF_TOKEN_FILE")
  export CF_TOKEN
fi

# ⚠️ LOADED HERE, GATED LATER, AND THE SPLIT IS DELIBERATE. Reading a file is safe this early
# and `--rollback` needs it — restore() purges, and a rollback that leaves the rejected build
# cached for six hours is cosmetic. What must wait until after the pull is the REFUSAL: see the
# note on the gate below.
if [ "$ROLLBACK" = 1 ] && [ -n "$ONLY_IF" ] && { [ -f /opt/eno/deploy-incomplete ] || [ "$(cat /opt/eno/last-deployed-sha 2>/dev/null)" != "$ONLY_IF" ]; }; then
  bad "$ONLY_IF is not the deployed commit any more — nothing rolled back"; exit 3
fi
# A deploy waiting for CI (step 2c) reads this and stops. Never a reason not to roll back.
[ "$ROLLBACK" = 1 ] && { echo "$$ $RANDOM$RANDOM" > /opt/eno/rollback-asked || warn "stop any deploy that is waiting for CI by hand"; }
if [ "$ROLLBACK" = 1 ]; then restore; exit $?; fi

# ⛔ NOTHING PUBLIC MAY STILL ROUTE TO THE RETIRED SERVICES CONTAINER (commit gate, 2026-11-26). It is no longer rebuilt, so a
# vhost still proxying to 127.0.0.1:3002 would serve a frozen image that every later fix misses — and every deploy would still
# go green. nginx's own config answers it (measured 2026-11-26: no route). Refused before anything is pulled or built.
# ⚠️ A HERE-STRING, NOT A PIPE (commit gate round 2): `nginx -T | sed | grep -q` lets grep exit at its first match, sed dies of
# SIGPIPE and, under pipefail, the `if` reads FALSE on exactly the config that has the route. And an unreadable nginx refuses —
# "could not look" is never "no route".
NGINX_CONF=$(nginx -T 2>/dev/null) || { bad "nginx -T failed — cannot prove nothing routes to the retired services edition; refusing"; exit 1; }
if grep -q '127\.0\.0\.1:3002' <<<"$(sed 's/#.*//' <<<"$NGINX_CONF")"; then
  bad "nginx still routes to 127.0.0.1:3002 (the retired services edition, no longer deployed) — remove that route first"; exit 1
fi
unset NGINX_CONF

say "1. source"
cd "$APP" || { bad "no $APP"; exit 1; }
if [ -n "$(git status --porcelain)" ]; then bad "checkout is DIRTY — refusing"; git status --short | head; exit 1; fi
if [ "$PULL" = 1 ]; then
  git fetch origin --quiet || { bad "fetch failed"; exit 1; }
  git merge --ff-only origin/main || { bad "not a fast-forward — resolve by hand"; exit 1; }
fi
# ⚠️ codex's catch: without this the box builds whatever origin/main happens to hold WHEN
# IT RUNS, which is not necessarily the commit that passed review minutes earlier.
if [ -n "$EXPECT" ] && [ "$(git rev-parse HEAD)" != "$(git rev-parse "$EXPECT" 2>/dev/null)" ]; then
  bad "HEAD is $(git rev-parse --short HEAD) but --expect=$EXPECT was requested — refusing."
  exit 1
fi
# ⚠️ THE SNAPSHOT IN /tmp WAS TAKEN BEFORE THE PULL. If this commit changes eno-deploy.sh,
# everything below is the OLD logic — so a fix to the deploy script would not take effect
# on the deploy that delivers it, which is the worst possible moment to be running stale
# code. Compare and hand over once.
if [ "${ENO_DEPLOY_RELOADED:-}" != "1" ] && \
   ! cmp -s "$ENO_DEPLOY_ORIGIN" "$ENO_DEPLOY_SELF"; then
  ok "eno-deploy.sh changed in this pull — re-running the new version"
  # ⛔ A NEW FILE, NOT AN OVERWRITE. Writing over $ENO_DEPLOY_SELF is writing over the file
  # THIS process is still reading by byte offset — the identical corruption the re-exec at
  # the top exists to prevent, reintroduced in the path that handles updates to this very
  # script. Fresh temp file, hand over, let the trap clean the old one up.
  NEXT=$(mktemp /tmp/eno-deploy.XXXXXX.sh) || exit 1
  cat "$ENO_DEPLOY_ORIGIN" > "$NEXT" && chmod +x "$NEXT" || exit 1
  export ENO_DEPLOY_RELOADED=1
  OLD=$ENO_DEPLOY_SELF; export ENO_DEPLOY_SELF="$NEXT"
  rm -f "$OLD"        # the EXIT trap will not run across exec, so clean up here
  exec "$NEXT" "$@"
fi
ok "at $(git log --oneline -1)"

# ⛔ THIS GATE RUNS AFTER THE PULL, AND THAT ORDERING IS THE BUG IT WAS BORN FROM.
# It sat in pre-flight, above `say "1. source"`, for exactly one deploy — during which the
# box refused thirteen lines before it would have fetched the very commit that taught it to
# read the token file. A pre-flight check that can fail for a reason a NEWER VERSION OF THIS
# SCRIPT would fix makes itself unfixable by deploying, and the only way out is an operator
# pulling by hand. Anything that can be repaired by an update belongs after the update.
#
# Nothing is at stake in waiting: the pull is a fast-forward on a clean checkout, and the
# swap that this gate protects is still five steps away.
if [ "$SKIP_PURGE" != 1 ] && [ -z "${CF_TOKEN:-}" ]; then
  bad "No CF_TOKEN in the environment and no readable $CF_TOKEN_FILE, so the cache could not be"
  bad "purged and the deploy would be invisible to visitors for up to six hours."
  bad "Install the token once and this never comes up again:"
  bad "  pbpaste | bash infra/vn-node/install-cf-token.sh"
  bad "It takes the token on STDIN — never in an ssh command string, where it would show in ps"
  bad "and land in root's history — and refuses to store one that cannot purge both zones."
  bad "Or accept the consequence deliberately with --skip-purge and purge by hand afterwards."
  exit 1
fi


say "2. schema"
# ⛔ CLAUDE.md: MIGRATE BEFORE DEPLOYING. Prisma selects every scalar column, so a commit
# that adds one makes every unscoped query throw 42703 against the old database — while
# `/` is prerendered and probes green, so the deploy reports success with the app broken
# for signed-in users. ⛔ NEVER "fix" that by running `prisma db push` or `npm run
# db:setup`: both DESTROY DATA on this project. Detect, report, and stop.
#
# ⚠️ THIS COMPARED `HEAD@{1}` FOR ONE REVISION AND ALL THREE REVIEWERS CAUGHT THE SAME
# DEADLOCK. The reflog does not move when you re-run after applying the migration — the
# merge is a no-op — so `HEAD@{1}` still names the pre-pull commit, prisma/ still reads as
# changed, and the script refuses FOREVER. Any schema-touching commit became undeployable.
# The honest question is "has prisma/ changed since the commit that is actually DEPLOYED",
# which needs state that survives a re-run, not a reflog window.
STATE=/opt/eno/last-deployed-sha
LAST=$(cat "$STATE" 2>/dev/null || echo "")
if [ -z "$LAST" ]; then
  bad "no $STATE — cannot tell whether prisma/ changed since the running build."
  bad "Record the commit the RUNNING CONTAINERS were built from — NOT HEAD, which you have"
  bad "just pulled. Naming HEAD here makes a real pending migration compare clean and skips"
  bad "the gate entirely on the one run where it mattered:"
  bad "  git rev-parse <the-deployed-commit> > $STATE"
  exit 1
fi
if git diff --quiet "$LAST" HEAD -- prisma/ 2>/dev/null; then
  ok "no schema change since the deployed commit ($(git rev-parse --short "$LAST"))"
elif [ "${SCHEMA_OK:-}" = "$(git rev-parse HEAD)" ]; then
  # ⚠️ SCOPED TO THIS COMMIT, not a bare "1". An exported SCHEMA_OK=1 lingering in a shell
  # would wave through every future schema change without anyone confirming a migration —
  # a bypass that silently outlives the one deploy it was meant for.
  ok "prisma/ changed since $(git rev-parse --short "$LAST") — SCHEMA_OK matches HEAD, proceeding"
else
  bad "prisma/ CHANGED since the deployed commit — apply the migration FIRST, then re-run"
  bad "with SCHEMA_OK=$(git rev-parse HEAD) to confirm you have applied it for THIS commit."
  bad "⛔ do NOT run 'prisma db push' or 'npm run db:setup' — they destroy data here."
  git diff --stat "$LAST" HEAD -- prisma/ 2>/dev/null | sed 's/^/      /'
  exit 1
fi

say "2b. legal amendment dates"
# ⛔ A LEGAL AMENDMENT IS PUBLISHED ON THE DAY ITS PAGES SAY, OR NOT AT ALL (2026-10-01 review).
# src/lib/compliance/legal-amendment.ts types the publication and in-force dates that /terms,
# /regulations, /returns, /prohibited and /privacy print, and the in-force date also switches the
# Terms version onboarding stamps. Shipped on a later day than `published`, the pages lie about
# the date and cut the 5 days' notice the Quy chế promises — or, from the in-force date, give none.
# The gate passes a routine deploy (the deployed commit already carries the same dates) and the
# publishing deploy on its own day; anything else stops here, before a minute is spent building.
# An owner-decided IMMEDIATE amendment (immediate: true — in force the day it is published, no notice)
# also needs LEGAL_AMENDMENT_IMMEDIATE=<published> exported for the publishing deploy.
# Three records since 2026-10-14, each gated the same way: LEGAL_AMENDMENT (the Terms & co.),
# REGULATIONS_AMENDMENT (the Quy chế's own amendments — version 3, immediate, already live) and
# PROHIBITED_AMENDMENT (/prohibited's own amendment — the e-Visa rules on eno.vn, WITH a notice window:
# its publishing deploy needs no export on its own day, which is set in the module first).
bash "$APP/infra/vn-node/legal-amendment-gate.sh" "$APP" "$LAST" || exit 1

say "2c. gates: CI is green for this commit, and not during the nightly crawl"
# After the cheap checks above, before anything is pinned or built. infra/vn-node/deploy-gate/README.md.
GATES=$APP/infra/vn-node/deploy-gate
# Reached only when a gate refused. The override counts only once it is on record.
override(){
  [ -n "${OVERRIDE// /}" ] || { bad "Emergency only: re-run with --override-gates=\"why\"."; return 1; }
  printf '%s %s gate=%s reason=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$(git rev-parse HEAD)" "$1" "$OVERRIDE" >> /opt/eno/deploy-overrides.log \
    || { bad "could not write /opt/eno/deploy-overrides.log — an override that is not on record does not count"; return 1; }
  warn "gate '$1' OVERRIDDEN: $OVERRIDE (recorded in /opt/eno/deploy-overrides.log)"
}
ci(){ /usr/bin/python3 -I -B "$GATES/eno-deploy-ci.py" --sha="$HEAD_SHA" --polls="$1"; }   # 0 green, 1 no, 2 not known yet
rollback_asked(){ cat /opt/eno/rollback-asked 2>/dev/null; }
serving(){ cat /opt/eno/last-deployed-sha; docker inspect -f '{{.Id}}' eno-vn-app; [ ! -e /opt/eno/deploy-incomplete ] || echo incomplete; }
# ⛔ THE WAIT DOES NOT HOLD THE DEPLOY LOCK, or a --rollback would be refused for a quarter of an hour. Nothing is pinned or built
# yet. Everything the steps above decided on is compared once the lock is back; a difference stops this deploy, it never adapts.
wait_for_ci(){
  local asked was
  asked=$(rollback_asked); was=$(serving 2>&1)
  warn "CI has not finished: waiting up to 15 minutes WITHOUT the deploy lock, so a --rollback can start at once"
  exec 9>&-
  ci 16 || { bad "CI is not green for this commit, or the Rust service does not fit it (the line above says which) — nothing built, users unaffected."; return 1; }
  exec 9>"$LOCK" || { bad "cannot open $LOCK"; return 1; }
  # 60 s: the nightly docker prune tries this lock for a moment, and an update of Reach takes it too.
  flock -w 60 9 || { bad "another deploy, a rollback or an update of Reach holds the deploy lock — this deploy stops, nothing built"; return 1; }
  # 3 minutes, not one look: GitHub failing to answer once must not stop a deploy whose CI was just seen green.
  ci 3 || { bad "a last look did not confirm that CI is green — nothing built, deploy again"; return 1; }
  [ "$(rollback_asked)" = "$asked" ] || { bad "a rollback was run during the wait — not deploying over it. Deploy again once you know why it was needed."; return 1; }
  if [ "$(git rev-parse HEAD)" != "$HEAD_SHA" ] || [ -n "$(git status --porcelain)" ]; then
    bad "the checkout moved or was edited during the wait (approved: ${HEAD_SHA:0:9}, now: $(git rev-parse --short HEAD)) — nothing built, deploy again"; return 1
  fi
  [ "$(serving 2>&1)" = "$was" ] || { bad "another version went live during the wait — nothing built, deploy again if this commit is still wanted"; return 1; }
  # The wait can cross midnight, and this gate is about today's date.
  bash "$APP/infra/vn-node/legal-amendment-gate.sh" "$APP" "$LAST" || return 1
}
HEAD_SHA=$(git rev-parse HEAD)
ci 1; CI_SAYS=$?
if [ "$CI_SAYS" = 2 ] && [ -z "${OVERRIDE// /}" ]; then   # an emergency looks once and does not wait
  wait_for_ci || exit 1
  ok "CI is green"
elif [ "$CI_SAYS" = 0 ]; then ok "CI is green"
else
  bad "CI is not green for this commit, or the Rust service does not fit it (the line above says which) — nothing built, users unaffected."; override ci || exit 1
fi
# ⛔ THE SWAP CUTS affiliate-crawl, which calls the app from 21:31 UTC (04:31 in Vietnam) to about 22:00. In UTC, like its
# timer. Here from 21:15, because the swap comes some ten minutes later; asked again before step 6b. A rollback never waits.
crawl_window(){   # $1 = closed from (HHMM, UTC)
  local clock; clock=$(date -u +%H%M)
  # An unreadable clock refuses.
  [[ "$clock" =~ ^[0-2][0-9][0-5][0-9]$ ]] && { [ "$clock" -lt "$1" ] || [ "$clock" -ge 2200 ]; } && return 0
  bad "the nightly crawl runs 04:31-05:00 Vietnam time and this deploy would cut it — deploy after 05:00."; override crawl-window
}
crawl_window 2115 || exit 1
# What the older version must not come back over by itself: the watch then only reports.
changed(){ local f; f=$(git --icase-pathspecs diff --name-only "$LAST" HEAD -- "$@" 2>/dev/null) || return 0; [ -n "$f" ]; }   # unreadable = changed
KEEP=""
# Broad on purpose: a needless email costs less than legal text or a licence rule going back unseen.
changed src/lib/compliance src/generated/vi-overrides.ts '*licen[cs]e*' '*visa*' '*itinerary*' '*edition*' '*taxonomy*' '*sitemap*' '*feed*' \
  '*paypal*' '*payment*' '*checkout*' \
  '*/terms/*' '*/regulations/*' '*/returns/*' '*/prohibited/*' '*/privacy/*' '*/legal/*' && KEEP="a change in files that may carry legal or payment rules"
changed prisma supabase '*-ddl.*' '*.sql' '*migration*' '*migrate*' && KEEP="a database change"
/usr/bin/python3 -I -B "$GATES/eno-deploy-watch.py" baseline || warn "no numbers from before the deploy: the watch after it can only report"

say "3. pin the rollback"
pin_prev
# ⛔ opus's catch: pin_prev only LOGGED when a container was missing. The script then
# built, swapped, and — if the probe failed — hit "NO :prev IMAGES EXIST" with the site
# already down. Refuse to start a deploy that has no way back.
# eno-vn only: no services image is built since 2026-11-26 (owner — eno.forum is Reach), so eno-forum:prev is not required.
docker image inspect eno-vn:prev >/dev/null 2>&1 || {
  bad "no eno-vn:prev — this deploy would have NO ROLLBACK. Start the container first,"
  bad "or tag a known-good image as eno-vn:prev deliberately."; exit 1; }

say "4. install the build helper FROM THE REPO"
# ⛔ ALL THREE REVIEWERS CAUGHT THIS. eno-build.sh was committed to the repo in the
# same change — and the deploy still executed /opt/eno/bin/eno-build.sh, which nothing
# updated. A committed file that nothing reads is WORSE than an uncommitted one: it
# looks managed, so nobody checks the copy that actually runs. Sync it, every deploy.
if ! install -m 755 "$APP/infra/vn-node/eno-build.sh" /opt/eno/bin/eno-build.sh; then
  bad "could not install eno-build.sh from the repo — refusing to build with an unknown helper"; exit 1
fi
ok "eno-build.sh synced from $(git log --oneline -1 -- infra/vn-node/eno-build.sh | cut -c1-40)"
# Same rule for the static helper step 6b runs: the copy that runs is the copy in this commit.
if ! install -m 755 "$APP/infra/vn-node/eno-static-sync.sh" /opt/eno/bin/eno-static-sync.sh; then
  bad "could not install eno-static-sync.sh from the repo — refusing (step 6b needs it)"; exit 1
fi
# ⚠️ NON-FATAL, like the image-cache janitor below: the nightly image purge is the erasure bound for photos
# now that a deploy no longer purges everything, so a failure here is loud — but it must not abort a deploy.
# ⛔ …AND IF IT IS NOT RUNNING, THIS DEPLOY PURGES EVERYTHING (codex, gate review): a tag-only deploy with no
# nightly image purge would leave an erased photo at the edge for months, so the old purge stays the fallback.
install -m 0755 "$APP/infra/vn-node/eno-edge-nightly-purge.sh" /opt/eno/bin/ \
  && install -m 0644 "$APP/infra/vn-node/eno-edge-nightly-purge.service" \
                     "$APP/infra/vn-node/eno-edge-nightly-purge.timer" /etc/systemd/system/ \
  && systemctl daemon-reload \
  && systemctl enable --now eno-edge-nightly-purge.timer >/dev/null \
  || bad "⚠️ could not install eno-edge-nightly-purge.timer (infra/vn-node/image-serving.md)"
# ⛔ A TIMER THAT FIRES A FAILING SERVICE IS STILL "active" (both reviewers, gate round 2): gate on the SERVICE's
# last run — Result=success and finished within 26 h. On the first deploy after install it has never run, so that
# deploy purges everything, exactly as before; the night after, tag-only deploys begin.
NIGHT_RES=$(systemctl show -p Result --value eno-edge-nightly-purge.service 2>/dev/null)
NIGHT_END=$(systemctl show -p ExecMainExitTimestampMonotonic --value eno-edge-nightly-purge.service 2>/dev/null)
NOW_MONO=$(awk '{printf "%d", $1 * 1000000}' /proc/uptime)
if systemctl is-active --quiet eno-edge-nightly-purge.timer && [ "$NIGHT_RES" = success ] \
   && [ "${NIGHT_END:-0}" -gt 0 ] && [ $(( (NOW_MONO - NIGHT_END) / 1000000 )) -lt 93600 ]; then
  ok "nightly photo purge ran OK $(( (NOW_MONO - NIGHT_END) / 3600000000 )) h ago — this deploy purges by tag"
else
  bad "nightly photo purge has not succeeded in the last 26 h (timer/Result=${NIGHT_RES:-none}) — this deploy purges EVERYTHING"
  PURGE_ALL=1
fi
# Cloudflare copies of the most-read pages (eno-edge-warm.mjs). Advisory: without it those readers wait for this box, as before.
install -m 0644 "$APP/infra/vn-node/eno-edge-warm.mjs" /opt/eno/bin/ \
  && install -m 0644 "$APP/infra/vn-node/eno-edge-warm.service" "$APP/infra/vn-node/eno-edge-warm.timer" /etc/systemd/system/ \
  && systemctl daemon-reload \
  && systemctl enable --now eno-edge-warm.timer >/dev/null \
  || warn "could not install eno-edge-warm.timer (advisory)"
SS=/opt/eno/bin/eno-static-sync.sh

say "5. build the marketplace (4 cores shared with the containers still serving)"
# ⚠️ The install scripts pull ~85MB from GitHub (libvips + a 78MB ffmpeg binary) and
# that download has failed transiently twice in one evening. eno-build.sh now fails
# loudly and asserts the image ID changed, so a failure here is real — but retry once
# before investigating.
# ⚠️ THE CLASSROOM'S SPEECH SERVER STEPS ASIDE WHILE THE APPS BUILD (infra/vn-node/classroom-speech/README.md).
# A Next.js build is the biggest memory peak this box sees, the box has no swap, and that container holds 1.2-1.7 GB
# of models — stopped here (a pause would keep the memory), started again after the build, whatever it did.
# Learners get "try again" for those minutes; the sites never notice. No container, nothing happens.
SPEECH_PAUSED=0
resume_speech(){
  [ "$SPEECH_PAUSED" = 1 ] || return 0
  SPEECH_PAUSED=0
  if docker start eno-classroom-speech >/dev/null; then ok "classroom speech started again"
  else warn "eno-classroom-speech did not start — run: docker start eno-classroom-speech"; fi
}
if docker ps -q --filter name='^eno-classroom-speech$' | grep -q .; then
  if docker stop -t 10 eno-classroom-speech >/dev/null; then
    SPEECH_PAUSED=1; ok "classroom speech stopped for the build"
    # A deploy killed mid-build (a dropped ssh, Ctrl-C, a TERM) still starts it again: bash runs the EXIT trap on HUP,
    # INT and TERM too (measured 2026-10-26, bash 5.x; the box runs 5.2.21). ⚠️ The trap REPLACES the one set at the top
    # of this file, so it repeats that clean-up — change the two together.
    trap 'resume_speech; rm -f "${ENO_DEPLOY_SELF:-}" "${MAN_ERR:-}"' EXIT
  else warn "could not stop eno-classroom-speech — building beside it"; fi
fi
# The marketplace only: the services edition stopped being built on 2026-11-26 (owner — eno.forum is Reach; storage-tombstones
# and visa-retention run on eno.vn). eno-build.sh still accepts `services` for a hand build; this deploy never asks for one.
if ! /opt/eno/bin/eno-build.sh marketplace; then
  bad "marketplace build FAILED — nothing swapped, users unaffected"; resume_speech; untag_bad; exit 1
fi
resume_speech
ok "marketplace image built"

say "6. edition boundary, read from the ARTIFACT"
# ⛔ SOURCE LINTS DO NOT PROVE THIS. `npm run lint` runs edition-lint.mjs over the
# SOURCE, and an edition leak has passed tsc, lint and 1800 tests here before. The
# route manifest inside the built image is the only thing that says what the
# marketplace bundle can actually serve.
# ⛔ AND IT MUST FAIL CLOSED. The first version piped the manifest straight into grep:
# if docker failed, the path moved, or the file was absent, the grep found nothing,
# the script printed "no visa/itinerary routes" and DEPLOYED. The one check whose
# failure is a legal problem could not tell "clean" from "did not run". So read the
# manifest first, prove it is non-empty and really is the manifest, and only then judge.
# ⛔ RETRIED, EXACTLY LIKE THE FORUM READ THAT SAT BELOW UNTIL 2026-11-26 — AND THIS ONE WAS THE HALF LEFT BEHIND. The forum
# gate carried a note about a read coming back empty on a 4-core box that had just built two images
# while still serving both editions; that hardening never reached this read. It bit on 2026-08-27:
# the build succeeded, both images exported, sharp passed, and THIS `docker run` returned nothing —
# so a healthy deploy was refused and rolled back with a message pointing at the bundle.
# ⚠️ A RETRY IS NOT A WEAKENING. An empty read is still never accepted; the retry only separates
# "could not read" from "read fine, wrong edition". Both refuse — but a wrong diagnosis sends the
# next person hunting an edition leak that never existed.
count_routes() { printf '%s' "$1" | grep -oE '"/[^"]*"' | sort -u | wc -l | tr -d ' '; }
# ⛔ COMPLETENESS IS PROVED STRUCTURALLY, NOT BY COUNTING. The first fix here required >= 50 routes,
# and two reviewers refuted it with the same arithmetic: the bundle serves ~288 routes, manifest keys
# are emitted in path order, and `/visa*` / `/itinerary*` sort LATE. So a read that died anywhere
# past ~17% of the file still clears a floor of 50, arrives with no visa keys in it, and the gate
# below happily reports "no visa/itinerary routes" over a manifest that was never going to contain
# them. That is a fail-OPEN window across most of the file, on the one check whose failure is a
# licensing problem — strictly worse than the `grep -q '"/'` it replaced, because it looks rigorous.
#
# ⛔ SO THE CONTAINER PARSES ITS OWN MANIFEST AND SAYS WHEN IT IS DONE. `require()` throws on
# truncated or corrupt JSON at ANY size, and the trailing sentinel proves the whole stream survived
# the pipe — which is the actual failure mode both retries were written for. A count cannot
# distinguish "half the file" from "all of it"; a parse plus an end-marker can.
# ⚠️ `--entrypoint bun` with `-e`, NOT `sh -c`: the server runs on Bun so bun is certainly there (:prev too, since 2026-12-21),
# and it keeps the JS out of nested shell quoting.
# ⚠️ The floor stays as a second belt, but it now runs INSIDE the container against the parsed
# object, where it counts real routes rather than however many survived the pipe.
# ⚠️ THE KEYS ARE WRITTEN BEFORE THE FLOOR IS TESTED, so a short manifest still reports its real
# size. An earlier draft exited first and the refusal then said "0 routes" for a 48-route bundle —
# a reviewer's catch, and exactly the kind of lying diagnostic this whole block exists to remove.
# ⚠️ VALUES TOO, NOT JUST KEYS. Keys are the URL paths; values are the FILES. A route group —
# `app/(payment)/checkout/page.js` — is invisible in the key, so a PayPal surface parked in one
# would never appear in `$ROUTES`. That hole predates this change (`$ROUTES` was always key-only),
# but it is a licensing gate, so it gets closed here rather than noted.
MANIFEST_JS='const m=require("./.next/server/app-paths-manifest.json");const k=Object.keys(m);process.stdout.write(k.map(x=>JSON.stringify(x)+" "+JSON.stringify(m[x])).join("\n")+"\n");if(k.length<50){process.exitCode=3}else{process.stdout.write("__MANIFEST_END__\n")}'
# ⚠️ STDERR AND THE EXIT CODE ARE KEPT, because a reviewer pointed out the old message asserted a
# diagnosis it had thrown away: both were sent to /dev/null, so "this is a READ failure, not evidence
# about the bundle" was a guess. A missing manifest and a busy box are now distinguishable.
# ⚠️ CHECKED, because an unchecked `mktemp` failure leaves MAN_ERR empty, `2>""` then fails the
# redirection, docker never runs, and a healthy build is refused with no stderr — the precise false
# refusal this section exists to prevent. Falling back to a pid-named path keeps that impossible.
MAN_ERR=$(mktemp) || MAN_ERR=/tmp/eno-manifest-err.$$
: > "$MAN_ERR"
read_manifest() {
  # ⚠️ APPENDS. `2>` truncates, so a second attempt that failed quietly used to erase the first
  # attempt's real message ("No such image") and print nothing — while the text below claimed the
  # two cases were now distinguishable.
  MAN_OUT=$(docker run --rm --entrypoint bun "$1" -e "$MANIFEST_JS" 2>>"$MAN_ERR")
  MAN_RC=$?
}
complete_manifest() { case "$1" in *__MANIFEST_END__*) return 0 ;; *) return 1 ;; esac; }

: > "$MAN_ERR"   # ⚠️ per-GATE, not per-script: without this an earlier attempt's error survives into the
                 # next gate's output and gets reported as its evidence — the same misattributed
                 # diagnosis this whole section exists to delete.
for attempt in 1 2; do
  read_manifest eno-vn:local
  MANIFEST="$MAN_OUT"
  complete_manifest "$MANIFEST" && break
  [ "$attempt" = 1 ] && sleep 3
done
if ! complete_manifest "$MANIFEST"; then
  bad "COULD NOT READ a complete route manifest from eno-vn:local after 2 attempts — refusing to deploy unverified."
  bad "(exit $MAN_RC$([ "$MAN_RC" = 3 ] && echo ' = manifest parsed but had < 50 routes'); $(count_routes "$MANIFEST") routes before the stream ended, no end-marker)"
  [ -s "$MAN_ERR" ] && sed 's/^/      /' "$MAN_ERR"
  bad "(a READ failure unless the exit code says otherwise — NOT evidence about the bundle)"
  untag_bad; exit 1
fi
ROUTES=$(printf '%s' "$MANIFEST" | grep -oE '"/[^"]*"' | sort -u)
ok "manifest read: $(printf '%s\n' "$ROUTES" | wc -l | tr -d ' ') routes"
# ⚠️ WHAT IS AND IS NOT A LEAK HERE — measured 2026-08-22, because the naive reading is
# wrong. The marketplace bundle LEGITIMATELY contains ~45 visa/trip entries
# (/api/visa/applications/*, /dashboard/visa, /admin/visas): MARKETPLACE_HOSTS_SERVICES
# compiles the `.svc.` tier in so eno.vn can host the PARTNER's visa chat. Banning
# "anything matching visa" would fail every clean build.
# The actual boundary is the `.forum.svc.` tier: eno's OWN e-visa storefront, the
# top-level marketing pages, and anything touching PayPal. Those must never compile in.
# ⚠️ `(/|")` NOT `/page"`. A narrower version of this line shipped for one revision and
# agy caught it: `"/(visa|itinerary)/page"` matches /visa/page and MISSES /visa/apply/page
# and /itinerary/[id]/page. Anchoring on the FIRST path segment catches every top-level
# services page while still permitting /api/visa/*, /dashboard/visa and /admin/visas,
# which the marketplace legitimately compiles. Verified against real manifest entries.
# ⛔ WHAT THIS CAN AND CANNOT SEE, SAID PLAINLY, because an earlier draft of these comments claimed
# coverage the data structure cannot give. `app-paths-manifest.json` lists ROUTE ENTRY FILES — one
# path per route — and nothing about what those files import. So a PayPal button pulled into
# `app/checkout/page.js`, or a visa form imported into a neutrally-named page, is INVISIBLE here and
# always was. This gate catches a forbidden SURFACE (its own route), not a forbidden dependency.
# The module-graph question needs a bundle scan, which is a different tool and is not this one.
# ⚠️ TWO SCANS, BECAUSE THEY LOOK AT DIFFERENT THINGS. The visa/itinerary test anchors on the URL
# path's FIRST SEGMENT, so it must run over keys only — over raw manifest text it would match every
# legitimate `app/api/visa/...` value and fail every clean build. PayPal has no such nuance: the
# marketplace may not carry it in any form, so that one scans keys AND file paths.
# ⛔ `(/\([^)]*\))*` — LEADING ROUTE GROUPS ARE SKIPPED BEFORE THE ANCHOR, and this is not
# hypothetical: this manifest already contains `/(home)/page`, so the pattern is in use here today.
# A page moved to `app/(services)/visa/page.tsx` gets the key `/(services)/visa/page`, which the
# bare `"/(visa|itinerary)` anchor does NOT match — the gate would print "no visa/itinerary routes"
# over a bundle that ships them. A route group changes the FILE tree and not the URL, so it is
# exactly the kind of refactor that would be made without a thought for this check.
# ⚠️ The allowances still hold, and they are what stop this being `grep -i visa`: `/api/visa/*`,
# `/dashboard/visa` and `/admin/visas` do not start with a group, so they still do not match.
# ⛔ `(/\[lang\])?` — EVERY PAGE KEY STARTS WITH THE HIDDEN LANGUAGE SEGMENT SINCE 2026-09-17
# (`/[lang]/visa/page`). Without it this anchor matched NOTHING and printed "no visa/itinerary routes"
# over any bundle — the exact vacuous pass the route-group note above describes, one level up.
LEAK=$(printf '%s\n' "$ROUTES" | grep -Ei '"(/\[lang\])?(/\([^)]*\))*/(visa|itinerary)(/|")')
PAYPAL=$(printf '%s' "$MANIFEST" | grep -Ei 'paypal')
# ⛔ AND THE SAME EVIDENCE FOR VISA/ITINERARY, BECAUSE A URL CANNOT ALWAYS SHOW IT. A route group
# named for the thing it holds — `app/(visa)/apply/page.tsx` — produces the URL `/apply` and the key
# `/(visa)/apply/page`. There is no arrangement of the key anchor above that finds "visa" in a path
# that does not contain it; only the FILE path does. Reviewers found this twice, from both sides.
# ⚠️ AN ALLOW-LIST, AND IT HAS TO BE, because `grep -i visa` over file paths matches every one of the
# 24 values this bundle legitimately carries — MARKETPLACE_HOSTS_SERVICES compiles the partner visa
# chat in on purpose. Measured against the real manifest: these five prefixes cover all 24, so a
# clean build reports nothing, and anything outside them is by definition a tree nobody has vouched
# for. ⛔ It fails CLOSED: a new legitimate `app/api/visa-*` route refuses the deploy until someone
# adds it here. On a licensing gate that is the right direction to be wrong in.
# ⛔ `(\([^)]*\)/)*` AND `-i` ON THE EXCLUSION TOO. The key anchor was made route-group tolerant
# and this list was not, so moving a PERMITTED tree into a group — `app/(dashboard)/dashboard/visa`
# — escaped the exclusion and refused a healthy deploy of BOTH editions until someone edited this
# script on the box. Fail-closed is the right direction, but not for a refactor that changed nothing
# about what ships. The include used `-Ei` while the exclusion was case-sensitive; now both are.
# ⛔ `(/|")` TERMINATES EVERY PREFIX, AND WITHOUT IT THIS LIST DID THE EXACT OPPOSITE OF THAT
# SENTENCE. `grep` matches substrings, so a bare `"app/api/visa` also excused `app/api/visa-quote`,
# `app/api/visa-checkout-session` and `app/dashboard/visa-apply` — a whole family of plausible names
# auto-vouched-for by an allow-list whose comment promised it fails closed. A reviewer caught it.
VISA_FILES=$(printf '%s' "$MANIFEST" | grep -oE '"app/[^"]*"' | grep -Ei '(visa|itinerary)' \
  | grep -viE '"app/(\[lang\]/)?(\([^)]*\)/)*(admin/visas|api/cron|api/trips|api/visa|dashboard/visa)(/|")')
[ -n "$VISA_FILES" ] && LEAK=$(printf '%s\n%s' "$LEAK" "$VISA_FILES" | grep -v '^$')
# ⚠️ `grep -v '^$'` — appending to an empty $LEAK leaves a leading newline, which `sed 's/^/      /'`
# below then prints as a stray indented blank line above the real evidence.
[ -n "$PAYPAL" ] && LEAK=$(printf '%s\n%s' "$LEAK" "$PAYPAL" | grep -v '^$')
if [ -n "$LEAK" ]; then
  bad "MARKETPLACE IMAGE CONTAINS FORBIDDEN SURFACES — refusing to deploy:"
  printf '%s\n' "$LEAK" | sed 's/^/      /'
  # ⚠️ THE WAY OUT IS PRINTED HERE, because this gate CAN refuse a healthy image and the operator is
  # on a box at the time. The file-path list is an allow-list of trees the marketplace legitimately
  # compiles; a newly added, genuinely permitted `app/api/visa-*` route is not on it and will land
  # here. That refusal is the intended direction — but only if the person reading it knows it is a
  # list they may extend, rather than evidence of a licensing breach.
  bad "If one of these is a tree eno.vn is PERMITTED to compile, add its prefix to the allow-list"
  bad "in this script (search VISA_FILES) and re-run. Do NOT widen it to clear a real /visa page."
  untag_bad; exit 1
fi
ok "marketplace: no top-level /visa or /itinerary page, no PayPal surface"

# ⛔ AND NO services ROUTE *NAME* IN THE ROUTE TREE IT SHIPS (2026-10-01). The manifest above proves
# eno.vn has no /itinerary or /vietnam-evisa PAGE — and still, measured on https://eno.vn, every 404
# and storefront page carried `…,"itinerary",…,"vietnam-evisa",…` in its RSC payload: Next ships the
# static SIBLINGS of a dynamic segment (`[handle]`, `[...rest]`) for client routing and builds that
# list from the DIRECTORY tree, which pageExtensions does not filter. The Dockerfile now builds the
# marketplace from a copy with those directories deleted (scripts/marketplace-route-prune.mjs); this
# reads the result out of the IMAGE, before anything is swapped.
# ⚠️ WHAT IT READS: every sibling list in the server bundle and prerendered pages that is the
# `[lang]`-level list — recognised by holding both "listings" and "privacy", two of its own entries —
# and reports any entry naming visa, itinerary or PayPal. Measured on a local compile of this commit:
# the unpruned bundle yields 2 lists with `itinerary` + `vietnam-evisa`; the pruned one 2 lists, clean.
# ⛔ ZERO LISTS FOUND IS NOT "CLEAN". It means the read failed or Next changed the format — the exact
# vacuous pass the manifest gates above were rewritten to rule out — so it refuses, like they do.
# ⚠️ ENO_PRUNE_FORUM_ROUTE_DIRS=0 (the same switch eno-build.sh passes to the Dockerfile) turns this
# into a warning: with the prune off the leak is expected, and refusing would block every deploy.
SIB_JS='const fs=require("fs"),p=require("path");const leaks=[];let arrays=0,files=0;const W=/visa|itinerar|paypal/i;(function w(d){for(const n of fs.readdirSync(d)){const f=p.join(d,n),s=fs.statSync(f);if(s.isDirectory()){w(f);continue}if(!/\.(js|html|rsc)$/.test(n))continue;files++;const t=fs.readFileSync(f,"utf8").replace(/\\"/g,"\"");for(const m of t.matchAll(/\[(?:"[^"\\\n]{1,200}",){8,}"[^"\\\n]{1,200}"\]/g)){let a;try{a=JSON.parse(m[0])}catch{continue}if(!a.includes("listings")||!a.includes("privacy"))continue;arrays++;for(const x of a)if(W.test(x))leaks.push(x)}}})(".next/server");process.stdout.write("files="+files+" lists="+arrays+" leaks="+[...new Set(leaks)].join(",")+"\n__SIBLINGS_END__\n")'
PRUNE_ON="${ENO_PRUNE_FORUM_ROUTE_DIRS:-1}"
SIB=""
: > "$MAN_ERR"
for attempt in 1 2; do
  SIB=$(docker run --rm --entrypoint bun eno-vn:local -e "$SIB_JS" 2>>"$MAN_ERR")
  case "$SIB" in *__SIBLINGS_END__*) break ;; esac
  [ "$attempt" = 1 ] && sleep 3
done
SIB_LINE=$(head -1 <<<"$SIB")
SIB_LISTS=$(sed -n 's/.* lists=\([0-9]*\) .*/\1/p' <<<"$SIB_LINE")
SIB_LEAKS=$(sed -n 's/.* leaks=//p' <<<"$SIB_LINE")
sib_refuse(){
  if [ "$PRUNE_ON" = 1 ]; then bad "$1"; untag_bad; exit 1
  else warn "$1 (ENO_PRUNE_FORUM_ROUTE_DIRS=0 — advisory only)"; fi
}
case "$SIB" in
  *__SIBLINGS_END__*)
    if [ -z "$SIB_LISTS" ] || [ "$SIB_LISTS" = 0 ]; then
      sib_refuse "found NO [lang] route-sibling list in eno-vn:local ($SIB_LINE) — cannot prove the route names are gone; Next's format may have changed (read infra/vn-node/eno-deploy.sh SIB_JS)"
    elif [ -n "$SIB_LEAKS" ]; then
      sib_refuse "eno-vn:local SHIPS services route names in its RSC route tree: $SIB_LEAKS ($SIB_LISTS lists) — the Dockerfile prune did not run or missed a directory"
    else
      ok "marketplace: no services route name in its route tree ($SIB_LISTS sibling lists read)"
    fi ;;
  *)
    [ -s "$MAN_ERR" ] && sed 's/^/      /' "$MAN_ERR"
    sib_refuse "COULD NOT READ the route-sibling lists from eno-vn:local after 2 attempts (a READ failure, not evidence about the bundle)" ;;
esac

# (The services-edition gate — eno-forum:local must carry /itinerary/page — went with that edition on 2026-11-26: owner,
# eno.forum is Reach and storage-tombstones / visa-retention run on eno.vn, so no services image is built to check.
# The pipefail here-string rule it taught, src/lib/deploy-script.test.ts, still holds for every grep -q in this file.)

crawl_window 2125 || { untag_bad; exit 1; }   # a slow build: nothing is swapped yet

say "6b. publish static from disk — old builds stay servable (speed plan item 2)"
# ⛔ BEFORE THE SWAP, AFTER EVERY EDITION GATE ABOVE. A build that failed step 6 never reaches disk, and once the
# new container serves HTML its chunks are already on disk — so neither old HTML (browser max-age, the Worker's
# stale window, a WebView) nor new HTML ever asks for a file nginx cannot serve. :prev is ingested too, which is
# a no-op except on the first deploy after the tree was created.
# ⛔ FATAL ON FAILURE, AND NOTHING HAS CHANGED YET. Without the files on disk a tag-only purge would leave old
# HTML pointing at chunks the new container lacks. `--no-static` deploys the old way (purge everything).
NEWBID_VN=; PREVBID_VN=
if [ "$NO_STATIC" = 1 ]; then
  warn "--no-static: step 6b skipped; this deploy purges EVERYTHING at step 8 (the old behaviour)"
else
  # One entry since 2026-11-26 (owner): the services edition ("eno-forum services www.eno.forum") is not built any more —
  # eno.forum is Reach, and its crons run on eno.vn. Its old static tree on disk is no longer ingested, pruned or dropped.
  for e in "eno-vn marketplace eno.vn"; do
    read -r img ed host <<<"$e"
    pb=$("$SS" ingest "$ed" "$img:prev") || { bad "static ingest of $img:prev FAILED — nothing swapped"; untag_bad; exit 1; }
    nb=$("$SS" ingest "$ed" "$img:local") || { bad "static ingest of $img:local FAILED — nothing swapped"; untag_bad; exit 1; }
    PREVBID_VN=$pb; NEWBID_VN=$nb
    # nginx, not the app: the RUNNING container cannot serve the new build's manifest, so a 200 with a strong
    # (non-W/) ETag proves the disk tree is live behind this vhost. Through the tunnel listener on loopback,
    # never through the edge — a probe through Cloudflare would cache the new build before the swap.
    h=$(curl -sS -o /dev/null -D - --max-time 15 -H "Host: $host" "http://127.0.0.1:8181/_next/static/$nb/_buildManifest.js" 2>/dev/null) || h=
    code=$(head -1 <<<"$h" | awk '{print $2}'); etag=$(grep -i '^etag:' <<<"$h" | tr -d '\r' | cut -d' ' -f2-)
    if [ "$code" = 200 ] && [ -n "$etag" ] && [ "${etag#W/}" = "$etag" ]; then
      ok "$host: build $nb served from disk by nginx (previous: $pb)"
    else
      bad "$host: nginx did not serve /_next/static/$nb/_buildManifest.js from disk (HTTP ${code:-none}, ETag ${etag:-none})."
      bad "Is snippets/eno-static-$ed.conf installed (infra/vn-node/nginx/README.md)? Or deploy with --no-static."
      untag_bad; exit 1
    fi
  done
fi

say "7. swap"
# ⛔ ONE EDITION AT A TIME. `up -d --force-recreate` on both recreates eno-vn and
# eno-forum simultaneously, so every deploy took BOTH domains down together for the
# restart plus the settle wait — worse than the Cloud Run revision switch this replaces,
# and worse again on rollback. Staggering keeps one edition serving throughout.
# (Moot since 2026-11-26: only eno-vn is swapped — owner, the services edition is not built; eno.forum is Reach.)
# ⛔ MARK BEFORE TOUCHING ANYTHING. codex's catch: this marker used to be written after
# both containers were swapped. An ssh drop or a kill mid-swap left new, unverified images
# running with NO marker — and the next run's pin_prev would then tag those as :prev,
# overwriting the only good rollback. Written first, removed only on success.
touch /opt/eno/deploy-incomplete
# ⚠️ ONCE, ABOVE THE PER-SERVICE LOOP. The first version sat inside `for svc in eno-vn
# eno-forum`, so it installed the same units twice per deploy — harmless but noise, and a
# reviewer was right to call it out.
# ⚠️ STDERR IS KEPT. Discarding it made the warning below name a failure with no reason
# attached, which is the kind of "loud" that tells an operator nothing.
# ⛔ THE CACHE VOLUME AND ITS CEILING SHIP TOGETHER, OR NEITHER SHIPS. apps.compose.yml makes
# the image-optimizer cache permanent the moment this line runs; the only thing bounding its
# growth is eno-image-cache-prune.timer. Three reviewers made the same point independently:
# persistence is automatic and the ceiling was a five-line snippet in a markdown file that
# nothing executes, so the ordinary deploy path produced an unbounded volume on a disk with
# 22GB free. Installing it here is idempotent and costs a few milliseconds.
# ⚠️ NON-FATAL ON PURPOSE. A failure to install the janitor must not abort a deploy that is
# otherwise good — but it is loud, because the volume it guards is already live by then.
if [ -f "$APP/infra/vn-node/eno-image-cache-prune.sh" ]; then
  install -m 0755 "$APP/infra/vn-node/eno-image-cache-prune.sh" /opt/eno/bin/ \
    && install -m 0644 "$APP/infra/vn-node/eno-image-cache-prune.service" \
                       "$APP/infra/vn-node/eno-image-cache-prune.timer" /etc/systemd/system/ \
    && systemctl daemon-reload \
    && systemctl enable --now eno-image-cache-prune.timer >/dev/null \
    && say "image-cache prune timer installed and enabled" \
    || bad "⚠️ could not install eno-image-cache-prune.timer — the optimizer cache volume is now UNBOUNDED; install it by hand (see infra/vn-node/image-serving.md)"
fi

# eno-vn only (2026-11-26, owner): eno-forum is no longer in apps.compose.yml, so compose reports a leftover eno-forum-app as
# an orphan (a warning, never an error) until the operator removes it; nothing here touches it.
for svc in eno-vn; do
  # ⛔ ADOPTING A HAND-CREATED CONTAINER IS A ONE-WAY DOOR, SO IT IS EXPLICIT.
  # Both app containers were started by hand with `docker run --name …` and carry no
  # com.docker.compose.project label. Compose will not adopt a container it did not
  # create: it tries to CREATE one with the same name and fails with a name conflict —
  # which is exactly how the first real deploy stopped (2026-08-22), harmlessly, having
  # changed nothing. The only way forward is to remove the old container first.
  # ⚠️ Irreversible WHEN THE OLD IMAGE IS ALSO GONE, which is the same state pin_prev
  # reports: once removed, that container cannot be recreated from anything on this box.
  # The replacement is the freshly built and boundary-checked image, and the fallback is
  # the DNS flip to Cloud Run — but there is no undo in between, so it is opt-in.
  cname=$(docker inspect -f '{{.Name}}' "${svc}-app" 2>/dev/null | sed 's|^/||')
  if [ -n "$cname" ] && [ -z "$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project"}}' "$cname" 2>/dev/null)" ]; then
    if [ "${ENO_ADOPT:-}" = "1" ]; then
      bad "$cname was created by hand, not by compose — removing it so compose can own it."
      bad "⛔ ONE-WAY: its image is gone, so this container cannot be recreated. Fallback is DNS→Cloud Run."
      docker rm -f "$cname" >/dev/null || { bad "could not remove $cname"; exit 1; }
    else
      bad "$cname is not compose-managed, so compose cannot replace it (name conflict)."
      bad "Re-run with ENO_ADOPT=1 to remove and re-create it under compose. Read the note above first."
      exit 1
    fi
  fi
  [ "$svc" = eno-vn ] && bridge_up
  docker compose -f "$COMPOSE" up -d --force-recreate "$svc" || { restore; exit 1; }
  # ⚠️ Next standalone needs a moment before it answers. Probing too early reports a
  # failure that would have passed, and the reflex then is to roll back a good deploy.
  # ⛔ ASSERT, DO NOT FALL THROUGH. Without the `ready` flag this loop simply ENDED after
  # 30 failures and printed "$svc up" — then the script purged the edge cache while the
  # origin was dead, which converts a contained bad deploy into every visitor hitting a
  # 502 with no cached page left to serve them.
  ready=0
  for _ in $(seq 1 30); do
    if docker compose -f "$COMPOSE" exec -T "$svc" bun -e \
      'require("net").connect(8080,"127.0.0.1").on("connect",()=>process.exit(0)).on("error",()=>process.exit(1))' \
      >/dev/null 2>&1; then ready=1; break; fi
    sleep 2
  done
  if [ "$ready" != 1 ]; then
    bad "$svc never started listening after 60s — rolling back before touching the cache"
    docker compose -f "$COMPOSE" logs --tail=30 "$svc" 2>&1 | sed 's/^/      /'
    restore; exit 1
  fi
  ok "$svc up"
  if [ "$svc" = eno-vn ] && ! bridge_down; then
    bad "stopping BEFORE the purge and the probe: they would read the old build through the bridge"; exit 1
  fi
done

# ⛔ DROP ISR ROWS NO RUNNING CONTAINER CAN READ. The payload key is eno:isr:<edition>:<BUILD_ID>:…, so the
# moment the swap above completes, every row from the previous build is unreadable — and it still sits in
# next_cache until its TTL (up to 30 days) runs out. Measured 2026-09-15: ~5 GB/day of payloads on the box,
# with two deploys that day each stranding a build's worth, against 24 GB free. cache-handler.cjs no longer
# writes payloads on the box (pgPayloads), so this is the backstop for any that remain or that an
# ENO_ISR_PG_PAYLOADS opt-in writes later.
# ⚠️ ONLY `eno:isr:` KEYS, and ONLY when the build id was read. An empty id would turn "not current" into
# "everything"; the rate-limit and site-stats KV share this table under other prefixes and are not touched.
# ⚠️ NON-FATAL: the swap has already succeeded, and a failed tidy must not fail a good deploy.
# ⚠️ VALIDATE THE IDS, DO NOT SANITISE THEM. Rewriting an unexpected id (stripping a ".") would leave it
# non-empty and delete the very rows it names; an id that is not the shape Next writes skips the cleanup.
# eno-vn's id alone since 2026-11-26 (owner): no services build is served, so the services edition's rows (eno:isr:services:…)
# are rows no SERVING container reads and go too — a leftover eno-forum-app only re-renders, and nothing public reaches it.
BID_VN=$(docker exec eno-vn-app cat /app/.next/BUILD_ID 2>/dev/null) || BID_VN=
BID_VN=${BID_VN//[$'\n\r']/}
if [[ "$BID_VN" =~ ^[A-Za-z0-9_-]+$ ]]; then
  # A statement timeout, because both apps read this table; and psql's EXIT STATUS decides the message —
  # a failed delete must not be reported as "dropped 0".
  if stale=$(docker exec supabase-db psql -U postgres -d postgres -v ON_ERROR_STOP=1 -A -t -c \
      "set statement_timeout = '60s'; with d as (delete from next_cache where key like 'eno:isr:%' and split_part(key, ':', 4) <> '$BID_VN' returning 1) select count(*) from d" </dev/null 2>&1); then
    ok "dropped $(printf '%s' "$stale" | tail -1 | tr -dc '0-9') ISR rows from builds no container can read (current: vn=$BID_VN)"
  else
    bad "stale ISR cleanup FAILED (deploy unaffected): $(printf '%s' "$stale" | grep -m1 -E 'ERROR|FATAL|Error' || printf '%s' "$stale" | head -1)"
  fi
else
  bad "BUILD_ID not readable or unexpected (vn='$BID_VN') — skipped the stale ISR cleanup"
fi

say "8. purge Cloudflare (tags $EDGE_DEPLOY_TAGS) — BEFORE verifying, not after"
# ⛔ ORDER MATTERS AND IT WAS WRONG. All three reviewers caught it: this ran AFTER the
# health probe, so the probe could be answered from cache by the PRE-DEPLOY build and
# pass — including the licensing 404s, which are just as cacheable as anything else.
# Purge first, then verify, so what the probe sees is what visitors get.
# ⛔ A DEPLOY IS NOT LIVE UNTIL THIS RUNS. The Worker serves stored HTML for up to SIX HOURS
# (SWR), so without a purge real visitors keep the pre-deploy page — and your own curl reads
# that same stale page, which is how a good deploy gets diagnosed as broken. Purge-by-URL
# cannot reach the Worker's `__k=` keys; the tag purge (purge_edge above) does, and leaves
# chunks, fonts and images cached — old HTML still hydrates from step 6b's files on disk.
if [ "$SKIP_PURGE" = 1 ]; then
  bad "--skip-purge: CACHE NOT PURGED. Visitors may see the old page for up to 6 hours."
  bad "Purge by hand now, from the machine that holds the token."
elif ! purge_edge; then
  # ⛔ FATAL, NOT ADVISORY. This was `curl … && ok || bad`, which prints and continues —
  # so a revoked or rate-limited token produced a deploy that exited 0 while every visitor
  # kept the old page. And `curl --fail` is not enough on its own: Cloudflare answers
  # HTTP 200 with {"success": false} for a rejected purge, so the status line alone says
  # nothing. Read the field Cloudflare actually sets.
  bad "PURGE FAILED — the new code is running but visitors are still being served the old"
  bad "page from the edge. Fix the token and purge before calling this deployed."
  bad "/opt/eno/deploy-incomplete left in place so the next run cannot pin these unverified"
  bad "images as the rollback. Remove it once you have purged and checked the site."
  exit 1
fi
# ⛔ READ IT BACK, AND FALL BACK TO THE OLD PURGE IF THE TAGS DID NOT TAKE (both reviewers, gate review): Cloudflare's
# success:true proves nothing about eviction, and a tag purge that missed would leave the pre-deploy page up for six
# hours with this deploy reporting green. The edge's `/` must carry the BUILD_ID the container reports (step 7).
# eno.vn only: www.eno.forum's read-back went with the services edition on 2026-11-26 (owner — eno.forum is Reach).
if [ "$SKIP_PURGE" != 1 ] && [ "$PURGE_ALL" != 1 ]; then
  if ! edge_html_fresh eno.vn "$BID_VN"; then
    bad "the tag purge did not refresh the edge — falling back to purge_everything"
    PURGE_ALL=1
    if ! purge_edge; then
      # ⛔ FATAL, as a failed purge always was (codex, gate round 2): green with the old page live is the failure
      # this whole step exists to prevent.
      bad "fallback purge_everything FAILED — visitors may still get the pre-deploy page. Purge by hand, check the"
      bad "site, then remove /opt/eno/deploy-incomplete (left in place so the next run cannot pin these images)."
      exit 1
    fi
    edge_html_fresh eno.vn "$BID_VN"
  fi
fi

say "9. verify through the edge"
if ! probe; then restore; exit 1; fi
# ⛔ AFTER probe() AND OUTSIDE IT — see route_name_leak_live: a rollback re-runs probe() alone.
if ! route_name_leak_live; then
  bad "eno.vn's 404 still names eno.forum's routes — rolling back (Dockerfile prune: scripts/marketplace-route-prune.mjs)"
  # ⛔ A BUILD REFUSED FOR WHAT IT SERVES MUST STOP BEING SERVABLE: restore() drops its own files from the disk
  # tree and purges EVERYTHING (not just tags), so no edge copy of it outlives the rollback.
  restore; exit 1
fi
ok "serving $(git log --oneline -1)"

# ⛔ THE MARKER COMES OFF LAST, AFTER THE PROBE PASSED. It used to be cleared right after
# the purge — so a probe failure, or an ssh drop in between, left unverified containers
# running with no marker, and the NEXT deploy would pin those as :prev and destroy the only
# good rollback. Nothing here runs unless step 9 actually succeeded.
# The schema gate is only as good as this line: it is what "the deployed commit" means on
# the next run.
git rev-parse HEAD > /opt/eno/last-deployed-sha && ok "recorded deployed sha"
rm -f /opt/eno/deploy-incomplete

say "10. state"
docker ps --format '  {{.Names}}\t{{.Image}}\t{{.Status}}' | grep -E 'eno-(vn|forum)-app'
# ⚠️ ADVISORY. Keeps the live and previous builds explicitly, plus the 10 newest and anything ingested within
# 30 days (eno-static-sync.sh); a failure only means the tree grows until the next deploy prunes it.
if [ "$NO_STATIC" != 1 ]; then
  "$SS" prune marketplace $NEWBID_VN $PREVBID_VN || warn "static prune (marketplace) failed — advisory"
  # (no services prune/status: that edition stopped being built on 2026-11-26 — owner, eno.forum is Reach)
  "$SS" status marketplace 2>/dev/null | sed 's/^/  /'
fi

say "11. warm the caches (advisory: nothing here can fail or roll back this deploy)"
# ⛔ WARN-ONLY, AND THAT IS WHY IT RUNS HERE. The deploy is verified, recorded and unmarked above,
# so nothing below can reach restore() or leave deploy-incomplete behind, and every miss is a
# yellow `warn`, never a red `bad` that would read as a broken deploy.
# ⚠️ WHAT IT DOES (infra/vn-node/eno-warmup.sh has the reasoning): the ISR cache is keyed by
# BUILD_ID, so every deploy starts cold. It warms /hcmc-rent-index first and waits for a snapshot
# computed by THIS build, then both sitemaps, then every URL they list in en and vi, so the cold
# renders are paid here instead of by the first visitors and crawlers. Timings per request go to
# /opt/eno/warmup/<sha>.tsv; `rent-index-cold` and the p50/p95/max summary print below.
# ⛔ THE DEPLOY LOCK IS RELEASED FIRST. The deploy is finished, and holding the lock for the warm-up
# would refuse a `--rollback` of a bad-but-healthy deploy for up to 15 minutes (opus, diff review).
# A deploy that starts meanwhile STOPS it: the warm-up sends nothing once that deploy's step 7 has
# touched /opt/eno/deploy-incomplete, so it never loads the new build's probe (eno-warmup.sh).
# ⚠️ `timeout 900` IS THE BELT: the script sends nothing past 840 s and cuts every request to what
# is left, so its summary prints first. `--foreground` keeps it in this terminal's process group,
# so Ctrl-C stops it. ENO_WARMUP=0 skips the step.
exec 9>&-
# The 15 minutes after a deploy (deploy-gate/README.md), in a unit of its own: an ssh drop does not end it. After the lock, which
# its rollback needs. Advisory, like everything below.
systemctl stop eno-deploy-watch.service 2>/dev/null
if systemd-run --quiet --collect --unit=eno-deploy-watch --setenv=HOME=/root \
    /usr/bin/python3 -I -B "$GATES/eno-deploy-watch.py" watch --sha="$HEAD_SHA" --keep="$KEEP"; then
  ok "watching the site for 15 minutes; a problem is emailed (journalctl -u eno-deploy-watch)"
else warn "the watch after the deploy did not start — look at the site yourself for 15 minutes"; fi
if [ "${ENO_WARMUP:-1}" = 0 ]; then
  warn "ENO_WARMUP=0: warm-up skipped; the first request to each page pays its cold render"
else
  WARM_SINCE=$(docker inspect -f '{{.State.StartedAt}}' eno-vn-app 2>/dev/null) || WARM_SINCE=
  timeout --foreground 900 bash "$APP/infra/vn-node/eno-warmup.sh" --sha="$(git rev-parse --short HEAD)" --since="$WARM_SINCE" \
    || warn "warm-up: exit $? (advisory; the deploy itself is complete, see /opt/eno/warmup/)"
fi

# The purge emptied every Cloudflare copy: refill the most-read pages now, not at the next 8-minute tick.
systemctl start --no-block eno-edge-warm.service 2>/dev/null || warn "eno-edge-warm did not start (advisory)"

say "12. IndexNow (advisory: nothing here can fail or roll back this deploy)"
# SEO wave B, I4. One run of the IndexNow cron right after the warm-up, so the URLs this deploy
# changed are offered now rather than at the next 01:30/13:30 UTC timer. The route builds the sitemaps
# in-process and diffs them against its stored snapshot (src/app/api/cron/indexnow/route.ts).
# ⛔ DORMANT UNTIL INDEXNOW_KEY IS SET: the route then answers 200 {skipped:"no_key"} and touches nothing.
# ⛔ `|| warn`, NEVER `|| bad`. `bad` (top of this file) only prints a red [XX] line and returns 0 — it
# counts nothing — so `|| bad` would never fail a deploy, but it would print an advisory miss exactly like
# a real failure. What does fail a deploy is a checked return code (probe()'s and purge_edge()'s `fail=1`,
# turned into `restore; exit 1` / `exit 1` in steps 8–9) or an explicit `exit 1`; none of those is reachable
# from here: the probe passed, the sha is recorded and deploy-incomplete is gone (step 9's tail). A 409
# (guard tripped, a hold is open), a 503 (a sitemap source failed) or a timeout is a yellow line only.
# ⚠️ `timeout 300`: eno-cron.sh itself allows a request 900 s (install-cron-timers.sh), which is for
# the long outbound crons; this one builds three sitemaps and sends at most one small POST.
timeout 300 /opt/eno/bin/eno-cron.sh indexnow eno.vn 3001 \
  || warn "indexnow: exit $? (advisory; see /tmp/eno-cron-indexnow.out)"

say "13. the job mailbox reader (advisory): refreshed from this commit if it is installed"
# Teacher job DMs (infra/vn-node/job-mailbox/README.md). Its unit runs the INSTALLED copy, so — step 4's rule for
# eno-build.sh — the copy that runs must be the copy in this commit, or a fix shipped here never reaches the box (codex +
# opus, gate 7b). Refreshed ONLY when already installed: the first install is a dry run by hand, never a deploy's side
# effect, and the timer is left enabled or not as it is. Warn-only, like step 12: the deploy is complete.
# The new script is COMPILED by the box's own python3 before anything is replaced (a copy that cannot start is never
# swapped in — opus, gate 7b2); then the units, then the script by an atomic rename — a run the timer starts meanwhile
# reads the old file or the new one, never half of one (codex, gate 7c); then the timer is restarted if it runs, so a
# changed schedule takes effect (opus, gate 7b2).
# Compiled by /usr/bin/python3 — the interpreter the unit runs, not whichever the deploy's PATH finds — and the temp
# file removed whatever happens (opus, gate 7b4).
if [ -f /opt/eno/bin/eno-job-mailbox.py ]; then
  install -m 0755 "$APP/infra/vn-node/job-mailbox/eno-job-mailbox.py" /opt/eno/bin/.eno-job-mailbox.py.new \
    && /usr/bin/python3 -I -c 'import sys; compile(open(sys.argv[1], "rb").read(), sys.argv[1], "exec")' /opt/eno/bin/.eno-job-mailbox.py.new \
    && install -m 0644 "$APP/infra/vn-node/job-mailbox/eno-job-mailbox.service" \
                       "$APP/infra/vn-node/job-mailbox/eno-job-mailbox.timer" /etc/systemd/system/ \
    && systemctl daemon-reload \
    && mv -f /opt/eno/bin/.eno-job-mailbox.py.new /opt/eno/bin/eno-job-mailbox.py \
    && systemctl try-restart eno-job-mailbox.timer \
    && ok "job mailbox reader refreshed from $(git -C "$APP" log --oneline -1 -- infra/vn-node/job-mailbox | cut -c1-40)" \
    || warn "job mailbox reader: could not refresh it (job-mailbox/README.md, Install)"
  rm -f /opt/eno/bin/.eno-job-mailbox.py.new
fi

say "14. Docker disk (advisory): dangling images dropped, build cache pruned to its newest 12GB"
# Every deploy writes ~10 GB of build cache that nothing reads (eno-build.sh builds --no-cache) and leaves the
# previous :prev image dangling. The nightly eno-docker-prune.timer alone let four deploys in one day write 44 GB
# (2026-10-27, the disk 82% full), so the same script runs here, after every deploy (its header has the rules).
# Warn-only, like steps 11–13: the deploy is complete. Runs the checkout's copy (this commit's, or a newer deploy's
# if one has moved the checkout since step 11 — codex + opus, gate), and refreshes the installed copy the timer runs (bash -n first, then an atomic rename — step 13's rule; a nightly run reads the old file or
# the new one, never half of one). The script tests the deploy lock (released at step 11) and skips while a newer
# deploy holds it; it does not hold the lock while it prunes, so it never makes a deploy refuse to start.
# The temp name carries this run's pid: two deploys can both be past step 11 (codex, gate).
install -m 0755 "$APP/infra/vn-node/eno-docker-prune.sh" "/opt/eno/bin/.eno-docker-prune.sh.new.$$" \
  && bash -n "/opt/eno/bin/.eno-docker-prune.sh.new.$$" \
  && mv -f "/opt/eno/bin/.eno-docker-prune.sh.new.$$" /opt/eno/bin/eno-docker-prune.sh \
  || warn "docker prune: could not refresh /opt/eno/bin/eno-docker-prune.sh — the nightly timer runs the old copy"
rm -f "/opt/eno/bin/.eno-docker-prune.sh.new.$$"
timeout --foreground 900 bash "$APP/infra/vn-node/eno-docker-prune.sh" 2>&1 | sed 's/^/  /' \
  || warn "docker prune: exit $? (advisory; the deploy itself is complete — 1 = a prune failed or under 15G free; the lines above say which)"

say "15. Manufact leaderboard (advisory): rescan eno Agentic Commerce after every deploy"
# Owner 2026-11-24: Manufact's "Rescan on every deploy" card for https://eno.vn/api/mcp. eno deploys from this script, not
# from GitHub Actions, so the one call their action makes (mcp-use/manufact-leaderboard@v1, rescan.sh) is made here, after
# the deploy is complete: POST <api>/api/v1/public/catalog {url} with x-api-key. It only STARTS the rescan (the action's
# wait=false); the new score lands on manufact.com/leaderboard/<slug> minutes later, so no deploy waits ten minutes for it.
# ⛔ DORMANT UNTIL THE KEY IS ON THE BOX: /opt/eno/secrets/manufact-api-key (0600, root), from the owner's clipboard —
#   pbpaste | ssh … 'umask 077; cat > /opt/eno/secrets/manufact-api-key'
# never in the repo, an env file or argv: the header reaches curl on stdin (cf_purge's rule above). Warn-only, like
# steps 12–14 — nothing here can fail or roll back this deploy.
# ⛔ WARM THE ENDPOINT FIRST (2026-11-27). The scan's first check is an MCP handshake with a 10 s limit, and a rescan started
# straight after a swap met a cold container: "MCP connection timed out after 10000ms" (scan 14:43:46Z, after 3b6da46b1),
# which blanked the WHOLE score (quality null) until the next scan; 11-24 had the same. So: an initialize every 5 s, up to
# 12 tries, until two in a row answer 200 within 3 s; if it never warms, the rescan is skipped — the previous score stands
# — and the line says how to start one by hand.
MANUFACT_KEY_FILE=/opt/eno/secrets/manufact-api-key
mf_warm=0
if [ -s "$MANUFACT_KEY_FILE" ]; then
  mf_init='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"eno-deploy-warmup","version":"1"}}}'
  mf_last=''
  for _ in $(seq 1 12); do
    mf_last=$(curl -s -o /dev/null --max-time 10 -w '%{http_code} %{time_total}' -X POST "https://eno.vn/api/mcp" \
      -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' --data "$mf_init" || true)
    if [ "${mf_last%% *}" = 200 ] && awk -v t="${mf_last#* }" 'BEGIN { exit !(t < 3) }'; then mf_warm=$((mf_warm + 1)); else mf_warm=0; fi
    [ "$mf_warm" -ge 2 ] && break
    sleep 5
  done
fi
if [ -s "$MANUFACT_KEY_FILE" ] && [ "$mf_warm" -lt 2 ]; then
  warn "Manufact rescan: skipped — /api/mcp did not answer an MCP initialize within 3 s twice in a row (last: ${mf_last:-none}); the previous score stands. Rescan by hand once it is fast: the POST in step 15 of this script"
elif [ -s "$MANUFACT_KEY_FILE" ]; then
  mf_key=$(tr -d '[:space:]' < "$MANUFACT_KEY_FILE")
  mf_key=${mf_key//\\/\\\\}   # curl config quoting: backslashes first, then quotes
  mf_out=$(curl -sS --connect-timeout 5 --max-time 20 --config - -X POST "https://cloud.manufact.com/api/v1/public/catalog" \
    -H "Content-Type: application/json" --data '{"url":"https://eno.vn/api/mcp"}' -w '\n%{http_code}' 2>&1 \
    <<<"header = \"x-api-key: ${mf_key//\"/\\\"}\"")
  unset mf_key
  mf_code=$(tail -n1 <<<"$mf_out")
  mf_slug=$(sed '$d' <<<"$mf_out" | grep -oE '"slug" *: *"[^"]*"' | head -1 | cut -d'"' -f4)
  if [[ "$mf_code" =~ ^2[0-9][0-9]$ ]]; then
    ok "Manufact rescan started — score in a few minutes at https://manufact.com/leaderboard/${mf_slug:-}"
  else
    warn "Manufact rescan did not start (HTTP ${mf_code:-none}): $(sed '$d' <<<"$mf_out" | grep -vi 'x-api-key' | tr -d '\n' | head -c 200)"
  fi
else
  ok "Manufact rescan: skipped (no key at $MANUFACT_KEY_FILE)"
fi
