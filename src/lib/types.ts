import type { JobPayLabel } from './job-pay-label'
import type { MapGlyph } from './listing-map-glyph'
import type { HomeFacts } from './home-facts'
import { isLanguage, localeForLanguage } from './languages'
import { portableAgo } from './i18n/portable-words'
// Client-safe shared types for the marketplace frontend.
// Mirrors the shapes returned by the API routes (see src/lib/serialize.ts).

export type CategoryColor = 'brand' | 'sky' | 'indigo' | 'violet' | 'cyan' | 'teal'

export type SerializedCategory = {
  id: string
  name: string
  nameVi: string
  slug: string
  icon: string
  color: CategoryColor
  description: string | null
  verifiedCount: number
}

// Card projection: exactly the fields the feed/rail/map cards render — the wire
// format for every list surface. SerializedListing (detail/dashboard) is a structural
// superset, so a full listing is always assignable where a card is expected.
export type SerializedListingCard = {
  /**
   * Only on a keyword search's default-order page answered by the lexical ranker
   * (api/listings/keyword-rank.ts): 'title' = the row is IN THE RANKED TITLE TIER — it names every word,
   * in its own title, model or brand or as the name of its own aisle (text-relevance.ts MatchClass);
   * 'aside' = it is NOT in that tier. ⚠️ 'aside' IS NOT "the title does not match": the ranker scores
   * only its candidate pools (the query's best 600 rows by rankScore plus up to 300 title/aisle hits), so
   * a row past them is 'aside' even when its title names every word. The 'title' rows come first, so
   * the first 'aside' row is where the ranked strong matches end — read it as that, nothing more.
   */
  matchClass?: 'title' | 'aside'
  /**
   * ⚠️ The partner project this unit belongs to, or null. Lets the map draw ONE pin per building
   * for grouped rentals while every other listing keeps its own pin — see LISTING_CARD_SELECT.
   */
  buildingKey?: string | null
  /**
   * ⚠️ ON THE WIRE SO A MAP PIN CAN DRAW ITS TYPE. `src/lib/listing-map-glyph.ts` turns this into
   * the apartment/house/office/room/land/vehicle mark a pin carries; without it every pin is an
   * identical dot and the map cannot answer "what kind of place is this" before a click. A short
   * slug, null on anything the taxonomy does not classify.
   */
  subcategorySlug?: string | null
  id: string
  /**
   * The owning STOREFRONT's id — already public (storefront URLs, /api/sellers/[id]).
   *
   * ⚠️ On the wire since 2026-08-14 so a seller meeting their own listing anywhere gets an Edit
   * control (owner-edit-button.tsx compares it against the viewer's own sellerId from /api/me).
   * The alternative was publishing the seller's `ownerId` — a real person's account UUID — in every
   * card payload on the site, to decide whether one button renders. Cost measured before adding it:
   * 62 bytes gzipped across a live 35-card feed.
   */
  sellerId: string
  title: string
  titleVi: string | null
  titleI18n?: Record<string, string>
  price: number
  priceUnit: string
  currency: string
  negotiable: boolean
  /// TRUE when this listing is booked and paid for on a partner's own site. The card uses it for
  /// one thing: prefixing the price with "from", because the number we hold is the lowest adult
  /// ticket and the real price is set at the partner's checkout by date.
  /// ⚠️ A BOOLEAN, NOT THE URL. The affiliate href is a tracker with our publisher id in it; the
  /// card grid never needs it, and shipping it would put that id in every feed payload on the site.
  isPartnerBooking: boolean
  /// TRUE when that outbound link can earn eno a commission (an AccessTrade tracker link —
  /// src/lib/affiliate-commission.ts). The card shows a small "Ad / Quảng cáo" marker for it (owner,
  /// 2026-10-01). A rental portal, a vehicle-hire site or a job board pays nothing and gets no marker.
  /// Optional: a card built from a payload that predates it shows no marker.
  isSponsored?: boolean
  /** A PAID AD placement (owner 2026-11-23, x402 ads — src/lib/ads/serve.ts): the ListingAd id, set only on the one card the
   *  feed puts first for it, which also carries `isSponsored: true` (the same "Ad / Quảng cáo" marker). The card renders it as
   *  `data-ad-id` so <AdBeacons> can count what is seen and tapped. Absent on every organic card. */
  adId?: string
  /** Listing.listingType ('sell' | 'rent' | 'job' | …) — <Price> labels a price-0 job. Optional: some card builders predate it. */
  listingType?: string
  /** A JOB's `jobtype` facet value ('fulltime', 'parttime', …), projected from its attributes by
   *  serializeListingCard; absent on every other listing. The card prints it on its info line, after the place
   *  (src/lib/card-title.ts jobTypeLabel); until 2026-11-07 it replaced "Salary: see details" in the price slot. */
  jobType?: string | null
  /** A LINKED job's employer (serialize.ts cardJobFacts) — the price slot prints it when the posting gives no figure; null
   *  when the importer stored none; absent on every other card. */
  jobEmployer?: string | null
  /** A JOB's stated pay where `price` does not say it whole (job-pay-label.ts cardJobPay): dollars, a range, a ceiling. Absent otherwise. */
  jobPay?: JobPayLabel
  /**
   * "IDENTITY VERIFIED" (owner, 2026-10-15; AUTOMATIC since 2026-10-16) — a TEACHER card whose teacher's identity check
   * is live with the profile's name within the ID's, and who has not hidden the mark (src/lib/teachers/identity-mark.ts),
   * as serializeListingCard reads it from the card's display cache (Listing.identityMarkNotice holding today's
   * IDENTITY_MARK_NOTICE_VERSION). `true` or ABSENT — never false, never a reason, a version or a document fact. The card
   * draws the tick beside the name (identity-verified-mark.tsx).
   */
  identityMark?: true
  /**
   * THE PROOF LINE'S FACTS (owner, 2026-11-12, "build 2") — a TEACHER card's at most two facet slugs, best first
   * ('celta', '5-10-years'), projected by serializeListingCard from Listing.facetTokens through
   * src/lib/teachers/card-proof.ts `teacherProofFacts`; the card prints them with `teacherProofLine`. ABSENT on every other
   * card and on a teacher with nothing printable — never empty, and never the tokens themselves (they also hold where a
   * teacher will teach or cover).
   */
  teacherProof?: string[]
  /** A TEACHER card's at most two subject slugs, best first (card-proof.ts `teacherSubjectFacts`), after the proof line. Absent otherwise. */
  teacherSubjects?: string[]
  /** A TEACHER card's photo crop: `object-position: 50% <this>%` (teachers/photo-focus.ts). Absent = the fixed cut. */
  photoFocusY?: number
  /**
   * ⛔ A HOME'S STORED FACTS FOR THE RENTALS CARD'S FACTS LINE (owner-approved 2026-12-20, the 10/10 hub's question 43 —
   * src/lib/home-facts.ts): the bedroom count ('0' a studio), the bathroom count and the floor area, projected by
   * serializeListingCard (rental-facts.ts cardHomeFacts) from the attributes and the `areaM2` column — never the attributes
   * themselves. ABSENT unless at least two are stored, and on every card but a place rental priced in đồng: a card without it
   * keeps its title line, and no other card's payload grows.
   */
  homeFacts?: HomeFacts
  // Active price-drop anchor (server-normalized): the struck-through "was" price
  // while the drop badge is live (3 days — see DROP.BADGE_MS in src/lib/price-drop.ts),
  // else null. Server-computed 30-day-min reference — never a seller-entered number.
  prevPrice: number | null
  // Urgent sale ("Bán gấp") — resolved read-time from urgentUntil.
  // ⚠️ `urgent` is resolved at SERIALIZE time, so on an ISR-cached page it is frozen at the
  // moment the HTML was generated. Anything that must stay honest on a cached page has to
  // read `urgentUntil` and compare against a live clock — see <LiveUntil>.
  urgent: boolean
  urgentUntil: string | null
  location: string
  district: string | null
  city: string
  lat: number | null
  lng: number | null
  images: string[]
  // Optional listing video (public URL). Autoplays muted on card hover + powers the Video feed.
  // Optional so full-listing surfaces (PDP shelves, storefront) that render SerializedListing
  // as a card still satisfy the type; they populate it from SerializedListing.video below.
  video?: string | null
  brandSlug: string | null
  model: string | null
  condition: string | null
  // Below the market band for its brand+model+segment (< P25) → "Good price" card chip.
  // Denormalized nightly (Listing.marketPosition); the PDP shows the exact live band.
  goodPrice?: boolean
  verified: boolean
  postedAt: string
  /** Under NEW_LISTING_MS old when this row was serialized: the card's "Just in" chip (card-badges.tsx). Absent on a row kept from before it existed: no chip. */
  isNew?: boolean
  savedCount: number
  // Demand proof for the card meta line ("Đã liên hệ N") — distinct authenticated
  // contact reveals, same counter the detail page uses. Cards render it only at ≥3.
  contactCount: number
  category: {
    id: string
    name: string
    nameVi: string
    slug: string
    icon: string
    color: CategoryColor
  }
  seller: {
    trustScore: number
    isBusiness: boolean
    /** Replaces the business glyph on the card — partner outranks it, and the row is icon-only.
     *  Optional so a projection that predates the column degrades to the business glyph rather
     *  than to a missing badge that looks like a bug. */
    officialPartner?: boolean
    /** No owner account and not an official partner (src/lib/linked-seller.ts): the trust score is a
     *  ranking default that describes nobody, so no card shows it. Optional for the same reason as
     *  `officialPartner` — an older projection falls back to the IMPORT_SELLERS rule in cardHidesTrust. */
    unrated?: boolean
  }
}

