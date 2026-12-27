import { scopedListingWhere } from '@/lib/edition-scope'
import { NextRequest, NextResponse } from 'next/server'
import { checkListingOwner } from '@/lib/listing-owner'
import { getCurrentProfileId } from '@/lib/admin'
import { ACTING_ACCOUNT_HEADER, actingAccountMismatch } from '@/lib/api/acting-account'
import { db } from '@/lib/db'
import { normalizePhone } from '@/lib/phone'
import { phoneTakenByOther } from '@/lib/phone-unique'
import { updateListingCore, deleteListingCore } from '@/lib/core/listings'
import { DELETE_HOLD_COPY } from '@/lib/delete-hold-copy'
import { TEACHER_PROFILE_REFUSAL } from '@/lib/taxonomy'
import { PROVIDER_LICENCE_REFUSAL } from '@/lib/provider-licence'
import { LISTING_CHANGED_COPY } from '@/lib/licence-check-copy'
import { isJobTextBlockCode } from '@/lib/publish-guard'
import { JOB_TEXT_REFUSAL } from '@/lib/job-listing'
import { isListingGuardCode, LISTING_GUARD_REFUSAL } from '@/lib/listing-guard-copy'
import { withGoplusTenantNote } from '@/lib/goplus-listing'
import { serializeListing } from '@/lib/serialize'
import { nativeFormClient } from '@/lib/apply-by'
import { getPriceBand } from '@/lib/price-stat'
import { topSellerReviews, sameSellerListings } from '@/lib/seller-metrics'
import { apiReviewsPayload } from '@/lib/service-deal'
import { isThinImport } from '@/lib/thin-import'
import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { getTeacherPageRow } from '@/lib/teachers/page-row'
import { appTeacherListing, appTeacherProfile } from '@/lib/teachers/app-profile'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

// ⚠️ WS6 — NOT MIGRATED (whole file: GET, PATCH and DELETE all stay hand-written).
//
// GET: all four wrapper options would be empty — public, no rate limit, no body — so `route()`
// would buy nothing but a level of indirection. It also returns a Response for its
// `Cache-Control: public, s-maxage=60, stale-while-revalidate=120` header, and its 404 body is
// `{"error":"Not found"}` (capital N, a space) which is NOT an ApiErrorCode, so it could not go
// through ApiError/apiFail without a wire change. Wrapping a public GET in an auth mode would
// 401 every guest and kill the native PDP outright.
//
// PATCH/DELETE: the blocker is `checkListingOwner()`, which RESOLVES THE CALLER ITSELF
// (`getCurrentProfile()` at src/lib/listing-owner.ts:15) and then answers four different
// outcomes — 401 auth_required · 403 no_storefront · 404 not_found · 403 forbidden. Only the
// first is what `auth: 'profile'` emits, and adding that mode would call `getCurrentProfile()`
// a SECOND time: an extra Supabase `auth.getUser()` network round-trip plus an extra Profile
// read on every seller edit and delete, for zero change on the wire. That is the wrapper making
// the codebase slower, which the handler.ts preamble calls out by name. `auth: 'public'` leaves
// all four options empty, i.e. pure churn.
//
// THE UNLOCK, for whoever owns `src/lib/listing-owner.ts` (shared with confirm/ and buyers/,
// outside this cluster, so not touched here): give `checkListingOwner` an optional
// already-resolved `profileId` so a `route({ auth: 'profile' })` handler can hand its own
// caller in. That single parameter migrates six routes at once.
//
// Two further reasons no `body:` schema could be added to PATCH even if auth were solved:
// malformed JSON answers `{"error":"Invalid body"}` — not an ApiErrorCode, so it cannot be an
// `invalidBodyCode` — and `updateListingCore` returns free-form codes through `r.error`
// (`title_too_short`, `no_phone_in_listing`, `invalid_price`, `urgent_quota`) that are absent from
// the ApiErrorCode union. ⚠️ `PublishBlockedError.code` USED to belong on that list and no longer
// does: all twelve PublishBlockCodes are now union members, derived rather than exempted in
// errors.test.ts and asserted at compile time in errors.ts. The other four codes above remain
// genuinely absent, so PATCH still cannot take a schema.

