import { ShopBuyLink } from '@/components/marketplace/shop-buy-button'
import Link from 'next/link'
import { Tr } from '@/context/language-context'
import Image from 'next/image'
import { scopedListingWhere } from '@/lib/edition-scope'
import { db } from '@/lib/db'
import { safeParse, serializeListing } from '@/lib/serialize'
import { localizeListingTitles } from '@/lib/translate'
import { isMockImageUrl } from '@/lib/listing-image'
import { categoryFor, subcategoryFor } from '@/lib/feed-taxonomy'
import { ArrowRight } from '@/components/ui/icons'
import { cn } from '@/lib/utils'
import { diversifyRail } from '@/lib/feed-diversity'
import { provinceWhere } from '@/lib/province-match'
import { ImageMark } from './image-mark'
import { CARD_APPROX, CARD_BODY, CARD_META, CARD_PRICE, TITLE_LINE } from '@/lib/card-text'
import { cardCompactAbove } from '@/lib/vnd'
import { LISTING_CARD_SIZES, LISTING_GRID } from './listing-grid'
import { Price } from './price'
import { seoLandingWhere, type SeoLandingTarget } from './seo-landing-where'
import { seoBrowseHref, type SeoBrowseTarget } from './seo-landing-href'
import { LocalizedLink } from './localized-link'

/**
 * THE LIVE LISTING RAIL OF THE SEO PAGES — one query and one markup for SeoLanding (the category
 * landing pages) and SeoArticle (the long-form guides), extracted from seo-landing.tsx (C-GUIDES-CTA,
 * 2026-09-29). A guide about renting ended on "Keep reading" with one inventory link in 6,455px; it now
 * ends on the homes it has just explained how to rent, from the same predicate the housing landing uses.
 *
 * ⚠️ ONE TARGET, SO THE RAIL AND ITS "BROWSE" LINK AGREE: `seoLandingWhere` builds the rows,
 * `seoBrowseHref` the destination, from the same target (see both modules' headers). ⚠️ ONE EXCEPTION,
 * DECIDED IN seo-landing-href.ts: a `subcategoryIn` of several kinds (the housing pages' homes) has no
 * feed param, so its link opens the category hub — a superset of the rail, until `homes=1` lands
 * (src/lib/rental-homes.ts). The query moved
 * here VERBATIM — the accessory guard for model pages, the photo-first partition for subcategory sets,
 * the price order for narrowed pages; only the hover zoom on the photo is gone (below).
 */

/** Shelves whose products are made FOR a device. A model page's rail must never show one. */
const ACCESSORY_SHELVES = new Set(['phone-cases', 'screen-protectors', 'cables-chargers', 'power-banks', 'accessories'])

export type SeoRailTarget = SeoLandingTarget & SeoBrowseTarget & {
  /**
   * `recent` — featured-then-newest even on a narrowed rail. A guide's rail is a window on what is for sale,
   * not a price ranking (phone-guides-rail.ts); the landing pages keep the default, which sorts a narrowed
   * rail by price because their question is what a thing costs.
   */
  order?: 'recent'
  /** See SeoContent.railCity. */
  railCity?: 'hcmc'
}
type RailListing = ReturnType<typeof serializeListing>

/**
 * The rail's browse link as the page wants it followed. A guide whose own CTA already points at the same
 * narrowed feed URL passes the CTA's props here (`rel: 'nofollow'`, `prefetch: false` — a query string
 * on the self-canonical `/` is not a page to rank, and a guide is read for minutes, so a prefetched feed
 * is wasted bytes), so the button and the rail's link agree. Left out, Next's defaults apply, as before.
 * `href` overrides the target-derived URL — a language-pinned guide passes its own localized URL so the rail's
 * link lands where its CTA does (a Vietnamese guide → the `/vi` feed, never the English-pinned plain `/`).
 */
export type SeoBrowseLinkProps = { rel?: string; prefetch?: boolean; href?: string }

