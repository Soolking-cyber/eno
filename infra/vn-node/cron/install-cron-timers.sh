#!/usr/bin/env bash
# Mirror the Cloud Scheduler jobs as systemd timers on the VN box.
#
# ⛔ WHY THIS EXISTS: at cutover the traffic moves but the SCHEDULES do not. All the
# app crons live in Cloud Scheduler, in the project the migration intends to retire —
# so without this, PII retention, digests, alerts and GC simply stop the day GCP goes.
#
# ⚠️ TIMES ARE UTC, MATCHING Cloud Scheduler's `Etc/UTC`. systemd OnCalendar uses the
# BOX's local time unless told otherwise, and this box runs ICT — a previous backup
# timer written as "18:15 UTC" scheduled itself for 6:15pm local peak. Every unit here
# sets Persistent=true and an explicit UTC timestamp.
#
# ⛔ THE EMAIL CRONS ARE INSTALLED BUT LEFT DISABLED. The box holds a SNAPSHOT of
# production, and production is still authoritative. Enabling digest-daily,
# saved-search-alerts or daily-reminders now would email real people from stale data,
# possibly twice. They are enabled at cutover, by the line printed at the end.
set -euo pipefail
# ⛔ ONE JOB, OR ALL ON PURPOSE. A run for all of them switches the mail timers off (the loop at the end), so it has to be asked for.
if [ -z "${ENO_CRON_ONLY:-}" ] && [ "${ENO_CRON_ALL:-}" != 1 ]; then
  echo "nothing done. One job: ENO_CRON_ONLY=<job> bash install-cron-timers.sh. Every job, which switches the mail timers OFF: ENO_CRON_ALL=1" >&2
  exit 1
fi
HOST_HEADER="${1:-eno.vn}"
PORT="${2:-3001}"

