---
name: ship
description: Ship the current work to production — typecheck, design-lint, edition-lint, build, preview, local guest e2e, commit, push, then DEPLOY ON THE BOX (Cloud Build was removed 2026-08-22), purge Cloudflare, and re-run the guest suite against both domains. Aborts on the first failure.
disable-model-invocation: true
model: opus
effort: medium
---

# /ship — the eno.vn release ritual

Run these in order. **Stop at the first failure** and report it — never push through a red gate, and never "fix forward" twice in a row on prod (if a deploy breaks prod, roll back to the last known-good image and pause).

Work from `/Users/mk1e3/eno.vn`. Use absolute paths for anything that starts a server — another project's `next-server` has stolen port 3000 before, producing phantom 404s.

## ⛔ A PUSH IS NOT A DEPLOY. READ THIS BEFORE ANYTHING ELSE.

Cloud Build was removed on **2026-08-22** (owner: *"remove cloud build entirely we preview locally and deploy on box from now on"*). Pushing to `main` now runs CI and **nothing else**. Code reaches users only when `eno-deploy.sh` runs on the box.

⚠️ **This is not a footnote, it is the failure this project already had.** When DNS moved to the box on 2026-08-21, Cloud Build kept building and deploying Cloud Run perfectly — to a service with no traffic. The box built from its own checkout, which nobody pulled. Production drifted **fourteen commits behind, including seven security fixes**, while CI and Cloud Build both reported green the entire time. A green pipeline was never evidence that users got the code, and now there is no pipeline to mistake for one.

So: **step 5 is mandatory.** A ship that stops after `git push` has shipped nothing.

## 0. ⛔ SUPERSEDED — there is no Codex handoff

This step told you to pick up pending `apps/forum/**` files as a Codex handoff. Both halves of that
are gone: `apps/forum` has been **dormant source** since the 2026-07-31 reversal (nothing builds or
deploys it — eno.forum is the repo root built as the services edition), and the Codex handoff
boundary was retired on 2026-09-05. Codex is not a contributor here.

⚠️ **The real pre-commit gate is step 4's second opinion**, which is enforced by a PreToolUse hook
rather than by remembering to read this file. Do not go looking for forum files to stage.

## 1. Gates (fast, local)

```bash
bun run typecheck     # TypeScript 7 (typescript-native), as CI
bun run lint          # the UMBRELLA gate — runs design-lint, edition-lint and docs-lint
bun run test           # ~35,000 unit tests (`bun test --parallel`, ~4 min), as CI; a rebase can break these while tsc stays green
```

⚠️ **`bun run lint` REPLACES running the two lint scripts by hand** — it runs them plus docs-lint,
so calling `design-lint.mjs` and `edition-lint.mjs` directly (what this step said until 2026-09-23)
silently skipped docs-lint. And the unit suite was **missing from this list entirely**, which
matters most after a rebase: a textual merge can leave `tsc` clean and the suite red.

`tsc` must be silent; design-lint must print `design-lint: clean`. If design-lint fails, fix the violation — do NOT add a `design-lint-allow` comment unless the line is genuinely third-party (a brand hex, a Leaflet CSS-in-JS color).

## 2. Build **and** preview — one command, not two

```bash
rm -f /tmp/preview-vn.log                      # ⛔ or the first grep matches the LAST run
bun scripts/preview.mjs vn > /tmp/preview-vn.log 2>&1 &
PREV=$!
for i in $(seq 1 240); do
  grep -q '── serving' /tmp/preview-vn.log && break
  kill -0 $PREV 2>/dev/null || { echo "preview died:"; tail -20 /tmp/preview-vn.log; exit 1; }
  sleep 5
done
grep -q '── serving' /tmp/preview-vn.log || { echo "preview never became ready"; kill $PREV; exit 1; }
```

⛔ **BACKGROUND IT, WITH A BOUND — AND EVERY LINE ABOVE IS LOAD-BEARING.** `preview.mjs` builds
and then serves *without returning*; in the foreground, anyone following this file top to bottom
(or an agent running it in one shell) blocks here forever and never reaches the deploy. A shorter
version of this recipe shipped for one revision and failed open three ways at once:

* **`rm -f` first.** The redirection truncates the log in the *child*, after fork — so the first
  `grep` can match a **previous** run's `── serving` and race straight into the suite.
* **240 × 5s, not 240 × 1s.** A clean build here takes ~360s. A four-minute bound times out on a
  perfectly normal build.
* **The assertion after the loop.** Without it a timeout is *silent*: the loop just ends and
  execution falls into the e2e step, which then runs against a stale :3000 or nothing at all and
  reports green while the real preview binds mid-suite.

