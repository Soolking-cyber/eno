import { Fragment } from 'react'
import { adPlaces, readingLength } from '@/lib/ad-spacing'
import { AdSenseSlot } from './adsense-slot'
import { type ListingCondition } from '@/lib/listing-condition'
// ⚠️ THE TAXONOMY UNION, NOT `string`. A typo silently empties the rail — there is no slug test
// covering this dimension the way seo-landing-slugs.test.ts covers category/subcategory (fable).
import { VisaDisclosure } from './visa-disclosure'
import type { ListingType } from '@/lib/taxonomy'
import { SITE_NAME } from '@/lib/edition'
import { RichBlock } from '@/components/marketplace/rich-text'
import type { ReactNode } from 'react'
import Link from 'next/link'
import { ArrowRight, ChevronRight, ShieldCheck } from "@/components/ui/icons"
import { Button } from '@/components/ui/button'
import { Rows, Row } from '@/components/ui/rows'
import { Header } from './header'
import { Footer } from './footer'
import { seoBrowseHref } from './seo-landing-href'
import { LocalizedLink } from './localized-link'
import { hasNoInventory, railFor } from './seo-landing-inventory'
// The rail's query and markup live in seo-listing-rail.tsx, shared with the long-form guides.
import { loadSeoRail, SeoListingGrid } from './seo-listing-rail'
import { appReviewGate } from '@/lib/app-review-gates'
import { IosAppHidden } from './ios-app-hidden'
import { VisaInAppNote } from '@/components/marketplace/visa-start' // ⚠️ the ALIASED specifier: './visa-start' would ship the e-Visa words on eno.vn