declare -A SCHED=(
  [visa-retention]="*-*-* 07:00:00 UTC"
  # Business-registration document retention (SellerVerification). Same shape as visa-retention,
  # half an hour later so the two PII sweeps never share a minute of the pooler.
  [business-verification-retention]="*-*-* 07:30:00 UTC"
  # Listing-tombstone retention (src/lib/core/listing-tombstone-retention.ts): a removed listing past
  # its ≥3-year retention loses its personal content; its media is queued for storage-tombstones at
  # 09:00. Half an hour after the other PII sweep, an hour before the storage sweep.
  [listing-tombstone-retention]="*-*-* 08:00:00 UTC"
  # /schools proofs of employment (src/lib/schools/employment.ts sweepProofRetention): LinkedIn URLs and
  # codes erased 30 days after a decision, undecided ones closed after 60 days. Between the other PII sweeps.
  [school-proof-retention]="*-*-* 08:30:00 UTC"
  # Unfinished teacher profiles (src/lib/teachers/draft.ts, 2026-10-11): a draft untouched for 90 days is deleted, as
  # /privacy says. After the other PII sweeps, before the 09:00 storage sweep.
  [teacher-draft-retention]="*-*-* 08:45:00 UTC"
  # /schools Teachers' Choice (src/lib/schools/awards.ts): closes LAST year's awards once, 17:10 UTC = 00:10 in
  # Saigon, ten minutes after the year ends there. Daily, so a missed night is caught up; later runs write nothing.
  # Installed NOT enabled (POLICY below): a moderator closes the year by default.
  [school-awards]="*-*-* 17:10:00 UTC"
  # Durable erasure queue (StorageTombstone): objects the fast paths could not delete. Every
  # tombstone carries a grace hour, so a row written at the moment another job runs is due only
  # well after it — 09:00 keeps this clear of the 07:30 retention sweep and its own grace.
  [storage-tombstones]="*-*-* 09:00:00 UTC"
  # Dead partner stock (src/lib/core/dead-stock.ts, owner 2026-12-02): imported rows seen dead 7 days (expired/stale) or
  # 14 (hidden) are DELETED; their photos are swept by the same job in its own lane (reason dead_stock), never by the
  # 09:00 sweep above. Every 15 minutes; POLICY (enable by hand after scripts/dead-stock-ddl.mjs and ?dryRun=1).
  [dead-stock]="*-*-* *:05/15:00 UTC"
  [price-stats]="*-*-* 03:00:00 UTC"
  [video-gc]="*-*-* 03:30:00 UTC"
  [warm-translations]="*-*-* 21:00:00 UTC"
  [daily-reminders]="*-*-* 02:00:00 UTC"
  [saved-search-alerts]="*-*-* 05:00:00 UTC"
  # The marketing digest, DAILY since 2026-11-19 (owner: at most 90 a day, each person once a week, then every 10 / 15 days as
  # the list grows; src/lib/digest-schedule.ts). It was `weekly-digest` on "Thu" and hit Resend's daily quota
  # every week. ⛔ A NEW JOB NAME ON PURPOSE: /api/cron/weekly-digest is now a no-op, so a rollback to older code (where that
  # path sent to everyone) can never be driven daily — the old code has no /digest-daily and 404s. On the box, once:
  #   ENO_CRON_ONLY=digest-daily bash install-cron-timers.sh && systemctl enable --now eno-cron-digest-daily.timer
  #   systemctl disable --now eno-cron-weekly-digest.timer
  # 01:45 UTC = 08:45 ICT, a quarter-hour BEFORE daily-reminders: the digest's batch path has no SMTP fallback, the
  # reminders' sendMail does, so the digest takes its share of the Resend day first.
  [digest-daily]="*-*-* 01:45:00 UTC"
  # Teacher message emails (2026-10-12): every 30 minutes, so a school's first message reaches the teacher's inbox within
  # the hour — someone new at once, otherwise one reminder a day while anything is unread (src/lib/teachers/message-emails.ts).
  # :07 and :37, off the :00 marks the daily email crons hold on Resend's shared 10 req/s. POLICY class (below): installed
  # disabled, enabled once by hand, and never switched off again by a re-run.
  [teacher-message-emails]="*-*-* *:07,37:00 UTC"
  [reply-reminders]="*-*-* *:22,52:00 UTC"
  # Teacher job-match emails (2026-09-30). ⛔ NO SCHEDULE SINCE 2026-10-08 — it is in MANUAL below: its SERVICE is written
  # and NO TIMER. The owner's daily /teachers skill STARTS eno-cron-teacher-match-emails.service itself, and only after the
  # owner approved that day's plan (~/eno-lead-pipeline scripts/teachers-send.sh). One email per teacher per 3 days,
  # ≤ 5 jobs, paced under Resend's shared 10 req/s (src/lib/teachers/match-emails.ts, the route's header).
  [teacher-match-emails]="manual — no timer (MANUAL below)"
  # Merchant price refresh for the imported affiliate catalogue. 20:00 UTC = 03:00 ICT, after
  # CellphoneS's own overnight repricing and well outside VN shopping hours — a ~50-page datafeed
  # walk plus a few thousand row updates should not compete with real traffic.
  # ⛔ SINCE THE ACCESSTRADE REMOVAL (owner, 2026-10-13: "remove all accesstrade products from the website") every
  # AccessTrade row is hidden (scripts/hide-accesstrade.ts) and NO campaign maps to a storefront any more
  # (affiliate-price-refresh.ts) — so the job is in POLICY below: written, never enabled by a re-run. It was disabled on
  # the box the same day. Unset or empty ACCESSTRADE_CAMPAIGNS walks NOTHING (campaignsFromEnv).
  [affiliate-prices]="*-*-* 20:00:00 UTC"
  # The AccessTrade CRAWL campaigns — Hoàng Hà, ShopDunk, chat-only partners (owner 2026-11-14 "All of them"): their used
  # sections are read from the shops' own pages every night, whole-shop (src/lib/affiliate-night.ts 'crawl'). 21:31 UTC =
  # 04:31 ICT, after the datafeed run; ~27 minutes of polite reads, so a 2,700 s curl. POLICY: enabled by hand once the two
  # storefronts are pinned and ACCESSTRADE_CRAWL_CAMPAIGNS=shopdunk_web,hoanghamobile is in both editions' env.
  [affiliate-crawl]="*-*-* 21:31:00 UTC"
  # The NEW iPhone 18 / current Macs of the same three partner shops (owner 2026-11-26: "search accesstrade shops for new iphone
  # model affiliate products import them…"): price and stock of the `new:` rows, each from its own product page
  # (src/lib/new-apple-night.ts). 22:31 UTC = 05:31 ICT, after the 03:01 and 04:31 nights and outside both budgets; ~3 minutes.
  # POLICY: enabled by hand BEFORE the first import — scripts/import-new-apple.ts --apply refuses while it is off (a night with
  # no `new:` rows is a no-op), and only on a box serving the `held` exclusion (--serving <sha>).
  [new-apple]="*-*-* 22:31:00 UTC"
  # HAGA Smartech's catalogue onto /hagasmartech (owner 2026-12-17: "make it a daily fetch for products prices sold new etc" —
  # src/lib/haga-sync.ts): its two lists read whole, new devices CREATED (at most 25 a night, gated, journaled), prices moved,
  # a device gone from the list and confirmed by its own page marked sold, the repair tables rebuilt. 19:40 UTC = 02:40 ICT,
  # outside every other outbound night; ~10 minutes of polite reads inside eno-cron.sh's 900 s, and every answer kept (its
  # journal). POLICY: enable by hand after `?dryRun=1` reads right — it is the first nightly job that creates listings.
  [haga-sync]="*-*-* 19:40:00 UTC"
  # Availability + price refresh for the thirteen SCRAPED partner shops (owner, 2026-09-08: "a
  # daily cron to fetch availability for all partner stores and price updates for existing
  # products"). 19:00 UTC = 02:00 ICT — an hour before affiliate-prices, so the two multi-minute
  # outbound jobs never overlap, and squarely outside VN shopping hours because this one re-reads
  # thirteen small shops on shared hosting rather than calling one datafeed API.
  # ⚠️ Retired new-goods shops (StoreConfig.retired, 2026-10-03) are skipped without a fetch.
  # ⛔ POLICY SINCE 2026-10-17, AND THE ROUTE ITSELF ANSWERS {skipped} WITHOUT ?force=1: it restocks every sold row a shop
  # lists again, which would push the second-hand shops past the owner's five (2026-10-16) — secondhand-showcase below
  # does the availability, price and replacement work now. It was never installed on this box (none of its units existed
  # on 2026-10-17).
  [partner-stock]="*-*-* 19:00:00 UTC"
  # The SECOND-HAND SHOWCASE (owner, 2026-10-17: "check out 2nd hand deals some of them are no longer available replace
  # with available options have a 2nd hand run weekly to check" — src/app/api/cron/secondhand-showcase/route.ts): each
  # partner shop's five live second-hand listings (the owner's cap, 2026-10-16) are read at the shop; one the shop no longer
  # sells goes `sold` and is replaced from the rows the cap hid, each proven on sale, the same item and sanely priced first.
  # Monday 00:00 UTC = 07:00 ICT, out of VN shopping hours. Its curl gets 30 minutes (below): ~17 small shops, politely.
  [secondhand-showcase]="Mon *-*-* 00:00:00 UTC"
  # Sign in with Apple (2026-10-08): retry the Apple tokens an account erasure could not revoke (daily, at most 14
  # days — TN3194) and probe both Apple clients (src/app/api/cron/apple-revocations/route.ts). 09:15 UTC: after the
  # 09:00 storage sweep, outside VN peak. A non-200 (a client refused, a token given up on) fails the unit.
  # Install it with I11 (plan): `ENO_CRON_ONLY=apple-revocations bash install-cron-timers.sh`.
  [apple-revocations]="*-*-* 09:15:00 UTC"
  # IndexNow pings for eno.vn's changed URLs (SEO wave B, I4). Twice a day, so a trip's hold ripens on
  # its third run, 24 h after the first (src/lib/indexnow-diff.ts); the deploy also calls it once.
  # ⛔ DORMANT UNTIL INDEXNOW_KEY IS IN THE eno-vn CONTAINER: without it every run answers 200
  # {skipped:"no_key"} and reads and writes nothing.
  [indexnow]="*-*-* 01,13:30:00 UTC"
  # The licence check's daily backstop (owner, 2026-10-14 — src/app/api/cron/licence-holds/route.ts): unpublishes any
  # live e-Visa / Legal & permits listing, not eno's own desk's, whose provider licence eno has not approved. 17:00 UTC
  # = 00:00 ICT, THE SECOND VietKite's grandfather ends on the /prohibited in-force date (LICENCE_GRANDFATHER,
  # src/lib/licence-stamp.ts — `now < end`, so a run at the instant sees it ended): no random delay and 1s accuracy for
  # this one timer (below), so its unapproved rows go down as the amendment takes force, not minutes after (gate). Without
  # this timer installed and enabled the grandfather NEVER ends — `systemctl list-timers 'eno-cron-licence-holds*'`.
  # Deploy day: read the sweep's ?dryRun=1 first, then `ENO_CRON_ONLY=licence-holds bash install-cron-timers.sh`. The dry
  # run is a check, not a precondition — this job is SAFE (below), so a full re-run of the installer before the deploy
  # installs it early, and its unit then FAILS nightly (the route 404s) until the deploy lands, harmlessly.
  [licence-holds]="*-*-* 17:00:00 UTC"
  # Import from Facebook (owner, 2026-11-04 — src/app/api/cron/fb-import): sorts drafts a report didn't reach, closes a queue nobody read, deletes imports past 7 days.
  [fb-import]="hourly"
  # The nightly identity reconcile (owner, 2026-10-15 — src/app/api/cron/identity-reconcile/route.ts): every profile with
  # an identity_verifications row is recomputed — the verification cache, trust (a LIVE verified identity is +10), the
  # enforcement state and a teacher's pages. 02:05 UTC = 09:05 ICT, NOT midnight: a document lapses at 00:00 ICT, but
  # losing the +10 can drop a seller under 60 (restricted) and the enforcement ladder then sends a bell + push — so this
  # run's notices land in the day. Five minutes after daily-reminders' 09:00 pass. ⛔ Never fold it into daily-reminders (EMAIL: every
  # full re-run disables it; a 60s budget shared with reminders, rank and stats). Deploy day: read `?dryRun=1` first,
  # then `ENO_CRON_ONLY=identity-reconcile bash install-cron-timers.sh` — and run the route once by hand right after the
  # deploy: a normal run IS the backfill (no ?all mode).
  [identity-reconcile]="*-*-* 02:05:00 UTC"
  # The teacher card's "Identity verified" tick, re-derived at 00:05 ICT (review, 2026-10-16 —
  # src/app/api/cron/identity-marks/route.ts): identity-reconcile's card-tick pass run ALONE. A document lapses at 00:00
  # ICT and the mark with it ("only while the identity check is LIVE" — owner), but a lapse is a clock, not an event, and
  # the reconcile above runs at 09:05 — so without this run a card and a baked profile line would keep the tick for nine
  # hours after every lapse. It syncs every teacher whose account holds an identity row (the mark is AUTOMATIC since
  # 2026-10-16), whose card carries the tick, or who hid it in the last 7 days, and purges their pages when the card
  # changed, for an identity holder who has not hidden it, and after a recent hide; no recompute, no trust, no
  # enforcement — it sends nothing at night. 17:05 UTC = 00:05 ICT, five minutes after licence-holds. Deploy day:
  # `?dryRun=1` first, then `ENO_CRON_ONLY=identity-marks bash install-cron-timers.sh` — and, right after the deploy
  # that made the mark automatic (or any IDENTITY_MARK_NOTICE_VERSION bump), run the route once by hand: its selection
  # covers every identity holder, so that run IS the backfill (identity-reconcile's loop does it too).
  [identity-marks]="*-*-* 17:05:00 UTC"
  # Teacher job DMs (owner, 2026-10-20 — src/lib/teachers/job-dms/run.ts): every 30 minutes 01:00–13:30 UTC = 08:00–20:30
  # ICT, so a cover request reaches a matching teacher the same day. Each run reads the new job posts (rules, then Jev on the ready ones), and
  # in 'live' mode sends at most one jobs message and one cover message per teacher per day from the jobs desk. POLICY
  # (below): installed disabled; enabled by hand after `?dryRun=1`. The send mode itself is a kv key (shadow by default).
  [teacher-job-dms]="*-*-* 01..13:00,30:00 UTC"
  # The one-time bell invite to switch on job messages (src/app/api/cron/job-dms-invite): daily 03:00 UTC = 10:00 ICT, so
  # a teacher who published since yesterday is invited once. POLICY too.
  [job-dms-invite]="*-*-* 03:00:00 UTC"
  # The Trustpilot invite (owner, 2026-11-17 — src/lib/trustpilot-invite.ts): daily 03:15 UTC = 10:15 ICT, one in-app bell
  # per account a week after its first buyer message or first live listing, never twice, no push. POLICY too.
  [trustpilot-invite]="*-*-* 03:15:00 UTC"
  # The teachers' schools ask (owner, 2026-11-20 — src/lib/teachers/schools-ask.ts): daily 01:20 UTC = 08:20 ICT, BEFORE the
  # digest (01:45 UTC): it may email only until 08:40 ICT, and the digest subtracts what it sent. ≤50 a run. POLICY too.
  [teacher-schools-ask]="*-*-* 01:20:00 UTC"
  # In-app calls (src/app/api/cron/calls-sweep/route.ts, 2026-10-21): every minute, ends calls nobody is touching any more
  # (ringing past 45 s, a side silent for 45 s, past the 2 h cap) and, with the switch OFF, every live call. Writes only
  # the call rows, their thread records and missed-call bells; nothing depends on it for correctness (the routes check
  # freshness in SQL). Answers {ended:0, tables:false} until scripts/calls-ddl.mjs has run on the database. POLICY, not
  # SAFE: enabled by hand AFTER the deploy that ships the route — otherwise 1,440 failing (404) runs a day until then:
  # `systemctl enable --now eno-cron-calls-sweep.timer`. ⛔ Calls cannot be switched ON without it: each run stamps
  # call_config.swept_at, and both writers of the switch refuse any mode but 'off' unless that is under 5 minutes old.
  [calls-sweep]="*-*-* *:*:00 UTC"
  # eno Classroom (src/app/api/cron/classroom-sweep/route.ts, 2026-10-25): every 5 minutes — ends abandoned sessions (and,
  # with the switch read as OFF, every live one), fails stale scores, builds the reports nobody built, expires invites and
  # erases removed seats past their 90 days. Answers {tables:false} until scripts/classroom-ddl.mjs has run. POLICY, not
  # SAFE: enabled by hand AFTER the deploy that ships the route (`systemctl enable --now eno-cron-classroom-sweep.timer`).
  # ⛔ The classroom cannot be switched ON without it: each run stamps classroom_config.swept_at, and the switch's writers
  # refuse any mode but 'off' unless that is fresh (src/lib/classroom/config.ts SWEEP_FRESH_S).
  [classroom-sweep]="*-*-* *:00/5:20 UTC"
  # The listing photo sweep (owner, 2026-11-15 — src/app/api/cron/listing-photos/route.ts): hourly at :20 — the queue, what
  # changed, and the weekly walk. POLICY: a real run holds and strips listings and bells their sellers. Enabled by hand once
  # the owner has read the dry-run counts; until PHOTO_RULES_WRITE=1 is in the container every run is a dry run anyway.
  [listing-photos]="*-*-* *:20:00 UTC"
  # Paid ads (owner 2026-11-23 — src/app/api/cron/ads-reconcile/route.ts): every 10 minutes, settles or closes ads whose x402
  # payment outcome was lost. Does nothing until X402_PAY_TO is in the container. Enabled by hand AFTER the deploy that ships
  # the route and scripts/listing-ad-ddl.mjs (`systemctl enable --now eno-cron-ads-reconcile.timer`).
  [ads-reconcile]="*-*-* *:00/10:40 UTC"
  # eno Trading's green-coffee prices from the supplier's Notion sheet, +10% (owner 2026-11-30 — src/lib/coffee-sync.ts,
  # src/app/api/cron/coffee-prices/route.ts): 01:05 and 08:05 UTC = 08:05 and 15:05 ICT — the morning puts the day's sheet
  # price on the site, the afternoon catches a sheet updated after 08:05 (a run that finds nothing new writes nothing). Reaches OUT to vietthienb2b.notion.site once; writes only the 16 pinned lots' prices, through the app's edit
  # path (PriceChange rows for the price chart, the price-drop pipeline — a drop can bell and push the lot's savers). A sheet
  # that does not load or does not parse changes nothing (502). POLICY: enabled by hand after the deploy that ships the
  # route, once `?dry=1` has been read (`systemctl enable --now eno-cron-coffee-prices.timer`).
  [coffee-prices]="*-*-* 01,08:05:00 UTC"
)
# ⚠️ affiliate-prices reaches OUT to api.accesstrade.vn and can run for minutes. It writes only price/affiliateUrl
# on imported rows and emails nobody — never on a hidden row (prices land on active|sold, restores take sold only).
# It sat in SAFE until the 2026-10-13 AccessTrade removal; it is POLICY now (see POLICY below).
# It NO-OPS with `{skipped:"no_key"}` until ACCESSTRADE_KEY is present in the container env. eno-cron.sh allows 900s.
# Enabled now: they only touch this box's own data.
# ⚠️ partner-stock reaches OUT to thirteen third-party shops and can run for many minutes. Safe to
# enable for the same reasons as affiliate-prices, plus one of its own: it NEVER creates a listing
# and never fetches an image, so the worst a bad night can do is move price/availability on rows a
# human already imported. It no-ops per shop with `{skipped:"no_storefront"}` until that shop's
# catalogue has been imported, so installing it before the import lands is harmless.
# ⛔ AND IT DECLINES TO RETIRE ANYTHING ON AN INCOMPLETE FETCH — see MIN_ROWS_TO_RECONCILE in the
# route. A shop whose host has a bad minute reports `reconcileSkipped`, not a sold-out catalogue.
# ⚠️ indexnow reaches OUT to www.bing.com with at most a few hundred URLs, twice a day, and only once a
# key is set. It writes only its own kv rows (indexnow:*). A guard trip exits non-zero on purpose (409):
# the unit then shows in `systemctl --failed` until the hold re-baselines or someone runs ?rebaseline=1.
# ⚠️ listing-tombstone-retention is SAFE to enable now because it cannot act before a year is up: no listing
# tombstone existed before 2026-10-01 (measured that day: 0 rows with status 'removed', 0 listing.removed
# audit rows), so nothing can be past its retention before 2027-10-02. It is enabled now precisely so
# that date does not depend on anyone remembering it. Until then every run is a 200 with {scrubbed:0}.
# ⚠️ teacher-draft-retention is SAFE to enable at once: it deletes only TeacherDraft rows untouched for 90 days — the
# table reaches production empty, so for 90 days it cannot delete anything.
# ⚠️ school-proof-retention is SAFE to enable at once: the proof and review tables reach production EMPTY (the
# importer loads only the directory), so its first run has nothing to act on, and every later run applies exactly what each teacher agreed to when submitting a proof —
# the LinkedIn link erased 30 days after the check, an undecided proof closed at 60, a review without a live proof
# deleted 60 days on (the proof step says so).
# ⚠️ apple-revocations is SAFE to enable: it reaches OUT to appleid.apple.com only for tokens of accounts that no
# longer exist — queued by an erasure, or left active by a sign-in that raced one and confirmed gone by auth.users or
# GoTrue's admin API — plus two probes a day; writes only its own table, emails nobody, and answers 200
# {probe:'unconfigured'} touching nothing until the APPLE_SIWA_* values are in the container env — and, enabled before
# scripts/apple-siwa-ddl.mjs has run, 200 {skipped:'no_table'} (a logged warning) while still unconfigured. So a full
# run of this installer may enable it before I11, harmlessly. Once APPLE_SIWA_* is in the env a missing table is RED
# (every Apple sign-in would keep no token) — that is the DDL step (I2) left undone, and the unit says so.
# ⚠️ licence-holds is SAFE to enable (owner, 2026-10-14 — SAFE, so any full re-run of this installer enables it; the
# alternative was POLICY): it only UNPUBLISHES, and only what the published rule already forbids — a non-desk e-Visa or
# Legal & permits listing live without eno's licence check (/prohibited, Quy chế Article 5). It emails nobody, writes one
# compliance_audit row per listing it pulls, is idempotent (a second run finds nothing), and REFUSES rather than guesses,
# leaving the unit FAILED for someone to read: an unresolved desk (500 desk_unresolved — eno's own e-Visa rows would
# otherwise read as anyone's; writes nothing); an unresolved grandfather inside its window (500 grandfather_unresolved —
# the rows of the storefronts it names stay live); more than 50 rows whose STAMP no longer matches (500, refused
# mass_pull — those stay live). ⚠️ The last two still pull every OTHER unchecked row: a listing that never carried a
# stamp is never kept public by a refusal. One edition is enough: the database is shared.
# ⚠️ identity-reconcile is SAFE to enable (owner, 2026-10-15 — SAFE, so any full re-run enables it): it applies only
# what the decided rule already says — the verification cache follows the identity rows, and a LIVE verified identity
# is +10 in trust, gone on expiry or revocation — through the same recomputeVerification every KYC decision runs. It
# is idempotent (a profile in sync costs its reads), emails nobody, and touches only accounts that have an identity row
# (2–3 on 2026-10-15). ⚠️ NOT SILENT, which is why 09:05 ICT: a score that crosses a ladder line moves the
# enforcement state, and syncEnforcement sends that transition's bell + web push (losing the +10 can take a seller
# under 60, the restricted tier). It purges a teacher's pages (shared invalidations) and a failed recompute leaves the
# unit FAILED (500 partial_failure) for someone to read. Installed before the deploy, its unit fails (the route 404s)
# until the deploy lands, harmlessly. One edition is enough: the database is shared.
# ⚠️ identity-marks is SAFE to enable (review, 2026-10-16 — SAFE, so any full re-run enables it): it rewrites only the
# teacher card's display cache (Listing.identityMarkNotice, through its one writer, src/lib/teachers/identity-mark-card.ts)
# to what the live identity, the teacher's own hide and their name already say, and purges those teachers' pages. It is
# idempotent, emails and notifies nobody, and touches only teachers who hold an identity row, whose card carries the
# tick, or who hid it in the last 7 days (a handful). So,
# unlike identity-reconcile, it IS replayed at boot when missed (the default Persistent=true): a sync and a purge are
# silent at any hour. Installed before the deploy, its unit fails (the route 404s) until the deploy lands, harmlessly. One
# edition is enough: the database and the ISR invalidations are shared.
# ⚠️ secondhand-showcase is SAFE (owner, 2026-10-17 — "have a 2nd hand run weekly"): it reaches OUT to the ~17 partner
# shops (honest user-agent, one request per host per 1.2 s) and writes only their OWNERLESS storefronts' second-hand rows —
# `sold` on per-row evidence the shop no longer sells one, a price inside ±50%, and a restore of a row the 2026-10-16 cap
# hid (untouched since, verified, clear, screened, proven on sale) while the storefront has fewer than five live. It emails
# nobody; a dry run is ?dryRun=1. A broken read retires nothing (unknown keeps its slot), half the showcase at once is
# refused (500 mass_retire), and every write is in the response, kept under /var/lib/eno/cron-journals (rollback:
# scripts/secondhand-showcase.ts --rollback <file>). Installed before the deploy, its unit fails (404) until it lands.
SAFE=(visa-retention storage-tombstones price-stats video-gc warm-translations secondhand-showcase indexnow listing-tombstone-retention school-proof-retention apple-revocations teacher-draft-retention licence-holds identity-reconcile identity-marks)
# Installed, NOT enabled: these send email to real people. They are enabled at cutover, by the line printed at the end.
EMAIL=(daily-reminders saved-search-alerts digest-daily)
# ⛔ STARTED BY HAND, NEVER ON A SCHEDULE: a SERVICE and NO TIMER (gate review, 2026-10-08 — codex + Opus). The teacher
# job-match emails go out only after the owner approved that day's plan (/teachers starts the service). Their timer used to
# sit in EMAIL, installed and disabled — one pasted cutover line (or a `systemctl enable 'eno-cron-*.timer'`) away from a
# 10:30 ICT send with no approved plan behind it. Now there is no timer to enable: every run that writes the unit disables
# and REMOVES a timer an older run left. Never give a MANUAL job a timer, and never add it to the cutover line.
MANUAL=(teacher-match-emails)
# `in_list <x> <list…>` — a loop, not `printf | grep -q`: under pipefail grep's early exit can SIGPIPE printf and read as "no".
in_list(){ local x=$1 j; shift; for j in "$@"; do [ "$j" = "$x" ] && return 0; done; return 1; }
# Installed, NOT enabled: the FIRST run acts on a policy nobody has acted on yet — every decided
# business-verification case older than 30 days loses its registration scans, approved sellers
# included (VERIFICATION_DOC_RETENTION_MS). Enable it once that retention is confirmed:
#   systemctl enable --now eno-cron-business-verification-retention.timer
# school-awards too (diff review): closing a Teachers' Choice year FREEZES public awards for good, so by default a
# moderator closes it (admin → Schools → Directory → "Close {year}") after looking at it. Enable this only to make
# that automatic:   systemctl enable --now eno-cron-school-awards.timer
# teacher-message-emails (2026-10-12) emails teachers when schools message them. POLICY, not EMAIL (Opus, plan review):
# every full re-run DISABLES the EMAIL timers, which would silently stop an email the owner asked for; a re-run never
# touches a POLICY timer. Enable it once, after scripts/teachers-ddl.mjs ran on production and `?dryRun=1` looks right:
#   systemctl enable --now eno-cron-teacher-message-emails.timer
# reply-reminders (2026-12-22): POLICY — it emails real people; enable after its dry run and the owner's yes:
#   systemctl enable --now eno-cron-reply-reminders.timer
# affiliate-prices (2026-10-13): POLICY since the AccessTrade removal — every AccessTrade row is hidden and no campaign
# maps to a storefront, so there is nothing to refresh; a SAFE job would be re-enabled by every installer re-run. Enable
# it only if the owner brings AccessTrade back (map the campaign in affiliate-price-refresh.ts and set the env first):
#   systemctl enable --now eno-cron-affiliate-prices.timer
# ✅ 2026-11-14 the owner brought the two used shelves back (cellphones_cps, dienthoaivui — mapped again). It stays
# POLICY so a re-run never changes it; enable it by hand after ACCESSTRADE_CAMPAIGNS is in the env and
# scripts/restore-accesstrade-used.ts has run.
# partner-stock (2026-10-17): POLICY while the owner's five-per-shop second-hand showcase stands — its restock of sold rows
# would push shops past five, and the route answers {skipped} without ?force=1 anyway. Enable only after the cap is lifted.
# teacher-job-dms + job-dms-invite (2026-10-20): POLICY — they message teachers; enable each by hand after its dry run:
#   systemctl enable --now eno-cron-teacher-job-dms.timer eno-cron-job-dms-invite.timer
# listing-photos (2026-11-15): POLICY — it holds listings and bells sellers; enable it after the dry runs:
#   systemctl enable --now eno-cron-listing-photos.timer
# trustpilot-invite (2026-11-17): POLICY — it bells real accounts; enable after its dry run:
#   systemctl enable --now eno-cron-trustpilot-invite.timer
# teacher-schools-ask (2026-11-20): POLICY — it messages and emails real teachers; enable after its dry run:
#   systemctl enable --now eno-cron-teacher-schools-ask.timer
# haga-sync (2026-12-17): POLICY — it CREATES listings on HAGA's storefront and marks devices sold; enable after its dry run
# (curl the route with ?dryRun=1 as eno-cron.sh does) reads right:   systemctl enable --now eno-cron-haga-sync.timer
POLICY=(dead-stock coffee-prices business-verification-retention school-awards teacher-message-emails reply-reminders affiliate-prices affiliate-crawl new-apple partner-stock teacher-job-dms job-dms-invite calls-sweep classroom-sweep listing-photos trustpilot-invite teacher-schools-ask haga-sync)

