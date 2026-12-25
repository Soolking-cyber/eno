import { homeFiledAsGoods } from '@/lib/home-rental-title'
import { priceUnitSuffix, UNIT_CODES } from '@/lib/price-unit'
import { isMonthlyRent } from '@/lib/rent-index'
import { plainSnippet } from '@/lib/strip-md'
import { isIsoDay, validThroughOf } from '@/lib/apply-by'

/**
 * THE LISTING PAGE'S STRUCTURED DATA — one pure function from a listing's fields to the one JSON-LD
 * node that page publishes, or null for none (SEO wave B, S3).
 *
 * ⛔ IT REPLACES ONE Product+Offer BLOCK THAT EVERY INDEXABLE LISTING BUT A JOB PUBLISHED, which was
 * false in five ways (measured on live eno.vn, 2026-09-27):
 *   · 25,502 rentals said the flat was FOR SALE: a sell Offer, no monthly unit, and the portal
 *     (Nhatot, Batdongsan…) as the seller, which is not the landlord;
 *   · 78 services (the partner desks' listings and 63 eSIMs) were published as used products;
 *   · a listing with no condition was published as UsedCondition, a condition the page never shows;
 *   · every offer carried a `priceValidUntil` (posted + 90 days) nobody set;
 *   · own listings published free 0–2 day shipping and "no returns", which contradicts /returns
 *     (business storefronts give 7-day returns) and describes nothing this marketplace does.
 * Google: structured data must be "a true representation of the page content", use "the most
 * specific applicable type", and not mark up "content that is not visible to readers".
 *
 * ⚠️ PURE, AND THAT IS WHY IT IS HERE AND NOT IN THE PAGE. No Prisma, no clock, no environment and no
 * edition strings, so both editions build it and a unit test covers every kind
 * (listing-jsonld.test.ts). The page passes plain fields — the day of the render among them (`today`),
 * so even the one date it compares is a value — and stays the one place that decides whether the
 * listing is indexable at all.
 *
 * WHAT EACH KIND PUBLISHES:
 *   rentals   → RealEstateListing, whose `mainEntity` is the Apartment, House, Room or Place, with a
 *               LeaseOut Offer priced per unit. Short stays → null.
 *   hire      → Service ("Car rental"), only when its rate names an hour, a day, a week or a month (hireLd).
 *   goods     → Product with an Offer (a booking: an AggregateOffer with `lowPrice`). A car, a motorbike or a home for sale
 *               names what it is BESIDE Product (`thingFor`).
 *   services  → Service, with an Offer only when there is a price.
 *   jobs      → JobPosting, only for a job an EMPLOYER posted on eno.vn (below). A linked job is null.
 *   wanted, event, anything else → null. The page keeps its BreadcrumbList either way.
 *
 * ⛔ NONE OF THEM CARRIES RETURN OR SHIPPING TERMS. Both described how *eno* fulfils a sale, and eno
 * fulfils none: publishing "returns not permitted" for a product we do not sell is a claim we have
 * no standing to make, and Google reads structured data as the merchant's own statement of terms.
 * No listing page is eligible for merchant listings anyway ("only pages where a shopper can purchase
 * a product… not pages with links to other sites"), so those blocks bought nothing but the
 * contradiction. The account-level return policy in Merchant Center is what applies to the feed.
 * ⛔ NOR `aggregateRating`/`review`: the only ratings here are the SELLER's, and Google's policy is
 * explicit that seller ratings are not product ratings.
 */

