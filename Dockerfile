# syntax=docker/dockerfile:1
# Production image for Cloud Run (Singapore). Builds the Next.js standalone server
# (next.config.ts emits `output: "standalone"` whenever VERCEL is unset) into a
# non-root runtime that listens on $PORT. Prisma 7 has no Rust engine and the pg
# driver is pure JS — but the base is debian-slim, NOT alpine: ffmpeg-static (the
# video transcode route) ships a glibc binary that ENOENTs on musl.

# ---------- deps: install node_modules (incl. dev, needed to build) ----------
# Bun in every stage (owner 2026-12-26: the build too), Bun's official Debian image pinned by digest so a re-pushed tag cannot change it.
# Its PATH ends in a `node` that IS Bun, for install scripts that say `node`. The three FROM lines carry one digest: change them together.
FROM oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d AS deps
WORKDIR /app
# Bun installs the packages (owner 2026-12-19: Bun replaces npm; bun.lock is the lockfile).
# prisma.config.ts EAGERLY resolves env('DIRECT_URL') when the CLI loads it, and
# postinstall runs `prisma generate` — generate never connects, so a placeholder
# satisfies the config here. The real value arrives in the builder stage's secret.
ENV DIRECT_URL="postgresql://build:build@localhost:5432/build"
# bunfig.toml: the hoisted node_modules layout (the @img copy below depends on it) and no .env auto-loading.
COPY package.json bun.lock bunfig.toml ./
# The install runs the postinstall `prisma generate`; the schema is needed for that.
# (Install scripts must run: ffmpeg-static downloads its platform binary there. package.json trustedDependencies
# lists every package whose scripts run — Bun runs no others.)
COPY prisma ./prisma
COPY prisma.config.ts ./
# ⚠️ RESILIENT install. The build box has recurring transient registry network stalls that hang or abort the
# install and lose a whole deploy (three times with npm, 2026-09-02/03). Each attempt gets 10 minutes (`timeout`: a stall
# that never exits would otherwise hold the build forever), and a failed attempt's node_modules is DELETED before the next,
# so each retry starts clean as `npm ci` did. (Measured 2026-12-19: Bun re-ran ffmpeg-static's failed download on a retry
# even without the wipe; the wipe keeps that from being something a later Bun can change.) The `test`s then prove the two
# things the install scripts make, the ffmpeg binary and the Prisma client, exist. --frozen-lockfile fails instead of
# re-resolving when package.json and bun.lock disagree.
RUN ok=0; for i in 1 2 3; do \
      if timeout -k 30 600 bun install --frozen-lockfile; then ok=1; break; fi; \
      echo "bun install failed (attempt $i/3)"; rm -rf node_modules; sleep $((i * 10)); \
    done; \
    [ "$ok" = 1 ] && test -x node_modules/ffmpeg-static/ffmpeg && test -f src/generated/prisma/client.ts