⛔ **WAIT FOR THE `── serving` LINE, NEVER FOR THE PORT TO ANSWER 200.** Polling the URL passes
the instant *any* server answers — including a leftover one on that port — so it fails open in
exactly the case worth guarding. `preview.mjs:12` documents the same rule from the other side.

`kill $PREV` when you are done; a forgotten preview holding :3000 is the next person's mystery.

⛔ **THIS IS ONE STEP BECAUSE IT IS ONE COMMAND.** `preview:vn` *is* `preview.mjs vn`, which
builds and then serves without returning. An earlier version of this file listed "run the
build" and "run the preview" as separate steps — following it literally blocks at the first
one forever, or, if you background it, builds the marketplace twice.

⛔ **A BARE `bun run build` COMPILES THE WRONG EDITION.** `src/lib/edition.ts:95` reads
`process.env.NEXT_PUBLIC_ENO_EDITION === 'marketplace' ? 'marketplace' : 'services'` — so with
no edition in the environment it silently builds **eno.forum's** bundle. Verifying the licensed
marketplace against the services build is exactly the wrong way round, and nothing in the
output says so.

It re-runs design-lint, edition-lint, `prisma generate` and `next build` on the way. A build
failure naming a missing table is almost never a code bug — check `DATABASE_URL`
(`scripts/db-identity.mjs`).

⚠️ **:3000 FOR THE MARKETPLACE, :3101 FOR THE FORUM** (`scripts/preview.mjs:51`). The `preview` skill
records the owner on 2026-08-17: *"kill 3000 and 3100 use only 3000 from now on"*. This file
said `:3100` until 2026-08-22; following that points `E2E_BASE` at a dead port, which does not
fail loudly — it reads as a broken app.

Use `--serve` to skip the rebuild and serve what is already in `.next`. For the forum:
`bun scripts/preview.mjs forum` (its own terminal — also foreground). Kill previews when
done; a forgotten one holding :3000 is the next person's mystery.

## 3. Local guest e2e against the preview you just started

⛔ **DO NOT START A SECOND SERVER.** `preview.mjs vn` from step 2 is already listening on 3000;
`PORT=3000 bun run start` here collides with it. Worse than the `EADDRINUSE`: the second process dies,
Playwright happily tests the *first* one, and the run looks green either way — so you cannot tell
from the output which artifact you tested. Point the suite at the preview that is already up.

```bash
# preview.mjs vn from step 2 is serving :3000 — leave it running
E2E_BASE=http://localhost:3000 bunx --bun playwright test --project=guest-desktop --project=guest-mobile
```

⚠️ **AND THAT IS WHY STEP 2 IS A PREVIEW RATHER THAN `bun run start`.** `src/lib/edition.ts:95` reads
`process.env.NEXT_PUBLIC_ENO_EDITION === 'marketplace' ? 'marketplace' : 'services'` — so a bare
`bun run build && bun run start`, with no edition in the environment, builds and serves the **services**
edition. Running the marketplace guest suite against it tests eno.forum's bundle while believing it
is eno.vn's, and a marketplace licensing leak passes local verification untouched.

⚠️ **`E2E_BASE` is not optional, and forgetting it fails OPEN.** `playwright.config.ts:13` defaults `GUEST_BASE` to **`https://eno.vn`** — a bare `bunx --bun playwright test` runs the whole suite against PRODUCTION and passes while never loading your build. This bit us on 2026-07-14: 44/44 "locally" against prod, local build untested. Two ways to be sure: the run must say `E2E_BASE=http://localhost:3000`, and a brand-new test for the feature you just built must FAIL against prod and PASS locally. If a new test passes against both, you are not testing what you think.

For authed (seller/admin) flows use `/authed-e2e`.

## 4. Commit + push

Stage only what belongs to this change — never sweep in another agent's half-finished tree; that has broken `origin/main` before by shipping an import whose export was still uncommitted. Include any regenerated `src/generated/ui-strings.ts`. Repeat `git status --short -- apps/forum` before committing.

⛔ `git add -A` and `commit -a` are **banned**. Commit by literal pathspec and read `--stat` back. Put the check in the SAME shell call as the commit — a separate call has swept a peer's files in before.

Commit message: a plain sentence saying what changed and why, in the repo's voice, ending with:

```
Co-Authored-By: Claude Opus 5 (1M context) <noreply@anthropic.com>
```

⛔ **THE COMMIT IS GATED ON AN EXTERNAL REVIEW, AND A HOOK ENFORCES IT.** Before `git commit`,
run — as its own shell call, because the PreToolUse hook inspects the command *before* it runs, so
chaining `bun scripts/second-opinion.mjs && git commit` fails on the un-reviewed hash:

```bash
bun scripts/second-opinion.mjs     # dispatches the panel against the STAGED diff, writes a receipt
```