# ⚠️ ONE JOB ONLY: `ENO_CRON_ONLY=<job> bash install-cron-timers.sh` writes, reloads and enables just
# that job's units (if it is in SAFE) and leaves every other unit as it is. A full re-run DISABLES the
# EMAIL timers (the loop at the end), which is right before cutover and wrong on a box whose email
# crons an operator has since enabled. Adding one new job must not switch the digests off.
ONLY="${ENO_CRON_ONLY:-}"
if [ -n "$ONLY" ] && [ -z "${SCHED[$ONLY]:-}" ]; then echo "ENO_CRON_ONLY=$ONLY: no such job" >&2; exit 1; fi

install -d -m 0755 /opt/eno/bin
# ⛔ A NEW FILE, THEN A RENAME: a timer may be running the old one, and bash reads a script on from where it was, so writing into it
# makes that run go on in the middle of the new text. The temporary file is in the same folder, so the rename is one step.
NEW=$(mktemp /opt/eno/bin/.eno-cron.sh.XXXXXX)
trap 'rm -f "$NEW"' EXIT
cat > "$NEW" <<'RUN'
#!/usr/bin/env bash
# Call one app cron on the local instance with the app's own CRON_SECRET.
# ⚠️ Reads the secret from the RUNNING CONTAINER rather than a file, so it cannot
# drift from what the app actually validates against — which is precisely the failure
# that left every Cloud Scheduler job returning UNAUTHENTICATED for weeks.
set -euo pipefail
JOB="${1:?job name}"; HOST="${2:-eno.vn}"; PORT="${3:-3001}"; MAXT="${4:-900}"
# ⛔ The services edition is retired (2026-11-26): a unit still calling eno.forum / :3002 was installed before that and must be
# re-installed (ENO_CRON_ONLY=<job> bash install-cron-timers.sh). Refused out loud — never a silent 401 or connection refused.
if [ "$HOST" = eno.forum ] || [ "$PORT" = 3002 ]; then echo "$JOB: $HOST:$PORT is the retired services edition — re-run install-cron-timers.sh for this job"; exit 1; fi
# ⛔ ONE SERVER DOES A JOB, never both and never the other one instead: Next, on the port of the unit, or the live container of the Rust service
# for a job that eno-cron-target.sh sent there. A run that Rust cannot do FAILS; the way back is `eno-cron-target.sh off <job>`.
# A job that was never compared with Rust has none of this: no lock, no mark, two calls at once as ever.
RUN_DIR=${ENO_CRON_RUN_DIR:-/run/eno-cron}; RS_DIR=${ENO_RS_STATE_DIR:-/opt/eno/rs}
NAME=${JOB%%\?*}   # a call by hand may carry a query: the same job
OPEN="${RUN_DIR:?}/${NAME:?}.open"
WHO=next; TWO=
if [ -e "$RS_DIR/timers/$NAME" ] || [ -e "$RS_DIR/timers-compared/$NAME" ]; then TWO=1; fi
if [ -e "$RS_DIR/timers/$NAME" ]; then
  WHO=rust-$(awk '$1 == "active" { print $2 }' "$RS_DIR/state" 2>/dev/null || true)
  case $WHO in
    rust-a) PORT=3003;; rust-b) PORT=3013;;
    *) echo "$JOB: sent to the Rust service, but $RS_DIR/state names no live container"; exit 1;;
  esac
  echo "$JOB: by the Rust service, port $PORT"