export type SerializedListing = {
  id: string
  title: string
  titleVi: string | null
  // Pre-warmed title translations embedded for seamless rendering (en/vi omitted — source +
  // titleVi cover those). Populated by localizeListingTitles at card-producing fetch sites.
  titleI18n?: Record<string, string>
  description: string
  /// Vietnamese description, mirroring titleVi. Null unless the listing was stored bilingually.
  descriptionVi: string | null
  price: number
  priceUnit: string
  currency: string
  negotiable: boolean
  /// Set ONLY on partner listings whose checkout is on the partner's own site. Null on every
  /// ordinary listing, which is what makes the PDP's affiliate branch inert for them.
  affiliateUrl: string | null
  /// The same fact as a boolean, so a full listing satisfies SerializedListingCard — several
  /// surfaces (saved, storefront, similar-listings) hand a full listing straight to <ListingCard>.
  isPartnerBooking: boolean
  /// See SerializedListingCard.isSponsored — the commission-bearing subset of the above.
  isSponsored: boolean
  /// Per-product checkout discount. Null falls back to the seller's partner-wide code.
  affiliateDiscountCode: string | null
  affiliateDiscountPercent: number | null
  // Price-drop badge (see SerializedListingCard.prevPrice) + when the drop landed
  // (ISO, only while the badge is live — powers "dropped 3 days ago" on the detail page).
  prevPrice: number | null
  priceDropAt: string | null
  // When the drop badge lapses (priceDropAt + DROP.BADGE_MS, ISO) while the drop is
  // live, else null. WHY: the PDP counts down the badge ("còn N ngày") — cards keep
  // the bare "−12%" so this is intentionally NOT on SerializedListingCard.
  dropExpiresAt: string | null
  urgent: boolean
  urgentUntil: string | null
  location: string
  district: string | null
  city: string
  lat: number | null
  lng: number | null
  condition: string | null
  images: string[]
  // Optional listing video (public URL) — shown on the detail page + carried so full-listing
  // surfaces (PDP shelves, storefront, saved) render it as a card video too.
  video: string | null
  categoryId: string
  subcategorySlug: string | null
  brandSlug: string | null
  model: string | null
  listingType: string
  category: {
    id: string
    name: string
    nameVi: string
    slug: string
    icon: string
    color: CategoryColor
  }
  sellerId: string
  seller: {
    id: string
    name: string
    avatarColor: string
    /** The shop's photo. `avatarColor` is only the initials FALLBACK — a surface that reads
     *  the colour without this renders initials for a shop that has a real logo, which is how
     *  the PDP and the storefront ended up showing the same seller two different ways. */
    avatarUrl: string | null
    rating: number
    reviewCount: number
    verifiedSeller: boolean
    /** eno's own commercial partner (Seller.officialPartner). A CLAIM ENO MAKES, not one the
     *  seller asserts and not a trust tier — see partner-badge.tsx for why it must never render
     *  as a second gold trust pill. Safe to serialize: unlike `phone` below it is meant to be
     *  public, and the badge has to reach cards, the PDP and the storefront. */
    officialPartner: boolean
    /// Partner-wide checkout discount, shown on every affiliate listing of this seller. Redeemed on
    /// the PARTNER's site — eno never validates it and never discounts anything.
    affiliateDiscountCode: string | null
    affiliateDiscountPercent: number | null
    trustTier: string
    trustScore: number
    responseRate: number
    responseTime: string
    // Seller join date (ISO) — powers the PDP SellerCard "Thành viên từ {year}".
    // Derive the year client-side; the raw responseRate/responseTime are for the
    // server-side responseBucket helper only (never render the number to buyers).
    memberSince: string
    phone: string | null
    isBusiness: boolean
    /** See SerializedListingCard.seller.unrated — no owner and not an official partner. */
    unrated: boolean
  }
  verified: boolean
  status: string
  // ⛔ Always null — reserved (2026-10-14). The Listing columns behind these four hold eno's private licence stamp
  // (src/lib/licence-stamp.ts), and serializeListing never emits them. The type stays `string | null`, so the OpenAPI
  // shape is unchanged.
  verificationMethod: string | null
  verifiedAt: string | null
  verifiedBy: string | null
  verificationNotes: string | null
  postedAt: string
  isNew?: boolean
  views: number
  savedCount: number
  contactCount: number
  availabilityConfirmedAt: string | null
  featured: boolean
  attributes: Record<string, unknown> | null
  // Structured numeric specs (vehicles) — null when not applicable.
  year: number | null
  mileageKm: number | null
  engineL: number | null
}