type SeoContentFields = {
  eyebrow: string
  h1: string
  intro: string
  /**
   * ⛔ THE NON-GOVERNMENT DISCLAIMER, RENDERED ABOVE THE FOLD AND NEVER INSIDE `.web-only`.
   * SeoArticle has had this for a while; SeoLanding did not, which is why five of the six
   * /vietnam-evisa routes shipped with no disclaimer a Play reviewer could see. Set it on any page
   * that sells a government-adjacent service.
   */
  disclosure?: { text: string; textVi?: string; linkLabel: string }
  /**
   * App Store gate `ios-hide-visa` (D5 = b; src/lib/ios-hide-visa.ts): set on the pages that SELL ONLY e-Visas (the
   * /vietnam-evisa family — not /services-for-expats-vietnam, whose grid is every service). With the gate on, in the
   * iOS app the CTA and the listing grid
   * — the way from this page to an application — are hidden by the `ios-app-hidden` hook and an `ios-app-only` line
   * says where applying happens, leaving the page information only. Off, or unset, nothing changes: no wrapper, no line.
   */
  appInfoOnly?: boolean
  /** Heading of the live listing rail; default "Trusted listings". A page whose rail is mostly LINKED
   *  postings eno.vn has not vetted (jobs) must not call them trusted. */
  railTitle?: string
  /**
   * false = NO listing rail and no rail query, for a page whose own copy says nothing can be listed yet
   * (a phone before its Vietnamese on-sale date — model-landing.tsx). The CTA is unchanged; the "be the
   * first to list one" empty state is NOT shown (seo-landing-inventory.ts `railFor`).
   */
  rail?: false
  /**
   * Which way leads while the category holds nothing yet (the empty-inventory branch below). 'list', the default, keeps "Be the
   * first to list one" as the brand button: on a category page what is missing is supply. 'browse' is for a buyer's price or
   * buying guide (2026-11-07 audit: the iPhone 18 hub, two rounds of judges): its readers came to buy, so browsing — where the
   * alert is set — takes the button and listing becomes the text link. One brand CTA either way, and the same two destinations.
   */
  emptyPrimary?: 'list' | 'browse'
  /**
   * `recent` — the rail lists featured-then-newest, not cheapest-first (seo-listing-rail.tsx). For a page
   * that quotes prices: a price-sorted rail would put the cheapest listing — a typo, or a lure priced to be
   * clicked — first, right under a table built to leave such prices out (review, 2026-10-03).
   */
  order?: 'recent'
  /** false = no report strip. It was turned off where the strip said "every seller has a public trust
   *  score" over linked postings whose "seller" is a job board eno.vn never rated; since 2026-10-04 the
   *  strip carries the report sentence instead, which is true there too — the pages that set false
   *  keep it off, unchanged. */
  trustStrip?: boolean
  categorySlug: string
  /**
   * Narrow the page to ONE subcategory of `categorySlug`.
   *
   * ⚠️ WITHOUT THIS, A LANDING PAGE IS ONLY AS PRECISE AS ITS CATEGORY, and for e-visa that was
   * true by luck rather than by design: 14 of the 15 live `services` listings are e-visa products,
   * so a category-only query LOOKED like a visa rail. The moment somebody posts a cleaning listing
   * it stops being one, silently — the rail just starts showing the wrong thing, exactly the kind
   * of failure seo-landing-slugs.test.ts exists to catch a sibling of.
   */
  subcategorySlug?: string
  /**
   * Narrow to SEVERAL subcategories of `categorySlug` — e.g. the three kinds of home
   * (src/lib/rental-homes.ts) out of a `rentals` category that also holds offices and shopfronts.
   *
   * ⚠️ UNLIKE `subcategorySlug` IT DOES NOT SWITCH THE RAIL TO PRICE ORDER: a set of kinds is still a
   * browse shelf (featured, then newest), not one product. It over-fetches and puts listings with
   * three or more photos first, because a shelf of mixed kinds is judged by its pictures (C1-HOUSING).
   * Ignored when `subcategorySlug` is set.
   */
  subcategoryIn?: readonly string[]
  /** The rail shows this city's rows first (the page says it covers it); the others still fill a short rail. */
  railCity?: 'hcmc'
  /**
   * Narrow to one listing INTENT — a `ListingType` from `taxonomy.ts` (`wholesale`, `service`,
   * `wanted`, `rent`, …), matched against `Listing.listingType`.
   *
   * ⚠️ INTENT IS NOT A CATEGORY, AND CONFLATING THEM IS HOW A B2B PAGE GOES WRONG. `food-drink`
   * carries `types: ['sell','service','wanted','wholesale']` over the same four subcategories, so
   * "wholesale green coffee" and a home baker's cake sit in `coffee-tea`/`home-baking` under one
   * category with nothing but this column between them. Without it a wholesale landing page would
   * describe per-tonne lots and then rail retail bags — and the mismatch would be invisible,
   * because the rail would still be full.
   */
  listingType?: ListingType
  /**
   * Narrow to one CONDITION — `used` or `new`.
   *
   * ⛔ WITHOUT THIS A "SECONDHAND" PAGE IS A CATEGORY PAGE WEARING A SECONDHAND TITLE.
   * `/moving-sales-vietnam` pointed at `moving-sale`, a category with ZERO listings, while 3,201
   * used furniture/appliance rows sat one category away — the page ranked (456 impressions, the
   * site's #2 page) and funnelled every one of them into an empty rail. Pointing it at
   * `furniture-appliances` without a condition narrowing would be the opposite error: that
   * category is 6,391 listings of which roughly half are brand new.
   *
   * ⚠️ IT MUST ALSO BE SET ON THE CTA — see seo-landing-href.ts, which widens its "narrowed at
   * all" test for this field. The component's contract is that the CTA shows what the rail showed.
   */
  condition?: ListingCondition
  /**
   * Narrow further by listing ATTRIBUTES (facet key → value), e.g. `{ visaSpeed: '1H' }`.
   *
   * ⚠️ SUBSTRING MATCH ON A JSON STRING, and deliberately the same one the live feed uses:
   * `Listing.attributes` is a String column holding serialized JSON, and
   * `src/app/api/listings/feed-query.ts` filters it with `contains: '"key":"value"'`. Restating
   * that convention here rather than inventing a second one is the point — a landing page and the
   * browse URL it links to must select the same rows, or the page advertises products the filtered
   * view then fails to show. Keys/values are authored in this repo, never user input.
   */
  attributes?: Record<string, string>
  /**
   * Narrow to one BRAND and its named product lines — `Listing.brandSlug` and `Listing.model`.
   *
   * ⛔ A PRODUCT PAGE IS NOT A CATEGORY PAGE, AND WITHOUT THIS IT SILENTLY WAS ONE. The rail below
   * filters on category+subcategory, so an "iPhone 18" page narrowed only that far would rail eight
   * arbitrary phones — a Samsung, a Xiaomi — under a headline about one Apple product, and a CTA
   * built from the same fields would browse them too. `models` takes the whole family ("iPhone 18
   * Pro", "iPhone 18 Pro Max") because `Listing.model` is exact free text, not a prefix.
   */
  brandSlug?: string
  models?: string[]
  /** The search term the CTA browses with when `models` names more than one line. */
  browseQuery?: string
  sections: { title: string; body: string }[]
  /**
   * Crawlable sibling/child links — how a hub page reaches its long-tail children and how each
   * child gets back. Editorial prose alone leaves the children orphaned: a page nothing links to
   * is a page Google discovers only from the sitemap and treats accordingly.
   */
  related?: { href: string; label: string; blurb: string }[]
  faqs: { q: string; a: string }[]
  /**
   * Additional JSON-LD nodes, emitted verbatim beside the FAQPage block.
   *
   * ⚠️ IT EXISTS FOR ONE REASON: the e-visa pages must declare, in machine-readable form, that the
   * licensed partner is the `provider` of the service and this site only the `broker`. The visible
   * copy has said so since the provider-of-record model landed; structured data that stayed silent
   * would leave a search engine free to read the page as the site's own offering. The node itself is
   * built in src/lib/vietnam-evisa/service-jsonld.ts, which never compiles on a marketplace build.
   *
   * Optional and unused by the four marketplace landing pages, so nothing about eno.vn changes.
   */
  jsonLd?: Record<string, unknown>[]
}

