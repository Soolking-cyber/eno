import { cardJobPay, type JobPayLabel } from './job-pay-label'
import type { Listing, Category, Seller, Prisma } from '@/generated/prisma/client'
import { listedAt } from './stale'
import { displayPriceUnit } from './price-unit'
import { isUnratedStorefront, partnerShown } from './linked-seller'
import { isCommissionLink } from './affiliate-commission'
import { isShopLinkSeller } from './eno-run-sellers'
import { categoryDescriptionFor, takesOffers } from './taxonomy'
import { NEW_LISTING_MS, type SerializedListing, type SerializedListingCard, type SerializedCategory, type CategoryColor } from './types'
import { storefrontAvatarUrl } from '@/lib/storefront-avatar'
import { IDENTITY_MARK_NOTICE_VERSION, TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { teacherProofFacts, teacherSubjectFacts } from '@/lib/teachers/card-proof'
import { storedPhotoFocusY } from '@/lib/teachers/photo-focus'
import { cardHomeFacts } from '@/lib/rental-facts'
import type { HomeFacts } from '@/lib/home-facts'

export function safeParse<T>(value: string | null, fallback: T): T {
  if (!value) return fallback
  try {
    return JSON.parse(value) as T
  } catch {
    return fallback
  }
}

// Price-drop badge normalization: the struck-through anchor is exposed ONLY while
// the badge is live — a qualifying drop within the last 3 days and an anchor still
// above the current price. Everything else serializes to null, so clients never
// have to reason about stale campaigns. Mirrors DROP.BADGE_MS in src/lib/price-drop.ts.
const DROP_BADGE_MS = 3 * 24 * 60 * 60 * 1000
function activeDropAnchor(previousPrice: number | null, priceDropAt: Date | null, price: number): number | null {
  if (previousPrice == null || !priceDropAt || previousPrice <= price) return null
  return Date.now() - priceDropAt.getTime() < DROP_BADGE_MS ? previousPrice : null
}

// MOCK DATA self-heal: older mock rows stored loremflickr image URLs, which now
// 502. Rewrite them to a stable picsum URL at serialize time so the catalog renders
// without a re-seed. No-op for real (Supabase) images. Remove with the mock data at launch.
function fixMockImage(u: string): string {
  if (typeof u !== 'string' || !u.includes('loremflickr.com')) return u
  const m = u.match(/lock=(\d+)/)
  const seed = m ? m[1] : String(Math.abs([...u].reduce((a, c) => (a * 31 + c.charCodeAt(0)) | 0, 7)))
  return `https://picsum.photos/seed/eno${seed}/600/450`
}

export function serializeListing(
  l: Listing & { category: Category; seller: Seller & { owner?: { accountType: string | null; avatarUrl?: string | null } | null } },
): SerializedListing {
  // The partner flag AS THIS LISTING SHOWS IT — never on a row that links out (linked-seller.ts partnerShown).
  const officialPartner = partnerShown(l.seller.officialPartner, !!l.affiliateUrl || isShopLinkSeller(l.sellerId))
  return {
    id: l.id,
    title: l.title,
    titleVi: l.titleVi,
    descriptionVi: (l as { descriptionVi?: string | null }).descriptionVi ?? null,
    description: l.description,
    price: l.price,
    // ⚠️ THE DISPLAY UNIT (price-unit.ts): Batdongsan/Rever's bare 'VND' reads 'VND/month'.
    priceUnit: displayPriceUnit(l.priceUnit, l.sellerId),
    isPartnerBooking: Boolean(l.affiliateUrl),
    isSponsored: isCommissionLink(l.affiliateUrl) || isShopLinkSeller(l.sellerId),
    currency: l.currency,
    // ⛔ What the CLIENT is told about offers, not the raw column: a job never takes one (taxonomy.ts
    // takesOffers), even a job row stored before that rule with negotiable=true — so the offer slider,
    // the card's "Make an offer" and the PDP composer all close on it without each re-deriving it.
    negotiable: takesOffers(l),
    affiliateUrl: l.affiliateUrl,
    affiliateDiscountCode: l.affiliateDiscountCode,
    affiliateDiscountPercent: l.affiliateDiscountPercent,
    prevPrice: activeDropAnchor(l.previousPrice, l.priceDropAt, l.price),
    priceDropAt: activeDropAnchor(l.previousPrice, l.priceDropAt, l.price) != null ? l.priceDropAt!.toISOString() : null,
    // When the drop badge expires (droppedAt + DROP.BADGE_MS) while a drop is live —
    // lets the PDP render "còn N ngày". Null once the anchor lapses or never dropped.
    dropExpiresAt:
      activeDropAnchor(l.previousPrice, l.priceDropAt, l.price) != null
        ? new Date(l.priceDropAt!.getTime() + DROP_BADGE_MS).toISOString()
        : null,
    urgent: !!l.urgentUntil && l.urgentUntil.getTime() > Date.now(),
    urgentUntil: l.urgentUntil ? l.urgentUntil.toISOString() : null,
    location: l.location,
    district: l.district,
    city: l.city,
    lat: l.lat,
    lng: l.lng,
    condition: l.condition,
    images: safeParse<string[]>(l.images, []).map(fixMockImage),
    video: l.video,
    categoryId: l.categoryId,
    subcategorySlug: l.subcategorySlug,
    brandSlug: l.brandSlug,
    model: l.model,
    listingType: l.listingType,
    category: {
      id: l.category.id,
      name: l.category.name,
      nameVi: l.category.nameVi,
      slug: l.category.slug,
      icon: l.category.icon,
      color: l.category.color as CategoryColor,
    },
    sellerId: l.sellerId,
    seller: {
      id: l.seller.id,
      name: l.seller.name,
      avatarColor: l.seller.avatarColor,
      // The shop's PHOTO. It was missing here, so every PDP fell back to initials-on-colour
      // while the storefront showed the real logo — the same shop looked like two different
      // sellers depending on which page you were on (owner 2026-07-24: "product page store
      // name image to be exact"). avatarColor alone is only the FALLBACK; without the url
      // beside it the fallback is all anyone ever saw.
      // A person's shop has no photo of its own — it shows its owner's, where the query read it (the PDP's does):
      // src/lib/storefront-avatar.ts (owner, 2026-10-15).
      avatarUrl: storefrontAvatarUrl(l.seller),
      rating: l.seller.rating,
      reviewCount: l.seller.reviewCount,
      verifiedSeller: l.seller.verifiedSeller,
      // eno's own commercial partners. Public by design — it is a claim eno makes about the
      // seller, unlike the phone beside it, and the badge has to reach cards and the PDP.
      // ⛔ THE SHOWN FLAG, NOT THE COLUMN (2026-10-01): false on a row that links out, whatever is
      // stored — see partnerShown. `unrated` below is asked of the same value.
      officialPartner,
      affiliateDiscountCode: l.seller.affiliateDiscountCode,
      affiliateDiscountPercent: l.seller.affiliateDiscountPercent,
      trustTier: l.seller.trustTier,
      trustScore: l.seller.trustScore,
      responseRate: l.seller.responseRate,
      responseTime: l.seller.responseTime,
      // Join year source for the PDP SellerCard ("Thành viên từ 2024"). ISO; derive the
      // year client-side. Raw responseRate/responseTime above are consumed ONLY by the
      // server-side responseBucket helper — never surface the number to buyers.
      memberSince: l.seller.memberSince.toISOString(),
      // Public-safe by default: phone is omitted from list/feed payloads to prevent
      // bulk PII harvesting. Use serializeListingWithContact for single-listing detail.
      phone: null,
      // True when the storefront is owned by a business account (false unless the
      // query included seller.owner — safe default).
      isBusiness: l.seller.owner?.accountType === 'business',
      // No owner and not an official partner → no trust chip anywhere (src/lib/linked-seller.ts).
      // A BOOLEAN, never the ownerId: that is a real person's account UUID on every other row.
      unrated: isUnratedStorefront({ ownerId: l.seller.ownerId, officialPartner }) || isShopLinkSeller(l.sellerId),
    },
    verified: l.verified,
    status: l.status,
    // ⛔ Reserved, never emitted (2026-10-14). The columns hold eno's private licence stamp (licence-stamp.ts) — the
    // approval of an e-Visa / Legal & permits provider's values and when it was given — so the wire carries constant
    // nulls whatever the row holds. The fields stay in the shape (OpenAPI unchanged).
    verificationMethod: null,
    verifiedAt: null,
    verifiedBy: null,
    verificationNotes: null,
    postedAt: listedAt(l).toISOString(),
    isNew: Date.now() - listedAt(l).getTime() < NEW_LISTING_MS,
    views: l.views,
    savedCount: l.savedCount,
    contactCount: l.contactCount,
    availabilityConfirmedAt: l.availabilityConfirmedAt ? l.availabilityConfirmedAt.toISOString() : null,
    featured: l.featured,
    attributes: safeParse<Record<string, unknown> | null>(l.attributes, null),
    year: l.year,
    mileageKm: l.mileageKm,
    engineL: l.engineL,
  }
}

// ── Card projection ───────────────────────────────────────────────────────────
// The feed/rails/map only render ~20 fields; the full serializeListing payload
// (description, attributes, verification meta, full Seller row…) tripled feed JSON
// and dragged searchText/PII through Postgres for nothing. Query with
// LISTING_CARD_SELECT and serialize with serializeListingCard on every list surface.
export const LISTING_CARD_SELECT = {
  // ⚠️ `sellerId` IS SELECTED FOR TWO THINGS NOW. src/lib/feed-diversity.ts groups the browse feed
  // by seller so one catalogue cannot take the whole first screen — and since 2026-08-14 it ALSO
  // reaches the client, so a seller meeting their own listing gets an Edit control. The note here
  // used to say it never left the server; that changed deliberately and the cost was measured at
  // 62 bytes gzipped across a 35-card feed. See serializeListingCard.
  sellerId: true,
  id: true, title: true, titleVi: true, price: true, priceUnit: true, currency: true, negotiable: true,
  previousPrice: true, priceDropAt: true, urgentUntil: true,
  location: true, district: true, city: true, lat: true, lng: true, images: true, video: true,
  /**
   * ⚠️ ON THE WIRE SO THE MAP CAN TELL A GROUPED UNIT FROM AN ORDINARY LISTING. Partner rentals
   * carry a project slug; the map draws ONE pin per building for those and leaves every other
   * listing on its own pin, with its popup height-sync and touch two-step untouched. Without this
   * the map would infer grouping from (lat,lng) — the coordinate-keying both plan reviewers
   * rejected. ~20 bytes gzipped per card, null on everything a human posted.
   */
  buildingKey: true,
  /** The pin's type glyph — see SerializedListingCard.subcategorySlug. ~15 bytes gzipped per card. */
  subcategorySlug: true,
  brandSlug: true, model: true, condition: true, marketPosition: true, verified: true, postedAt: true, savedCount: true, contactCount: true,
  // For `listedAt` only — see src/lib/stale.ts. A card's "Posted" line is when it appeared on eno.
  createdAt: true,
  // ⚠️ PROJECTED TO A BOOLEAN by serializeListingCard — the affiliate href is a tracker
  // carrying our publisher id, and the card grid needs only the fact, not the link.
  affiliateUrl: true,
  /** <Price> labels a price-0 JOB "Salary: see details" instead of "Free" — it needs the type. */
  listingType: true,
  /**
   * ⚠️ READ FOR ONE STRING AND NEVER SHIPPED WHOLE: a job card's `jobType` (the jobs `jobtype` facet),
   * which its info line prints after the place (2026-11-07; rentals-09 printed it in the price slot). Measured 2026-10-04 over
   * every active listing: 55 bytes average, 222 max — under a seventh of `images`, which every card
   * already reads. Every other listing's attributes stop here.
   */
  attributes: true,
  /**
   * ⛔ READ FOR ONE BOOLEAN, NEVER SHIPPED (owner, 2026-10-15): the teacher card's "Identity verified" display cache —
   * the IDENTITY_MARK_NOTICE_VERSION (the rule's version) under which src/lib/teachers/identity-mark-card.ts last computed
   * the mark SHOWN, or NULL. serializeListingCard turns it into `identityMark: true` on a teacher card holding today's
   * value and drops it otherwise; the version string never leaves the server. Null on every other listing.
   */
  identityMarkNotice: true,
  /**
   * ⚠️ READ FOR A TEACHER'S PROOF LINE ONLY, NEVER SHIPPED WHOLE (owner, 2026-11-12, "build 2"): serializeListingCard turns
   * a teacher row's tokens into `teacherProof`, at most two facet slugs (a certificate, the experience band, a degree —
   * src/lib/teachers/card-proof.ts), and drops the rest. The column ALSO holds where a teacher will teach (`workIn`) and
   * cover (`coverArea`), an importer's amenities, sizes and rental periods: none of that leaves the server. Same row, no
   * join (a `teacherProfile` relation select would be a second query on every card query — no `relationJoins`).
   * A teacher row's tokens are written by the teacher save and by the cover and native re-derivations (publish.ts
   * saveTeacherProfile and the cover withdrawal, projection.ts withNativeFacet / scripts/teacher-native-backfill.ts,
   * scripts/teachers-backfill.ts) — all from the stored profile, all keeping its cert, degree and experience tokens.
   * MEASURED 2026-11-12 over active + verified rows: rent 5,410 rows avg 166 B (max 421), teacher 186 avg 434 (max 894);
   * sell, job, service and wholesale rows hold NULL. Under 1 KB everywhere, so it is read here rather than only at the
   * teacher-capable callers. Drift between the tokens and TeacherProfile, both directions, all 186 live teachers: 0.
   */
  facetTokens: true,
  /**
   * ⚠️ READ FOR THE RENTALS CARD'S FACTS LINE, NEVER SHIPPED AS ITSELF (owner-approved 2026-12-20, the 10/10 hub's question 43 —
   * src/lib/home-facts.ts): the floor area, beside the bedroom and bathroom counts already in `attributes` above.
   * serializeListingCard turns the three into `homeFacts` on a place rental priced in đồng with two of them stored, and drops
   * them everywhere else. One nullable float on the row the query already reads; no join.
   */
  areaM2: true,
  category: { select: { id: true, name: true, nameVi: true, slug: true, icon: true, color: true } },
  // `ownerId` is read for ONE boolean (`unrated`, src/lib/linked-seller.ts) and never leaves the server:
  // it is a real person's account UUID on every storefront a human owns.
  seller: { select: { trustScore: true, officialPartner: true, ownerId: true, owner: { select: { accountType: true } } } },
} as const

type ListingCardRow = {
  sellerId: string
  id: string; title: string; titleVi: string | null; price: number; priceUnit: string
  currency: string; negotiable: boolean; location: string; district: string | null; city: string
  previousPrice: number | null; priceDropAt: Date | null; urgentUntil: Date | null
  lat: number | null; lng: number | null; images: string; video: string | null; brandSlug: string | null
  /** Partner project slug, or null — see LISTING_CARD_SELECT. */
  buildingKey?: string | null
  /** Taxonomy leaf, or null — drives the map pin's glyph. */
  subcategorySlug?: string | null
  model: string | null; condition: string | null; marketPosition: string | null; verified: boolean; postedAt: Date; createdAt: Date; savedCount: number; contactCount: number
  affiliateUrl: string | null
  listingType?: string
  /** Raw attributes JSON — read for a job's `jobtype` only. Optional: a hand-built row without it shows today's label. */
  attributes?: string | null
  /** The "Identity verified" display cache (see LISTING_CARD_SELECT) — read for `identityMark` only. Optional: a
   *  hand-built row without it shows no tick (fails closed). */
  identityMarkNotice?: string | null
  /** The facet tokens (see LISTING_CARD_SELECT) — read for a teacher's `teacherProof` only. Optional: a hand-built row
   *  without it shows the reserved empty line (fails closed). */
  facetTokens?: string | null
  /** The floor area (see LISTING_CARD_SELECT) — read for a home's `homeFacts` only. Optional: a hand-built row without it simply
   *  does not know the area. */
  areaM2?: number | null
  category: { id: string; name: string; nameVi: string; slug: string; icon: string; color: string }
  /** `ownerId` REQUIRED, so a card query that forgets it fails to compile instead of showing every
   *  ownerless storefront's default 100 as a trust chip. */
  seller: { trustScore: number; officialPartner: boolean; ownerId: string | null; owner?: { accountType: string | null } | null }
}

/**
 * A job card's facts from its attributes JSON — never the whole object:
 *   · `jobType`, the `jobtype` facet slug (the info line prints it after the place), or null;
 *   · `jobEmployer`, a LINKED job's employer as the importer stored it (job-listing.ts `attributes.employer`: the board's
 *     own line, past its person-name screen — a public fact the listing's title and Details already print), or null.
 *     The card's price slot prints it when the posting gives no figure (UI climb 2026-11-09, owner "resolve with
 *     recommended" on the all21 hunt's #4). ⛔ Linked jobs only: an employer's OWN job keeps "Salary: negotiable";
 *   · `jobPay`, the pay the posting states where `price` cannot say it (job-pay-label.ts), as numbers, never the posting's text.
 */
function cardJobFacts(l: ListingCardRow): { jobType: string | null; jobEmployer: string | null; jobPay?: JobPayLabel } {
  const linked = Boolean(l.affiliateUrl)
  const a = safeParse<Record<string, unknown> | null>(l.attributes ?? null, null)
  // An employer's own job at 0 is "Negotiable", whatever an older line or title says; a linked one at 0 has only the line.
  const jobPay = !linked && l.price === 0 ? null : cardJobPay({ title: l.title, salaryText: a?.salaryText, price: l.price, priceUnit: l.priceUnit })
  const t = a?.jobtype
  const e = linked && typeof a?.employer === 'string' ? a.employer.replace(/\s+/g, ' ').trim() : ''
  return { jobType: typeof t === 'string' && t.length <= 32 ? t : null, jobEmployer: e && e.length <= 120 ? e : null, ...(jobPay ? { jobPay } : {}) }
}

/**
 * A teacher card's proof facts (src/lib/teachers/card-proof.ts): `{ teacherProof }` with ≤ 2 facet slugs, best first, or
 * `{}` — the identityMark convention: never an empty array, never the tokens (they also hold where the teacher will teach
 * or cover). The caller passes a teacher row's tokens only.
 */
function teacherProofEntry(tokens: string | null | undefined): { teacherProof?: string[] } {
  const teacherProof = teacherProofFacts(tokens)
  return teacherProof ? { teacherProof } : {}
}

/**
 * A teacher card's subjects and photo crop (owner-approved 2026-12-25, hub question 79): at most two subject slugs, best first
 * (card-proof.ts), and the crop percentage read from the row's own first photo (photo-focus.ts). Absent keys, never the columns.
 */
function teacherCardEntry(l: ListingCardRow): { teacherSubjects?: string[]; photoFocusY?: number } {
  const teacherSubjects = teacherSubjectFacts(l.facetTokens)
  const y = storedPhotoFocusY(l.attributes, safeParse<string[]>(l.images, [])[0])
  return { ...(teacherSubjects ? { teacherSubjects } : {}), ...(y !== null ? { photoFocusY: y } : {}) }
}

/**
 * A home's facts for the rentals card (rental-facts.ts cardHomeFacts): `{ homeFacts }` on a place rental priced in đồng with two of
 * bedrooms, bathrooms and area stored, or `{}` — the identityMark convention: an absent key costs no other card a byte, and the
 * attributes themselves never ship.
 */
function homeFactsEntry(l: ListingCardRow): { homeFacts?: HomeFacts } {
  if (l.category.slug !== 'rentals') return {}
  const homeFacts = cardHomeFacts({
    categorySlug: l.category.slug,
    subcategorySlug: l.subcategorySlug,
    listingType: l.listingType,
    currency: l.currency,
    attributes: safeParse<Record<string, unknown> | null>(l.attributes ?? null, null),
    areaM2: l.areaM2,
  })
  return homeFacts ? { homeFacts } : {}
}

export function serializeListingCard(l: ListingCardRow): SerializedListingCard {
  // The partner flag AS THIS CARD SHOWS IT — never on a row that links out (linked-seller.ts partnerShown).
  const officialPartner = partnerShown(l.seller.officialPartner, !!l.affiliateUrl || isShopLinkSeller(l.sellerId))
  return {
    id: l.id,
    /**
     * ⚠️ `sellerId` NOW REACHES THE WIRE, AND THE NOTE ON LISTING_CARD_SELECT USED TO SAY IT DOES
     * NOT — this is a deliberate reversal, priced before it was made.
     *
     * It exists so a seller meeting their OWN listing anywhere on the site gets an Edit control
     * (owner, 2026-08-14; see owner-edit-button.tsx). Ownership is `card.sellerId === my sellerId`,
     * and the alternative — the seller's `ownerId` against the session user — would publish an
     * ACCOUNT UUID for a real person in every card payload on the site. A storefront id is already
     * public: it is in storefront URLs and /api/sellers/[id].
     *
     * MEASURED before adding it, because the note it overrides was about payload weight: the live
     * 35-card feed goes 66,228 -> 68,048 raw, and **11,335 -> 11,397 gzipped — 62 bytes**. Repeated
     * UUIDs compress almost to nothing. That is the whole cost.
     */
    sellerId: l.sellerId,
    title: l.title,
    titleVi: l.titleVi,
    price: l.price,
    // ⚠️ THE DISPLAY UNIT (price-unit.ts): Batdongsan/Rever's bare 'VND' reads 'VND/month'.
    priceUnit: displayPriceUnit(l.priceUnit, l.sellerId),
    isPartnerBooking: Boolean(l.affiliateUrl),
    // The commission-bearing subset (the card's "Ad" marker) — computed here so the link never ships.
    isSponsored: isCommissionLink(l.affiliateUrl) || isShopLinkSeller(l.sellerId),
    listingType: l.listingType,
    // Only a job carries them, so no other card's payload grows (see LISTING_CARD_SELECT.attributes).
    ...(l.listingType === 'job' ? cardJobFacts(l) : {}),
    /**
     * ⛔ "IDENTITY VERIFIED" — A BOOLEAN, AND ONLY ON A TEACHER CARD HOLDING TODAY'S VALUE (owner, 2026-10-15; AUTOMATIC
     * since 2026-10-16). The cache holds the rule version the mark was last computed SHOWN under (identity-mark-card.ts,
     * its one writer — live identity, the name within the ID, not hidden by the teacher); an older version — a bump, the
     * opt-in's '2026-10-16' among them — or NULL shows nothing, with no data migration. Never `false` (an absent key costs
     * no other card a byte), and never the version, a reason or anything about the document.
     * ⚖️ THE NAME IT VOUCHES FOR: the card prints this row's `title`, and a teacher row's title IS the TeacherProfile's
     * fullName — written only by the teacher save (publish.ts saveTeacherProfile), in the transaction that re-derives
     * this cache from that same name under the teacher lock. Every generic editor refuses a teacher row
     * (core/listings.ts updateListingCore — dashboard, /api/v1, sync, MCP), and the card shows that title as stored,
     * never a translation of it (listing-card.tsx, compact-listing-row.tsx). So the tick never sits beside a name the
     * mark was not judged on.
     */
    ...(l.listingType === TEACHER_LISTING_TYPE && l.identityMarkNotice === IDENTITY_MARK_NOTICE_VERSION ? { identityMark: true as const } : {}),
    // The proof line's facts (owner, 2026-11-12, "build 2"): a teacher card's ≤ 2 slugs, or no key — never the tokens.
    ...(l.listingType === TEACHER_LISTING_TYPE ? { ...teacherProofEntry(l.facetTokens), ...teacherCardEntry(l) } : {}),
    // The rentals card's facts line (owner-approved 2026-12-20, hub question 43): a home's ≥ 2 stored facts, or no key.
    ...homeFactsEntry(l),
    currency: l.currency,
    negotiable: takesOffers(l), // never on a job — see serializeListing
    prevPrice: activeDropAnchor(l.previousPrice, l.priceDropAt, l.price),
    urgent: !!l.urgentUntil && l.urgentUntil.getTime() > Date.now(),
    urgentUntil: l.urgentUntil ? l.urgentUntil.toISOString() : null,
    location: l.location,
    district: l.district,
    city: l.city,
    lat: l.lat,
    lng: l.lng,
    buildingKey: l.buildingKey ?? null,
    subcategorySlug: l.subcategorySlug ?? null,
    images: safeParse<string[]>(l.images, []).map(fixMockImage),
    video: l.video,
    brandSlug: l.brandSlug,
    model: l.model,
    condition: l.condition,
    // "Good price" card badge = below the market band's P25. Only the deal-positive signal
    // reaches the card (never "above market" — that would just be hostile to sellers).
    goodPrice: l.marketPosition === 'low',
    verified: l.verified,
    // ⚠️ THE DISPLAY DATE, NOT THE RANKING AGE — see listedAt. Identical for every posted listing.
    postedAt: listedAt(l).toISOString(),
    isNew: Date.now() - listedAt(l).getTime() < NEW_LISTING_MS,
    savedCount: l.savedCount,
    contactCount: l.contactCount,
    category: {
      id: l.category.id,
      name: l.category.name,
      nameVi: l.category.nameVi,
      slug: l.category.slug,
      icon: l.category.icon,
      color: l.category.color as CategoryColor,
    },
    seller: {
      trustScore: l.seller.trustScore,
      isBusiness: l.seller.owner?.accountType === 'business',
      officialPartner,
      unrated: isUnratedStorefront({ ownerId: l.seller.ownerId, officialPartner }) || isShopLinkSeller(l.sellerId),
    },
  }
}

// Wizard/dashboard category picker shape — was copy-pasted at 3 call sites.
// verifiedCount is 0 here on purpose: only the homepage feed computes real counts.
export function serializeCategoryBasic(c: { id: string; name: string; nameVi: string; slug: string; icon: string; color: string; description: string | null }): SerializedCategory {
  return {
    id: c.id, name: c.name, nameVi: c.nameVi, slug: c.slug, icon: c.icon,
    // The edition's own wording (O-34: no visa wording in the marketplace's chrome — taxonomy.ts
    // MARKETPLACE_CATEGORY_DESCRIPTIONS); the shared database keeps the canonical text.
    color: c.color as SerializedCategory['color'], description: categoryDescriptionFor(c.slug, c.description), verifiedCount: 0,
  }
}

/**
 * THE PRODUCT-FEED PROJECTION — the narrowest row the Google Merchant / Meta catalog feeds need.
 *
 * ⚠️ IT EXISTS BECAUSE `serializeListing` REQUIRES A WHOLE `Listing`, and satisfying that meant the
 * feeds fetching every scalar plus `include: { seller: true }` — which joined the seller's phone and
 * email into a response that reads NOT ONE seller field. Narrowing the query is what surfaced the
 * dependency: tsc rejected the narrow row against `serializeListing`'s wide parameter, which is the
 * type system correctly refusing to pretend.
 *
 * Adding a third serializer is the smaller cost. The alternative — widening the feed's select back
 * to satisfy a function whose output it 90% discards — is how the PII got there in the first place.
 *
 * ⚠️ IMAGE HANDLING STAYS SHARED. `images` is a JSON string column, and mock rows need
 * `fixMockImage`; duplicating either into the route would be the real duplication. That is the whole
 * reason this lives here rather than in the feed handlers.
 */
/**
 * ⚠️ THERE IS DELIBERATELY NO `take` HERE, AND THAT IS A REVERSAL WORTH RECORDING.
 * An earlier version of this change added `take: 45000` to both product feeds to bound a query that
 * had none. All THREE reviewers independently refused it, and they were right: Google Merchant and
 * Meta treat a full-catalog feed as AUTHORITATIVE, so an item missing from a fetch is DELISTED, not
 * ignored. With `orderBy: postedAt desc`, crossing the cap would silently pull the oldest live
 * listings out of Shopping and the Meta catalog — trading a hypothetical out-of-memory for a certain
 * business regression. The cap also did not fix what it was written for: the whole result set is
 * still concatenated into one string, so the response ceiling is hit long before the item count
 * matters.
 *
 * The unbounded query is a REAL risk and it is still open. The fix is to stream rows into the
 * response rather than to truncate the catalogue; it is genuine work and it does not belong in the
 * same commit as a PII removal. Tracked, not silently "handled".
 */

/**
 * ⚠️ EVERY COLUMN HERE IS READ BY A FEED ROW — that is the bar, and it is the reason `seller` was
 * removed (it dragged phone and email through a file that reads neither). The 2026-09-18 additions
 * each answer a Merchant Center attribute the feeds could not previously emit:
 *   · `status`              → `availability`, which was a hardcoded `in_stock` literal
 *   · `subcategorySlug`    → a leaf `google_product_category` instead of one id per top category
 *   · `model`              → `mpn`, and a model-bearing title front
 *   · `attributes`         → `color` / `gender` / `age_group`, required on apparel
 *   · `facetTokens`        → `size`, which `attributes` cannot express (it is multi-valued)
 */
export const LISTING_FEED_SELECT = {
  id: true, title: true, titleVi: true, description: true, descriptionVi: true, price: true, currency: true,
  condition: true, images: true, brandSlug: true, model: true,
  status: true, subcategorySlug: true, attributes: true, facetTokens: true,
  category: { select: { slug: true, name: true } },
} as const

/**
 * ⚠️ DERIVED FROM THE SELECT, NOT RETYPED BESIDE IT. A hand-written row type is bound to the query
 * by nothing at all: widen LISTING_FEED_SELECT and the two drift apart in silence. Deriving makes
 * the select the single source of truth, so the type follows it automatically — verified by adding
 * `seller: { select: { phone: true } }` and watching `SerializedFeedListing` gain `seller.phone`.
 *
 * ⚠️ IT SURFACES A LEAK, IT DOES NOT BLOCK ONE — an earlier version of this comment claimed more
 * than that, and codex was right to call it. `serializeFeedListing` spreads `{ ...l }`, so anything
 * added to the select still flows into the output; what changes is that it now appears in the TYPE,
 * where a reader and every consumer can see it, instead of being invisible behind a stale hand-
 * written shape. That is a meaningful difference and it is not a guarantee. The guarantee, if this
 * ever needs one, is an explicit field-by-field return rather than a spread.
 */
type ListingFeedRow = Prisma.ListingGetPayload<{ select: typeof LISTING_FEED_SELECT }>

export type SerializedFeedListing = Omit<ListingFeedRow, 'images'> & { images: string[] }

export function serializeFeedListing(l: ListingFeedRow): SerializedFeedListing {
  return { ...l, images: safeParse<string[]>(l.images, []).map(fixMockImage) }
}

/**
 * THE APARTMENT-RENTALS FEED PROJECTION (/api/feeds/facebook-rentals, src/lib/rentals-feed.ts) — the same
 * bar as LISTING_FEED_SELECT: every column is read by a row, and there is no `seller` (phone and email
 * never enter a feed). `sellerId` is the bare id — it decides whether a bare `VND` is monthly
 * (`isMonthlyRent`) and names the source in custom_label_4.
 */
export const RENTAL_FEED_SELECT = {
  id: true, title: true, titleVi: true, description: true, price: true, priceUnit: true, currency: true,
  images: true, sellerId: true, status: true, subcategorySlug: true, attributes: true,
  city: true, district: true, areaM2: true,
} as const

type RentalFeedRow = Prisma.ListingGetPayload<{ select: typeof RENTAL_FEED_SELECT }>

export type SerializedRentalFeedListing = Omit<RentalFeedRow, 'images'> & { images: string[] }

/** ⚠️ ONE MALFORMED `images` VALUE MUST NOT 500 THE WHOLE FEED: anything but an array of strings is no
 *  images, and the row is then withheld as `no_image`. */
export function serializeRentalFeedListing(l: RentalFeedRow): SerializedRentalFeedListing {
  const parsed = safeParse<unknown>(l.images, [])
  const images = Array.isArray(parsed) ? parsed.filter((u): u is string => typeof u === 'string').map(fixMockImage) : []
  return { ...l, images }
}