/**
 * The rail's rows. `known` is false when the query did not return — an outage, or no database at
 * build time — which is NOT the same state as an empty result: SeoLanding's "nothing to browse yet"
 * branch must only ever show for the second (see its `hasNoInventory` note).
 */
/**
 * A SUBCATEGORY-SET SHELF (the housing guides): best-photographed rows first, the page's city first when it names one,
 * then the rails' own rule (diversifyRail: one card per photo, two per seller once three sellers are in it). Measured
 * 2026-11-06 on /housing-vietnam-expats: seven of eight cards were one bathroom photo in Biên Hòa, on a page that says it
 * covers Ho Chi Minh City. `min: 8` keeps a thin pool's repeats rather than a short shelf.
 * ⚠️ "IN THE CITY" IS DECIDED ONCE, BY THE CITY READ in loadSeoRail (`inCity` = the row came back from it), so the read and
 * the shelf cannot disagree about a row. History: the first version tested isHcmc(location), which matches a bare city
 * value while these rows' location reads "Quận Bình Thạnh (Phường …)", so it matched nothing and the shelf did not
 * change; and the city alone is not enough: measured the same day, the partner import stores city "Hồ Chí Minh" on rows
 * in Biên Hòa and Đà Nẵng (Ngũ Hành Sơn, Cẩm Lệ, Liên Chiểu), and those are exactly its rows with no district.
 */
function homesShelf<R extends { id: string; images: string | null; sellerId: string; subcategorySlug: string | null; listingType: string | null; condition: string | null; category: { slug: string } | null; brandSlug: string | null; model: string | null }>(
  rows: R[], photos: (r: R) => number, inCity: ((r: R) => boolean) | undefined,
): R[] {
  const lit = [...rows.filter((r) => photos(r) >= 3), ...rows.filter((r) => photos(r) < 3)]
  const shelf = (list: R[], take: number) => diversifyRail(
    list.map((row) => ({ id: row.id, sellerId: row.sellerId, subcategorySlug: row.subcategorySlug, listingType: row.listingType, condition: row.condition, category: row.category, brandSlug: row.brandSlug, model: row.model, images: safeParse<string[]>(row.images, []), row })),
    { take, min: take, interleave: false },
  ).map((x) => x.row)
  if (!inCity) return shelf(lit, 8)
  // TWO PASSES: the page's own city is chosen first, under the rails' rule over its own rows, and only the places left go
  // to the rest. One pass over both let the per-seller cap skip a city row and seat another city's in its place (codex,
  // 2026-11-06: seven city rows from one seller lost places to two sellers elsewhere). The seller cap is per pass, so on a
  // thin city a seller seated in it may be seated again in the fill: the city first is worth more than seller spread.
  const own = shelf(lit.filter(inCity), 8)
  return own.length >= 8 ? own : [...own, ...shelf(lit.filter((r) => !inCity(r)), 8 - own.length)]
}