export type Stats = {
  totalListings: number
  verifiedListings: number
  pendingListings: number
  totalSellers: number
  verifiedSellers: number
  flaggedThisMonth: number
  verificationRate: number
  byCategory: { slug: string; name: string; count: number }[]
}

export type VerificationMethod = 'in-person' | 'video-call' | 'document-check' | 'agent-visit'

/** A listing wears "Just in" for its first 24 hours (48 until 2026-11-05: fresh imports put it on nearly every rental card). */
export const NEW_LISTING_MS = 24 * 60 * 60 * 1000

export function timeAgo(iso: string, lang: string = 'vi', now: number = Date.now()): string {
  const m = Math.floor((now - new Date(iso).getTime()) / 60000)
  const h = Math.floor(m / 60), d = Math.floor(h / 24), mo = Math.floor(d / 30), y = Math.floor(mo / 12)
  // Hand-crafted compact forms for the two primary markets.
  if (lang === 'vi') {
    if (m < 1) return 'vừa xong'
    if (m < 60) return `${m} phút trước`
    if (h < 24) return `${h} giờ trước`
    if (d < 30) return `${d} ngày trước`
    if (mo < 12) return `${mo} tháng trước`
    return `${y} năm trước`
  }
  const en = () => m < 1 ? 'just now' : m < 60 ? `${m}m ago` : h < 24 ? `${h}h ago` : d < 30 ? `${d}d ago` : mo < 12 ? `${mo}mo ago` : `${y}y ago`
  if (lang === 'en') return en()
  // The languages whose words Chrome or Safari lacks or spells differently: written out, so the server and the browser agree.
  const [n, unit] = m < 1 ? [0, 'second'] as const : m < 60 ? [m, 'minute'] as const : h < 24 ? [h, 'hour'] as const : d < 30 ? [d, 'day'] as const : mo < 12 ? [mo, 'month'] as const : [y, 'year'] as const
  const written = portableAgo(lang, n, unit)
  if (written) return written
  // Every OTHER supported language → properly localized via Intl.RelativeTimeFormat
  // ("12 дн. назад", "12日前", …) so relative time is never stuck in English.
  try {
    return new Intl.RelativeTimeFormat(lang, { numeric: 'auto', style: 'short' }).format(n === 0 ? 0 : -n, unit)
  } catch { return en() }
}