# ---------- builder: next build → .next/standalone ----------
FROM oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d AS builder
WORKDIR /app
COPY --from=deps /app/node_modules ./node_modules
COPY . .
ENV NEXT_TELEMETRY_DISABLED=1
# ⛔ The build's memory ceiling is NOT here: Bun ignores --max-old-space-size, and an uncapped build froze the box on 2026-12-17. The cap is
# `docker build --resource memory=…` in infra/vn-node/eno-build.sh, which stops the whole step. So that no build can miss it, the build step below
# first fails when it has no limit (in the same RUN: a separate one could be answered from the layer cache). `--build-arg ALLOW_UNCAPPED_BUILD=1` is for a machine that serves nothing.
ARG ALLOW_UNCAPPED_BUILD=0
# Build-time env arrives as a BuildKit secret (docker build --secret id=buildenv,src=…):
# NEXT_PUBLIC_* values are INLINED into the client bundle, and DATABASE_URL is read if
# any route pre-renders against the DB. A secret mount — unlike --build-arg — never
# lands in image history or layer metadata, and nothing here reaches the runtime layer.
# ⛔ THE MARKETPLACE IMAGE MUST NOT CARRY SERVICES ARTWORK, AND `public/` IS THE ONE PLACE THE
# EDITION SPLIT DOES NOT REACH. Every other mechanism in this repo keys off the bundler — a
# `.svc.` pageExtension fold, a resolveAlias stub — and none of them touch static files: `public/`
# is copied verbatim into BOTH images. So eno.forum's baked e-visa banner, which exists only to be
# rendered by the services edition, was still fetchable at https://eno.vn/banners/evisa-desktop.webp
# with "Vietnam e-Visa … Apply now" painted into it. Unlinked and unindexed, but the standing rule
# names SERVING as the failure, not linking, and a licensed sàn TMĐT serving visa marketing from its
# own origin is the exact thing the split exists to prevent. Two reviewers caught this; a
# `.next/static` grep cannot, because the file was never in a chunk.
#
# ⚠️ IT IS PRUNED HERE, INSIDE THE BUILDER STAGE, AND DELIBERATELY NOT IN `bun run build`. This
# filesystem is ephemeral; a developer's working tree is not. The same prune in package.json would
# DELETE these files from the repo the first time anyone ran `bun scripts/preview.mjs vn`.
#
# ⚠️ The pattern is prefix-based (`evisa-*`), so new services artwork inherits the prune by being
# named for the surface it belongs to. Name a services asset anything else and it ships to eno.vn.
#
# ⚠️ `public/icons/services/` IS THE SAME RULE WITH A DIRECTORY INSTEAD OF A PREFIX (2026-08-28).
# The category tiles gained 3D artwork, including a Vietnam e-Visa icon and a Trip planner icon.
# A whole folder is the clearest form of "named for the surface it belongs to": anything a designer
# drops in there is pruned by being in there, with no filename convention to remember. The taxonomy
# artwork stays in `public/icons/categories/` and ships to both editions, which is correct — those
# are categories, not services.
# ⛔ `bun run build &&`, NOT `;`. A RUN step exits with its LAST command's status, and the last
# command here is the pruning `if`, which always succeeds — so a failed `next build` sailed through
# this step and only surfaced (if at all) as a missing-file error in a later COPY, far from the real
# failure (2026-09-05 review, O02). With `&&` the stage stops at the build, on the build's own exit.
#
# ⛔ AND THE MARKETPLACE IS BUILT WITHOUT eno.forum's FORUM-ONLY PAGE DIRECTORIES — e-visa, itinerary
# and the three expat guides; the list is PRUNED_ROUTE_DIRS in the script below (2026-10-01).
# Measured on https://eno.vn: every 404 and storefront page shipped
# `…"itinerary",…,"vietnam-evisa",…` in its RSC payload — Next lists the STATIC SIBLINGS of a
# dynamic segment for client routing and takes them from the directory tree, so `pageExtensions`
# kept the pages out while their NAMES still shipped. Deleting the directories BEFORE `bun run build`
# is the only lever that removes a name. It runs here, on this stage's throwaway copy (`COPY . .`),
# for the same reason as the public/ prune below: the box's checkout is what the services build uses
# next. scripts/marketplace-route-prune.mjs re-proves the deletion is safe (only `.forum.svc.` route
# files inside, no importer anywhere in what tsconfig typechecks) and EXITS 1 otherwise, which fails
# this layer and the deploy swaps nothing. ENO_PRUNE_FORUM_ROUTE_DIRS=0 in the build env
# (eno-build.sh) turns it off.
RUN --mount=type=secret,id=buildenv \
    m=$(cat /sys/fs/cgroup/memory.max 2>/dev/null || echo max); s=$(cat /sys/fs/cgroup/memory.swap.max 2>/dev/null || echo max); \
    echo "build memory limit: $m, swap: $s"; \
    if [ "$ALLOW_UNCAPPED_BUILD" != 1 ] && { [ "$m" = max ] || [ "$s" != 0 ]; }; then \
      echo "NO MEMORY LIMIT ON THIS BUILD: use infra/vn-node/eno-build.sh (docker build --resource memory=7g --resource memory-swap=7g)"; exit 1; \
    fi; \
    sh -c 'set -a; [ -f /run/secrets/buildenv ] && . /run/secrets/buildenv; set +a; \
           if [ "$NEXT_PUBLIC_ENO_EDITION" = "marketplace" ] && [ "${ENO_PRUNE_FORUM_ROUTE_DIRS:-1}" = "1" ]; then \
             bun scripts/marketplace-route-prune.mjs --delete || exit 1; \
           fi; \
           bun run build && \
           if [ "$NEXT_PUBLIC_ENO_EDITION" = "marketplace" ]; then \
             rm -fv public/banners/evisa-* .next/standalone/public/banners/evisa-* 2>/dev/null || true; \
             rm -rfv public/icons/services .next/standalone/public/icons/services 2>/dev/null || true; \
           fi'

