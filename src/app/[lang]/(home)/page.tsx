import { cache } from 'react'
import { unstable_cache } from 'next/cache'
import { PhoneHintProvider } from '@/hooks/phone-hint'
import { ANSWERED_SCRIPT } from '@/lib/explorer-url'
import type { ServerFeed } from '@/lib/browse-document'
import { BROWSE_HOME_TAG } from '@/lib/browse-route'
import { folderText } from '@/lib/i18n/folder-copy'
import { PHASE_PRODUCTION_BUILD } from 'next/constants'
import { folderMetadata, pageTitleLang } from '@/lib/folder-metadata'
import { SITE_TITLE } from '@/lib/site-title'
import { liveFolderOf } from '@/lib/lang-pinned'
import { MARKETPLACE_DESCRIPTION } from '@/lib/site-identity'
import { DeskResolutionError, scopedListingWhere } from '@/lib/edition-scope'
import { HOME_FEED_SEATS } from '@/lib/feed-diversity'
import { inAppOnly } from '@/lib/in-app-listing'
import { diverseFeedHead } from '@/lib/feed-window'
import type { Metadata } from 'next'
import { db } from '@/lib/db'
import { serializeListingCard, LISTING_CARD_SELECT } from '@/lib/serialize'
import { localizeListingTitles } from '@/lib/translate'
import { getCategoriesByDemand } from '@/lib/categories'
import { topBusinessListings } from '@/lib/core/business-rail'
import { HOME_TRENDING_TAKE, trendingRailListings } from '@/lib/core/trending-rail'
import { homeTeacherShelf } from '@/lib/core/teacher-shelf'
import { homeCategoryRails, type CategoryRailRow } from '@/lib/core/category-rails'
import { logError } from '@/lib/log'
import type { SerializedCategory, SerializedListingCard } from '@/lib/types'
import { ListingsExplorer } from '@/components/marketplace/listings-explorer'
import { homeMetadata, homeWebPageId, homeWebPageJsonLd } from './home-metadata'
import { HomeFaq, HomeFaqJsonLd } from '@/components/marketplace/home-faq'
import { jsonLdText } from '@/lib/home-item-lists'
import { HOME_RAIL_DEPTH, slimHomeRails } from '@/lib/home-lanes'

// ISR: near-static homepage data, refreshed at most once a minute (better LCP/TTFB).
export const revalidate = 21600 // 6h — the client explorer fetches live listings via /api/listings, so the ISR HTML is just first-paint+SEO. Home is a HOT page that regenerates per edge region, so a 6h window (vs 1h) cuts ISR writes ~6× with zero UX/speed change

// Self-canonical, plus the Vietnamese title and description on the marketplace's `vi` variant (SEO wave
// B, V2) — home-metadata.ts has the rules.
/** In a live language folder (`/ko/…`) the head is in that language (src/lib/folder-metadata.ts); en|vi exactly as before. */
const homeHead = cache((lang: string) => {
  const md = homeMetadata(lang)
  return folderMetadata(lang, liveFolderOf(lang) ? { title: SITE_TITLE, description: MARKETPLACE_DESCRIPTION, ...md } : md)
})

export async function generateMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  return homeHead((await params).lang)
}

