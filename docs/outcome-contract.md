# Outcome contract v1 (marketplace)

Code: `src/lib/outcome-contract.ts` (pure rules, tests in `outcome-contract.test.ts`). Change a definition there and bump
`OUTCOME_CONTRACT_VERSION`; task 08 (weekly organic cohorts) uses these functions only. Owners: Growth lead (definitions),
Marketplace owner (publish / messaging). The numbers below are proposed defaults until the owners sign off on others.

## GA4 events and their success states
| Event | Fires when (server-confirmed) | Source |
|---|---|---|
| `view_item` | a public listing page rendered and TrackView mounted | track-view.tsx |
| `search` | a settled query (2+ chars) whose results arrived | listings-explorer.tsx |
| `generate_lead` | `POST /api/conversations` 200, `created:true`, a delivered `message`, no `held` | messages/pending/page.tsx |
| `post_listing` | `POST /api/listings` 201 with `verified:true`, no `held` (public) | post-wizard.tsx |

Fixed with this contract: `generate_lead` used to fire on a thread opened without a sent message (teacher "2 until reply"
hold); `post_listing` used to fire on a row held for a licence or store-review check. A GA lead is a contact, not a
qualified conversation. Never a click, a price or a contact counts as revenue.

## Outcomes
- **First valid public listing**: one per seller, the earliest listing that became public (held, rejected, removed, draft,
  staff, test, bot, spam and retried publishes do not count; relisting never adds a second).
- **Qualified conversation**: one per buyer-listing pair. Anchor = first delivered, non-retry message. Within 7 days
  after the anchor (both ends inclusive) the seller gives a substantive reply (10+ letters/digits, or an offer action;
  not automated or system) or a qualification is confirmed. `pending` (window open) and `expired` (window closed) stay
  distinct from `qualified` and are never counted.
- **Exclusions**: self-contact, bots, staff, test accounts/hosts, rejected or removed items, retries (repeated message id
  or publish attempt key), spam.

## Attribution
First touch (`eno_attr`, 180 days) and the current session source are separate fields and are never merged.
Both exist only while analytics consent (v2 purpose `a`) was in force at the time of the outcome. The outcome itself is
still counted as an unattributed marketplace fact. Declined, unanswered and revoked behave the same; revocation applies
from the revocation time; the cookie is purged.

## Privacy
No search query, email, phone or name leaves eno.vn or joins an outcome (`redactSearchEvent`). Labels are sanitised.
Search Console and GA4 are reconciled on landing page, channel, language and market only; their differences (consent,
sampling, session definitions) stay visible and are not forced to match.

## Held first listings and consent withdrawal (commit gate round 2)
- **A first listing that was held and approved later is credited.** The listing beacon (`beaconAction('listing', id)`) now fires for every
  created listing, held or public; only the GA `post_listing` event stays tied to `verified:true`, no `held`. The cohort export judges
  "first valid public listing" from the row's state when it is read (`loadCohortInput`), so a held row yields no credit until it is public,
  and then credits the session that created it (inside the 24 h action window). Held-then-rejected rows never count. This is the
  credit-on-approval option, not an exclusion: no approval time is stored, so the session claim is taken at creation instead.
- **Withdrawal is complete for a signed-in person.** With the collection on, the revoke is sent with or without a tab-session id (in a
  build with the collection off, only by a tab that still holds an id: a consent answer must not post to a tracking endpoint that never
  recorded anything); the server deletes the tab's
  session (when an id is sent) and every session tied to the signed-in profile (`purgeProfileSessions`). A session with no recorded action
  has no link to a person or browser: the tab id lives only in that tab's sessionStorage and no cookie, IP, user agent or device id is
  stored, so such a session cannot be found from another tab and is removed only by the tab's own revoke or by the 28-week retention.

