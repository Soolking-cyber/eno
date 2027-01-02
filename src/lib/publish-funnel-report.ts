// Turning the raw publish_funnel counters into the numbers the admin page shows.
// PURE — no React, no database — so the arithmetic that a human will act on is unit-tested
// rather than eyeballed. src/app/[lang]/admin/funnel/page.tsx is the renderer.

import { MISSING_FIELD_PREFIX } from '@/lib/publish-funnel-codes'

/** One grouped row as the page's SQL returns it. */
export type PublishFunnelRow = { outcome: string; total: number }

export type PublishFunnelReport = {
  attempts: number
  published: number
  refused: number
  /** Whole-percent share of attempts that became a live listing. */
  successRate: number
  /** Refusal reasons, biggest first, each with its share OF REFUSALS. */
  reasons: { outcome: string; total: number; share: number }[]
  /**
   * Which fields the `client_missing_fields` taps lacked (the `missing_field:<key>` rows, recorded since 2026-11-30), biggest
   * first, each with its share OF THOSE TAPS. One tap can lack several fields, so the shares can add up past 100. Older taps
   * carry no breakdown, so over a window that starts before then the counts sum to less than the taps.
   */
  missingFields: { field: string; total: number; share: number }[]
  /**
   * Taps while fields were still empty (`client_missing_fields`), OUT of attempts and refusals (2027-01-02). The button does not say
   * Publish then: since 2026-11-05 it names the next step ("Set a price") and the tap goes there. Counted as refusals they were the
   * biggest line on the page and read as a broken Publish: 80 of 309 taps in December.
   */
  stepTaps: number
}

/**
 * ⚠️ SHARE IS OF REFUSALS, NOT OF ATTEMPTS, and the distinction is the whole point of the
 * table. "photos_min is 60% of refusals" tells you which rule to go and look at; "photos_min
 * is 6% of attempts" buries it next to a healthy success rate. The success rate above is the
 * number that is a share of attempts, and it is labelled as such on the page.
 */
export function summarisePublishFunnel(rows: readonly PublishFunnelRow[]): PublishFunnelReport {
  // Defensive: the counter is written by a fail-open path, so a malformed or negative row is
  // possible in principle and must not produce NaN on an operator's screen.
  const clean = rows
    .filter((r) => typeof r.outcome === 'string' && r.outcome.length > 0)
    .map((r) => ({ outcome: r.outcome, total: Number.isFinite(r.total) && r.total > 0 ? Math.trunc(r.total) : 0 }))
    .filter((r) => r.total > 0)

  // The missing-field rows are a breakdown of ONE refusal, never taps of their own: kept out of every total.
  const breakdown = clean.filter((r) => r.outcome.startsWith(MISSING_FIELD_PREFIX))
  const taps = clean.filter((r) => !r.outcome.startsWith(MISSING_FIELD_PREFIX))
  const published = taps.find((r) => r.outcome === 'published')?.total ?? 0
  const refusals = taps.filter((r) => r.outcome !== 'published' && r.outcome !== 'client_missing_fields')
  const missingTaps = taps.find((r) => r.outcome === 'client_missing_fields')?.total ?? 0
  const refused = refusals.reduce((sum, r) => sum + r.total, 0)
  const attempts = published + refused

  return {
    attempts,
    published,
    refused,
    successRate: attempts === 0 ? 0 : Math.round((published / attempts) * 100),
    reasons: refusals
      .slice()
      .sort((a, b) => b.total - a.total || a.outcome.localeCompare(b.outcome))
      .map((r) => ({ ...r, share: refused === 0 ? 0 : Math.round((r.total / refused) * 100) })),
    missingFields: breakdown
      .map((r) => ({ field: r.outcome.slice(MISSING_FIELD_PREFIX.length), total: r.total }))
      .sort((a, b) => b.total - a.total || a.field.localeCompare(b.field))
      .map((r) => ({ ...r, share: missingTaps === 0 ? 0 : Math.round((r.total / missingTaps) * 100) })),
    stepTaps: missingTaps,
  }
}

/** The checklist key's name on the funnel page (post-wizard.tsx's checklist, MISSING_FIELD_KEYS). */
export const MISSING_FIELD_COPY: Record<string, string> = {
  photo: 'Photos (fewer than the category needs)',
  category: 'Category',
  subcategory: 'Subcategory (a licensed aisle was guessed)',
  provider: 'Licence details (e-Visa, Legal & permits)',
  teacher: 'A teacher looking for work (sent to the teacher form)',
  title: 'Title (under 3 characters)',
  description: 'Description (under 20 characters)',
  condition: 'Condition',
  details: 'Required specifics',
  price: 'Price',
  location: 'Area',
  contact: 'Name and phone',
}

