import { ENO_RUN_SELLER_IDS } from '@/lib/eno-run-sellers'
import { scopedListingWhere } from '@/lib/edition-scope'
import { db } from '@/lib/db'
import { LISTING_FEED_SELECT, serializeFeedListing } from '@/lib/serialize'
import { NextResponse } from 'next/server'
import { plainSnippet } from '@/lib/strip-md'
import { SITE_NAME } from '@/lib/edition'
import {
  feedCategories, feedListingTypes, FEED_EXCLUDED_PRICE_UNITS, isMockImages, goodsFeedExcluded, feedAuthError, feedCacheHeaders,
  feedStock, gpcFor, feedIdentifiers, feedApparel, isApparel,
} from '@/lib/product-feed'

// Helper to escape XML special characters
function escapeXml(unsafe: string): string {
  return unsafe
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;')
}

// ⚠️ WS6 — NOT MIGRATED, for the same four reasons as its Meta sibling
// (src/app/api/feeds/facebook-catalog/route.ts) — WS6 audit, 2026-08-06:
//   · `feedAuthError()` is HTTP Basic: it resolves the caller itself and answers a PROSE 401 (the
//     body is `Unauthorized`, not JSON) carrying `WWW-Authenticate`, `Cache-Control: no-store` and
//     `Vary: Authorization`. `auth:` speaks only Supabase sessions and `apiFail()` carries no
//     headers.
//   · Unconfigured (no FEED_USER/FEED_PASSWORD) the feed is deliberately OPEN — a guest gets 200
//     and the catalog, so any authed mode would 401 the normal caller.
//   · The success body is `application/xml` plus `feedCacheHeaders()`; a plain-object return is
//     always JSON with no headers.
//   · The catch emits `{"error":"Internal Server Error"}` — prose, not an ApiErrorCode, and not the
//     `{"error":"internal_error"}` route() produces.
// Auth, rate limit and body would all be empty, so the wrapper buys nothing here regardless.
export async function GET(req: Request) {
  // Same Basic-Auth protection as the Meta feed (Google Merchant supports a
  // scheduled-fetch login). Open until FEED_USER/FEED_PASSWORD are set.
  const authError = feedAuthError(req)
  if (authError) return authError

  try {
    const excludeMock =
      new URL(req.url).searchParams.get('exclude_mock') === '1' ||
      process.env.CATALOG_EXCLUDE_MOCK === 'true'

    const listings = await db.listing.findMany({
      // Only items actually FOR SALE (not rent/wanted/job/service/free/event) and
      // only in product categories — everything else isn't Shopping-eligible.
      // ⚠️ DEFENCE IN DEPTH. This feed is clean TODAY only by accident of taxonomy — FEED_CATEGORIES
      // omits 'services' and the desk's rows are listingType 'service'. Re-categorise ONE product
      // and eno's e-Visa service enters the licensed company's live Merchant Center / Meta ad
      // catalog. The accident becomes a guarantee here.
      //
      // No try/catch around this: a DeskResolutionError must 500 rather than emit an unfiltered
      // feed, because a bad feed is a licensing breach that nobody notices.
      /**
       * ⛔ NO AFFILIATE ROWS IN THE GOOGLE FEED (owner, 2026-09-20, on the Merchant Center banner
       * "Fix Affiliates issue that prevents your products from showing on Google").
       *
       * Merchant Center requires the purchase to COMPLETE on the claimed domain. An affiliate row's
       * landing page is an eno.vn PDP whose buy button hands the visitor to CellphoneS / Tiki / Thế
       * Giới Di Động through `go.isclix.com`, so Google classifies it as affiliate content and
       * withholds the whole account's free listings. Measured 2026-09-18: 82,084 of 82,130 live sale
       * listings carry an `affiliateUrl`, so this filter is not a trim — it is nearly the entire
       * feed, and what remains is the genuinely peer-to-peer catalogue.
       *
       * ⚠️ NOT A FEED BUG, AND FEED TUNING NEVER FIXED IT. The attribute pass on 2026-09-18 made the
       * rows themselves correct (53 categories, clean identifiers) and did not move this, because the
       * objection is to the landing page, not the row. Google had already reached the same verdict
       * organically — 756 of 45,117 submitted URLs indexed, 1.7% — which is why affiliate rows left
       * sitemap.xml on 2026-09-17. Submitting them anyway risks an account-level strike, which is far
       * harder to undo than a pause.
       * ⛔ THE META FEED DELIBERATELY KEEPS THEM (`/api/feeds/facebook-catalog`): Meta's catalogue
       * policy admits redirect destinations, that catalogue is live and clean, and it is the one
       * actually earning traffic. Do not "make the two feeds consistent" — they answer to different
       * rules, and this asymmetry is the point.
       *
       * ⚠️ `affiliateUrl: null` MATCHES SQL NULL ONLY — an EMPTY STRING would sail through and ship
       * the exact rows this filter exists to withhold. A reviewer raised that on 2026-09-20 and it
       * was measured rather than argued: across the live+verified set there are **79 NULL, 0 empty,
       * 0 whitespace-only and 79,575 real affiliate URLs**, so the clause selects precisely the
       * non-affiliate catalogue today. Recorded because the next reader will wonder the same thing.
       * ⛔ IF THE IMPORTER EVER STARTS WRITING `''`, THIS FILTER SILENTLY RE-BROADENS and the feed
       * earns the account strike again — so that is the thing to check here, not the clause itself.
       */
      where: await scopedListingWhere({
        verified: true,
        status: 'active',
        affiliateUrl: null,
        // ⛔ NOR A SHOP WITH A PUBLIC "Buy at <shop>" BUTTON (owner, 2026-12-24; it reverses the 2026-11-15 "Home and Google"):
        // its page now hands the buyer to the shop for a commission, which Merchant Center does not allow in free listings
        // ("You're not allowed to use Shopping to promote affiliate … links"). By storefront, never by purchase link.
        sellerId: { notIn: [...ENO_RUN_SELLER_IDS] },
        listingType: { in: feedListingTypes() },
        category: { slug: { in: feedCategories() } },
        // A rate (an hourly service) is not a product price — product-feed.ts FEED_EXCLUDED_PRICE_UNITS.
        priceUnit: { notIn: [...FEED_EXCLUDED_PRICE_UNITS] },
      }),
      /**
       * ⚠️ `select`, NOT `include`, AND AN EXPLICIT `take`. This was
       * `include: { category: true, seller: true }` with no limit, on a URL Google Merchant and Meta
       * fetch UNATTENDED. The include joined every Seller scalar — phone and email — into a feed
       * that reads NOT ONE field from it; before this change the only occurrence of that relation in
       * the whole file WAS the include. PII was loaded, held in memory and discarded.
       *
       * ⚠️ STILL NO `take`, DELIBERATELY. Bounding this query was tried and reverted — see the note
       * on LISTING_FEED_SELECT in src/lib/serialize.ts. Truncating an authoritative catalog feed
       * DELISTS the omitted items from Google Shopping and Meta, which is worse than the unbounded
       * read it was meant to fix. Streaming is the real answer and is not done yet.
       */
      select: LISTING_FEED_SELECT,
      orderBy: { postedAt: 'desc' },
    })

    // Resolve real product brands (one query) so each item carries its own brand,
    // not a placeholder — placeholder brands break Merchant matching + policy.
    const brandSlugs = Array.from(new Set(listings.map((l) => l.brandSlug).filter(Boolean))) as string[]
    const brandRows = brandSlugs.length
      ? await db.brand.findMany({ where: { slug: { in: brandSlugs } }, select: { slug: true, name: true } })
      : []
    const brandName = new Map(brandRows.map((b) => [b.slug, b.name]))

    const hostUrl = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'

    // ⛔ NO "Your Trusted Vietnam Network" / "Trusted classifieds" (owner 2026-10-04, retiring unbacked
    // trust claims — this channel text reaches Merchant Center), and the deployment's own name rather
    // than a typed "eno.vn".
    let xml = `<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:g="http://base.google.com/ns/1.0">
  <channel>
    <title>${escapeXml(SITE_NAME)}</title>
    <link>${hostUrl}</link>
    <description>Classifieds listings for expats. Moving sales, rentals, jobs and more.</description>
    <language>vi-vn</language>
`

    // Tallied and returned on X-Feed-Excluded — see the note in the facebook-catalog route.
    const excluded: Record<string, number> = {}

    for (const l of listings) {
      const listing = serializeFeedListing(l)
      if (excludeMock && isMockImages(listing.images)) continue
      const baseTitle = listing.titleVi || listing.title

      /**
       * Lawful here, refused by Google Shopping's policy — the SAME list Meta is filtered against
       * (FEED_EXCLUDE_RULES), because both platforms ban these classes. Filtering one feed and not
       * the other is how the two catalogues drift apart.
       */
      const refused = goodsFeedExcluded(baseTitle)
      if (refused) { excluded[refused] = (excluded[refused] ?? 0) + 1; continue }
      // Same language preference as the title above — the channel declares <language>vi-vn</language>,
      // so an English description here contradicts the feed's own header. See the note in the
      // facebook-catalog route.
      const displayDesc = listing.descriptionVi || listing.description
      const itemUrl = `${hostUrl}/listings/${listing.id}?utm_source=google&utm_medium=shopping`
      const imageUrl = listing.images[0] || `${hostUrl}/placeholder.png`
      const extraImages = listing.images.slice(1, 11)

      // Real brand for this item (canonical catalogue name), if known.
      const bName = l.brandSlug ? brandName.get(l.brandSlug) ?? null : null
      /**
       * Lead the title with brand, then model — the two tokens a shopping query is most often
       * built from, in the order Google reads them.
       *
       * ⚠️ BOTH ARE APPENDED ONLY WHEN ABSENT. A merchant title is usually already
       * "Mipow IRONBULL BJ18A-RD …", and prefixing a brand it already carries costs the 70-odd
       * characters that actually render before the truncation — measured 2026-09-18, 24.8% of
       * titles already exceed that, so there is nothing spare to spend on a duplicate.
       */
      const has = (s: string | null | undefined) => !!s && baseTitle.toLowerCase().includes(s.toLowerCase())
      const title = [bName && !has(bName) ? bName : null, l.model && !has(l.model) ? l.model : null, baseTitle]
        .filter(Boolean).join(' ')

      const ident = feedIdentifiers(l)
      const apparel = isApparel(l.category.slug, l.subcategorySlug) ? feedApparel(l) : null

      // Condition → new | used | refurbished (match the Meta feed)
      const cond = listing.condition?.toLowerCase() || ''
      const condition = listing.condition === 'new' || cond.includes('mới') ? 'new'
        : cond.includes('refurb') ? 'refurbished' : 'used'

      const currencyCode = listing.currency === '₫' ? 'VND' : 'USD'
      const formattedPrice = `${listing.price} ${currencyCode}`
      const gpc = gpcFor(l.category.slug, l.subcategorySlug)
      const tag = (name: string, value: string | undefined) =>
        value ? `      <g:${name}>${escapeXml(value)}</g:${name}>\n` : ''

      xml += `    <item>
      <g:id>${escapeXml(listing.id)}</g:id>
      <g:title>${escapeXml(title.slice(0, 150))}</g:title>
      <g:description>${escapeXml(plainSnippet(displayDesc).slice(0, 500))}</g:description>
      <g:link>${escapeXml(itemUrl)}</g:link>
      <g:image_link>${escapeXml(imageUrl)}</g:image_link>
${extraImages.map((img) => `      <g:additional_image_link>${escapeXml(img)}</g:additional_image_link>`).join('\n')}${extraImages.length ? '\n' : ''}      <g:condition>${condition}</g:condition>
      <g:price>${formattedPrice}</g:price>
      <g:availability>${feedStock(l)}</g:availability>
      <g:product_type>${escapeXml(listing.category.name)}</g:product_type>
${tag('google_product_category', gpc)}${tag('brand', bName ?? undefined)}${tag('gtin', ident.gtin)}${tag('mpn', ident.mpn)}${ident.identifierExists ? '      <g:identifier_exists>no</g:identifier_exists>\n' : ''}${apparel ? tag('color', apparel.color) + tag('size', apparel.size) + tag('gender', apparel.gender) + tag('age_group', apparel.ageGroup) : ''}    </item>
`
    }

    xml += `  </channel>
</rss>`

    /**
     * ⚠️ A RESPONSE HEADER IS NOT OBSERVABILITY. `X-Feed-Excluded` below is convenient for a
     * curl, but it is spread alongside `feedCacheHeaders()` so a CDN hit returns whatever build
     * filled the cache, and Meta and Google never show you response headers at all — so
     * the tally is ALSO logged, where the box's container logs keep it. The whole reason
     * these rules exist is that a silent rejection went unnoticed for weeks; a silent
     * exclusion would be the same mistake wearing the other hat.
     * ⚠️ AND IT CARRIES THE DENOMINATOR. `{medical: 60}` and `{medical: 5400}` read identically
     * without one; against the eligible row count, a rule that suddenly takes 8% of the catalogue
     * is obvious at a glance.
     */
    if (Object.keys(excluded).length) console.info('google-shopping: withheld %o of %d eligible rows', excluded, listings.length)

    return new Response(xml, {
      headers: {
        'Content-Type': 'application/xml; charset=utf-8',
        'X-Feed-Excluded': JSON.stringify(excluded),
        ...feedCacheHeaders(),
      },
    })
  } catch (error) {
    console.error('Failed to generate Google Shopping feed:', error)
    return NextResponse.json({ error: 'Internal Server Error' }, { status: 500 })
  }
}
