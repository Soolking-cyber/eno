import 'server-only'
import { createHash } from 'node:crypto'
import { feedCategories, feedListingTypes, feedExcluded, FEED_EXCLUDED_PRICE_UNITS } from '@/lib/product-feed'
import { isPublicListing } from '@/lib/storefront-gone'
import { listingJsonLd, listingLdKind, type ListingLdInput } from '@/lib/listing-jsonld'

/**
 * ONE REVIEWED LISTING REVISION, SEEN FROM EVERY SURFACE (task 17). Pure: a listing row in, what each channel does with it out.
 * The channel rules are the ones the surfaces already apply, never a second opinion:
 *   html                the public page: viewable for verified active|sold (get-listing.ts listingIsViewable); INDEXABLE and on offer only active
 *   jsonld              the Product/Offer the page prints (listing-jsonld.ts, called here, not re-derived); a sold unit prints SoldOut
 *   feed                the Google Shopping feed query (api/feeds/google-shopping/route.ts: verified, active, no affiliate link, a 'sell'
 *                       row in a product category, no rate unit, not a policy-excluded title)
 *   mcp                 the public buyer search (api/mcp/search): searchable verified+active; a sold id still answers, status "sold"
 *   index_notification  the sitemap the IndexNow cron diffs (sitemap.ts submittedListingWhere: verified, active, no affiliate link); a row
 *                       that leaves it (sold, hidden) is a REMOVAL notification
 * ⛔ "eligible" is OUR side only: nothing here says a destination (Merchant Center, Bing, an AI answer) accepted a peer-to-peer item or
 * shows it. Acceptance, rejection and visibility are separate evidence, recorded in Reach only when a provider reports them.
 * ⛔ A SOLD OR WITHDRAWN UNIT IS `offered: false` ON EVERY CHANNEL, because each of them reads `status` live.
 * No seller name, phone, email or account id is in the output: listing id, URL, status, revision time and channel facts only.
 */
export type ChannelId = 'html' | 'jsonld' | 'feed' | 'mcp' | 'index_notification'
export const CHANNELS: readonly ChannelId[] = ['html', 'jsonld', 'feed', 'mcp', 'index_notification']

export type ChannelRow = {
  id: string
  title: string
  description: string
  images: readonly string[]
  price: number
  /** ISO 4217 (VND for every marketplace post). */
  currency: string
  priceUnit: string | null
  listingType: string
  categorySlug: string
  categoryName: string
  subcategorySlug: string | null
  condition: string | null
  /** active | sold | hidden | … as stored. */
  status: string
  verified: boolean
  affiliateUrl: string | null
  /** Inside this edition's scope (edition-scope.ts: not the visa desk, not a teacher profile). */
  inScope: boolean
  /**
   * EVIDENCE THE LISTING WAS PUBLIC BEFORE (a publish record: its URL was in the sitemap snapshot the IndexNow cron keeps, or a compliance
   * takedown/restore is on file). A moderation takedown writes `verified: false`, which alone looks like "never reviewed"; this is what
   * tells a removal from a listing that was never public. Absent = no evidence.
   */
  wasPublic?: boolean
  updatedAt: Date | number
  postedAt: Date | number
}

export type ChannelState = {
  channel: ChannelId
  /** OUR side would include it. */
  eligible: boolean
  /** The channel presents the unit as available right now. */
  offered: boolean
  /** For the notification channel: what the next notification would be. */
  expected?: 'submit' | 'remove' | 'none'
  reason: string
}

export type ListingChannels = {
  listingId: string
  url: string
  status: string
  /** False when a visitor cannot open the page (held, parked, expired, removed): the row stays so Reach sees the removal, but price and revision are withheld. */
  viewable: boolean
  /** The price a buyer sees, in whole units of `currency` (public on the listing page). Omitted when not `viewable`. */
  price?: number
  currency: string
  /** A digest of everything a buyer can see or a feed can state: it changes when the price, title, condition or status does. Omitted when not `viewable`. */
  revision?: string
  revisedAt: string
  channels: ChannelState[]
}