/**
 * The inbox row's time: relative for the first week, then a DATE (break-ui, 2026-10-05). "11 tháng
 * trước" / "3 năm trước" never said when, and at 320px those long relative strings were half of what
 * erased the counterpart's name. Same year → "12 thg 9" / "12 Sept"; older → "12/9/2023" / "12/09/2023".
 * ⚠️ Client-rendered only (the inbox is client-fetched), so the render-time clock and the viewer's
 * timezone cannot mismatch a server render.
 */
export function inboxTime(iso: string, lang: string = 'vi', now: number = Date.now()): string {
  const t = new Date(iso).getTime()
  if (!Number.isFinite(t)) return ''
  // Relative only for the past week. A time in the FUTURE beyond ten minutes of clock skew is bad data, and
  // timeAgo would call it "just now" until it arrived (codex) — it gets its date instead.
  const age = now - t
  if (age > -10 * 60 * 1000 && age < 7 * 24 * 60 * 60 * 1000) return timeAgo(iso, lang, now)
  const locale = lang === 'vi' ? 'vi-VN' : lang === 'en' ? 'en-GB' : isLanguage(lang) ? localeForLanguage(lang) : 'en-GB'
  const sameYear = new Date(t).getFullYear() === new Date(now).getFullYear()
  try {
    return new Intl.DateTimeFormat(locale, sameYear ? { day: 'numeric', month: 'short' } : { day: 'numeric', month: 'numeric', year: 'numeric' }).format(t)
  } catch {
    return timeAgo(iso, lang, now)
  }
}