# ⛔ A CACHED PAGE MUST NOT CARRY THE QUERY OF THE VISITOR WHO MADE IT (2026-12-21): `bun run build` patches Next's page
# runtime (scripts/patch-next-ssg-query.mjs) so a page Next caches is rendered without the request's query. This fails the
# image when the compiled server does not hold the patch (a Next that moved the code would otherwise leak searches again).
RUN bun scripts/patch-next-ssg-query.mjs --check-built .next

# ---------- runner: minimal non-root server ----------
# ⛔ BUN'S OWN IMAGE, NO NODE IN IT (owner 2026-12-23). Until then this was node:24-slim with Bun copied in, because the deploy's
# in-image checks had to work on a rolled-back :prev without Bun; every image since 2026-12-21 has it, and the checks run `bun -e`.
# Debian 13 slim, glibc (ffmpeg-static and sharp need it). Its PATH ends in a `node` that IS Bun, so a box script that still says
# `node` keeps working. The same digest as the build stages: change all three together.
FROM oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d AS runner
WORKDIR /app
ENV NODE_ENV=production
ENV NEXT_TELEMETRY_DISABLED=1
# Cloud Run injects PORT (default 8080) and expects the server bound to 0.0.0.0.
ENV PORT=8080
ENV HOSTNAME=0.0.0.0
RUN groupadd -g 1001 nodejs && useradd -u 1001 -g nodejs -m nextjs
# ⛔ THE SERVER RUNS ON BUN (owner 2026-12-19/21: "exclusive bun … everything related to eno.vn"). Measured before the switch
# (2026-12-21, the live image with Bun beside it on the box): 46 pages, en and vi, gave the same DOM, the same JSON-LD and the same
# RSC rows as Node, apart from render timestamps and row order. The build runs on Bun too since 2026-12-26.
# The standalone bundle is self-contained; static/ and public/ are copied alongside it
# (the build script already nests them, but copy explicitly so the image is correct
# regardless of the host shell that ran the build).
COPY --from=builder --chown=nextjs:nodejs /app/.next/standalone ./
COPY --from=builder --chown=nextjs:nodejs /app/.next/static ./.next/static
COPY --from=builder --chown=nextjs:nodejs /app/public ./public
# The language folders' text is read from disk at runtime (src/lib/i18n/article-text.ts), so it is copied whole from the source tree
# rather than left to what the file tracer picked. The check after USER nextjs reads every file as the server will.
COPY --from=builder --chown=nextjs:nodejs /app/src/content/i18n ./src/content/i18n

