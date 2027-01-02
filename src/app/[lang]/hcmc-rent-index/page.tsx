import type { Metadata } from 'next'
import { markdownCopy } from '@/lib/markdown-copy'
import { folderIndexing, langAlternatesFor } from '@/lib/lang-alternates'
import { LocalizedDate } from '@/components/marketplace/localized-date'
import { pageShare } from '@/lib/site-identity'
import Link from 'next/link'
import { notFound } from 'next/navigation'
import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { moneyLocale } from '@/lib/vnd'
import { vnIsoDay } from '@/lib/calendar-day'
import { Tr } from '@/context/language-context'
import { Bilingual } from '@/components/marketplace/bilingual'
import { teachGuideLinks } from '@/lib/teach-guides/site-links'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { MIN_CELL_N, type RentIndex } from '@/lib/rent-index'
import { DATA_LICENCE_URL, LICENCE_HTML, LICENCE_TEXT } from '@/lib/data-licence'
import { chartEmbedSnippet, chartImageObject, chartPath, chartShareImage, rentChart } from '@/lib/infographics'
import { TEACHER_COST_INDEX_NAME, TEACHER_COST_INDEX_PATH } from '@/lib/teacher-cost-index'
import { loadRentIndex } from './load-rent-index'
import { BedroomTable, DistrictTable, Headline, Methodology, Unavailable } from './rent-index-sections'
import { CiteBox } from './cite-box'
import { faqPageJsonLd } from './faq'
import { rentIndexMeta } from './meta'
import { rentReferenceEnabled } from '@/lib/rent-reference'
import { loadPublicReference } from './load-rent-reference'
import { RentReferenceSection } from './rent-reference-section'
import { GuidePromoShelf } from '@/components/marketplace/guide-promo'
import type { GuidePick } from '@/lib/guides/promo'
import { ViTwinLink } from '@/components/marketplace/vi-twin-link'

/**
 * /hcmc-rent-index — median asking rent by district and property type in Ho Chi Minh City, computed
 * here from the rentals category. Original analysis the source portals do not publish, built to be
 * linked to and cited (the site is otherwise mostly imported catalogue rows).
 *
 * ⛔ RENDERED PER REQUEST, CACHED ONE LEVEL DOWN. `revalidate` would give this page an ISR copy on its
 * own clock while /hcmc-rent-index.csv kept another, so the table and the download could disagree for
 * a day; both now read the single daily snapshot in ./load-rent-index.ts, which is where the 86,400 s
 * lives. It also means a database outage shows "could not be read" for one request rather than being
 * baked into cached HTML for a day (both plan reviewers).
 *
 * ⚠️ MARKETPLACE ONLY (owner's spec). The repo has no marketplace-only route tier — `.svc.` excludes
 * routes FROM the marketplace, not the other way — so the services build answers 404 here, the CSV
 * route does the same, and the sitemap submits the URL only from eno.vn. Nothing on the page is a
 * licensed-services surface, so compiling into the eno.forum bundle is harmless; it just never renders.
 */
export const dynamic = 'force-dynamic'

const ORIGIN = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'
const PATH = '/hcmc-rent-index'
const URL_ = `${ORIGIN}${PATH}`

/**
 * The title and description: one language per variant, with the snapshot's figures (./meta.ts says why). The share card
 * carries the same words. ⚠️ `loadRentIndex` is the page's own cached daily snapshot, so the head and the tables quote the
 * same day; a failed read gives the plain wording, never an invented figure.
 */