// Single-accent palette: every category renders in the one brand blue.
// Keeping the per-category keys lets existing lookups resolve while the UI
// stays cohesive (the product photos carry the colour, not the chrome).
const BRAND_BLUE = {
  bg: 'bg-primary',
  text: 'text-brand',
  ring: 'ring-brand/20',
  soft: 'bg-brand-50 text-brand border-brand/15',
  grad: 'from-brand to-[#2f80c4]',
}

export const CATEGORY_COLOR_CLASSES: Record<CategoryColor, { bg: string; text: string; ring: string; soft: string; grad: string }> = {
  brand: BRAND_BLUE,
  sky: BRAND_BLUE,
  indigo: BRAND_BLUE,
  violet: BRAND_BLUE,
  cyan: BRAND_BLUE,
  teal: BRAND_BLUE,
}

/**
 * One BUILDING pin on the map: a partner project, with counts computed across the whole filtered
 * result set rather than the loaded page. Served by /api/listings/buildings.
 * ⚠️ `count` is authoritative and `hero`/`name`/`lat`/`lng` are NOT — those come from the generated
 * `rever-buildings` module, because they describe the building rather than any of its units.
 */
export type BuildingPin = {
  key: string
  name: string
  hero: string | null
  lat: number
  lng: number
  district: string | null
  count: number
  minPrice: number | null
  maxPrice: number | null
  /**
   * The dominant kind among this project's units, so the pin draws a tower / house / office mark
   * rather than an anonymous dot. Derived server-side in /api/listings/buildings from the same
   * grouped query as the count — never inferred on the client, where only the current page of
   * listings is in hand and a drilled-out map holds none of this building's units at all.
   */
  glyph?: MapGlyph
}