fi
MARKED=
if [ -n "$TWO" ]; then
  mkdir -p "$RUN_DIR"
  exec 8>"$RUN_DIR/$NAME.lock"
  flock -n 8 || { echo "$JOB: another call of it is still waiting for its answer"; exit 1; }
  # The mark of a call that got no whole answer: that server may still be at work, so every other one waits an hour. The two containers of the
  # Rust service are two servers here. A call that ends well leaves the mark as it found it; one that does not begins the hour anew.
  [ -z "$(find "$OPEN" -mmin -60 2>/dev/null)" ] || MARKED=$(cat "$OPEN")
  if [ -n "$MARKED" ] && [ "$MARKED" != "$WHO" ]; then
    echo "$JOB: another server ($MARKED) began it within the hour and did not say how it ended"; exit 1
  fi
fi
# eno-vn-app always: the services container (eno-forum-app, eno.forum :3002) is not built or run since 2026-11-26 (owner —
# eno.forum is Reach), so every job calls eno.vn and validates against eno.vn's CRON_SECRET.
S=$(docker exec eno-vn-app printenv CRON_SECRET)
[ -n "$S" ] || { echo "no CRON_SECRET in the container"; exit 1; }
# Last run's answer gone first: a call that never answers must not leave last week's to be read (or kept) as this one's.
rm -f /tmp/eno-cron-$JOB.out
# ⚠️ `|| rc=$?`: under `set -e` a curl that gives up (exit 28 at MAXT) would end the script on this line, before the echo
# and the keep below. Its exit code is kept: a 200 whose body was cut off (exit 18/56) fails the unit like a non-200.
rc=0
# ⛔ THE SECRET NEVER GOES ON THE COMMAND LINE (security review 2026-10-22, item 26). `-H "Authorization: Bearer $S"` put
# CRON_SECRET in curl's argv for up to MAXT seconds — readable by ANY local process in /proc/<pid>/cmdline (cloudflared, an
# nginx worker), and enough to call every /api/cron/* route. curl reads the header from a config on stdin instead, the way
# eno-edge-nightly-purge.sh already does. A here-string, not a pipe: no writer process, so `pipefail` can never turn a
# SIGPIPE into the run's exit code. `\` and `"` are escaped for curl's config quoting.
S_ESC=${S//\\/\\\\}; S_ESC=${S_ESC//\"/\\\"}
[ -z "$MARKED" ] || cp -p "$OPEN" "$OPEN.before"
[ -z "$TWO" ] || { echo "$WHO" > "$OPEN.new"; mv -f "$OPEN.new" "$OPEN"; }
code=$(curl -s --config - -o /tmp/eno-cron-$JOB.out -w '%{http_code}' --max-time "$MAXT" \
        -H "Host: $HOST" "http://127.0.0.1:$PORT/api/cron/$JOB" <<<"header = \"Authorization: Bearer ${S_ESC}\"") || rc=$?
# 7: nobody took the call, so nothing began.
case $TWO:$rc in 1:0|1:7)
  if [ -n "$MARKED" ]; then mv -f "$OPEN.before" "$OPEN"; else rm -f "${RUN_DIR:?}/${NAME:?}.open"; fi;;