export async function loadSeoRail(target: SeoRailTarget): Promise<{ listings: RailListing[]; known: boolean }> {
  try {
    const read = async (where: object, take: number) => db.listing.findMany({
      // ⚠️ ONE INSERTION COVERS TEN LANDING PAGES AND THE GUIDES. This is a COMPONENT, so a route-level
      // audit never finds it — and these pages were built to surface the live visa listings by
      // attribute, which is exactly what must not happen on eno.vn.
      // ⛔ THE SAME PREDICATE `generateMetadata` COUNTS WITH — see seo-landing-where.ts. Built once,
      // in one place, so the rail and the page's own `robots` tag can never disagree about whether
      // the page has inventory.
      where: await scopedListingWhere(where),
      // Narrowed pages sort by price: these are products (one entry type × one speed), and the
      // question a visitor arrives with is what it costs. Category pages keep featured-then-newest.
      // Narrowed pages sort by price — and a brand/model page is the narrowest of them.
      orderBy: target.order !== 'recent' && (target.subcategorySlug || target.models?.length) ? [{ price: 'asc' }] : [{ featured: 'desc' }, { postedAt: 'desc' }],
      take,
      include: { category: true, seller: true },
    })
    const base = seoLandingWhere(target)
    // A model page over-fetches so the accessory guard below can drop rows and still fill the rail;
    // a subcategory-set page, so the photo partition below has rows to choose from.
    const poolRead = read(base, target.models?.length ? 64 : target.subcategoryIn?.length ? 24 : 8)
    // A page that names its city also reads that city's homes on their own: the newest 24 can all be one partner's rows
    // elsewhere (its Biên Hòa and Đà Nẵng rows are stored as city HCMC, with no district — see homesShelf), and the
    // shelf must still find its own city's. The pool stays behind them, so a thin city still fills the shelf.
    // District-resolved rows first is a preference, not a definition of the city: an HCMC row with no district still
    // fills after them from the pool. The city read failing costs only the preference: the pool already loaded is kept.
    const ownRead = target.railCity === 'hcmc' && target.subcategoryIn?.length && !target.subcategorySlug
      ? read({ AND: [base, provinceWhere('Ho Chi Minh'), { district: { not: null } }, { NOT: { district: '' } }] }, 24).catch(() => [])
      : Promise.resolve([])
    const [pool, own] = await Promise.all([poolRead, ownRead])
    const ownIds = new Set(own.map((r) => r.id))
    const rows = own.length ? [...own, ...pool.filter((r) => !ownIds.has(r.id))] : pool
    /**
     * ⚠️ THE RAIL, LIKE THE PRICE TABLE, MUST NOT DEPEND ON A REPAIR SCRIPT HAVING RUN. Both external
     * reviewers found that the table re-derives the shelf from the title and this rail did not, so a
     * case still stored on `phones-tablets` with a phone's model — the exact state 95 live rows were
     * in — would sort to the top of a price-ascending iPhone rail. Only model pages pay for it.
     */
    /**
     * ⚠️ A SUBCATEGORY-SET SHELF LEADS WITH ITS BEST-PHOTOGRAPHED ROWS — a STABLE partition, so each
     * half keeps the featured-then-newest order: three or more photos first, then the rest. Measured
     * 2026-09-29, the housing rail's newest rows were bulk imports with one blur-filled photo. Rows
     * with fewer photos still fill the shelf when nothing better exists; nothing is dropped.
     */
    const photos = (r: (typeof rows)[number]) => safeParse<string[]>(r.images, []).length
    const shown = target.models?.length
      ? rows.filter((r) => {
          const name = r.titleVi || r.title
          const shelf = subcategoryFor(categoryFor(name), name)
          return !(shelf && ACCESSORY_SHELVES.has(shelf))
        }).slice(0, 8)
      : target.subcategoryIn?.length && !target.subcategorySlug
        ? homesShelf(rows, photos, target.railCity ? (r) => ownIds.has(r.id) : undefined)
        : rows
    return { listings: await localizeListingTitles(shown.map(serializeListing)), known: true }
  } catch {
    /* DB unreachable at build → render the content shell; ISR fills listings later */
    return { listings: [], known: false }
  }
}

/**
 * The AccessTrade shelf's commission disclosure, per language — for a shelf whose language is fixed (a guide's, `lang`). The
 * English is also the <Tr> key for a shelf in the reader's language, and the Vietnamese is that key's curated entry in
 * vi-overrides.ts (seo-listing-rail.browse-link.test.tsx holds the two equal).
 */
export const ACCESSTRADE_DISCLOSURE = {
  en: 'Ad · Buy opens the shop’s own page. We may earn a commission through AccessTrade, at no extra cost to you.',
  vi: 'Quảng cáo · Nút Mua mở trang của chính cửa hàng. Chúng tôi có thể nhận hoa hồng qua AccessTrade, bạn không phải trả thêm.',
} as const

/**
 * A card photo's name (Google audit 2026-12-21: a Vietnamese guide's card was named in English, "🛵 MOTORBIKE RENTAL IN SAIGON…"):
 * the title in the shelf's language when it has one (`lang`), exactly as the listing's page shows it in that language — the
 * Vietnamese title (`titleVi`, else the source), the English one embedded for a title not written in English
 * (localizeListingTitles). ⛔ No case or symbol rewriting (gate 2026-12-21). Without `lang`, the title as stored.
 */