const ms = (d: Date | number) => (d instanceof Date ? d.getTime() : d)
export const listingPublicUrl = (id: string, origin = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn') => `${origin}/listings/${encodeURIComponent(id)}`

/** The revision: sha256 over the fields a channel states and whether moderation passed it, first 16 hex. Not secret, not reversible to a person. */
export function revisionOf(r: Pick<ChannelRow, 'verified' | 'title' | 'price' | 'currency' | 'priceUnit' | 'condition' | 'status' | 'categorySlug' | 'subcategorySlug' | 'images' | 'description'>): string {
  const canon = JSON.stringify([r.verified, r.title, r.price, r.currency, r.priceUnit ?? '', r.condition ?? '', r.status, r.categorySlug, r.subcategorySlug ?? '', r.images.length, createHash('sha256').update(r.description).digest('hex').slice(0, 12)])
  return createHash('sha256').update(canon).digest('hex').slice(0, 16)
}

function ldInput(r: ChannelRow): ListingLdInput {
  return {
    id: r.id, url: listingPublicUrl(r.id), title: r.title, description: r.description, images: r.images, price: r.price, currency: r.currency,
    priceUnit: r.priceUnit, listingType: r.listingType, categorySlug: r.categorySlug, categoryName: r.categoryName, subcategorySlug: r.subcategorySlug,
    condition: r.condition, status: r.status, sellerId: 'redacted', sellerName: 'seller', sellerHasOwner: true, sellerIsBusiness: false, sellerOfficialPartner: false,
    imported: !!r.affiliateUrl, isBooking: false, brandName: null, areaM2: null, attributes: null, district: null, city: null,
    postedAt: new Date(ms(r.postedAt)).toISOString(), today: new Date().toISOString().slice(0, 10),
  }
}

export function listingChannels(r: ChannelRow): ListingChannels {
  const live = r.verified && r.inScope
  const active = live && r.status === 'active'
  const viewable = r.inScope && isPublicListing(r) // the repo's own "a visitor can open it" rule (storefront-gone.ts, pinned to the PDP)
  const why = (ok: boolean, yes: string, no: string) => (ok ? yes : no)
  const stateWord = !r.verified ? 'not reviewed yet' : r.status === 'sold' ? 'sold' : r.status === 'active' ? 'active' : `status ${r.status}`

  // JSON-LD: the page's own builder decides; the Offer's availability says whether the unit is on offer.
  const ld = viewable && listingLdKind(ldInput(r)) === 'goods' ? listingJsonLd(ldInput(r)) : null
  const offer = ld && typeof ld.offers === 'object' && ld.offers ? (ld.offers as Record<string, unknown>) : null
  const ldOffered = !!offer && offer.availability === 'https://schema.org/InStock'

  const feedEligible = active && !r.affiliateUrl && feedListingTypes().includes(r.listingType) && feedCategories().includes(r.categorySlug)
    && !FEED_EXCLUDED_PRICE_UNITS.includes(r.priceUnit ?? '') && r.price > 0 && feedExcluded(r.title) === null
  const sitemapEligible = active && !r.affiliateUrl
  const wasPublic = (r.verified || r.wasPublic === true) && r.inScope && !r.affiliateUrl

  const channels: ChannelState[] = [
    { channel: 'html', eligible: viewable, offered: active, reason: why(viewable, active ? 'public page, indexable' : 'public page, noindex (sold)', `no public page (${stateWord})`) },
    { channel: 'jsonld', eligible: !!ld, offered: ldOffered, reason: ld ? (ldOffered ? 'Product with an in-stock Offer' : 'Product states SoldOut') : `no Product markup (${viewable ? 'not a priced goods listing' : stateWord})` },
    { channel: 'feed', eligible: feedEligible, offered: feedEligible, reason: why(feedEligible, 'would be in the Google Shopping feed (our side only; Google has not been asked)', active ? 'not a feed row (category, type, unit, policy or link rule)' : `not in the feed (${stateWord})`) },
    { channel: 'mcp', eligible: active, offered: active, reason: why(active, 'returned by public search', viewable ? 'answers by id with status sold; not searchable' : `not served (${stateWord})`) },
    { channel: 'index_notification', eligible: sitemapEligible, offered: sitemapEligible, expected: sitemapEligible ? 'submit' : wasPublic ? 'remove' : 'none', reason: why(sitemapEligible, 'in the sitemap the notification job diffs', wasPublic ? `left the sitemap (${stateWord}): a removal notification` : 'never in the sitemap') },
  ]
  return { listingId: r.id, url: listingPublicUrl(r.id), status: r.status, viewable, ...(viewable ? { price: r.price, revision: revisionOf(r) } : {}), currency: r.currency, revisedAt: new Date(ms(r.updatedAt)).toISOString(), channels }
}