esac
echo "$JOB -> ${code:-000} (curl $rc) $(head -c 200 /tmp/eno-cron-$JOB.out 2>/dev/null)"
# A job whose answer is its journal (secondhand-showcase: every write with its prior state, what a rollback replays) sets
# ENO_CRON_KEEP_DIR in its unit, and every run's answer is kept there for 180 days — /tmp is overwritten by the next run.
# (A cut-short answer is kept as far as it got; the job's container log has each landed write — its route says how.)
if [ -n "${ENO_CRON_KEEP_DIR:-}" ]; then
  install -d -m 0750 "$ENO_CRON_KEEP_DIR"
  [ -f /tmp/eno-cron-$JOB.out ] && cp /tmp/eno-cron-$JOB.out "$ENO_CRON_KEEP_DIR/$JOB-$(date -u +%Y%m%dT%H%M%SZ)-${code:-000}.json"
  find "$ENO_CRON_KEEP_DIR" -name "$JOB-*.json" -mtime +180 -delete
fi
# ⛔ NON-ZERO ON A NON-200 OR A CURL ERROR, so `systemctl list-units --failed` and the journal show it.
# A cron that logs a failure as success is the silent failure this whole exercise exists
# to remove.
[ "$code" = "200" ] && [ "$rc" = 0 ]
RUN
chmod 0755 "$NEW"
mv -f "$NEW" /opt/eno/bin/eno-cron.sh
trap - EXIT