async function getData(onlyTitleLang: string | undefined): Promise<{ categories: SerializedCategory[]; listings: SerializedListingCard[]; total: number; businesses: Awaited<ReturnType<typeof topBusinessListings>>; trending: Awaited<ReturnType<typeof trendingRailListings>>; teachers: SerializedListingCard[]; categoryRails: CategoryRailRow[] }> {
  try {
    // verified:true AND status:'active' matches the /api/listings response (GET
    // forces verified+active-only), so this SSR data can seed React Query's
    // default-view cache exactly — and never leaks sold/hidden items on first paint.
    /**
     * ⛔ THE SCOPE IS RESOLVED BEFORE THE ARRAY, NOT INSIDE IT. It used to be `await
     * scopedListingWhere(...)` written as an ARGUMENT to two of the entries below — and an array
     * literal evaluates left to right, so that await suspended CONSTRUCTION of the array. The count,
     * the businesses rail and the trending rail were not merely awaited later, they had not been
     * STARTED: `Promise.all` cannot run what does not exist yet. Only `getCategoriesByDemand()`
     * overlapped it. Hoisting it means all six actually begin together, which is what this
     * `Promise.all` was always meant to say.
     *
     * ⚠️ The cost was bounded because `scopedListingWhere`'s seller lookups are `cache()`d, so this
     * was one desk-seller round trip rather than four — but it sat in front of the home page's
     * entire server render, which is the one place a round trip is least affordable.
     */
    /**
     * ⚠️ AND THE ONE QUERY THAT DOES NOT NEED THE SCOPE IS STARTED BEFORE IT (reviewer). Hoisting
     * the await alone would have made this measurably SLOWER, not faster: `getCategoriesByDemand()`
     * used to overlap the scope lookup, and putting the await first serialised it behind. Kicking it
     * off without awaiting keeps that overlap while the other five still begin together — strictly
     * better than either arrangement.
     */
    const categoriesPromise = getCategoriesByDemand()
    /**
     * ⛔ MARKED HANDLED THE INSTANT IT IS CREATED (reviewer). Between this line and the `Promise.all`
     * below there is an `await`; if THAT throws, the function unwinds before `Promise.all` ever
     * adopts this promise — leaving a rejected floating promise with no handler, i.e. an
     * `unhandledRejection` from the most-requested route in the app. Attaching a no-op catch marks
     * the original as observed without changing what `Promise.all` sees: it still receives the
     * original promise and still rejects on it.
     */
    categoriesPromise.catch(() => {})
    /**
     * ⛔ ONLY LISTINGS DEALT ON eno (owner, 2026-10-28 — in-app-listing.ts): nothing whose button leads to another website (a
     * partner's or a source site). /api/listings narrows the explorer's identical request the same way (feed-payload.ts, on
     * `goodsSeatsFor`), so the seed, the count and every later page describe one feed.
     */
    const publicScope = inAppOnly(await scopedListingWhere({ verified: true, status: 'active' }))

    const firstPagePromise = diverseFeedHead(
      // ⚠️ EDITION-SCOPED. eno.vn is a licensed sàn TMĐT; the e-visa SKUs are ordinary Listing
      // rows and they rank into this feed. This is the ISR-baked HTML of the root URL, served
      // from disk to every anonymous visitor and every crawler — the most-seen leak there was.
      publicScope,
      // Match /api/listings' default sort EXACTLY (the balanced rankScore blend, id
      // tiebreaker) so this SSR seed doesn't reshuffle on hydration into the client feed.
      [{ rankScore: 'desc' }, { id: 'desc' }],
      LISTING_CARD_SELECT,
      // The rules /api/listings derives for the explorer's default request (sharedSeatsFor with nothing
      // chosen + goodsSeatsFor): one seat per shared catalogue, and the goods seats — at least two of the
      // first four cards and four of the first twelve are second-hand goods (feed-diversity.ts GOODS_SEATS).
      // Any other rule here and page 2 repeats or skips a card.
      HOME_FEED_SEATS,
    )
      // The head is the window dealt by the seat rules — the SAME function /api/listings cuts its pages
      // from (feed-window.ts diverseFeedHead). Slicing AFTER the deal is the whole point: slicing first
      // would hand the reorder the same monopolised twelve rows.
      .then((head) => head.slice(0, 12))

    const [serializedCategories, firstPage, total, businesses, trending, teachers, categoryRails] = await Promise.all([
      // Categories ordered by live DEMAND — most-wanted lead the rail + home grid. Already in
      // flight, above.
      categoriesPromise,
      // Joined here, so its rejection is observed (the trending rail below only derives from it).
      firstPagePromise,
      // MUST match the findMany predicate exactly: this seeds the client explorer's `initialTotal`,
      // which terminates its load-more (`listings.length < total`). A count that disagrees with the
      // cards either stops the infinite feed 14 items early or never lets it finish.
      // Same object as the findMany above, so the two cannot drift — which is the invariant the
      // comment demands and which two separate `await` calls only happened to satisfy.
      db.listing.count({ where: publicScope }),
      // Outstanding-businesses rail, server-known (perf Phase 1): the rail's
      // presence/geometry is decided at first paint — the client fetch's
      // skeleton→empty collapse was the homepage's dominant CLS (0.142).
      topBusinessListings().catch(() => []),
      // "Trending now" seed for the ForYouRail — same server-known-geometry fix
      // (the client's empty thin-catalog answer collapsed the SSR'd skeletons).
      // ⛔ NOT THE FEED'S OWN CARDS (home-07): Trending opened on the feed's first card, two rows
      // above it. The first page's ids leave the rail's 96-row pool before it chooses its 16 — of which this page draws
      // the first HOME_TRENDING_TAKE (12, owner 2026-11-19), sliced HERE so slimHomeRails and initialTrending agree
      // (trending-rail.ts POOL); its narrow read still runs alongside the feed window — only its
      // choosing step waits for the ids. For a visitor without personalisation signals (every first
      // visit) the client keeps this seed (for-you-rail.tsx skips the fetch), so this exclusion is
      // what they see, not a first paint that hydration replaces.
      // Its titles carry their translations like the feed's (Seobility, 2026-11-25: a Vietnamese seller's title on this rail
      // reached the English HTML untranslated — "text invisible to AI bots" — and the MT languages had none either).
      trendingRailListings({ excludeIds: firstPagePromise.then((rows) => rows.map((r) => r.id)) })
        .then((rows) => localizeListingTitles(rows.slice(0, HOME_TRENDING_TAKE), onlyTitleLang))
        .catch(() => []),
      // The "Find a teacher" shelf after the feed's first page (owner, 2026-10-13 — teacher-shelf.ts): /c/teachers' own
      // first cards, minus the owner's demo. Same fail-soft as the rails: a failed read is a page without the shelf. (A
      // desk-resolution failure cannot hide here — `publicScope` above already rethrew it.) ⚠️ LOGGED, unlike the rails'
      // silent catches (reviewer): the shelf has no client fetch behind it, so a failed read is a home page without
      // teachers for the whole 6h ISR window, and only the log says why.
      homeTeacherShelf().catch((e) => { logError(e, { op: 'home.teacherShelf' }); return [] }),
      // The per-category shelves, server-known since 2026-11-14 (owner-approved, cook r04 home-b "lanes as rails"): on a
      // phone they are lanes ABOVE the feed, so a client fetch would push the feed down under the reader; on desktop they
      // stay below it, deferred, from this same data. The ISR entry's own title language, like the seed. ⚠️ THE ANSWER IS
      // CHECKED ON THE CLIENT once its cards are drawn (category-rails.tsx useFreshCategoryLanes, one /api/category-rails
      // ask): not every takedown purges '/', so a card taken down since would otherwise stay in the lanes for the 6h
      // window. `initialFetchedAt` below, stamped in this same render, names the snapshot the answer applies to.
      // ⚠️ LOGGED and fail-soft like the teacher shelf: a failed read is a home page without category lanes for the 6h
      // window, and only the log says why. (`publicScope` above already rethrew a desk failure.)
      // Not the feed's first page again (Seobility, 2026-11-23: the same card twice in one page).
      homeCategoryRails(onlyTitleLang, { excludeIds: firstPagePromise.then((rows) => rows.map((r) => r.id)), perRail: HOME_RAIL_DEPTH }).catch((e) => { logError(e, { op: 'home.categoryRails' }); return [] }),
    ])

    // ⚡ PAYLOAD (speed plan item 8): on the /vi ISR entry embed NO titleI18n — a vi reader renders from
    // the row's titleVi, never titleI18n, so the 9 MT title variants are dead weight (and passing 'vi' also
    // skips the translation query). /en embeds only `en` (translate.ts PAGE_EMBED_LANGS, owner 2026-11-25): the 9 MT UI
    // languages are served the /en variant and translate titles client-side. (generateStaticParams prerenders en + vi.)
    const serializedListings: SerializedListingCard[] = await localizeListingTitles(firstPage.map(serializeListingCard), onlyTitleLang)

    return { categories: serializedCategories, listings: serializedListings, total, businesses, trending, teachers, categoryRails }
  } catch (e) {
    /**
     * ⚠️ A DESK-RESOLUTION FAILURE MUST NOT BE SWALLOWED HERE. This catch exists so a transient
     * database blip renders an empty home page rather than a 500 — sensible for a marketplace. But
     * `scopedListingWhere` throws DeskResolutionError precisely when it CANNOT prove which sellers
     * to exclude, and swallowing that would prerender an empty page into a 6-hour ISR window while
     * hiding the one error an operator needs to see. Re-thrown so it surfaces.
     */
    if (e instanceof DeskResolutionError) throw e
    /**
     * ⛔ ONLY A BUILD MAY PRERENDER EMPTY. A blip during the 6-hourly regeneration used to take this same path, and that empty page is
     * what got cached: measured 2026-11-05, a preview that lost its database for a minute served one category tile and no listing in
     * the HTML for the rest of the window, to visitors and to crawlers, with the database long back. Throwing at runtime makes ISR
     * keep the last good page and try again on the next request.
     */
    if (process.env.NEXT_PHASE !== PHASE_PRODUCTION_BUILD) throw e
    // DB unreachable at build → prerender empty and let ISR (revalidate) fill it
    // on the first request, so a transient build-time DB error never fails the deploy.
    return { categories: [], listings: [], total: 0, businesses: [], trending: [], teachers: [], categoryRails: [] }
  }
}