/**
 * Operator-facing wording for each outcome code. A code with no entry falls back to the raw
 * string, which is why the page also prints the code itself underneath — a new refusal reason
 * shows up as an unfamiliar label rather than disappearing.
 */
export const PUBLISH_OUTCOME_COPY: Record<string, string> = {
  rate_limited: 'Hit the posting rate limit',
  invalid_input: 'Missing or malformed required fields',
  unknown_category: 'Category did not exist',
  contact_in_text: 'Phone / email / link in the title or description',
  contact_in_name: 'Phone / email / link in the seller name',
  banned_words: 'Contained a banned word',
  photo_required: 'No photo at all',
  photos_min: 'Not enough DIFFERENT-ANGLE photos',
  duplicate_listing: 'Duplicate of a listing already live',
  account_restricted: 'Account restricted by the trust gate',
  location_required: 'No location set',
  // The listing guard (listing-guard.ts, 2026-11-22).
  price_required: 'Priced post under 1,000 đ',
  price_placeholder: 'Price read as a placeholder (Jev)',
  not_a_listing: 'An advert, not an offer (Jev)',
  listing_check_limit: 'Storefront past its day of listing checks',
  home_rental_category: 'A home for rent posted under goods (sent to Rentals)',
  category_not_postable: 'Tried to post into a form-only category (teachers)',
  teacher_profile_instead: 'A teacher posted Jobs › Teaching "looking for work" (sent to the teacher form)',
  // The job-text screen on hiring posts, both editions (job-listing.ts jobTextProblem, 2026-10-18) — one code per rule, so
  // a rule that refuses honest ads (word tests with no sense of who a phrase is about: "siêu thị thực phẩm" holds "thị thực",
  // and students "under 12 years old" read as an age cap) shows up here as its own line.
  job_residence_wording: 'Hiring post mentioned visas or residence cards',
  job_discrimination: 'Hiring post set an age, gender, race, nationality or appearance requirement',
  job_candidate_fee: 'Hiring post mentioned a fee or deposit for candidates',
  job_adult_venue: 'Hiring post mentioned karaoke, massage, nightclub or hostess work',
  // A hiring post's "Apply by" day (apply-by.ts, owner 2026-12-09).
  apply_by_required: 'Hiring post sent no apply-by date (the post form requires one)',
  apply_by_invalid: 'Hiring post’s apply-by date was not a day from tomorrow to 180 days ahead',
  // ⚠️ These four come from branches OUTSIDE publish-guard — resolve-seller.ts and the
  // enforcement gate in enforcement.ts. A reviewer's privacy challenge sent me to read every
  // remaining branch of the route, which is how they were found missing: they would have shown
  // up on the page as bare codes. (That audit also confirmed the privacy claim: every `error`
  // value in every branch is a server-authored constant. The only place user data appears is
  // `detail`, which publishOutcome deliberately never reads.)
  phone_taken: 'Phone number already claimed by another account',
  account_suspended: 'Account suspended',
  account_held: 'Account on hold',
  probation_listing_cap: 'New account hit its active-listing cap',
  released_charge_listing_cap: 'Released scam hold: hit the active-listing cap while the charge stands',
  exception: 'Server threw before it could answer',
  'Failed to create listing': 'Unhandled server error',

  // ⚠️ THE CLIENT HALF — a Publish tap that never reached the server. These are the five early
  // returns in post-wizard.tsx's submit(), and they are almost certainly the BIGGEST branch of
  // this funnel, because a form bounces people long before a request does. Labelled "Tapped
  // Publish…" so an operator can tell at a glance which side of the network a refusal happened on.
  client_missing_fields: 'Tapped the button while fields were still empty',
  client_contact_in_name: 'Tapped Publish — contact info in their seller name',
  client_contact_in_text: 'Tapped Publish — contact info in the title or description',
  client_banned_words: 'Tapped Publish — banned word in the listing',
  // ⚠️ READ THIS ONE FIRST. The form was complete and VALID and we asked for an account. A high
  // number here means the listing flow works and account creation is the wall; a low one means
  // people never get that far. Opposite problems, opposite fixes.
  client_signin_required: 'Reached Publish with a valid listing, then hit the sign-in wall',
}