for job in "${!SCHED[@]}"; do
  [ -n "$ONLY" ] && [ "$job" != "$ONLY" ] && continue
  # ⛔ NO SECOND CALL TO eno.forum:3002 ANY MORE (2026-11-26, owner: the services edition is not built; eno.forum is Reach).
  # affiliate-prices, affiliate-crawl and new-apple each had an `ExecStart=-… eno.forum 3002` line whose only purpose was
  # flushing the services container's ISR cache, and storage-tombstones ran on :3002 alone. All four now run once, on eno.vn
  # :3001 — storage-tombstones is a `.svc.` route the marketplace compiles in (MARKETPLACE_HOSTS_SERVICES; measured answering
  # 200 there on 2026-11-26), like visa-retention. Units are rewritten only for the jobs this run installs, so the box
  # needs `ENO_CRON_ONLY=<job>` for each of those four once.
  EXTRA=""
  [ "$job" = affiliate-crawl ] && EXTRA='TimeoutStartSec=3600'
  [ "$job" = new-apple ] && EXTRA='TimeoutStartSec=1800'
  TARGET="$HOST_HEADER $PORT"
  # ⚠️ affiliate-crawl reads on eno.vn with a 2,700 s curl (eno-cron.sh's 4th argument), under the unit timeout above: a
  # oneshot unit has none by default, and nothing may cut the read before its own deadline. new-apple the same way.
  [ "$job" = affiliate-crawl ] && TARGET="eno.vn 3001 2700"
  [ "$job" = new-apple ] && TARGET="eno.vn 3001 1200"
  # ⚠️ indexnow is eno.vn's ONLY, whatever host this installer was run for: the route 404s on the
  # services edition, and IndexNow is told about https://eno.vn URLs only.
  [ "$job" = indexnow ] && TARGET="eno.vn 3001"
  # ⚠️ apple-revocations runs ONCE, on eno.vn, whatever host this installer was run for: the token table is in the
  # shared database, so a second edition's run would only repeat the probes against Apple.
  [ "$job" = apple-revocations ] && TARGET="eno.vn 3001"
  # ⚠️ teacher-message-emails sends from eno.vn ONLY (teachers live there, and both editions share the database): the
  # route answers {skipped:'marketplace_only'} on eno.forum, and the unit never calls it there.
  [ "$job" = teacher-message-emails ] && TARGET="eno.vn 3001"
  [ "$job" = reply-reminders ] && TARGET="eno.vn 3001"
  # ⚠️ The teacher job DMs too — teachers are eno.vn's; both routes answer {skipped:'marketplace_only'} on eno.forum.
  [ "$job" = teacher-job-dms ] && TARGET="eno.vn 3001"
  [ "$job" = job-dms-invite ] && TARGET="eno.vn 3001"
  # ⚠️ trustpilot-invite too: one sender, eno.vn (the route answers {skipped:'marketplace_only'} on eno.forum).
  [ "$job" = trustpilot-invite ] && TARGET="eno.vn 3001"
  # ⚠️ teacher-schools-ask too: teachers are eno.vn's (the route answers {skipped:'marketplace_only'} on eno.forum).
  [ "$job" = teacher-schools-ask ] && TARGET="eno.vn 3001"
  # ⚠️ licence-holds runs ONCE, on eno.vn, whatever host this installer was run for: the listings and the ISR
  # invalidations are in the shared database, so a pull there is a pull on both sites; a second run would find nothing.
  [ "$job" = licence-holds ] && TARGET="eno.vn 3001"
  # ⚠️ identity-reconcile runs ONCE, on eno.vn, whatever host this installer was run for: the identity rows, the trust
  # columns and the ISR invalidations are all in the shared database — a second run on eno.forum would find nothing.
  [ "$job" = identity-reconcile ] && TARGET="eno.vn 3001"
  # ⚠️ identity-marks too: the card caches and the ISR invalidations are in the shared database — once, on eno.vn.
  [ "$job" = identity-marks ] && TARGET="eno.vn 3001"
  # ⚠️ calls-sweep runs ONCE, on eno.vn: the call rows are in the shared database, so one minute-timer covers both sites.
  [ "$job" = calls-sweep ] && TARGET="eno.vn 3001"
  # ⚠️ classroom-sweep too: the classroom is eno.vn's and its rows are in the shared database — once, on eno.vn.
  [ "$job" = classroom-sweep ] && TARGET="eno.vn 3001"
  # ⚠️ listing-photos runs ONCE, on eno.vn (the route answers {skipped:'marketplace_only'} on eno.forum), with a 900 s curl:
  # the route's own maxDuration (it stops starting passes at 780 s).
  [ "$job" = listing-photos ] && TARGET="eno.vn 3001 900"
  # ⚠️ secondhand-showcase runs ONCE, on eno.vn (the listings and the ISR invalidations are shared), with a 30-minute curl
  # (eno-cron.sh's 4th argument) — it reads ~17 shops politely — and its answer, the run's journal, kept for a rollback.
  # TimeoutStartSec spelled out (a oneshot unit has none by default) so nothing cuts the curl before its own 1800 s.
  [ "$job" = secondhand-showcase ] && { TARGET="eno.vn 3001 1800"; EXTRA=$'Environment=ENO_CRON_KEEP_DIR=/var/lib/eno/cron-journals\nTimeoutStartSec=2400'; }
  [ "$job" = haga-sync ] && { TARGET="eno.vn 3001 900"; EXTRA='Environment=ENO_CRON_KEEP_DIR=/var/lib/eno/cron-journals'; }
  cat > "/etc/systemd/system/eno-cron-$job.service" <<UNIT