The panel is the seats in `REVIEWER_NAMES` (since 2026-09-29: codex + opus). Two labs must answer; a seat
that errors or times out is NOT a pass. A REFUTED verdict does **not** block the commit — read the
findings and verify each by measuring, because roughly a third of them do not survive checking on
this repo. Re-run the script after any change, or the receipt no longer matches the diff hash.

Then `git push`. CI (`gh run list --limit 5`) must go green.

⚠️ **CHECK WHETHER YOU ARE BEHIND `origin/main` FIRST.** On 2026-09-23 two local commits sat on a
base 11 commits stale, and `origin/main` held an unauthenticated-RCE patch and a PII-leak fix that
were absent from the local tree — deploying that HEAD would have shipped a build missing both.
`git fetch && git log --oneline HEAD..origin/main` before pushing; **rebase, never force-push.**

⛔ **AND A REBASE INVALIDATES EVERYTHING ABOVE IT.** It rewrites your commits onto a new base, so the
tree you tested is not the tree you are about to ship and the receipt no longer matches the staged
hash. After any rebase, re-run **step 1** (tsc, lint, vitest) and re-run `second-opinion.mjs`. On
2026-09-23 the rebase pulled in 11 commits including a Next/sharp version bump — textual merge,
semantic risk.

⚠️ **`gh run list --commit <sha>` is unreliable** — it returned no rows for a run that was live the whole time (2026-08-22). Use the unfiltered list and match the SHA yourself.

## 5. ⛔ DEPLOY — the step that actually ships

```bash
ssh -i "${ENO_SSH_KEY:-$HOME/.ssh/CS-Linux-20260920135129228.pem}" -p 24700 root@162.4.176.233 \
  "bash /opt/eno/app/infra/vn-node/eno-deploy.sh --expect=$(git rev-parse HEAD)"
```

⛔ **`$ENO_SSH_KEY` IS UNSET IN A NORMAL SHELL, SO THE BARE FORM FAILS.** This step read
`-i "$ENO_SSH_KEY"` until 2026-09-23 — which expands to `ssh -i ""` and dies before reaching the box.
The `${VAR:-default}` form keeps the indirection (export `ENO_SSH_KEY` and it wins) while still
working with nothing exported. It is the same idiom the repo's own infra scripts already use
(`install-cf-token.sh:21`, `apply-google-signin.sh:8`, `setup-offsite-backup.sh:12`).