/** One page a hub's CTA leads to — see `browseLinks`. */
export type SeoBrowseLink = { href: string; label: string }

/**
 * The CTA: one label over the browse link `seoBrowseHref` builds, or a hub's list of child pages.
 *
 * ⛔ `browseLinks` EXISTS BECAUSE THE BROWSE LINK OF A NARROWED PAGE IS A QUERY STRING ON `/`, AND
 * THE HOME PAGE IS SELF-CANONICAL — every `/?category=…` URL canonicalises to `/`. A hub whose
 * children are real, indexable pages (the iPhone 18 hub and its model pages) links those instead,
 * and never links the explorer from its CTAs. The empty-inventory branch still does: the alert its
 * sentence promises exists only there.
 *
 * ⚠️ A UNION, NOT TWO OPTIONAL FIELDS: a page sets exactly one of them, so a CTA can be neither
 * missing nor ambiguous.
 */
type SeoCta =
  | {
      /** CTA label, e.g. "Browse verified housing". */
      cta: string
      browseLinks?: undefined
    }
  | { cta?: undefined; browseLinks: SeoBrowseLink[] }

export type SeoContent = SeoContentFields & SeoCta

/** Keyword landing page (server-rendered, ISR). Pulls real verified listings for
 *  the target category (optionally narrowed to a subcategory + attributes) so the page is
 *  substantive + internally links to listings (crawlable <a>), then funnels to the matching
 *  browse view. Plain English — these target English expat search queries.
 *
 *  `after` is rendered at the END of <main>, below every section and above the footer.
 *
 *  ⚠️ A NODE PROP, NOT A FLAG, AND THAT IS WHAT KEEPS THIS FILE EDITION-NEUTRAL. The services
 *  edition passes <CrossSitePromo/> here; the marketplace's four landing pages pass nothing. An
 *  `IS_SERVICES && <CrossSitePromo/>` inside this component would have been the obvious version and
 *  the wrong one — this file compiles on BOTH editions, so the import alone would pull the promo's
 *  copy into eno.vn's chunks (the alias would stub it, but only because the alias exists; a node
 *  prop needs no alias to be correct). It also keeps the placement decision at the call site, where
 *  "which pages carry the promo" is a question somebody can answer by grepping for the component.
 */