[Unit]
Description=eno cron: $job
After=docker.service
[Service]
Type=oneshot
ExecStart=/opt/eno/bin/eno-cron.sh $job $TARGET
# Item 26: the answer file is no longer a predictable path in the SHARED /tmp, and what the run writes is owner-only.
# (The first 200 characters of each answer still reach the journal; a job with a keep directory still keeps its copy.)
PrivateTmp=yes
UMask=0077
$EXTRA
UNIT
  if in_list "$job" "${MANUAL[@]}"; then
    # ⛔ NO TIMER (MANUAL above): stop and disable one an older run left, then delete its file — the daemon-reload below
    # forgets it, and `systemctl enable` then has nothing to enable.
    systemctl disable --now "eno-cron-$job.timer" >/dev/null 2>&1 || true
    rm -f "/etc/systemd/system/eno-cron-$job.timer"
    continue
  fi
  # Every timer is spread over two minutes and coalesced to the minute (systemd's own default) — except licence-holds, which
  # must fire ON 00:00 ICT, when the grandfather ends: no spread, one-second accuracy (commit gate, 2026-10-14).
  DELAY=120; ACCURACY=1min; PERSIST=true
  [ "$job" = licence-holds ] && { DELAY=0; ACCURACY=1s; }
  # ⚠️ identity-reconcile is NOT replayed at boot (commit review, 2026-10-15): it runs at 09:05 ICT so the enforcement bell
  # or push a lost +10 can trigger lands in the day, and Persistent=true would fire a missed run the moment the box
  # boots, whatever the hour. Nothing is lost — the next 09:05 run reconciles every identity holder again (idempotent).
  # identity-marks keeps the default (replayed at boot): it sends nothing, and a lapse it missed should go at once.
  [ "$job" = identity-reconcile ] && PERSIST=false
  cat > "/etc/systemd/system/eno-cron-$job.timer" <<UNIT