/**
 * The same data for a page rendered per request (~browse/page.tsx): one shared copy an hour, never six queries a visit. The rails and the
 * home's own first rows are what clearing the link's filters shows, stamped with the time they were read. ⚠️ Bump the key with the shape.
 * The tag is the home's own purge (revalidate-lang.ts): a listing taken down leaves these rows with the home page's.
 */
const homeDataForBrowse = unstable_cache(async (titleLang: string) => ({ at: Date.now(), feed: await getData(titleLang || undefined) }), ['browse-home:v1'], { revalidate: 3600, tags: [BROWSE_HOME_TAG] })

export default async function Home({ params, served }: { params: Promise<{ lang: string }>; /** ~browse only: this request's own first page of results. */ served?: ServerFeed | null }) {
  /**
   * ⛔ NO SEPARATE PARTNER BANNER STRIP HERE — <PromoBanner> INSIDE ListingsExplorer IS THE ONE
   * BANNER SLOT, and a second one above it would stack two banners over the feed. The strip built
   * on 2026-08-24 was superseded within the day by putting VinWonders into promo-slides.ts beside
   * VietKite and GMBR, which was already the tuned path: art direction, avif+webp, a measured LCP
   * story, and the "Quảng cáo · <partner>" disclosure chip that a bare <img> would not carry.
   * The strip, its edition-scoped query and its tests were REMOVED rather than left unused: dead
   * code with a passing suite still reads as a live feature to the next person. It is in git at
   * 8f78172 if a data-driven strip is ever wanted — the part worth re-reading there is that the
   * deny-list and allow-list must be one `id` object, not two spreads that overwrite each other.
   */
  const { lang } = await params
  // folderMetadata primes the same UI dictionary that renders each question.
  const folder = liveFolderOf(lang)
  const [{ at, feed }, md] = await Promise.all([
    served === undefined ? getData(pageTitleLang(lang)).then((feed) => ({ at: Date.now(), feed })) : homeDataForBrowse(pageTitleLang(lang) ?? ''),
    homeHead(lang),
  ])
  const { categories, listings, total, businesses, trending, teachers, categoryRails } = feed
  const pageLd = homeWebPageJsonLd(lang)
  if (folder) {
    pageLd.inLanguage = folder
    const title = md.title
    if (typeof title === 'string') pageLd.name = title
    else if (title && 'absolute' in title && typeof title.absolute === 'string') pageLd.name = title.absolute
    if (typeof md.description === 'string') pageLd.description = md.description
    pageLd.breadcrumb = {
      '@type': 'BreadcrumbList',
      itemListElement: [{ '@type': 'ListItem', position: 1, name: folderText('Home', folder), item: pageLd.url }],
    }
  }
  // ⚡ PAYLOAD (owner, 2026-11-17): the rail cards this page's first paint does not draw go as their ids, in their places —
  // every Outstanding-businesses card and every category-lane card but the first product lane's (src/lib/home-lanes.ts has
  // the rule and how each rail draws them later). The CHOICE is unchanged: the explorer dedups and floors the same ids.
  const slim = slimHomeRails({ categories, trending, businesses, rails: categoryRails })

  const explorer = (
    <ListingsExplorer
      categories={categories}
      initialListings={listings}
      initialTotal={total}
      // Baked at ISR regeneration time — tells the client explorer the seed's TRUE age
      // so a 6h-old snapshot revalidates in the background instead of posing as fresh.
      initialFetchedAt={at}
      serverFeed={served ?? undefined}
      initialBusinesses={slim.businesses}
      initialTrending={trending}
      initialTeachers={teachers}
      initialCategoryRails={slim.rails}
      siteHeading={false}
      homeItemLists
    />
  )

  /**
   * ⛔ THE WRAPPER, HEADER, `<main>`, H1 AND FOOTER ARE IN `(home)/layout.tsx` SINCE SEO WAVE B, H1c,
   * above this route's loading boundary, where crawlers can read them. This page renders only the feed,
   * which the skeleton stands in for. `siteHeading={false}` because the layout owns the one H1; the
   * explorer's own copy is for `/s/[handle]`, which has none.
   */
  return (
    <>
    {/* The page itself as a WebPage (home-metadata.ts homeWebPageJsonLd); its lists are ItemLists from the explorer. */}
    <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: jsonLdText(pageLd) }} />
    {/* The questions' FAQPage + Article JSON-LD up here, before the feed's ~330 KB, where checkers that read only the start find it. */}
    <HomeFaqJsonLd lang={lang} webPageId={homeWebPageId(lang)} />
    {/* A page rendered for its own filters takes the layout's "hide these rows" mark off before its grid is parsed, and says which screen it drew for. */}
    {served ? <><script dangerouslySetInnerHTML={{ __html: ANSWERED_SCRIPT }} /><PhoneHintProvider phone={served.phone}>{explorer}</PhoneHintProvider></> : explorer}
    {/* Seven questions in one accordion, drawn and as FAQPage JSON-LD (home-faq.tsx); after the feed, so products stay first. */}
    <HomeFaq />
    </>
  )
}