## Rental-journey export schema 1.1.0 (commit gate round 2)
Small cells are folded PER WEEK, never across the requested window (a window-wide bucket changes with `from`/`to`, so two overlapping
windows could be differenced to isolate one small cell). Additive minor change: `otherByWeek` (one bucket per week that had small cells,
each with its own `week` and `mergedCells`) and `withheldWeeks` (weeks whose small cells cannot be combined safely). The v1.0 window-wide
`other` stays in the shape and is always `null`. A reader that knows only 1.0 keeps working and shows no small-cell line.

## Release controls (all default OFF; names only, no values)
Build-time (the value is compiled into the bundle, so set it where the build reads its env and rebuild; never only on a running container):
- `NEXT_PUBLIC_SELLER_PRICE_HANDOFF=1`: the "price it and post" panel on the used-item asking-price tool, and the /post hand-off read and notice.
- `NEXT_PUBLIC_RENT_CHECK_JOURNEY=1`: on /hcmc-rent-check the budget field, journey panel, saved requirement, stock probe and state URLs (noindex on a state);
  on /hcmc-rent-index the "Check a rent" link in a district row (off, the rent check reads no state, so no page links to one).
- `NEXT_PUBLIC_OUTCOME_SESSIONS=1`: the browser side of the outcome session beacon. Off, no browser sends `/api/track/outcome`; a withdrawal is then
  sent only by a tab that still holds an id recorded while it was on (see "Switching the collection off" below).

Read by the server when its container is created (changing one means recreating the container, not only restarting it):
- `OUTCOME_SESSIONS=1`: the consent-gated session record is written (after `scripts/outcome-sessions-ddl.mjs`). A withdrawal is honoured with it off.
- `RENTAL_JOURNEY_EVENTS=1`: the rental-journey events are written (after `scripts/rental-journey-ddl.mjs`; needs the outcome session record).
- `REACH_OUTCOMES_EXPORT=1` with `REACH_OUTCOMES_TOKEN` (32+ characters): `/api/reach/outcomes` and `/api/reach/rental-journey` answer; otherwise 404.
  `REACH_OUTCOMES_MIN_CELL` sets the smallest cell that is published.
- `REACH_LISTING_CHANNELS_EXPORT=1` (same token): `/api/reach/listing-channels` answers; otherwise 404.
- `RENT_REFERENCE_ASSET=1`: the dated comparison on /hcmc-rent-index, once a person has approved a revision (after `scripts/rent-reference-ddl.mjs`).
  `RENT_REFERENCE_STALE_DAYS` (default 45) sets when the stale warning shows.

The three DDL scripts are additive and idempotent, are not Prisma migrations and are not run by the deploy: run each one before its own flag, in the
order outcome sessions, rental journey, rent reference. Expired outcome sessions (28 weeks) are purged by the daily retention cron.

### Switching the collection off
- **Server flag only (`OUTCOME_SESSIONS` off, the container RECREATED so it reads the changed env file; a plain restart keeps the old
  environment):** every write stops; browsers built with the flag keep sending withdrawals and the
  server keeps honouring them. This is the way to pause.
- **Browser flag off as well** (a rebuild without it, or an IMAGE ROLLBACK to a build made without it, since each image carries the value it
  was built with): those requests stop too. A signed-in person's withdrawal in a new tab then no longer reaches the server. ⛔ So this step
  is never done alone: in the same change, decide what happens to the sessions already recorded, and do it. Either delete them at once
  with `DELETE FROM outcome_session` (it cascades to the actions and the rental-journey events), which is the default when the collection
  is not coming back within days, or record that they are left to the 28-week purge (the daily retention cron runs with the flags off).
  The decision is the owner's.
- **Order, when deleting:** first `OUTCOME_SESSIONS` off and the container recreated, then check that nothing is written any more (the
  `outcome_session` row count stands still), then the `DELETE`, then count once more. Tabs that still run a bundle built with the flag keep
  posting until they reload, and with the server flag still on they would write the rows back.
- **An automatic restore counts.** `eno-deploy.sh` puts the previous image back when its health check fails. If that happens on a deploy
  that switches the browser flag on, sessions may have been recorded for a few minutes by an image that is no longer serving: treat it
  as the rollback above (server flag off, then decide).