[Unit]
Description=eno cron timer: $job (${SCHED[$job]})
[Timer]
OnCalendar=${SCHED[$job]}
Persistent=$PERSIST
RandomizedDelaySec=$DELAY
AccuracySec=$ACCURACY
[Install]
WantedBy=timers.target
UNIT
done
systemctl daemon-reload
if [ -n "$ONLY" ]; then
  if in_list "$ONLY" "${MANUAL[@]}"; then
    echo "  installed eno-cron-$ONLY.service — NO timer: started by hand only (the /teachers send), never on a schedule"
    exit 0
  fi
  if in_list "$ONLY" "${SAFE[@]}"; then
    # A clear yes or no: a one-job install is where the operator expects one (opus, diff review).
    if systemctl enable --now "eno-cron-$ONLY.timer"; then echo "  enabled  eno-cron-$ONLY.timer"
    else echo "  FAILED to enable eno-cron-$ONLY.timer" >&2; exit 1; fi
  else
    echo "  installed, NOT enabled eno-cron-$ONLY.timer (not in SAFE — enable it by hand when intended)"
  fi
  exit 0
fi
for j in "${SAFE[@]}"; do systemctl enable --now "eno-cron-$j.timer" >/dev/null 2>&1 && echo "  enabled  eno-cron-$j.timer"; done
# ⚠️ Units for POLICY jobs are written by the SCHED loop above like every other job — only the
# enable is left to the operator, and this line is how they learn that (and how POLICY is consumed).
# ⚠️ STATED FROM systemd, NOT ASSUMED: a re-run of this installer neither enables nor disables a
# POLICY unit (that decision is the operator's and must survive re-installs), so the line reports
# whatever state the unit is actually in.
for j in "${POLICY[@]}"; do
  if systemctl is-enabled --quiet "eno-cron-$j.timer" 2>/dev/null; then echo "  enabled  eno-cron-$j.timer (policy — enabled by an operator earlier)"
  else echo "  installed, NOT enabled (policy) eno-cron-$j.timer — when confirmed: systemctl enable --now eno-cron-$j.timer"; fi
done
for j in "${EMAIL[@]}"; do systemctl disable "eno-cron-$j.timer" >/dev/null 2>&1 || true; echo "  installed (DISABLED, sends email) eno-cron-$j.timer"; done
for j in "${MANUAL[@]}"; do echo "  installed (NO timer — started by hand only, never at cutover) eno-cron-$j.service"; done
echo
# EMAIL only — never a MANUAL job (src/lib/cron-installer.test.ts runs this line and holds it to that).
echo "At cutover, enable the email crons:"
echo "  for j in ${EMAIL[*]}; do systemctl enable --now eno-cron-\$j.timer; done"