// GET — public detail payload for the native iOS app (the web PDP is SSR and
// never calls this). Visibility contract matches the page exactly: only
// verified + active listings exist here — sold/hidden/held/missing all 404.
// serializeListing keeps seller.phone null; contact reveal stays auth-gated.
export async function GET(_req: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  const { id } = await params
  // findFirst, not findUnique — see the PDP. The existing null/verified/status check below already
  // turns an excluded row into the same 404 a missing one gets, so nothing downstream changes.
  const listing = await db.listing.findFirst({
    // `{ teachers: true }`: pinned to ONE id, as the page's own read is (get-listing.ts).
    where: await scopedListingWhere({ id }, { teachers: true }),
    include: { category: true, seller: { include: { owner: { select: { accountType: true, avatarUrl: true } } } } },
  })
  if (!listing || !listing.verified || listing.status !== 'active') {
    return NextResponse.json({ error: 'Not found' }, { status: 404 })
  }
  // A TEACHER is a person, not a product: the profile the page prints, and none of the product's bands, reviews or shelf.
  // ⛔ NOT CACHED, unlike the rest: a profile taken down, or a mark that lapsed, must not live on in a shared cache.
  if (listing.listingType === TEACHER_LISTING_TYPE) {
    const row = await getTeacherPageRow(id)
    if (!row) return NextResponse.json({ error: 'Not found' }, { status: 404 })
    const shown = serializeListing(listing)
    return NextResponse.json(
      { listing: appTeacherListing(shown, await appTeacherProfile(row, shown)), priceBand: null, reviews: null, sameSellerListings: [] },
      { headers: { 'Cache-Control': 'private, no-store', 'X-Robots-Tag': 'noindex' } },
    )
  }
  // Parallelize the three PDP-parity reads (all cache()-wrapped / cheap):
  //  - the market-price gauge (fail-safe null below the sample floor),
  //  - the top seller reviews (#31: avg + verified-first snippets), and
  //  - the same-seller shelf (#92: other active listings, as the page picks them).
  // Native decoders ignore unknown keys, so these are additive/back-compatible.
  const [priceBand, reviews, moreFromSeller] = await Promise.all([
    getPriceBand({
      brandSlug: listing.brandSlug,
      model: listing.model,
      categorySlug: listing.category.slug,
      subcategorySlug: listing.subcategorySlug,
      listingType: listing.listingType,
      condition: listing.condition,
      year: listing.year,
    }),
    topSellerReviews(listing.sellerId, 2, { total: listing.seller.reviewCount, avg: listing.seller.rating }),
    // The page's own shelf: the ones posted just before this one (seller-metrics.ts says why), so app and site show the same ten.
    sameSellerListings(listing.sellerId, listing.id, 10, listing.affiliateUrl || isThinImport(listing) ? null : listing.postedAt),
  ])
  // ⚠️ BRAND+MODEL BANDS ONLY. A fallback band (`basis: 'similar'`, src/lib/price-fallback.ts) is a
  // weaker, similar-items comparison, and the shipped native builds ignore unknown keys — they would
  // print it under their "Good price" / "Above typical" verdicts as if it were the same-model band.
  // A native build that renders `basis` can take it; until then it is withheld, not relabelled.
  // ⛔ `apiReviewsPayload`: a review of a seller-confirmed rental / lesson / service goes out with `verified: false` — the
  // native PDP prints "Verified buyer" for `verified` and cannot read `basis` (spec v3 A1; src/lib/service-deal.ts).
  // A GoPlus apartment opens on its tenant note (owner, 2026-12-27): the app prints this text, as the page prints the note.
  const shown = serializeListing(listing)
  shown.description = withGoplusTenantNote(listing, shown.description, 'en')
  if (shown.descriptionVi) shown.descriptionVi = withGoplusTenantNote(listing, shown.descriptionVi, 'vi')
  const res = NextResponse.json({ listing: shown, priceBand: priceBand?.basis === 'model' ? priceBand : null, reviews: apiReviewsPayload(reviews), sameSellerListings: moreFromSeller })
  res.headers.set('Cache-Control', 'public, s-maxage=60, stale-while-revalidate=120')
  return res
}