# ⚠️ sharp's NATIVE BINARIES COME FROM THE DEPS STAGE'S INSTALL, NOT FROM THE FILE TRACER. This is the fix for the
# 2026-07-27 outage, and it is one line because the tracer was the whole problem: Next decides what
# lands in `.next/standalone/node_modules` by tracing from the BUILD HOST, and on 0.35.3 it stopped
# emitting the linux-x64 `@img/*` packages — so the image shipped a sharp with nothing to load.
# The deps stage already installed on this exact platform, so it holds precisely the right
# platform packages (npm, and Bun since 2026-12-19, filter optional deps by os/cpu). Copying them makes the runtime depend on
# what was INSTALLED rather than on what was guessed.
#
# Additive and idempotent: when the tracer does the right thing these files are identical, and when
# it does not they are the difference between a working image and a nine-hour outage. It must come
# AFTER the standalone COPY so it wins on overlap.
COPY --from=deps --chown=nextjs:nodejs /app/node_modules/@img ./node_modules/@img

# ⚠️ THE GUARD THAT WOULD HAVE PREVENTED THE 2026-07-27 OUTAGE. sharp@0.35.3 shipped an image whose
# standalone bundle carried NO loadable native backend for linux-x64: `next build` was green, every
# local gate was green, and production returned 500 on /api/listings for nine hours — because
# lib/ai-moderation imports sharp at MODULE SCOPE, so a failed native load takes down every route
# that transitively imports it, GET included.
#
# ⚠️ IT HAS TO RUN HERE, IN THE RUNNER STAGE, NOT LOCALLY. Next traces the standalone bundle's
# node_modules from the BUILD HOST, so the only place the question "can this image load sharp?" has
# a meaningful answer is inside this image, on this platform. A `docker run` on an arm64 laptop
# would resolve the darwin/arm64 binaries and pass while the deployed linux-x64 image was broken —
# that verification is theatre. This line is the real one, and it converts a silent runtime outage
# into a failed build, which blocks the deploy and leaves the previous revision serving.
#
# ⚠️ AFTER `USER nextjs`, DELIBERATELY. As root the check passes on files the SERVER may not be able
# to read, since everything above arrives via COPY --chown=nextjs:nodejs — so a root-run guard would
# be exactly the false green this exists to prevent. It runs as the account that runs server.js.
#
# Both branches were verified before shipping: with sharp absent the one-liner exits 1 (require
# throws synchronously, and the rejection path exits 1 too); with it present it exits 0 and prints
# the version. It also EXERCISES libvips rather than just resolving the module, so a binary that
# loads but cannot decode still fails here.
# ⛔ THE IMAGE CACHE DIR IS CREATED HERE SO A NAMED VOLUME CAN INHERIT ITS OWNERSHIP.
# Measured 2026-09-14: `docker inspect eno-vn-app` returned `Mounts: []`, so the 173MB /
# 3,330-entry optimizer cache at this path lived in the container layer and was destroyed by
# every deploy. At ~505ms per cold AVIF encode (measured on this box, against 120ms warm) that
# is ~28 minutes of CPU thrown away per deploy — and it is not paid by the deploy, it is paid by
# whichever real users scroll the feed next, which is exactly the "images load slowly" report.
# ⚠️ IT MUST EXIST IN THE IMAGE, AND THIS IS THE ONLY REASON THE LINE IS HERE. Docker seeds a
# NEW named volume from the image's content at the mount path, ownership included. If the path
# is absent the daemon creates it root-owned, server.js runs as nextjs(1001), every write fails,
# and the optimizer silently falls back to re-encoding on every request — a slower site with no
# error anywhere. Creating it owned by nextjs is what makes the volume writable.
RUN install -d -o nextjs -g nodejs /app/.next/cache /app/.next/cache/images