function railPhotoName(l: { title: string; titleVi?: string | null; titleI18n?: Record<string, string> }, lang: 'en' | 'vi' | undefined): string {
  return lang === 'vi' ? l.titleVi || l.title : lang === 'en' ? l.titleI18n?.en || l.title : l.title
}

/** The rail's markup: a heading, the grid of real listings (crawlable internal links), a browse link. */
export function SeoListingGrid({
  listings,
  accessTradePhones,
  title,
  cta,
  href,
  links,
  className,
  heading = 'h-section',
  browseLink,
  lang,
}: {
  listings: RailListing[]
  accessTradePhones?: boolean
  title: React.ReactNode
  /** The one CTA over `href`. Unused when `links` is given. */
  cta?: string
  href: string
  /**
   * A hub's child pages, linked INSTEAD of `href` (SeoContent.browseLinks): a narrowed browse link is
   * a query string on the self-canonical `/`, so a hub with real child pages links those.
   */
  links?: { href: string; label: string }[]
  className?: string
  /** The heading step of the page it sits in: the landing pages' h2s are h-section, a guide's h-title. */
  heading?: 'h-section' | 'h-title'
  /** Link props for the browse link over `href` (see SeoBrowseLinkProps). */
  browseLink?: SeoBrowseLinkProps
  /**
   * The language of `title` and `cta` when it is not the page's: a guide's own English words on a Vietnamese render
   * (seo-article.tsx `textLang`). It marks the heading and the browse link only — the cards' prices and titles are
   * written in the page's language and stay unmarked. Left out, nothing is marked.
   */
  lang?: 'en' | 'vi'
}) {
  return (
    <section className={cn('mt-12', className)}>
      <h2 lang={lang} className={cn(heading, 'h-phone-section text-foreground mb-4')}>{title}</h2>
      {/* The disclosure is in the SHELF's language, like its title: on a guide that is the article's (`lang`), so a Vietnamese
          article never carries an English disclosure under its Vietnamese heading; without `lang` (the iPhone 18 hub), the reader's. */}
      {accessTradePhones && (
        <p lang={lang} className="mb-4 text-sm text-body">
          {lang ? ACCESSTRADE_DISCLOSURE[lang] : <Tr text="Ad · Buy opens the shop’s own page. We may earn a commission through AccessTrade, at no extra cost to you." />}
        </p>
      )}
      <div className={LISTING_GRID}>
        {listings.map((l) => (
          <div key={l.id} data-sid={l.sellerId} className="flex flex-col">
          <Link href={`/listings/${l.id}`} className="group flex flex-1 flex-col">
            {/* The card photo's own corner, hairline and sizes (owner, 2026-10-18 — see ListingCard's media
                box): `rounded-media`, `media-hairline` over an `isolate` box so its z-1 line stays inside
                the tile, and the grid's derived `sizes`. */}
            <div className="media-hairline relative isolate aspect-square w-full overflow-hidden rounded-media bg-tint">
              {l.images[0] && (
                /* ⛔ THE PHOTO FILLS ITS SQUARE, as on <ListingCard> (owner-approved 2026-11-14, cook r05: "photo fills its
                   square (cover)"; it reverses the 2026-11-12 whole photo over a blurred fill, photo-fill.tsx). One <img>.
                   ⛔ NO HOVER ZOOM. This photo carried `group-hover:scale-[1.03]`, against the owner's
                   rule that a listing photo never scales on hover — every other card obeys it; the
                   title's underline is the hover signal here, as on <ListingCard>. */
                <Image
                  src={l.images[0]}
                  alt={railPhotoName(l, lang)}
                  fill
                  unoptimized={isMockImageUrl(l.images[0]) || undefined}
                  sizes={LISTING_CARD_SIZES}
                  quality={60}
                  className="object-cover"
                />
              )}
              <ImageMark src={l.images[0]} />
            </div>
            {/* Same shape as <ListingCard>: price → one-line title → location (owner, 2026-09-13), inset
                onto the page gutter on a phone like the card's text, and the card's price form
                (`compact` + `cardCompactAbove`: a rent reads "8.5M đ / month", owner 2026-10-18; a whole-thousand sale price
                "12.8M đ", owner-approved 2026-11-14 — the listing page keeps every digit). Since 2026-11-14 the card's own text
                block, from the same strings (src/lib/card-text.ts: price 17/22 ink, ≈$ 13 muted, title 15/20 ink-3, meta 13/18
                muted). */}
            <div className={CARD_BODY}>
              <Price native compact compactAbove={cardCompactAbove(l)} price={l.price} currency={l.currency} priceUnit={l.priceUnit} listingType={l.listingType} linked={l.isPartnerBooking} className={CARD_PRICE} approxClassName={CARD_APPROX} />
              {/* The spaces keep price, title and place apart for a program reading the page's text; a flex column draws none. */}
              {' '}<span className={TITLE_LINE}>{l.title}</span>{' '}
              <span className={`truncate ${CARD_META}`}>{l.location}</span>
            </div>
          </Link>
          {accessTradePhones && l.seller?.name && <ShopBuyLink listingId={l.id} shop={l.seller.name} from="guide" lang={lang} className="mx-3 mt-1 sm:mx-0" />}
          </div>
        ))}
      </div>
      {links ? (
        <div className="mt-5 flex flex-wrap gap-x-6 gap-y-2">
          {links.map((b) => (
            <LocalizedLink
              key={b.href}
              href={b.href}
              className="inline-flex items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline"
            >
              {b.label} <ArrowRight className="h-4 w-4" />
            </LocalizedLink>
          ))}
        </div>
      ) : cta ? (
        // ⚠️ IN THE READER'S LANGUAGE, LIKE A GUIDE'S HereLink (A1-LANG): the `/vi` twin of a pilot path on a
        // Vietnamese page. A LocalizedLink rather than a server-side variant, because the article's language
        // is not the page's on a guide that negotiates (the furnishing guide is English for everyone who
        // reads it, Vietnamese chrome included) — this way the rail and the body's links always agree.
        <LocalizedLink
          href={href}
          lang={lang}
          rel={browseLink?.rel}
          prefetch={browseLink?.prefetch}
          className="mt-5 inline-flex items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline"
        >
          {cta} <ArrowRight className="h-4 w-4" />
        </LocalizedLink>
      ) : null}
    </section>
  )
}