/** Everything the builder reads, as plain values. The page assembles it from the listing row. */
export type ListingLdInput = {
  id: string
  /** The page's canonical URL. Every `url` below is this, and relative photos resolve against it. */
  url: string
  /** The SOURCE title, as posted — the same string the page's <title> uses. */
  title: string
  /** The raw description; flattened here with `plainSnippet`, as the meta description is. */
  description: string
  images: readonly string[]
  price: number
  /** ISO 4217 (`currencyCode` in lib/analytics.ts turns the stored symbol into it). */
  currency: string
  priceUnit: string | null
  listingType: string
  categorySlug: string
  /** The category's English name, the same the breadcrumb prints. */
  categoryName: string
  subcategorySlug: string | null
  condition: string | null
  status: string
  sellerId: string
  sellerName: string
  /** A storefront a person or business owns (`Seller.ownerId`); importer storefronts have none. */
  sellerHasOwner: boolean
  /** The owner's account is a business (`Profile.accountType`). */
  sellerIsBusiness: boolean
  sellerOfficialPartner: boolean
  /**
   * The row came from somewhere else: it stores an `affiliateUrl` (an import or a partner's item),
   * whether or not the page trusts that link enough to show it.
   */
  imported: boolean
  /** A partner BOOKING — a ticket whose price is a floor, printed "from" (isBookingCategory). */
  isBooking: boolean
  brandName: string | null
  /** `feedIdentifiers`, so the page and the Merchant feed state one GTIN and one MPN. */
  gtin?: string
  mpn?: string
  areaM2: number | null
  /** A vehicle's model year and odometer, as the page's rows print them. */
  year?: number | null
  mileageKm?: number | null
  attributes: Record<string, unknown> | null
  district: string | null
  city: string | null
  /** When the listing appeared on eno, as the page's "Posted" line prints it (`listedAt`), ISO. */
  postedAt: string
  /** The Vietnamese calendar day this page is rendered on, YYYY-MM-DD (apply-by.ts vnDay) — what a job's apply-by is read against. */
  today: string
}

export type ListingLdKind = 'rental' | 'goods' | 'service' | 'job'

const LEASE_OUT = 'http://purl.org/goodrelations/v1#LeaseOut'

/**
 * The rentals subcategory → the thing that is let. A Map, like UNIT_CODES, so a stored slug such as
 * 'toString' finds nothing.
 * ⚠️ office-rental IS A Place, NOT an Accommodation: schema.org's Accommodation is somewhere to live,
 * and floorSize/bedroom counts are Accommodation properties, so an office publishes none of them.
 * ⚠️ SHORT STAYS AND VEHICLE HIRE ARE ABSENT ON PURPOSE: a hotel night is not a lease (null) and a car is not real estate (it is
 * a Service — HIRE_SERVICE, below). A subcategory not listed here is treated the same way, so a
 * new one publishes nothing until someone decides what it is.
 */
const RENTAL_ENTITY: ReadonlyMap<string, 'Apartment' | 'House' | 'Room' | 'Place'> = new Map([
  ['apartment-rental', 'Apartment'],
  ['house-rental', 'House'],
  ['room-rental', 'Room'],
  ['office-rental', 'Place'],
])

/** Which of the three shapes a listing takes, or null when it publishes no item at all. */
export function listingLdKind(l: Pick<ListingLdInput, 'listingType' | 'categorySlug'>): ListingLdKind | null {
  const t = l.listingType
  if (t === 'job') return 'job'
  if (t === 'wanted' || t === 'event') return null
  /**
   * ⚠️ THE CATEGORY COUNTS AS WELL AS THE TYPE. Every production rental is `rent`, but the CI fixture
   * `ci-l-4` is a `sell` row in rentals with the bare unit 'month' (scripts/ci-fixtures.ts), and the
   * rentals category takes only `rent` and `wanted` (taxonomy.ts), so a `sell` there is a rental too.
   */
  if (t === 'rent' || l.categorySlug === 'rentals') return 'rental'
  if (t === 'service') return 'service'
  if (t === 'sell' || t === 'wholesale' || t === 'free') return 'goods'
  return null
}

/**
 * The UN/CEFACT code of the unit the price is quoted per, '' for a bare price, or null when the unit
 * cannot be stated. Parsed by `priceUnitSuffix`, the function `<Price>` prints its "/ month" with, so
 * the markup and the page cannot name different units.
 */
function unitCodeOf(priceUnit: string | null): string | null {
  const suffix = priceUnitSuffix(priceUnit)
  if (suffix === null) return ''
  return UNIT_CODES.get(suffix) ?? null
}

/**
 * A rent's unit: the stored one, or MON for a bare 'VND' from the two sellers proven to store monthly
 * rent without the suffix (`isMonthlyRent`, the rent index's own rule — Batdongsan and Rever write
 * "Rent: <price>/month" into the description instead). Any other bare rent is a price with no known
 * period, so it gets no unit and, below, no Offer.
 */
function rentUnitCode(priceUnit: string | null, sellerId: string): string | null {
  const code = unitCodeOf(priceUnit)
  if (code) return code
  if (code === '' && isMonthlyRent(priceUnit, sellerId)) return 'MON'
  return null
}