export async function generateMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  const { lang } = await params
  await primeFolderCopy(lang)
  // eno.forum answers 404 here (the page body's notFound), so it never reads the snapshot for a head nobody sees.
  const lookup = IS_SERVICES ? ({ known: false } as const) : await loadRentIndex()
  const { title, description } = rentIndexMeta(lookup.known ? lookup.index : null, lang)
  // The share picture is the page's own chart (src/lib/infographics.ts) when the snapshot has one; else the site's card.
  const chart = lookup.known ? rentChart(lookup.index, lang) : null
  const metadata: Metadata = {
    title,
    description,
    alternates: { canonical: PATH, ...markdownCopy(PATH) },
    ...pageShare({ title, description, url: PATH, ...(chart ? { images: [chartShareImage('hcmc-rent-index', lang, chart.alt)] } : {}) }),
  }
  /** The canonical follows the variant (src/lib/lang-alternates.ts): the Vietnamese render says `/vi/hcmc-rent-index`, with reciprocal hreflang. */
  const twin = langAlternatesFor(PATH, lang, metadata.robots)
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(lang, twin ? { ...metadata, alternates: twin.canonical === PATH ? { ...twin, ...markdownCopy(PATH) } : twin } : metadata)
}

function jsonLd(index: RentIndex | null, lang: string): Record<string, unknown>[] {
  const nodes: Record<string, unknown>[] = [
    {
      '@context': 'https://schema.org',
      '@type': 'BreadcrumbList',
      itemListElement: [
        { '@type': 'ListItem', position: 1, name: 'Rentals', item: `${ORIGIN}/c/rentals` },
        { '@type': 'ListItem', position: 2, name: 'HCMC Rent Index', item: URL_ },
      ],
    },
  ]
  /**
   * ⚠️ THE FAQ NODE, LIKE THE DATASET, ONLY WITH FIGURES: its first answer points at "the figures at the
   * top of this page", which a could-not-read render does not show (opus, diff review).
   */
  if (index) nodes.push(faqPageJsonLd(lang))
  /**
   * ⚠️ THE DATASET IS DECLARED ONLY WHEN THERE ARE FIGURES. A Dataset node with a `dateModified` of a
   * snapshot that could not be read would describe data the page is not showing.
   * ⚠️ `temporalCoverage` IS THE SNAPSHOT'S DAY, NEVER A RANGE OF POSTING DATES: the figures are the asking rents live on
   * eno.vn that day (in Ho Chi Minh City time, the day the page prints), and the listings' own posting dates are not
   * something the index reads — a range built from them would be invented (opus, plan review). `version` is the rules
   * version with that day, "5 (2026-12-18)": the rules alone do not say which figures, the day alone not under which rules.
   * Both come from the snapshot, so a snapshot time that does not parse leaves both out rather than throwing.
   */
  if (index) {
    const chart = rentChart(index, lang)
    const at = Date.parse(index.computedAt)
    const day = Number.isFinite(at) ? vnIsoDay(new Date(at)) : null
    nodes.push({
      '@context': 'https://schema.org',
      '@type': 'Dataset',
      name: 'Ho Chi Minh City Rent Index',
      description:
        `Median, 25th and 75th percentile monthly asking rent in Vietnamese đồng for apartments (also for studios and by 1, 2 and 3+ bedrooms), houses and rooms in each Ho Chi Minh City district, computed daily by ${SITE_NAME} from live rental listings. Houses with no bedroom count are left out as commercial. Cells with fewer than ${MIN_CELL_N} listings are not published. Asking prices, not signed leases.`,
      url: URL_,
      creator: { '@type': 'Organization', name: SITE_NAME, url: ORIGIN },
      // CC BY 4.0 (owner, 2026-12-09, "pick one for maximum backlinks"; src/lib/data-licence.ts), and `usageInfo` points at
      // the one place the terms are written out: the cite box.
      license: DATA_LICENCE_URL,
      usageInfo: `${URL_}#cite`,
      isAccessibleForFree: true,
      dateModified: index.computedAt,
      ...(day ? { temporalCoverage: day, version: `${index.rulesVersion} (${day})` } : {}),
      spatialCoverage: {
        '@type': 'Place',
        name: 'Ho Chi Minh City, Vietnam',
        geo: { '@type': 'GeoCoordinates', latitude: 10.7769, longitude: 106.7009 },
      },
      variableMeasured: ['median monthly asking rent (VND)', 'interquartile range (VND)', 'listing count', 'median rent per square metre (VND)'],
      keywords: ['Ho Chi Minh City', 'Saigon', 'rent', 'rental prices', 'apartments', 'Vietnam housing'],
      distribution: {
        '@type': 'DataDownload',
        encodingFormat: 'text/csv',
        contentUrl: `${ORIGIN}/hcmc-rent-index.csv`,
      },
      // The chart of these figures, as a picture others may reuse under the same licence.
      ...(chart ? { image: chartImageObject({ origin: ORIGIN, name: 'hcmc-rent-index', lang, chart, usageInfo: `${URL_}#cite` }) } : {}),
    })
  }
  return nodes
}