/**
 * The rail as a self-loading block, for a page whose content does not otherwise depend on it (a guide).
 *
 * ⚠️ `minCount`: A THIN RAIL IS WORSE THAN NONE ON AN ARTICLE. Two cards under "Homes for rent now"
 * reads as an empty marketplace, which is the opposite of the point; below the floor the article
 * simply ends as it did. SeoLanding does not use this — its "nothing to browse" branch needs the rows
 * itself (it calls loadSeoRail + SeoListingGrid).
 */
export async function SeoListingRail({
  target,
  title,
  cta,
  minCount = target.accessTradePhones ? 1 : 4,
  className,
  heading,
  browseLink,
  lang,
}: {
  target: SeoRailTarget
  title: string
  cta: string
  minCount?: number
  className?: string
  heading?: 'h-section' | 'h-title'
  browseLink?: SeoBrowseLinkProps
  /** See SeoListingGrid `lang`. */
  lang?: 'en' | 'vi'
}) {
  const { listings } = await loadSeoRail(target)
  if (listings.length < minCount) return null
  // An explicit browseLink.href wins (a language-pinned guide hands over its own localized URL — A11); otherwise the
  // plain URL, which SeoListingGrid's LocalizedLink CTA turns into the reader's language (A1-LANG).
  return <SeoListingGrid listings={listings} accessTradePhones={target.accessTradePhones} title={title} cta={cta} href={browseLink?.href ?? seoBrowseHref(target)} className={className} heading={heading} browseLink={browseLink} lang={lang} />
}