export async function SeoLanding({ content, lede, after, inventory }: {
  content: SeoContent
  lede?: ReactNode
  after?: ReactNode
  /**
   * ⚠️ A PAGE THAT LISTS ITS WHOLE INVENTORY ITSELF — the teaching jobs board, jobs-vietnam-expats/teaching-board.tsx —
   * hands its block over INSTEAD of the rail: `node` renders where the rail would (after the masthead hairline), and
   * what the page's OWN read found decides the empty state below (`known` false = could not look, exactly as the
   * rail's). No rail query runs: eight cards over the same rows would repeat the first eight lines of the list.
   */
  inventory?: { known: boolean; count: number; node: ReactNode }
}) {
  // Where its Google ads go, by the text between them (src/lib/ad-spacing.ts): after a section, or after "Keep reading", whose rows
  // are about as tall as 300 characters of text each. Four at most (the Quy chế's Article 14).
  const related = content.related?.length ?? 0
  const ads = new Set(adPlaces([...content.sections.map((s) => readingLength(s.body)), ...(related ? [related * 300] : [])], 4, related > 0 || content.sections.length === 2))
  // ⚠️ `inventoryKnown`, NOT `listings.length === 0` — loadSeoRail ALSO returns an empty array when the
  // database is unreachable at build time, and those two states must not share a UI. Treating a
  // transient build failure as "nobody has listed one" would put "Be the first to list one" on a
  // page with a hundred listings until the next ISR regen, a week later. `known` is set only after
  // the query genuinely returns, so an outage falls back to today's behaviour.
  const { listings, known: inventoryKnown } = inventory
    ? { listings: [], known: inventory.known }
    : await railFor(content, () => loadSeoRail(content))
  // The plain browse URL: its CTAs below are LocalizedLinks, which turn it into the reader's own — the
  // `/vi` twin of a pilot path on a Vietnamese page (A1-LANG). This server component has no `params` to
  // read the language from; the client context starts at the variant the server rendered, so the href
  // hydrates as rendered. The rail's CTA (SeoListingGrid) does the same.
  const browseHref = seoBrowseHref(content)

  // Nothing to browse, and we know it rather than merely failing to look. The predicate lives in
  // its own module so it can be unit-tested — this file imports Prisma, so a test cannot.
  const noInventory = hasNoInventory(inventoryKnown, inventory ? inventory.count : listings.length)
  // App Store gate `ios-hide-visa` — CSS hooks, never the user agent: this page is ISR and the edge cache shares its
  // HTML between the app and the web (see `appInfoOnly`).
  const iosInfoOnly = content.appInfoOnly === true && appReviewGate('ios-hide-visa')

  // FAQPage structured data for rich results.
  const faqLd = {
    '@context': 'https://schema.org',
    '@type': 'FAQPage',
    mainEntity: content.faqs.map((f) => ({
      '@type': 'Question',
      name: f.q,
      acceptedAnswer: { '@type': 'Answer', text: f.a },
    })),
  }

  return (
    <div className="flex min-h-page flex-col blob-bg">
      {content.faqs.length > 0 && (
        <script
          type="application/ld+json"
          dangerouslySetInnerHTML={{ __html: JSON.stringify(faqLd).replace(/</g, '\\u003c') }}
        />
      )}
      {content.jsonLd?.map((node, i) => (
        <script
          key={i}
          type="application/ld+json"
          dangerouslySetInnerHTML={{ __html: JSON.stringify(node).replace(/</g, '\\u003c') }}
        />
      ))}
      <Header />
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-10 pb-16">
        {/* Hero */}
        {/* ⛔ lang="en" ON THE PAGE'S OWN ENGLISH (sweep 2026-10-22). These landings are English on every render, but a
            Vietnamese visitor gets them under <html lang="vi">: a screen reader read the article with Vietnamese rules and
            the document declared it Vietnamese. Each English block says so, as ArticleText does; what is NOT literal
            English stays outside (the visa disclosure carries its own lang="vi" half, `lede`, `inventory.node`, `after`,
            and the listing prices in the grid, which follow the reader). */}
        <p lang="en" className="eyebrow text-muted-foreground mb-2">{content.eyebrow}</p>
        <h1 lang="en" className="h-display text-foreground">{content.h1}</h1>
        {/* ⚠️ RichBlock, NOT A BARE <p>. An intro is authored prose and some of these now carry the
            same light markdown a listing description does — **bold**, blank-line paragraphs, ✓
            lines. Through a <p> that renders as literal asterisks AND, worse, silently joins the
            tick lines into one run-on sentence, because HTML collapses newlines. RichBlock is the
            server half of the formatter (src/components/marketplace/rich-text.tsx): no translation,
            no client JavaScript, so these ISR pages are byte-identical except for the markup that
            was always intended. Plain prose is unaffected — a paragraph with no markers formats to
            exactly one <p>. */}
        <div lang="en"><RichBlock text={content.intro} className="mt-4 max-w-prose space-y-4 text-base leading-relaxed text-body" /></div>

        {/*
          ⛔ ABOVE THE CTA AND THE PRICE GRID, AND OUTSIDE `.web-only`. Google Play rejected this app
          because the disclaimer was invisible: it lived in `sections` below, which the wrapper at
          the bottom of this file hides in the native build via `html.native .web-only`. A reviewer
          saw prices and an Apply button and nothing else. Anything that moves this below the grid,
          or inside that wrapper, reopens the rejection.
        */}
        {content.disclosure && (
          <VisaDisclosure
            text={content.disclosure.text}
            textVi={content.disclosure.textVi}
            linkLabel={content.disclosure.linkLabel}
            className="mt-6"
          />
        )}
        {iosInfoOnly && <VisaInAppNote kind="page" className="ios-app-only mt-6 max-w-3xl" />}
        {/* gap/weight on the BUTTON — see header.tsx: asChild concatenates the child's
            className instead of twMerging it, so overrides there are settled by
            stylesheet order rather than by intent. */}
        {/* ⚠️ AN EMPTY CATEGORY MUST NOT ADVERTISE STOCK. Measured 2026-07-28: `vehicles` had
            ZERO live listings while `honda` was the single most-searched term on the site, and
            this page still led with "Browse motorbikes" over prose promising "You'll find both
            here". A visitor arriving from Google got a confident promise, tapped the CTA, and
            landed on an empty grid — the worst possible first impression on a marketplace whose
            entire pitch is that its listings are real.

            The prose stays (it is about the category, and it is what ranks — these pages are
            substantial original content, not thin doorways, so they keep their index). What
            changes is the promise: the primary action becomes supplying the thing, and browse
            drops to a secondary link. Browse still WORKS, and lands on the explorer's
            zero-results recovery — remove-filters / create an alert / post a Wanted / jump to
            another category — which is already built and good, so this deliberately does not
            duplicate it here. */}
        <IosAppHidden when={iosInfoOnly}>
        {noInventory ? (
          <>
            {/* ⚠️ DELIBERATELY NOT INTERPOLATED FROM THE EYEBROW. The obvious version —
                `No {eyebrow.split('·')[0].toLowerCase()} are listed yet` — reads correctly for
                Motorbikes/Jobs/Services and ungrammatically for the other half of the pages
                that use this component: "No housing ARE listed yet", "No e-visa are listed yet".
                A neutral sentence is right on all six; the keyword is already in the h1 directly
                above it. Add an optional per-page override the day one is actually wanted.

                ⚠️ AND IT MUST STAY TRUE WHEN IT GOES STALE, which is why this says "just getting
                started" rather than "nothing is listed here". These pages are ISR at
                `revalidate = 604800` and NOTHING invalidates them on publish — revalidatePath is
                only ever called for `/listings/<id>` — so the first seller in a category would
                otherwise be greeted by a page insisting the category is empty, for up to a WEEK.
                A hard assertion about inventory is exactly the wrong shape of sentence to cache
                for seven days; this one survives a listing appearing an hour later.

                The stronger fix is on-demand revalidation of the landing paths on publish, which
                needs a categorySlug→path registry. Not built: seo-landing-slugs.test.ts scans the
                directory rather than importing a list precisely BECAUSE a registry is the thing
                people forget to update, and these pages have near-zero traffic today. If they ever
                start ranking, build it — and extend that scan to assert the registry is complete,
                so the forgetting is caught by CI. */}
            <p lang="en" className="mt-6 max-w-3xl text-sm font-semibold text-body">
              This part of the marketplace is just getting started, so there is not much to browse
              here yet.
            </p>
            {content.emptyPrimary === 'browse' ? (
              // A buyer's guide (`emptyPrimary`): the same two ways, browse first, and still one brand button. A label short enough for
              // one line on a 320px phone (t33, 2026-11-07: the longer "Browse the category — you can set an alert there" ran off it).
              // `shrink` on the Button (2026-11-06 review): its base is `shrink-0`, so `whitespace-normal` alone never let this ~400px
              // label wrap. It stayed on one line and ran past a phone's 296–390px column, scrolling the page sideways.
              <div lang="en" className="mt-4 flex flex-wrap items-center gap-3">
                <Button asChild variant="cta" size="none" className="shrink gap-1.5 font-semibold whitespace-normal text-center">
                  <LocalizedLink href={browseHref} className="px-5 py-2.5 text-sm">
                    Browse and set an alert <ArrowRight className="h-4 w-4" />
                  </LocalizedLink>
                </Button>
                <Link href="/post" className="text-sm font-semibold text-accent-foreground hover:underline">
                  Or be the first to list one
                </Link>
              </div>
            ) : (
              <div lang="en" className="mt-4 flex flex-wrap items-center gap-3">
                <Button asChild variant="cta" size="none" className="gap-1.5 font-semibold">
                  <Link href="/post" className="px-5 py-2.5 text-sm">
                    Be the first to list one <ArrowRight className="h-4 w-4" />
                  </Link>
                </Button>
                {/* ⚠️ THE ANCHOR DESCRIBES WHAT THE LINK DOES, NOT WHAT HAPPENS TWO TAPS LATER.
                    An earlier draft read "Or set an alert for when one appears" while pointing at
                    the browse URL — the alert button lives in the explorer's zero-results state, so
                    the link promised an action its destination does not perform. Naming both steps
                    is honest and still routes to the recovery UI that is already built. */}
                <LocalizedLink
                  href={browseHref}
                  className="text-sm font-semibold text-accent-foreground hover:underline"
                >
                  Or browse the category — you can set an alert there
                </LocalizedLink>
              </div>
            )}
          </>
        ) : content.browseLinks ? (
          <div className="mt-6 flex flex-wrap gap-3">
            {content.browseLinks.map((b) => (
              <Button key={b.href} asChild variant="cta" size="none" className="gap-1.5 font-semibold">
                <Link href={b.href} className="px-5 py-2.5 text-sm">
                  {b.label} <ArrowRight className="h-4 w-4" />
                </Link>
              </Button>
            ))}
          </div>
        ) : (
          <Button asChild variant="cta" size="none" className="gap-1.5 font-semibold whitespace-normal text-center">
            <LocalizedLink
              href={browseHref}
              className="mt-6 px-5 py-2.5 text-sm"
            >
              {content.cta} <ArrowRight className="h-4 w-4" />
            </LocalizedLink>
          </Button>
        )}
        </IosAppHidden>

        {/* ⚠️ THE `lede` SLOT IS ABOVE THE FOLD ON PURPOSE, WHICH IS WHAT SEPARATES IT FROM
            `after`. `after` renders below the FAQ and the brand line — correct for a cross-site
            promo, wrong for the thing the visitor searched for. A page answering "what does it
            cost" must answer it before the editorial prose, or the answer is three screens down. */}
        {lede}

        {/* Masthead hairline — on the content box, as on the category pages and home (C1-HAIRLINE):
            the SEO-landing family shares their statement-header close. */}
        <div className="mt-8 border-t border-border" aria-hidden />

        {/* Live listings (crawlable internal links). ⛔ The default heading was "Trusted listings" — the
            claim CS-3 (claim 2) took off every category title: nothing on the site verifies a listing. */}
        {listings.length > 0 && (
          <IosAppHidden when={iosInfoOnly}>
          <SeoListingGrid listings={listings} title={content.railTitle ?? 'Listed now'} cta={content.cta} links={content.browseLinks} href={browseHref} lang="en" />
          </IosAppHidden>
        )}
        {inventory && <IosAppHidden when={iosInfoOnly}>{inventory.node}</IosAppHidden>}

        {/* Editorial / keyword sections — wide container, readable measure.
            web-only: long-form SEO prose for Google, hidden in the native apps
            (html.native .web-only in globals.css); the listings grid stays. */}
        <div lang="en" className="web-only mt-12 max-w-3xl space-y-8">
          {content.sections.map((s, i) => (
            <Fragment key={i}>
              <section>
                <h2 className="h-section h-phone-section text-foreground mb-2">{s.title}</h2>
                <p className="text-base leading-relaxed text-body">{s.body}</p>
              </section>
              {/* An inline Google ad by the text since the last one (`ads`), never by counting sections. */}
              {ads.has(i) && <AdSenseSlot kind="inline" />}
            </Fragment>
          ))}
        </div>

        {/* Related pages — real <a> links, and NOT inside `web-only`: unlike the editorial prose
            above these are navigation, useful in the native shell too, and they are the only thing
            connecting a hub to its long-tail children. */}
        {content.related && content.related.length > 0 && (
          <section lang="en" className="mt-12 max-w-3xl">
            <h2 className="h-section h-phone-section text-foreground mb-4">Keep reading</h2>
            {/* Ruled rows, not a grid of bordered cards (flat-surface canon §3b; C-BOXES) — the same
                shape as SeoArticle's "Keep reading", with every chevron on one right edge. */}
            <Rows bordered>
              {content.related.map((r) => (
                <Row key={r.href} className="py-0">
                  {/* ⛔ THE LINK IS THE TITLE, STRETCHED OVER THE ROW (seo-article.tsx's "Keep reading", the same reason): the whole
                      row as one <a> made its anchor text the title AND the blurb (Seobility crawl 5: /housing-vietnam-expats' rows,
                      "anchor text too long"). The row still takes the click, the hover and the focus ring. */}
                  <div className="group relative grid grid-cols-[minmax(0,1fr)_1rem] items-center gap-x-3 py-4">
                    <span className="min-w-0">
                      <span className="block text-base font-bold text-foreground group-hover:text-accent-foreground">
                        <Link href={r.href} className="outline-none after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-ring">{r.label}</Link>
                      </span>
                      {' '}<span className="mt-1 line-clamp-2 text-sm leading-relaxed text-body">{r.blurb}</span>
                    </span>
                    <ChevronRight className="size-4 text-ink-4 group-hover:text-accent-foreground" aria-hidden />
                  </div>
                </Row>
              ))}
            </Rows>
          </section>
        )}
        {ads.has(content.sections.length) && <AdSenseSlot kind="inline" className="web-only mt-10" />}

        {/* Trust strip */}
        {content.trustStrip !== false && (
        <div lang="en" className="mt-12 flex max-w-3xl items-start gap-3">
          {/* ⚠️ THIS COMMENT USED TO FORBID EXACTLY WHAT THE LINE BELOW NOW DOES — it read "the eno
              seal, not a lucide badge (icon-language §0b): this strip claims the first-party trust
              score, and that moment is reserved for the signature mark." The seal was replaced
              app-wide with Solar's shield-check (owner, 2026-08-13: "use solar"), so the rule it
              cited no longer holds; leaving the note would have had the file arguing against
              itself, and the next reader "fixing" it back. Caught by agy on the diff review. */}
          <span className="flex h-5 w-5 shrink-0 text-accent-foreground">
            <ShieldCheck className="h-5 w-5" />
          </span>
          {/* ⛔ NOT "Every {SITE_NAME} seller has a public trust score, and buyers can report bad listings —
              so fakes and bait prices get caught fast" (owner 2026-10-04): an official partner shows a
              partner badge instead of a score, an ownerless storefront shows none, and "caught fast" is
              an outcome no code measures. The sentence is the owner's approved one, verbatim
              (category-copy.ts REPORT_SENTENCE) — true of every listing on either deployment: the
              listing page always carries the Report button (listings/[id]/(pdp)/page.tsx), and the
              report route takes it from any signed-in member (api/report/route.ts). It names no site,
              so it cannot name the wrong one (this strip renders on eno.forum's e-visa pages too). */}
          <p className="text-sm leading-relaxed text-body">
            Members can report any listing that breaks the rules.{' '}
            <Link href="/trust" className="font-semibold text-accent-foreground hover:underline">See how trust works</Link>.
          </p>
        </div>
        )}

        {/* FAQ — web-only, same reasoning as the editorial sections (the FAQPage
            JSON-LD above is what Google reads either way). */}
        {content.faqs.length > 0 && (
          <section lang="en" className="web-only mt-12">
            <h2 className="h-section h-phone-section text-foreground mb-4">Frequently asked questions</h2>
            <div className="grid grid-cols-1 gap-x-14 gap-y-5 lg:grid-cols-2">
              {content.faqs.map((f, i) => (
                <div key={i}>
                  {/* ⛔ A HEADING TO A SCREEN READER, NOT AN <h3> — SeoArticle's FAQ rule (seo-article.tsx, Seobility crawl 3): the FAQ
                      restates the page by design, and its questions were most of the headings a crawler counted (crawl 10, 2026-11-26:
                      /iphone-18-vietnam at 33 of ~25, nine of them these). role="heading" keeps them in a screen reader's heading
                      list; preflight styles <p> and <h3> alike, so nothing moves. */}
                  <p role="heading" aria-level={3} className="text-sm font-bold text-foreground">{f.q}</p>
                  <p className="mt-1 text-sm leading-relaxed text-body">{f.a}</p>
                </div>
              ))}
            </div>
          </section>
        )}

        {/* Brand line — the site signing its own page, so it names THIS deployment. */}
        <p lang="en" className="mt-12 max-w-3xl text-sm leading-relaxed text-muted-foreground">
          <strong className="font-semibold text-foreground">{SITE_NAME}</strong> — for Vietnam’s
          international community.
        </p>

        {/* Caller-supplied tail block — see the `after` note on the props above. Last inside
            <main> so it can never push the page's own content below the fold. */}
        {after}
      </main>
      <Footer />
    </div>
  )
}