/** The row's picks: apartments priced inside the index's own middle half, then any home, should those be too few (or the figure held back). */
function typicalHomes(index: RentIndex): GuidePick[] {
  const { p25, p75 } = index.cityWide.apartment
  return p25 && p75 ? [{ sub: 'apartment-rental', priceMin: p25, priceMax: p75 }, {}] : [{}]
}

export default async function HcmcRentIndexPage({ params }: { params: Promise<{ lang: string }> }) {
  if (IS_SERVICES) notFound()
  const { lang } = await params
  await primeFolderCopy(lang)
  const locale = moneyLocale(lang)
  const teachGuides = teachGuideLinks(['where-to-live-in-ho-chi-minh-city-as-a-teacher', 'cost-of-living-in-ho-chi-minh-city-for-teachers'])
  const lookup = await loadRentIndex()
  const index = lookup.known ? lookup.index : null
  // ⛔ RENT_REFERENCE_ASSET=1 (default off): the dated comparison appears only once a person has approved a revision; off = this page is unchanged.
  const reference = rentReferenceEnabled() ? await loadPublicReference() : null
  /**
   * ⚠️ A DATE IN HO CHI MINH CITY TIME, FROM THE SNAPSHOT — not from the render, and not a clock time — so
   * the page and the CSV name the same day. Both language forms are formatted HERE, on the server, and
   * handed to a client leaf that only picks one: the nine machine-translated languages (never server-
   * rendered) get their own month name there, while en and vi print exactly these strings, so hydration
   * cannot disagree with them.
   */
  const snapshotOpts: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }
  const snapshot = index
    ? (
        <LocalizedDate
          iso={index.computedAt /* already ISO (rent-index.ts); never re-serialised: toISOString() throws on a bad date */}
          options={snapshotOpts}
          enText={new Date(index.computedAt).toLocaleDateString('en-GB', snapshotOpts)}
          viText={new Date(index.computedAt).toLocaleDateString('vi-VN', snapshotOpts)}
        />
      )
    : null
  /**
   * ⚠️ THE CITATION AND THE LINK SNIPPET ARE ENGLISH ON BOTH LANGUAGES — they are pasted into other
   * people's articles under an English-titled dataset, and "27 tháng 9, 2026" inside an English
   * reference mixed two languages (opus). HCMC-local dates, never UTC: 17:00–24:00 UTC on
   * 31 December is already the next year in Saigon. With no snapshot, the month is today's — this
   * page renders per request, so that is the month the reader is citing it in.
   */
  const hcmc = (opts: Intl.DateTimeFormatOptions) =>
    new Date(index?.computedAt ?? Date.now()).toLocaleDateString('en-GB', { ...opts, timeZone: 'Asia/Ho_Chi_Minh' })
  const citedOn = hcmc({ day: 'numeric', month: 'long', year: 'numeric' })
  const citedMonth = hcmc({ month: 'long', year: 'numeric' })
  const citation = index
    ? `${SITE_NAME} (${citedOn.slice(-4)}). Ho Chi Minh City Rent Index, ${citedOn}. ${URL_} ${LICENCE_TEXT}`
    : `${SITE_NAME}. Ho Chi Minh City Rent Index. ${URL_} ${LICENCE_TEXT}`
  // ⛔ A BRAND ANCHOR, NEVER A KEYWORD ONE (owner decision 9 and the D1 plan: the copy-snippet links "eno.vn", as the
  // Teacher Cost & Pay Index's does) — the dataset's name stays in the text beside the link, where it credits without
  // optimising an anchor. It used to link the words "HCMC Rent Index, eno.vn (October 2026)".
  const htmlSnippet = `HCMC Rent Index, ${citedMonth} (<a href="${URL_}">${SITE_NAME}</a>, ${LICENCE_HTML})`
  // The chart to embed: shown in the visitor's language, its snippet English like the citation (src/lib/infographics.ts).
  const chart = index ? rentChart(index, lang) : null
  const chartEmbed = index && chart
    ? { src: chartPath('hcmc-rent-index', lang), alt: chart.alt, snippet: chartEmbedSnippet({ origin: ORIGIN, name: 'hcmc-rent-index', pageUrl: URL_, alt: rentChart(index, 'en')?.alt ?? chart.alt }) }
    : undefined

  return (
    <div className="flex min-h-page flex-col blob-bg">
      {jsonLd(index, lang).map((node, i) => (
        <script
          key={i}
          type="application/ld+json"
          dangerouslySetInnerHTML={{ __html: JSON.stringify(node).replace(/</g, '\\u003c') }}
        />
      ))}
      <Header />
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-10 pb-16">
        <p className="eyebrow text-muted-foreground mb-2"><Tr text="Data · Ho Chi Minh City" /></p>
        {/* text-pretty on this title only (2026-11-07): balance, the site rule for h1/h2, split the name as "Ho Chi Minh / City Rent
            Index"; pretty keeps "Ho Chi Minh City" on the first line. A global switch to pretty lost a blind round (t31). */}
        <h1 className="h-display text-pretty text-foreground"><Tr text="Ho Chi Minh City Rent Index" /></h1>
        <p className="mt-4 max-w-prose text-base leading-relaxed text-body">
          <Tr text="What renting a home in Saigon costs right now, district by district: the median monthly asking rent for apartments, houses and rooms, recalculated every day from live listings and free to cite." />
        </p>
        {index ? (
          <p className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm text-body">
            {/* The snapshot's day in body ink, not the faintest grey: it is what a citation names (2026-11-07 audit: dates and counts
                read small and pale beside the bold figures). */}
            <span><Tr text="Snapshot" />: {snapshot}</span>
            {/* The backlink box sits at the foot of the page; this puts it one tap from the top. */}
            <a href="#cite" className="font-semibold text-accent-foreground hover:underline">
              <Tr text="Cite or link to this data" />
            </a>
          </p>
        ) : (
          <Unavailable />
        )}

        {index && (
          <>
            <Headline index={index} locale={locale} />
            {/* One of the five most read pages, and it showed no listing at all (2027-01-02). Apartments inside the middle half printed above
                first: in the site's own order the row opened on flats at 19-30 million under a 5.5 million median. */}
            <GuidePromoShelf promo={{ topic: 'homes', picks: typicalHomes(index), mixSellers: true }} className="mt-12" />
            <DistrictTable index={index} lang={lang} locale={locale} />
            <BedroomTable index={index} lang={lang} locale={locale} />
          </>
        )}
        {reference && (
          <RentReferenceSection aggregate={reference.aggregate} approval={reference.approval} history={reference.history} lang={lang} locale={locale} now={Date.now()} />
        )}

        <Methodology index={index} locale={locale} snapshot={snapshot} />

        <section className="mt-12" aria-labelledby="faq">
          <h2 id="faq" className="h-section h-phone-section text-foreground mb-4"><Tr text="Frequently asked questions" /></h2>
          <div className="grid grid-cols-1 gap-x-14 gap-y-5 lg:grid-cols-2">
            {/* ⚠️ LITERAL <Tr>s, SO scripts/gen-ui-strings.mjs HARVESTS THEM for the nine MT languages (every
                diff reviewer) — and a literal <Bilingual> where FAQS carries `aVi` (the harvest reads its `en`).
                FAQS (./faq.ts) feeds the JSON-LD; hcmc-rent-index.test.ts fails if the two drift. */}
            <div>
              <h3 className="text-sm font-bold text-foreground"><Tr text="How much is rent in Ho Chi Minh City?" /></h3>
              <p className="mt-1 text-sm leading-relaxed text-body"><Tr text="It depends mostly on the type of home and the district. The figures at the top of this page are the city-wide medians of current asking rents for apartments, houses and rooms, and the table below them gives the same figures for each district, so you can compare any district with the city as a whole." /></p>
            </div>
            <div>
              <h3 className="text-sm font-bold text-foreground"><Tr text="Are these the rents people actually pay?" /></h3>
              <p className="mt-1 text-sm leading-relaxed text-body"><Tr text="No — they are asking prices from live listings. Signed rents are often lower after negotiation, and a long lease or paying several months up front usually earns a discount. Use the index to compare districts and spot an outlier, not as a quote." /></p>
            </div>
            <div>
              <h3 className="text-sm font-bold text-foreground"><Tr text="Can I use this data in an article or report?" /></h3>
              <p className="mt-1 text-sm leading-relaxed text-body"><Bilingual en="Yes. The figures are free to reuse under the CC BY 4.0 licence: credit eno.vn with a link to https://eno.vn/hcmc-rent-index (a nofollow link is fine). The full table is available as a CSV download, with the snapshot time on every row." vi="Có. Các số liệu được tự do sử dụng lại theo giấy phép CC BY 4.0: vui lòng ghi nguồn eno.vn kèm liên kết đến https://eno.vn/hcmc-rent-index (liên kết nofollow cũng được). Toàn bộ bảng có thể tải về dưới dạng CSV, mỗi dòng đều ghi thời điểm số liệu." /></p>
            </div>
          </div>
        </section>

        <CiteBox url={URL_} htmlSnippet={htmlSnippet} citation={citation} chart={chartEmbed} />

        <p className="mt-12 max-w-3xl text-sm text-body">
          <Link href="/housing-vietnam-expats" className="font-semibold text-accent-foreground hover:underline">
            <Tr text="Housing and apartment rentals for expats in Vietnam" />
          </Link>
        </p>
        {/* The two teacher guides built on this index (teacher visibility plan, 2026-10-18 — measurement in
            src/lib/teach-guides/site-links.ts): it is the page most cited for HCMC rent, and it linked neither. English
            guides, so the link text is the guide's own English label, marked `lang="en"` — on every render, since the
            client sets `<html lang>` to a machine-translated language too (language-context.tsx; opus, D1 gate review).
            Then the HCMC Teacher Cost & Pay Index (D1, 2026-10-21), the data page built on this one, English as well. */}
        <p className="mt-3 max-w-3xl text-sm text-body">
          <Bilingual en="Teaching in Ho Chi Minh City?" vi="Dạy học ở TP.HCM?" />{' '}
          {[...teachGuides, { href: TEACHER_COST_INDEX_PATH, label: TEACHER_COST_INDEX_NAME }].map((g, i) => (
            <span key={g.href}>
              {i > 0 && ' · '}
              <Link href={g.href} hrefLang="en" lang="en" className="font-semibold text-accent-foreground hover:underline">
                {g.label}
              </Link>
            </span>
          ))}
        </p>
        <ViTwinLink path="/hcmc-rent-index" lang={lang} name="Chỉ số giá thuê nhà TP. Hồ Chí Minh" />
      </main>
      <Footer />
    </div>
  )
}