USER nextjs
RUN bun -e "const fs=require('fs'),r='src/content/i18n',a=fs.readdirSync(r,{recursive:true}).filter(f=>f.endsWith('.json'));for(const f of a)fs.readFileSync(r+'/'+f);if(!a.length){console.error('NO FOLDER TEXT IN IMAGE');process.exit(1)}console.log('folder text OK:',a.length,'files')"
# ⚠️ NO `require('sharp/package.json')` HERE. The guard used to print the version that way and it
# broke the moment sharp 0.35 landed — 0.35's `exports` map does not expose ./package.json, so the
# CHECK ITSELF would have failed the build (ERR_PACKAGE_PATH_NOT_EXPORTED). A guard that fails for
# its own reasons is worse than no guard: it cries wolf on a healthy image. It reports the format of
# the bytes it produced instead, which is evidence libvips actually ran.
RUN bun -e "const m=require('sharp'); const s=m.default??m; s({create:{width:1,height:1,channels:3,background:'#000'}}).png().toBuffer().then(b=>console.log('sharp OK — encoded',b.length,'bytes, PNG magic',b.subarray(1,4).toString()),e=>{console.error('SHARP BROKEN IN IMAGE:',e.message);process.exit(1)})"
# ⛔ THE IMAGE MUST SHIP A NEXT WHOSE IMAGE OPTIMIZER CANNOT BE WEDGED. Next 16.3.x handed the requester's socket to the
# mocked response it reads a local image through; one dropped request then wedged that /_next/image variant until the
# container restarted, and anyone could do it for the build's /_next/static/media files (vercel/next.js#98168). Next
# fixed it in 16.4; eno.vn patched 16.3 until 2026-12-20, and scripts/patch-next-image-optimizer.mjs now refuses a Next
# older than 16.4. This checks the copy the SERVER will load (the one traced into the standalone bundle): the mocked
# response must carry maximumResponseBody and nothing else (`maximumResponseBody` alone, or `: <value>` as 16.5 writes it).
RUN bun -e "const f='node_modules/next/dist/server/image-optimizer.js',s=require('fs').readFileSync(f,'utf8');if(/socket: _req\.socket,\s*maximumResponseBody/.test(s)||!/MockedResponse\(\{\s*maximumResponseBody(?::\s*[\w.]+)?\s*\}\)/.test(s)){console.error('UNSAFE '+f+': a dropped request wedges its /_next/image variant until restart (vercel/next.js#98168). Next must be 16.4 or later; scripts/patch-next-image-optimizer.mjs refuses an older one.');process.exit(1)}console.log('next image-optimizer OK: the response mock carries no socket')"
# ⛔ AND THE IMAGE CACHE SCAN PATCH (same script): as shipped, every photo waits for a read of the whole
# image cache after a restart. Next >= 16.4 needs this reading again, not deleting.
RUN bun -e "const s=require('fs').readFileSync('node_modules/next/dist/server/image-optimizer.js','utf8');if(!s.includes('eno-patch: image cache scan')){console.error('image-optimizer.js does not carry the image cache scan patch');process.exit(1)}"
# ⛔ AND THE WEBP ANIMATION CHECK: up to Next 16.3 a still photo whose bytes happen to hold "ANIM" was sent at its original
# size for every width, and a patch fixed it. Next 16.5 reads the VP8X animation flag itself; this proves the shipped copy does.
RUN bun -e "const s=require('fs').readFileSync('node_modules/next/dist/compiled/is-animated/index.js','utf8');if(s.split('e.read(12,16)===\"VP8X\"&&(e.at(20)&2)!==0').length!==2){console.error('compiled/is-animated no longer reads the WebP VP8X animation flag');process.exit(1)}"
EXPOSE 8080
# Runtime env arrives as a Secret Manager volume mounted at /secrets/env (one
# dotenv file per service — see gcloud run deploy --set-secrets). Sourcing it
# here is deterministic for every var, with no reliance on Next's .env loading.
# Values were audited $-free; `exec` keeps the server as PID 1 for signals. `--no-env-file`: Bun would otherwise read a .env
# from /app by itself, which Node never did (there is none today; this keeps it that way if one is ever copied in).
CMD ["sh", "-c", "set -a; [ -f /secrets/env ] && . /secrets/env; set +a; exec bun --no-env-file server.js"]