⚠️ **THOSE THREE SCRIPTS STILL DEFAULT TO THE RETIRED BOX'S KEY** — `$HOME/Desktop/eno.vn
server/CS-Linux-20260821173657299.pem`. The box moved to **162.4.176.233 on 2026-09-20** with
`~/.ssh/CS-Linux-20260920135129228.pem`; 162.4.176.208 is retired and everything on it is stale, so
a command that silently reaches the old one looks like a successful no-op. Fix them when you next
touch one.

✅ **No token in this command any more.** The box holds a purge-only Cloudflare token at
`/opt/eno/secrets/cf-token` (root, 0600) and the script reads it itself, so every deploy purges
the edge without anyone remembering to. Install it once with
`pbpaste | bash infra/vn-node/install-cf-token.sh` — that script takes the token on **stdin**,
never in an ssh command string where it would show in `ps` and land in root's history, and it
refuses to store a token that cannot actually purge both zones.

⛔ **`--expect` still matters.** Without it the box builds whatever `origin/main` holds *at the
moment it runs*, which is not necessarily the commit that just passed review; if someone else
pushed in between, you deploy their untested work under your green CI.

⚠️ `--skip-purge` remains, for the rare deliberate case. It is now the exception rather than
every single deploy, which is the point: the step most likely to be skipped is no longer a step.

The script pulls to `origin/main`, pins `:prev` images for rollback, builds both editions sequentially, **verifies the marketplace bundle contains no visa/itinerary routes by reading the route manifest inside the built image**, swaps via `apps.compose.yml`, and health-checks through Cloudflare. Any failure rolls back automatically.

⚠️ Builds are **network-heavy and occasionally fail transiently** — the install scripts pull ~85MB (libvips + a 78MB ffmpeg binary) from GitHub. Two consecutive failures on 2026-08-22 were transient; the third succeeded with nothing changed. Re-run before investigating, but read the error first: `eno-build.sh` now fails loudly and asserts the image ID changed, because it used to end in `|| true` and reported success while printing the size of the image it had not replaced.

Roll back at any time with `eno-deploy.sh --rollback` (instant, offline, uses the `:prev` tags).

## 6. Confirm the purge actually happened

`eno-deploy.sh` purges both zones itself — by TAG (`eno-html`, `eno-public`; step 8) — and **exits
non-zero if the purge fails**, so a green deploy already implies a refreshed edge. It also reads `/`
back and prints whether the edge serves a post-purge document. Verify rather than repeat it — the
check is cheap and the failure it catches is invisible:

```bash
curl -s -D- -o /dev/null https://eno.vn/ | grep -iE 'x-eno-cache|x-eno-age'   # expect MISS, or an age younger than the deploy
# …and the point of the tag purge — chunks and images were NOT evicted (age keeps growing across the deploy):
curl -s -D- -o /dev/null "https://eno.vn$(curl -s https://eno.vn/ | grep -o '/_next/static/chunks/[^"]*\.js' | head -1)" | grep -iE 'cf-cache-status|^age'
```

⛔ **`/` IS EDGE-CACHED FOR 6 HOURS, SO A NAIVE POST-DEPLOY CHECK READS THE OLD BUILD.** There is
a Cloudflare Cache Rule on the homepage (`s-maxage=21600`). On 2026-08-22 a freshly-deployed CSS
token looked MISSING from production because `curl https://eno.vn/` returned `cf-cache-status:
HIT` with `age: 20514` — a 5.7-hour-old page naming 5.7-hour-old content-hashed chunks. The
deploy was fine. Always read the header that tells you which you got.

⚠️ **Tags, never `purge_everything`, never by URL.** Purge-by-file returns `success: true` and
silently does nothing to the Worker's stored HTML (its keys carry `__k=`); `purge_everything` also
evicts every chunk and image variant. A hand purge after a data change is
`{"tags":["eno-html","eno-public"]}` on both zones. `--purge-everything` exists for emergencies and
the script uses it on a licensing-leak rollback. The script also reads Cloudflare's `"success"`
field rather than trusting HTTP 200 — a rejected purge comes back 200 with `"success": false`.

What the tags cover (moved from the root CLAUDE.md, 2026-10-18; speed plan item 2): `eno-html` is
every document the HTML Worker stores, `eno-public` everything an app `location /` answers through
nginx — the tag table is in `infra/vn-node/nginx/eno.conf`. `/_next/static` stays cached on purpose:
every recent build's files stay on disk (`infra/vn-node/eno-static-sync.sh`), so old HTML still
hydrates. `/_next/image` and sb.eno.vn are purged nightly instead (`infra/vn-node/eno-edge-nightly-purge.sh`,
the erasure bound). `purge_everything` evicted every chunk, font and image variant several times a day.

## 7. Prod smoke — eno.vn, and eno.forum's redirects

```bash
E2E_BASE=https://eno.vn bunx --bun playwright test --project=guest-desktop --project=guest-mobile
```

⚠️ **NO GUEST SUITE AGAINST eno.forum SINCE ITS PUBLIC PAGES WERE RETIRED (owner, 2026-11-03).** Since 2026-11-22 every
`www.eno.forum` path 301s to the APEX, `https://eno.forum<path>`, which is the Reach hub (not eno.vn as this step said until
2026-11-25; `eno-deploy.sh` step 9 checks the same: "www.eno.forum/privacy goes to eno.forum", "eno.forum/privacy is answered
by Reach"). Pointed at `www.eno.forum`, the suite would assert forum-edition behaviour on Reach: failures that mean nothing.
The forum container is still built and health-checked by `eno-deploy.sh`; what the public sees is the redirect, so check that:

```bash
# Silent and exit 0 when all are right (a permanent redirect, 301 or 308, to the same path on the eno.forum apex); otherwise it
# names the wrong one and exits 1.
fail=0; for p in / /visa /itinerary /listings; do r=$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' "https://www.eno.forum$p"); case "$r" in "301 https://eno.forum$p"|"308 https://eno.forum$p") ;; *) echo "FORUM REDIRECT WRONG: $p -> $r"; fail=1 ;; esac; done; [ $fail -eq 0 ]
```

⛔ eno.vn's own `/visa` and `/itinerary` MUST 404: the boundary check below, never skipped. The apex's Reach hub is not this
deploy: it ships and is checked with Reach's own box update.

⚠️ The eno.vn suite has no known failures: any red is a regression (e2e/known-failures.md). On 2026-11-08 the last five
reds were test drift and were fixed (a hidden first icon, the one-ask-per-visit prompt rule, a hidden duplicate option,
a pre-hydration arrow key); a new red is not "the usual five".

⛔ And check the licensing boundary explicitly — it is the one failure that is a legal problem
rather than a bug:

```bash
curl -s -o /dev/null -w '%{http_code}\n' https://eno.vn/itinerary   # MUST be 404
curl -s -o /dev/null -w '%{http_code}\n' https://eno.vn/visa        # MUST be 404
```

All 44 must pass. A single failure — re-run that spec once; the ISR race never fails twice. A repeat failure is real: `eno-deploy.sh --rollback` and pause.

## 8. Report

One short paragraph: what shipped, the commit SHA, **that the box was deployed and the boundary check passed**, and the prod suite result. Mention anything skipped and why.
