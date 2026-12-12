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
- **Withdrawal is complete for a signed-in person.** The revoke is sent with or without a tab-session id; the server deletes the tab's
  session (when an id is sent) and every session tied to the signed-in profile (`purgeProfileSessions`). A session with no recorded action
  has no link to a person or browser: the tab id lives only in that tab's sessionStorage and no cookie, IP, user agent or device id is
  stored, so such a session cannot be found from another tab and is removed only by the tab's own revoke or by the 28-week retention.

## Rental-journey export schema 1.1.0 (commit gate round 2)
Small cells are folded PER WEEK, never across the requested window (a window-wide bucket changes with `from`/`to`, so two overlapping
windows could be differenced to isolate one small cell). Additive minor change: `otherByWeek` (one bucket per week that had small cells,
each with its own `week` and `mergedCells`) and `withheldWeeks` (weeks whose small cells cannot be combined safely). The v1.0 window-wide
`other` stays in the shape and is always `null`. A reader that knows only 1.0 keeps working and shows no small-cell line.

## Release controls (both default OFF; set at build time)
- `NEXT_PUBLIC_SELLER_PRICE_HANDOFF=1`: the "price it and post" panel on the used-item asking-price tool, and the /post hand-off read and notice.
- `NEXT_PUBLIC_RENT_CHECK_JOURNEY=1`: on /hcmc-rent-check the budget field, journey panel, saved requirement, stock probe and state URLs (noindex on a state).