/**
 * The price as an Offer states it. With a unit it goes inside a UnitPriceSpecification with a
 * `referenceQuantity`. Google's doc accepts the price there alone, and reads `offers.price` first and
 * ignores the specification when both are present.
 * ⚠️ GOODS PRICED PER KG ALSO STATE IT BARE (`bare`, owner 2026-11-30: "add plain price too"). Search Console flagged
 * every per-kg Product (the wholesale coffee) as Merchant listings 'Missing field "price" (in
 * "offers")', a critical issue, despite the doc. The cost, accepted by the owner: Google now reads
 * the per-unit amount as the item's price without its unit. The specification stays for every other
 * reader. Rentals and services are no Merchant listing, so they keep the price only in the spec.
 */
function priceFields(price: number, currency: string, unitCode: string, bare = false): Record<string, unknown> {
  if (!unitCode) return { price, priceCurrency: currency }
  return {
    ...(bare ? { price } : {}),
    priceCurrency: currency,
    priceSpecification: {
      '@type': 'UnitPriceSpecification',
      price,
      priceCurrency: currency,
      referenceQuantity: { '@type': 'QuantitativeValue', value: 1, unitCode },
    },
  }
}

/**
 * A person or a business. ⚠️ Every seller used to be published as an Organization, so a private
 * individual selling a sofa was a company. A storefront with no owner is an importer's or a partner's
 * shop, and a business account or an official partner is an organisation by definition.
 */
function sellerNode(l: ListingLdInput): Record<string, unknown> {
  const org = !l.sellerHasOwner || l.sellerIsBusiness || l.sellerOfficialPartner
  return { '@type': org ? 'Organization' : 'Person', name: l.sellerName }
}

/**
 * The condition the page's chip shows, in schema.org terms, or null to state none.
 * ⚠️ NULL IS NOT "USED". An unset condition was published as UsedCondition, a claim the page never
 * makes (the chip renders only when a condition is set). The words follow the Google feed's mapping
 * (google-shopping/route.ts), so an own item's page and its feed row agree; a stored value the feed
 * would guess at ("used" for anything else) states nothing here.
 * ⛔ A PARTNER'S GOODS KEEP THEIR STORED CONDITION. Only a booking has none (goodsLd). This once read
 * `affiliateUrl ? NewCondition : …` from the days when the only partner was VinWonders, and the
 * CellphoneS import then published its 1,009 second-hand, openly scratched phones and laptops to
 * Google as new. A boxed thing has a condition; a date on a calendar does not.
 */
function conditionOf(condition: string | null): string | null {
  if (!condition) return null
  const c = condition.toLowerCase()
  if (c === 'new' || c.includes('mới')) return 'https://schema.org/NewCondition'
  if (c.includes('refurb')) return 'https://schema.org/RefurbishedCondition'
  if (c === 'used' || c === 'like_new') return 'https://schema.org/UsedCondition'
  return null
}

/**
 * The stored photos as absolute URLs. Real rows are absolute; fixtures are `/…`, resolved against
 * the page's own origin. Anything else is dropped.
 * ⚠️ A PAGE URL THAT DOES NOT PARSE DROPS THE RELATIVE PHOTOS, IT DOES NOT THROW: this runs inside the
 * listing page's render, and markup is never worth a 500.
 */