// PATCH — a seller edits their OWN listing (title/description/price/district/
// condition/images…). Category isn't editable here. auth → core → respond; the edit
// logic (validation, searchText rebuild, the licence hold, reindex) lives in the shared
// core so /api/v1's PATCH reuses it verbatim.
export async function PATCH(req: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  const { id } = await params
  const auth = await checkListingOwner(id)
  if (!auth.ok) return NextResponse.json({ error: auth.error }, { status: auth.code })

  let body: Record<string, unknown>
  try { body = await req.json() } catch { return NextResponse.json({ error: 'Invalid body' }, { status: 400 }) }

  // Contact-phone parity with CREATE (audit P2): the edit wizard's "Đổi số" sends
  // contactPhone on PATCH, but nothing applied it — the seller saw success while
  // buyers kept reaching the OLD number. Same rules as the create route: normalize,
  // refuse a number another account owns, then update the storefront.
  if (body.contactPhone !== undefined) {
    const contactPhone = normalizePhone(String(body.contactPhone || ''))
    if (contactPhone.replace(/\D/g, '').length >= 9) {
      const current = await db.seller.findUnique({ where: { id: auth.sellerId }, select: { phone: true } })
      if (current && contactPhone !== current.phone) {
        if (await phoneTakenByOther(contactPhone, auth.profileId)) {
          return NextResponse.json({ error: 'phone_taken' }, { status: 409 })
        }
        await db.seller.update({ where: { id: auth.sellerId }, data: { phone: contactPhone } })
      }
    }
  }

  // The wizard's edit must leave a hiring post with its "Apply by" day (apply-by.ts, owner 2026-12-09); the native apps' own
  // edit screens send no attributes, and are treated as API clients all the same (POST /api/listings).
  const r = await updateListingCore(id, body, { requireApplyBy: !nativeFormClient(req.headers.get('user-agent')) })
  // A move into a teacher's job-seeker post (taxonomy.ts TEACHER_SEEKING_POST, 2026-10-12) carries its bilingual sentence,
  // as POST /api/listings does; so do the two provider-licence refusals (with `detail` '<field>:<reason>' for an invalid
  // value), `listing_changed`, the 409 of an e-Visa / Legal & permits edit that raced an approval (owner, 2026-10-14), and
  // the job-text screen's refusals of a hiring post's edit (2026-10-18; `detail` '<field>:<snippet>').
  if (!r.ok) return NextResponse.json({ error: r.error, ...(r.detail ? { detail: r.detail } : {}), ...refusalMessage(r.error) }, { status: r.code })
  // `held`: the listing is waiting for eno's licence check in e-Visa or Legal & permits — moved there, a value changed, or
  // not yet approved — and is unpublished until an admin approves it. The wizard says so and goes to the dashboard.
  // `unpublished` (round 5): a store-review seat's listing that is not public after the save — never published by any
  // check (review-seat-accounts.ts); the wizard goes to the dashboard with the neutral line. Set for nobody else.
  return NextResponse.json(r.held ? { ok: true, held: true } : r.unpublished ? { ok: true, unpublished: true } : { ok: true })
}

/** The bilingual sentence a native client shows for an edit refusal it cannot word itself — none for the rest. */
function refusalMessage(code: string): { message?: { en: string; vi: string } } {
  if (code === 'teacher_profile_instead') return { message: TEACHER_PROFILE_REFUSAL }
  if (code === 'provider_licence_required' || code === 'provider_licence_invalid') return { message: PROVIDER_LICENCE_REFUSAL }
  if (code === 'listing_changed') return { message: LISTING_CHANGED_COPY }
  // The listing guard (listing-guard.ts, owner 2026-11-22): what to fix, for the native apps — as the create route.
  if (isListingGuardCode(code)) return { message: LISTING_GUARD_REFUSAL[code] }
  if (isJobTextBlockCode(code)) return { message: JOB_TEXT_REFUSAL[code] }
  return {}
}

// DELETE — a seller removes their OWN listing (a tombstone: gone for them and the public, its reports
// and conversations kept — src/lib/listing-removed.ts) — or, while the
// account or the listing is under investigation, it is HIDDEN instead (deleteListingCore):
// 200 `{ ok: true, deleted: false, hidden: true, reason, message: { en, vi } }`. The web dashboard
// words it itself (tr); `message` is for the native dashboards, which call this same route and had
// nothing to show — a held seller watched a "deleted" listing come back hidden with no reason.
// A row that vanished concurrently stays the idempotent `{ ok: true }` it always was.
//
// ⛔ FIRST: the dashboard's DELETE waits out a 5s undo window, so it names the account that tapped it
// (src/lib/api/acting-account.ts). A session that belongs to someone else → 409 account_changed, before
// the owner check. The caller is read from the locally verified JWT, and only when the header is there:
// the native dashboards send none and pay nothing.
export async function DELETE(req: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  const { id } = await params
  if (req.headers.get(ACTING_ACCOUNT_HEADER) && actingAccountMismatch(req, await getCurrentProfileId())) {
    return NextResponse.json({ error: 'account_changed' }, { status: 409 })
  }
  const auth = await checkListingOwner(id)
  if (!auth.ok) return NextResponse.json({ error: auth.error }, { status: auth.code })
  const r = await deleteListingCore(id)
  if (r.ok && !r.deleted) return NextResponse.json({ ok: true, deleted: false, hidden: true, reason: r.reason, message: DELETE_HOLD_COPY[r.reason] })
  // A refusal that is NOT "already gone" (the held delete's hide was refused) is answered as itself —
  // only a 404 is the idempotent no-op below.
  if (!r.ok && r.code !== 404) return NextResponse.json({ error: r.error }, { status: r.code })
  return NextResponse.json({ ok: true })
}