function absoluteImages(images: readonly string[], pageUrl: string): string[] {
  let origin: string | null = null
  try { origin = new URL(pageUrl).origin } catch { origin = null }
  return images.flatMap((src) => {
    if (typeof src !== 'string') return []
    if (/^https?:\/\//i.test(src)) return [src]
    if (origin && src.startsWith('/') && !src.startsWith('//')) return [`${origin}${src}`]
    return []
  })
}

/** The fields every kind opens with: name, description and photos, each only when there is one. */
function common(l: ListingLdInput): Record<string, unknown> {
  const description = plainSnippet(l.description)
  const image = absoluteImages(l.images, l.url)
  return {
    name: l.title,
    ...(description ? { description } : {}),
    ...(image.length ? { image } : {}),
  }
}

/** A '0'–'5' room count as a number, '6' (the "6+" bucket) and up as ≥6, anything else as absent. */
function roomCount(v: unknown): number | 'six-plus' | null {
  if (typeof v !== 'string' && typeof v !== 'number') return null
  const s = String(v).trim()
  if (!/^\d{1,2}$/.test(s)) return null
  const n = Number(s)
  return n >= 6 ? 'six-plus' : n
}

/**
 * ── VEHICLE HIRE → Service with its rate (A16, 2026-12-15: 104 pages printed "600,000 đ / day" and published no item at all).
 * ⛔ ONLY A RATE THE PAGE PRINTS: a period schema.org can name, from the stored unit. A bare price is a sale price to a reader.
 * ⛔ RENT-TO-OWN IS NOT HIRE: the rider ends up owning it, so a lease rate would misstate the deal. Nothing is published.
 * ⛔ The provider is named only for a shop on eno or an official partner; an import's storefront is where it was copied from.
 * ⚠️ No availability, deposit or minimum term: the page leaves them to the chat.
 */
const HIRE_SERVICE: ReadonlyMap<string, string> = new Map([
  ['car-rental', 'Car rental'],
  ['motorbike-rental', 'Motorbike rental'],
  ['bicycle-rental', 'Bicycle rental'],
  ['ebike-rental', 'Electric bike rental'],
])
const HIRE_UNITS = new Set(['HUR', 'DAY', 'WEE', 'MON'])
const RENT_TO_OWN = /rent[\s-]*to[\s-]*own|lease[\s-]*to[\s-]*own|thuê\s+(?:để\s+)?(?:mua|sở hữu)|thuê\s+trả\s+góp/iu

function hireLd(l: ListingLdInput, serviceType: string): Record<string, unknown> | null {
  const unitCode = unitCodeOf(l.priceUnit)
  if (!unitCode || !HIRE_UNITS.has(unitCode) || !Number.isFinite(l.price) || l.price <= 0) return null
  if (RENT_TO_OWN.test(l.title) || RENT_TO_OWN.test(l.description)) return null
  return {
    '@context': 'https://schema.org',
    '@type': 'Service',
    url: l.url,
    ...common(l),
    serviceType,
    ...(!l.imported || l.sellerOfficialPartner ? { provider: sellerNode(l) } : {}),
    category: l.categoryName,
    offers: { '@type': 'Offer', businessFunction: LEASE_OUT, url: l.url, ...priceFields(l.price, l.currency, unitCode) },
  }
}

/** The rooms and the address the page prints. ⚠️ schema.org types numberOfBathroomsTotal as an Integer only, so "6 or more" cannot be stated. */
function roomFields(l: ListingLdInput): Record<string, unknown> {
  const beds = roomCount(l.attributes?.bedrooms)
  const baths = roomCount(l.attributes?.bathrooms)
  return {
    // The stored '6' is the "6+" bucket (taxonomy.ts ROOM_COUNT_TOP), so it states a minimum.
    ...(beds === 'six-plus' ? { numberOfBedrooms: { '@type': 'QuantitativeValue', minValue: 6 } } : beds !== null ? { numberOfBedrooms: beds } : {}),
    ...(typeof baths === 'number' ? { numberOfBathroomsTotal: baths } : {}),
  }
}
function floorSize(l: ListingLdInput): Record<string, unknown> {
  return typeof l.areaM2 === 'number' && Number.isFinite(l.areaM2) && l.areaM2 > 0
    ? { floorSize: { '@type': 'QuantitativeValue', value: l.areaM2, unitCode: 'MTK' } }
    : {}
}
function placeAddress(l: ListingLdInput): Record<string, unknown> {
  return {
    '@type': 'PostalAddress',
    ...(l.district ? { addressLocality: l.district } : {}),
    ...(l.city ? { addressRegion: l.city } : {}),
    addressCountry: 'VN',
  }
}

function rentalLd(l: ListingLdInput): Record<string, unknown> | null {
  const hire = l.subcategorySlug ? HIRE_SERVICE.get(l.subcategorySlug) : undefined
  if (hire) return hireLd(l, hire)
  // No subcategory: 569 rentals, mostly Batdongsan warehouses, land and "other" — a Place, nothing more.
  const entity = !l.subcategorySlug ? 'Place' : RENTAL_ENTITY.get(l.subcategorySlug)
  if (!entity) return null
  const isAccommodation = entity !== 'Place'
  const mainEntity: Record<string, unknown> = {
    '@type': entity,
    ...(isAccommodation ? { ...floorSize(l), ...roomFields(l) } : {}),
    address: placeAddress(l),
    // ⛔ NO `geo` (owner decision S-b): Batdongsan stores six decimals, which can pinpoint a house.
  }
  /**
   * ⚠️ NO seller, availability, itemCondition or priceValidUntil. The portal an import comes from is
   * not the landlord, whether a flat is still free cannot be checked (Batdongsan cannot be re-read at
   * all), and a lease has no condition. An Offer whose period is unknown is dropped entirely: a rent
   * with no unit is not a statement anyone can check.
   */
  const unitCode = rentUnitCode(l.priceUnit, l.sellerId)
  const offers = unitCode && Number.isFinite(l.price) && l.price > 0
    ? { '@type': 'Offer', businessFunction: LEASE_OUT, url: l.url, ...priceFields(l.price, l.currency, unitCode) }
    : null
  return {
    '@context': 'https://schema.org',
    '@type': 'RealEstateListing',
    url: l.url,
    ...common(l),
    /**
     * ⚠️ ONLY ON AN OWN RENTAL (owner decision S-c). An import's "Posted" date is the day eno imported
     * the ad, not the day its landlord posted it, so it would state a date nobody posted on.
     */
    ...(l.imported ? {} : { datePosted: l.postedAt }),
    mainEntity,
    ...(offers ? { offers } : {}),
  }
}

/**
 * ── WHAT A CAR, A MOTORBIKE OR A HOME FOR SALE IS, BESIDE Product (owner 2026-12-25: "best recommended practices").
 * Google: "use the most specific applicable type"; its Product guide wants `["Product", "Car"]`, because a Car alone is not read
 * as a product. schema.org pairs a room with Product the same way (docs/hotels.html). Product stays, and with it the price.
 * ⛔ ONLY FACTS THE PAGE PRINTS, and only words the form offers: a stored value outside the list states nothing.
 * ⛔ NO floorSize ON A HOUSE FOR SALE: "Diện tích" of a Vietnamese house is its LAND (98 m², 7×14, on five floors).
 */
const SALE_THING: ReadonlyMap<string, string> = new Map([
  ['vehicles/car', 'Car'], ['vehicles/motorbike', 'Motorcycle'],
  ['property/apartment', 'Apartment'], ['property/house', 'House'], ['property/land', 'Place'], ['property/office-retail', 'Place'],
])
const FUEL: ReadonlyMap<string, string> = new Map([['petrol', 'Petrol'], ['diesel', 'Diesel'], ['hybrid', 'Hybrid'], ['electric', 'Electric']])
const TRANSMISSION: ReadonlyMap<string, string> = new Map([['automatic', 'Automatic'], ['manual', 'Manual']])

function thingFor(l: ListingLdInput): { type: string; facts: Record<string, unknown> } | null {
  const type = SALE_THING.get(`${l.categorySlug}/${l.subcategorySlug}`)
  if (!type) return null
  if (l.categorySlug === 'property') {
    return { type, facts: { ...(type === 'Apartment' ? floorSize(l) : {}), ...(type === 'Place' ? {} : roomFields(l)), address: placeAddress(l) } }
  }
  const fuel = FUEL.get(String(l.attributes?.fuel))
  const transmission = TRANSMISSION.get(String(l.attributes?.transmission))
  // An odometer of 0 is "not given": the page prints no row for it.
  return { type, facts: {
    ...(typeof l.year === 'number' && l.year > 0 ? { vehicleModelDate: String(l.year) } : {}),
    ...(typeof l.mileageKm === 'number' && l.mileageKm > 0 ? { mileageFromOdometer: { '@type': 'QuantitativeValue', value: l.mileageKm, unitCode: 'KMT' } } : {}),
    ...(fuel ? { fuelType: fuel } : {}),
    ...(transmission ? { vehicleTransmission: transmission } : {}),
  } }
}

function goodsLd(l: ListingLdInput): Record<string, unknown> | null {
  const unitCode = unitCodeOf(l.priceUnit)
  // A unit with no UN/CEFACT code ('VND/bag') cannot be stated, and a price without it would be false.
  if (unitCode === null) return null
  if (!Number.isFinite(l.price) || l.price < 0) return null
  // "Free" is a price only on a giveaway; a `sell` at 0 is a price nobody set.
  if (l.price === 0 && l.listingType !== 'free') return null
  const condition = conditionOf(l.condition)
  /**
   * ⚠️ A BOOKING'S PRICE IS A FLOOR. The page prints "from": the partner sets the real amount at
   * checkout by date, so the markup states the lowest price, not an offer at it, and no condition (a
   * date on a calendar has none). A booking priced per unit is not a shape anything stores; it
   * publishes nothing rather than a floor without its unit.
   */
  if (l.isBooking && unitCode) return null
  const offers = l.isBooking
    ? { '@type': 'AggregateOffer', url: l.url, lowPrice: l.price, priceCurrency: l.currency }
    : {
        '@type': 'Offer',
        url: l.url,
        // Bare only per kilogram: a weight price is still the price of what is sold. A goods price per
        // day/week/month is a hire, and stated bare it would read as a sale at the hire rate.
        ...priceFields(l.price, l.currency, unitCode, unitCode === 'KGM'),
        availability: l.status === 'sold' ? 'https://schema.org/SoldOut' : 'https://schema.org/InStock',
        ...(condition ? { itemCondition: condition } : {}),
        seller: sellerNode(l),
      }
  // A booking is a ticket, whatever shelf it stands on.
  const thing = l.isBooking ? null : thingFor(l)
  return {
    '@context': 'https://schema.org',
    '@type': thing ? ['Product', thing.type] : 'Product',
    ...common(l),
    ...thing?.facts,
    sku: l.id,
    ...(l.brandName ? { brand: { '@type': 'Brand', name: l.brandName } } : {}),
    ...(l.gtin ? { gtin: l.gtin } : {}),
    ...(l.mpn ? { mpn: l.mpn } : {}),
    category: l.categoryName,
    offers,
  }
}

function serviceLd(l: ListingLdInput): Record<string, unknown> {
  /**
   * ⚠️ A SERVICE AT PRICE 0 HAS NO Offer, NOT AN OFFER AT 0: the free eSIMs and the trip desk's
   * planning cost nothing up front, and "0 VND" is not a price anyone quoted. A unit with no code
   * drops the Offer the same way.
   */
  const unitCode = unitCodeOf(l.priceUnit)
  const offers = unitCode !== null && Number.isFinite(l.price) && l.price > 0
    ? { '@type': 'Offer', url: l.url, ...priceFields(l.price, l.currency, unitCode) }
    : null
  return {
    '@context': 'https://schema.org',
    '@type': 'Service',
    url: l.url,
    ...common(l),
    provider: sellerNode(l),
    category: l.categoryName,
    ...(offers ? { offers } : {}),
  }
}

/**
 * ── A JOB AN EMPLOYER POSTED HERE → JobPosting (owner 2026-12-06, "1 by 1 go": the agentic-commerce audit found that
 * first-party jobs carried no structured data, so Google's job search and the agents that read it could not see them).
 *
 * ⛔ ONLY A FIRST-PARTY, LIVE JOB FROM AN ORGANISATION. Null for:
 *   · a LINKED job (`imported`: the posting lives on a board or a school's careers site and is applied for there — eno
 *     marked those up never, on purpose: jobs-vietnam-expats/page.tsx);
 *   · a job that is not `active` (Google's policy: a filled or closed job must not stay marked up);
 *   · a private person's post (a tutor wanted by a parent): `hiringOrganization` is an Organization in Google's guide,
 *     and a person published as one is a false statement. Organisation = the seller rule `sellerNode` uses.
 *   · a job whose "Apply by" day has passed in Vietnam (below): Google's policy again — an expired job is not marked up.
 * WHAT IT STATES, all of it already on the page: the title, the seller's text, the posting date, the employer (the
 * storefront's name), the employment type the form records (`jobtype`; the Internship shelf is INTERN), the place
 * (district, city, Vietnam), TELECOMMUTE beside it for a remote job with applicants in Vietnam (below), the salary when the price
 * has a period, and `validThrough` when the job states its apply-by day (below).
 * ⛔ validThrough IS THE EMPLOYER'S OWN "APPLY BY" DAY (owner, 2026-12-09 — Search Console's Job Postings report: "Missing field
 * validThrough"), as the page prints it: the end of that day in Vietnam, `<day>T23:59:59+07:00` (apply-by.ts validThroughOf).
 * Until then a direct post stored no closing date, and a guessed one would have been a claim, so the markup carried none
 * (2026-12-06); since 2026-12-09 the post form asks for the day (required from tomorrow to 180 days ahead), so the date is
 * the employer's statement, not ours. A job posted before that, or by an API client that sends none, still carries no
 * validThrough. ⚠️ THE PAGE IS ISR-CACHED FOR UP TO 30 DAYS: a page rendered before the day keeps its JobPosting after it,
 * but with that validThrough, which is how Google reads a job as expired; the next render returns null.
 * ⛔ NO directApply (applying means signing in to chat, not a one-step form), NO salary for a price of 0, a unit with no
 * period, or a row whose page prints the seller's salary words (`salaryText`) instead of the figure — EXCEPT the one wording
 * that is plainly a figure (2026-12-17, Search Console "Missing field baseSalary" on La Mia Casa's job, whose page prints
 * "25–28 million VND/month"): a monthly range in whole millions whose LOWER figure is the job's own price. That states the
 * range the page prints, as `minValue`/`maxValue`; any other wording still states no figure (statedMonthlyRange).
 */
const EMPLOYMENT_TYPE: ReadonlyMap<string, string> = new Map([
  ['fulltime', 'FULL_TIME'],
  ['parttime', 'PART_TIME'],
  ['contract', 'CONTRACTOR'],
  ['freelance', 'CONTRACTOR'],
  ['temporary', 'TEMPORARY'],
])
/** "25–28 million VND/month", "25-28 triệu/tháng": a monthly range in whole millions, and nothing else around it. */
const MILLION_RANGE = /^(\d{1,3})\s*[–-]\s*(\d{1,3})\s*(?:million|triệu|tr)\.?(?:\s*(?:VND|VNĐ|đ|₫))?(?:\s*\/\s*|\s+(?:a|per|mỗi|một)\s+)(?:month|tháng)$/iu
/** The Salary facet's top, in millions a month (taxonomy.ts, jobs: 0–100): a higher ceiling is not stated as a figure. */
const SALARY_TOP_M = 100
/**
 * The range a job's `salaryText` prints, in đồng, when it is a MILLION_RANGE whose lower figure is the job's own price (above 0)
 * and whose upper figure is within the Salary facet; else null. NFC first: a decomposed "triệu" reads the same.
 */
function statedMonthlyRange(text: string, price: number): { min: number; max: number } | null {
  if (!Number.isFinite(price) || price <= 0) return null
  const m = MILLION_RANGE.exec(text.normalize('NFC').replace(/\s+/g, ' ').trim())
  if (!m) return null
  const min = Number(m[1]) * 1_000_000
  const max = Number(m[2]) * 1_000_000
  return max > min && max <= SALARY_TOP_M * 1_000_000 && min === price ? { min, max } : null
}

/** UN/CEFACT unit (UNIT_CODES) → the salary period Google's `unitText` takes. */
const SALARY_PERIOD: ReadonlyMap<string, string> = new Map([['HUR', 'HOUR'], ['DAY', 'DAY'], ['WEE', 'WEEK'], ['MON', 'MONTH']])

/** The attribute's value(s) as strings: the form stores one string, an older row may hold a list. */
function attrValues(attributes: Record<string, unknown> | null, key: string): string[] {
  const v = attributes?.[key]
  if (typeof v === 'string') return [v]
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : []
}

/**
 * Whose job publishes a JobPosting: a live first-party job (not imported) of an organisation — a business account or an
 * official partner — or of a seller with no owner account (eno's own). ONE predicate: the listing page's `unavailable_after`
 * (src/lib/listing-end.ts) is set on exactly these pages, the ones Reach reports to Google's Indexing API when they change.
 */
export function publishesJobPosting(l: Pick<ListingLdInput, 'imported' | 'status' | 'sellerHasOwner' | 'sellerIsBusiness' | 'sellerOfficialPartner'>): boolean {
  if (l.imported || l.status !== 'active') return false
  return !(l.sellerHasOwner && !l.sellerIsBusiness && !l.sellerOfficialPartner)
}

function jobLd(l: ListingLdInput): Record<string, unknown> | null {
  if (!publishesJobPosting(l)) return null
  // The apply-by day as the page prints it; a value that is not a real day states nothing. Past (before today in Vietnam —
  // the day itself still takes applications) → no JobPosting at all.
  const stated = l.attributes?.applyBy
  const applyBy = isIsoDay(stated) ? stated : null
  if (applyBy && applyBy < l.today) return null
  // Case-blind, as the page reads a value (facet-value.tsx): an API's 'Remote' is the same option.
  const types = attrValues(l.attributes, 'jobtype').map((t) => t.trim().toLowerCase()).filter(Boolean)
  const employmentType = [
    ...new Set([...types.map((t) => EMPLOYMENT_TYPE.get(t)), l.subcategorySlug === 'internship' ? 'INTERN' : undefined].filter((x): x is string => !!x)),
  ]
  // Remote by the WORK MODE the employer chose, every value of it "remote" — the row the page prints as "Remote (Vietnam)".
  // Never a hybrid or on-site job: Google takes TELECOMMUTE for fully remote work only (review, 2026-12-08). With no work mode, a
  // job type of "remote" or the Remote/Freelance shelf (where on-site freelance work sits too) leaves it unknown whether there is
  // a work site at all, so the job publishes nothing rather than a guess either way.
  const modes = attrValues(l.attributes, 'workMode').map((m) => m.trim().toLowerCase()).filter(Boolean)
  if (!modes.length && (types.includes('remote') || l.subcategorySlug === 'remote-freelance')) return null
  const remote = modes.length > 0 && modes.every((m) => m === 'remote')
  /**
   * ⛔ A REMOTE JOB IS TELECOMMUTE FOR APPLICANTS IN VIETNAM (owner, 2026-12-08: "applicants in Vietnam ok"). Google refuses a
   * TELECOMMUTE job without `applicantLocationRequirements` (Search Console on Axcela's post, 2026-12-08: "Missing field",
   * so no job box at all). eno.vn is a job board for Vietnam, so the country is the board's, stated as eno.vn's own rule —
   * it replaces the 2026-12-06 call that left it out as a claim no employer made. The page says it too, as Google requires: the
   * work mode's Remote option reads "Remote (Vietnam)" on the job page and in the posting form (taxonomy.ts). The place the post gives stays beside it
   * (Google's "a work site in Detroit, or at home"); a remote job with no place states the country alone, which Google
   * takes for a fully remote job.
   */
  const place = !!(l.district || l.city)
  // A job's price is its MONTHLY salary by construction (taxonomy.ts salaryPriceFor), so a bare unit is a month — the
  // page prints " / month" after it the same way. When the page prints the seller's own salary words instead
  // (`salaryText`), the markup states no figure: the number would not be what the reader sees.
  const unit = unitCodeOf(l.priceUnit)
  const period = unit === '' ? 'MONTH' : SALARY_PERIOD.get(unit ?? '')
  const salaryText = typeof l.attributes?.salaryText === 'string' && l.attributes.salaryText.trim() !== ''
  const statedRange = salaryText && period === 'MONTH' && l.currency === 'VND' ? statedMonthlyRange(String(l.attributes?.salaryText), l.price) : null
  const salary = statedRange
    ? { '@type': 'MonetaryAmount', currency: l.currency, value: { '@type': 'QuantitativeValue', minValue: statedRange.min, maxValue: statedRange.max, unitText: period } }
    : !salaryText && period && Number.isFinite(l.price) && l.price > 0
      ? { '@type': 'MonetaryAmount', currency: l.currency, value: { '@type': 'QuantitativeValue', value: l.price, unitText: period } }
      : null
  const description = plainSnippet(l.description)
  return {
    '@context': 'https://schema.org',
    '@type': 'JobPosting',
    url: l.url,
    title: l.title,
    description: description || l.title,
    datePosted: l.postedAt,
    hiringOrganization: { '@type': 'Organization', name: l.sellerName },
    ...(employmentType.length ? { employmentType: employmentType.length === 1 ? employmentType[0] : employmentType } : {}),
    ...(place || !remote ? {
      jobLocation: {
        '@type': 'Place',
        address: {
          '@type': 'PostalAddress',
          ...(l.district ? { addressLocality: l.district } : {}),
          ...(l.city ? { addressRegion: l.city } : {}),
          addressCountry: 'VN',
        },
      },
    } : {}),
    ...(remote ? { jobLocationType: 'TELECOMMUTE', applicantLocationRequirements: { '@type': 'Country', name: 'Vietnam' } } : {}),
    ...(salary ? { baseSalary: salary } : {}),
    ...(applyBy ? { validThrough: validThroughOf(applyBy) } : {}),
  }
}

/** The one JSON-LD item a listing page publishes, or null for none. */
export function listingJsonLd(l: ListingLdInput): Record<string, unknown> | null {
  // A home for rent filed as goods is no product, and its offer names no rent period: nothing is said until it is refiled (A11).
  if (homeFiledAsGoods(l)) return null
  switch (listingLdKind(l)) {
    case 'rental': return rentalLd(l)
    case 'goods': return goodsLd(l)
    case 'service': return serviceLd(l)
    case 'job': return jobLd(l)
    default: return null
  }
}
