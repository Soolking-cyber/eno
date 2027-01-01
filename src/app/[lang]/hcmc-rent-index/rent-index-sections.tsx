import type { ReactNode } from 'react'
import Link from 'next/link'
import { homesHref, rentCheckHref, rentCheckJourneyOn } from '@/lib/rental-journey'
import { localizedHref } from '@/lib/lang-pinned'
import { Tr } from '@/context/language-context'
import { Bilingual } from '@/components/marketplace/bilingual'
import { ArrowRight } from '@/components/ui/icons'
import { formatMoneyFull, groupVnd, type MoneyLocale } from '@/lib/vnd'
import { isIndexableCount } from '@/lib/index-floor'
import {
  APARTMENT_BANDS, DISPLAY_STEP_VND, MAX_AREA_M2, MAX_MONTHLY_VND, MAX_VND_PER_M2, MIN_AREA_M2, MIN_CELL_N,
  MIN_MONTHLY_VND, MIN_VND_PER_M2, RENT_INDEX_RULES_VERSION, RENT_TYPES, ROUND_VND, roundForDisplay, sharePercent,
  type ApartmentBand, type DistrictRow, type ExclusionReason, type RentIndex, type RentSource, type RentType, type Stats,
} from '@/lib/rent-index'

/**
 * The visible half of /hcmc-rent-index. Server components only: every number here is rendered from the
 * one `RentIndex` the page loaded, and the copy goes through `<Tr>` with curated Vietnamese in
 * src/generated/vi-overrides.ts, so a Vietnamese reader gets Vietnamese in the first HTML.
 *
 * ⛔ COPY ADDED FROM RULES v3 ON (SEO wave B, R2) RENDERS THROUGH `<Bilingual en vi>`, NOT `<Tr>`, with
 * the Vietnamese from the owner-approved copy sheet CS-2 (2026-09-30). A new `<Tr>` key has no curated
 * Vietnamese until vi-overrides is regenerated, and that run would also pull in hundreds of unreviewed
 * machine translations for strings elsewhere (plan v4, R2). Unchanged `<Tr>` strings stay.
 * The 2026-10-20 method fix (the sources line, the 16 October line) follows the same rule; its Vietnamese was written
 * with the change, not taken from CS-2. So does rules v5's studio band (its label, its definition, the 21 October line).
 *
 * ⚠️ NUMBERS STAY OUTSIDE THE TRANSLATED SENTENCES. A `<Tr>` key is the exact English string; a
 * sentence with a count baked in is a new key on every snapshot and would never match its override
 * (the same trap src/app/[lang]/returns/page.tsx records for SITE_NAME).
 */

/** Literal `<Tr>`s rather than a lookup table, so scripts/gen-ui-strings.mjs harvests them. */
function TypeLabel({ t }: { t: RentType }) {
  if (t === 'apartment') return <Tr text="Apartments" />
  if (t === 'house') return <Tr text="Houses" />
  return <Tr text="Rooms" />
}

/**
 * An apartment band's label (CS-2 R2-2…R2-4; "Studio" since rules v5 — Vietnamese uses the word, as the post form's
 * own Studio chips do, taxonomy.ts). Literal pairs, one per band, so a band added in rent-index.ts fails to compile
 * here until it has approved copy.
 */
const BAND_LABEL: Record<ApartmentBand, { en: string; vi: string }> = {
  studio: { en: 'Studio', vi: 'Studio' },
  br1: { en: '1 bedroom', vi: '1 phòng ngủ' },
  br2: { en: '2 bedrooms', vi: '2 phòng ngủ' },
  br3plus: { en: '3 or more bedrooms', vi: 'Từ 3 phòng ngủ' },
}
function BandLabel({ b }: { b: ApartmentBand }) {
  return <Bilingual en={BAND_LABEL[b].en} vi={BAND_LABEL[b].vi} />
}

/** Unit marks: the same in every language, and outside the jsx-no-literals allowlist. */
const PER_M2 = '/ m²'
const M2 = 'm²'

/**
 * ⚠️ EXACT COUNTS, NOT formatCount's "25.5k". A cited figure has to be the figure, and "2k m²" read
 * as an abbreviation nobody would put in a methodology.
 */
const count = (n: number, locale: MoneyLocale) => groupVnd(String(n), locale)

const money = (n: number, locale: MoneyLocale) => formatMoneyFull(n, '₫', locale)

/**
 * ⚠️ ROUNDED FOR READING, FINER IN THE CSV. The page shows 100,000 ₫ steps (`roundForDisplay`, beside
 * the rules in src/lib/rent-index.ts so every surface printing an index figure rounds it one way);
 * the downloadable file keeps the 1,000 ₫ figure.
 */
const shown = (n: number, locale: MoneyLocale) => money(roundForDisplay(n), locale)

/**
 * ⛔ A MEDIAN IS PRINTED ONLY AT THE PUBLISHING THRESHOLD, CHECKED HERE TOO. The rules already leave
 * `median` null below MIN_CELL_N (rent-index.ts `stats`); the page does not rely on that alone, so a
 * snapshot built any other way can never publish a median of a handful (review, R2).
 */
const publishable = (s: Stats): s is Stats & { median: number } => s.median !== null && s.n >= MIN_CELL_N

/** The figures could not be read — say so, and never say there is no data. */
export function Unavailable() {
  return (
    <p className="mt-6 max-w-prose text-sm font-semibold text-body">
      <Tr text="The live figures could not be read just now. They come back within a few minutes; the method below is unchanged." />
    </p>
  )
}

/**
 * One city-wide figure on the ruled band: its label, the median, the middle half, ₫/m² and the count.
 * Shared by the type row and the bedroom-band row, so both print a figure one way.
 * ⚠️ `four`: the band row holds FOUR figures since rules v5 (Studio, 1, 2, 3+), so from md it steps the figure down
 * one size more than the three-up type row (xl gets the full size back) and tightens the gutter. MEASURED offline —
 * these components rendered, the project's Tailwind compiled, Chromium at 390/768/1024/1280px, Open Runde loaded, in EN
 * and VI, today's figures and every band at eight digits ("88,800,000 đ"): with the type row's sizes, 12 band figures
 * wrapped or overflowed at 768px (today's "6,500,000 đ" among them) and 6 wrapped at 1024px; with these, none at any
 * width (2026-10-21). Literal class strings, so Tailwind sees them.
 */
function Figure({ label, s, locale, four = false }: { label: ReactNode; s: Stats; locale: MoneyLocale; four?: boolean }) {
  // From md a column with its count at the foot (`md:mt-auto` below): the figures on a band stretch to one height, so every count
  // on it is level, a dash's beside a median's, as the tables' counts are (2026-11-07 audit: one way to show a missing figure).
  const pad = four ? 'min-w-0 py-4 md:flex md:flex-col md:px-4 md:first:pl-0' : 'min-w-0 py-4 md:flex md:flex-col md:px-6 md:first:pl-0'
  if (!publishable(s)) {
    // ONE LINE BELOW md — the label, then the words and the count — not a ~100px block: on a phone, Houses and Rooms stacked two
    // of them between the city-wide figure and the district table (2026-11-06 audit). From md it is a column like the figures
    // beside it. Words, not a 30px bold dash: at that size the dash read as a loading bar (2026-11-06, both design judges).
    // ⛔ AND NOT THE TABLES' 16px DASH EITHER (t33, 2026-11-07): batch 30 tried it here with a legend under the heading, and both
    // blind judges read the words in the figure's place more clearly (a lone dash "reads as punctuation" beside its count).
    return (
      <div className={`${pad} max-md:flex max-md:flex-wrap max-md:items-baseline max-md:gap-x-3 max-md:py-3`}>
        <p className="text-sm font-semibold text-muted-foreground">{label}</p>
        <p className="mt-2 text-sm text-muted-foreground max-md:mt-0"><Tr text="Too few listings for a figure" /></p>
        <p className="mt-2 text-t-meta text-muted-foreground max-md:mt-0 md:mt-auto md:pt-2">{count(s.n, locale)} <Tr text="listings" /></p>
      </div>
    )
  }
  return (
    <div className={pad}>
      <p className="text-sm font-semibold text-muted-foreground">{label}</p>
      <p className={four
        ? 'mt-1 text-t-figure tabular-nums text-foreground md:text-xl md:max-xl:tracking-normal lg:text-2xl xl:text-t-figure'
        : 'mt-1 text-t-figure tabular-nums text-foreground md:text-2xl md:max-lg:tracking-normal lg:text-t-figure'}
      >
        {shown(s.median, locale)} <span className="whitespace-nowrap text-sm font-semibold tracking-normal text-muted-foreground"><Tr text="per month" /></span>
      </p>
      <p className="mt-1 text-t-meta text-body">
        <Tr text="Middle half" />: {shown(s.p25!, locale)} – {shown(s.p75!, locale)}
      </p>
      {s.medianPerM2 !== null && (
        <p className="text-t-meta text-body">{money(Math.round(s.medianPerM2 / ROUND_VND) * ROUND_VND, locale)} {PER_M2}</p>
      )}
      <p className="mt-2 text-t-meta text-body md:mt-auto md:pt-2">{count(s.n, locale)} <Tr text="listings" /></p>
    </div>
  )
}

/** Three figures on one ruled band, not three bordered tiles (flat-surface canon §3b; C-BOXES). */
const BAND_ROW = 'grid grid-cols-1 border-t border-border md:grid-cols-3 md:divide-x md:divide-border max-md:divide-y max-md:divide-border'
/** The apartment bands' row: the same ruled band with four figures (rules v5's Studio beside 1, 2 and 3+ bedrooms). */
const BAND_ROW_FOUR = 'grid grid-cols-1 border-t border-border md:grid-cols-4 md:divide-x md:divide-border max-md:divide-y max-md:divide-border'

export function Headline({ index, locale }: { index: RentIndex; locale: MoneyLocale }) {
  const banded = APARTMENT_BANDS.some((b) => index.cityBands[b].n > 0)
  return (
    <section className="mt-8" aria-labelledby="city-wide">
      <h2 id="city-wide" className="h-section h-phone-section text-foreground mb-4">
        <Tr text="Median asking rent across the city" />
      </h2>
      {/* Hairlines between the figures, stacked with a rule between each below md. The figure drops a
          step between md and lg only, where three columns share a tablet width and "12,000,000 ₫" at
          30px would wrap; "per month" wraps as one unit or not at all. */}
      <div className={BAND_ROW}>
        {RENT_TYPES.map((t) => <Figure key={t} label={<TypeLabel t={t} />} s={index.cityWide[t]} locale={locale} />)}
      </div>
      {/* ⚠️ THE BANDS ARE A SUBSET OF THE APARTMENT FIGURE ABOVE, NOT A SPLIT OF IT: an apartment with
          no bedroom count and no studio type has no band but still counts in "Apartments" (rules v3, R-d;
          the Studio band since v5 — rent-index.ts `apartmentBand`). */}
      {/* Like BedroomTable: no row of "— 0 listings" when no apartment is in any band. */}
      {banded && (
        <>
          <h3 className="mt-6 mb-2 text-sm font-bold text-foreground">
            <Bilingual en="Apartments by number of bedrooms" vi="Căn hộ theo số phòng ngủ" />
          </h3>
          <div className={BAND_ROW_FOUR}>
            {APARTMENT_BANDS.map((b) => <Figure key={b} label={<BandLabel b={b} />} s={index.cityBands[b]} locale={locale} four />)}
          </div>
        </>
      )}
    </section>
  )
}

/**
 * One district × type cell. Below md each carries its own type label, because the column headers are
 * visually hidden there (see DistrictTable); from md the headers show and the label hides.
 * Figures are tabular and right-aligned on desktop, so the medians line up by digit down a column.
 */
function Cell({ s, heading, locale }: { s: Stats; heading: ReactNode; locale: MoneyLocale }) {
  // ⚠️ THE `{' '}` BETWEEN THE LINES OF A CELL (2026-12-20): the lines are stacked by CSS alone, so a program reading the page's
  // text got "4,500,000 đ3,592 listings" — one wrong number. A space between two blocks draws nothing.
  const label = <span className="block text-t-meta font-semibold text-muted-foreground md:hidden">{heading}</span>
  // From xl a cell reads 16px, 14px, 14px — the median, its middle half, its count — where it was 14px over two 12px lines: the
  // range and the count are the evidence behind each figure, and the judges kept finding them small and pale (2026-11-06 audit).
  // Read off the 1440px capture: the widest range, "4,800,000 đ – 15,000,000 đ", is about 155px at 12px, so ~181px at 14px, and
  // four band columns then take ~950px of the bedroom table's 1,024. Below xl the sizes are as they were (lg left unmeasured).
  // Under a figure the count is in body ink, as its range is: the sample a reader weighs the median by (2026-11-06 audit, a later
  // round). Under a dash it stays muted with the dash, so a column with nothing to show stays quiet.
  // Below md a cell is a column with its count at the foot: a row's cells stretch to one height, so a dash's count is level with a
  // figure's beside it, where it sat a line high (2026-11-07 audit). From md the empty line under the dash does that.
  const listed = <span className={`block text-t-meta tabular-nums max-md:mt-auto xl:text-sm ${publishable(s) ? 'text-body' : 'text-muted-foreground'}`}>{count(s.n, locale)} <Tr text="listings" /></span>
  if (!publishable(s)) {
    return (
      <td className="min-w-0 align-top max-md:flex max-md:flex-col md:py-2 md:pl-4 md:text-right">
        {label}{' '}
        <span className="block font-semibold text-muted-foreground xl:text-base">—</span>{' '}
        {/* From md, an empty line where a figure's range sits, so this count is level with the counts beside it (it sat a line high). */}
        <span aria-hidden className="hidden text-t-meta md:block xl:text-sm">&nbsp;</span>
        {listed}
      </td>
    )
  }
  return (
    <td className="min-w-0 align-top max-md:flex max-md:flex-col md:py-2 md:pl-4 md:text-right">
      {label}{' '}
      <span className="block whitespace-nowrap font-bold tabular-nums text-foreground xl:text-base">{shown(s.median, locale)}</span>{' '}
      <span className="block text-t-meta tabular-nums text-body md:whitespace-nowrap xl:text-sm">{shown(s.p25!, locale)} – {shown(s.p75!, locale)}</span>{' '}
      {listed}
    </td>
  )
}

/** Thủ Đức is the union of its own rows and Districts 2 and 9, so each of those rows says so. */
function DistrictNote({ d }: { d: DistrictRow }) {
  if (d.slug === 'thu-duc') {
    // 12px in body ink: what the row holds is the source note behind its figures (2026-11-07 audit: small and pale).
    return <>{' '}<span className="block text-t-meta font-normal text-body"><Tr text="All of Thu Duc City, including listings still labelled District 2 or 9" /></span></>
  }
  if (d.partOf) {
    return <>{' '}<span className="block text-t-meta font-normal text-body"><Tr text="Listings labelled with the former district name; also counted in Thu Duc City" /></span></>
  }
  return null
}

export function DistrictTable({ index, lang, locale }: { index: RentIndex; lang: string; locale: MoneyLocale }) {
  return (
    <section className="mt-12" aria-labelledby="by-district">
      <h2 id="by-district" className="h-section h-phone-section text-foreground mb-1">
        <Tr text="Median rent by district" />
      </h2>
      {/* The tables' helper lines in body ink, like the count under each figure (2026-11-06 audit: the evidence read small and pale). */}
      <p className="mb-4 max-w-prose text-sm text-body">
        <Tr text="Each cell shows the median monthly asking rent, the middle half of asking rents below it, and how many listings it is computed from. A dash means fewer listings than the publishing threshold." />
      </p>
      {/* ⚠️ ONE TABLE AT EVERY WIDTH, RESTYLED BELOW md — NOT A SCROLLER, NOT A SECOND LIST (C-RENT-INDEX).
          Four columns of full đồng amounts are wider than a phone, and the table used to scroll sideways
          inside the page with no affordance (638px of content in a 366px box at 390, 24 rows). Below md
          each district row becomes a heading line over a 3-up grid of its figures, each cell labelled;
          the header row stays in the DOM for assistive tech but leaves the layout. Keeping one <table>
          keeps what the Dataset JSON-LD, print and a crawler read, and never prints a number twice.
          From md it is the plain table again, horizontally scrollable only if a column ever outgrows it.
          ⚠️ AT MOST max-w-4xl: at the page's full width the district names sat ~700px from their figures (2026-11-06 audit).
          Below md the Apartments column is the wider, 3fr to the others' 2fr (2026-11-07 audit): measured on Open Runde, its middle
          half ("3,200,000 đ – 5,300,000 đ", 138px at 11px) now fits one line in 147px at 390, where a third of the row (114px)
          broke it in two; Houses and Rooms keep 98px, room for an eight-digit figure ("88,800,000 đ", 95px at 14px bold).
          ⚠️ NEVER NARROWER THAN THEIR FIGURE (min-content, 2026-11-06 gate review): at 360 a 2fr share is 89px, under that figure,
          which never wraps, so it ran into the gap; there the Apartments column gives up the difference instead. */}
      <div className="max-w-4xl md:overflow-x-auto">
        <table className="w-full text-sm max-md:block md:min-w-[36rem]">
          <thead className="max-md:sr-only">
            <tr className="text-left text-t-meta text-muted-foreground">
              <th scope="col" className="pb-2 pr-4 font-semibold"><Tr text="District" /></th>
              {RENT_TYPES.map((t) => (
                <th key={t} scope="col" className="pb-2 pl-4 text-right font-semibold"><TypeLabel t={t} /></th>
              ))}
            </tr>
          </thead>
          <tbody className="max-md:block">
            {index.districts.map((d) => (
              <tr key={d.slug} className="border-t border-border max-md:grid max-md:grid-cols-[minmax(0,3fr)_minmax(min-content,2fr)_minmax(min-content,2fr)] max-md:gap-x-3 max-md:py-3">
                <th scope="row" className="text-left align-top font-semibold text-foreground max-md:col-span-3 max-md:pb-2 md:min-w-[9rem] md:py-2 md:pr-4 xl:text-base">
                  {/* ⚠️ EVERY ROW HERE HAS ≥ 1 LISTING, AND /c/rentals/<slug> MATCHES A SUPERSET OF
                      THEM (the same curated spellings on `district` OR `location`; apartments, houses
                      and rooms are all places), so the link can never land on that page's 404. Its
                      count is larger than this row's n for the same reason — the methodology says so.
                      ⛔ AND A ROW IS LINKED ONLY AT THE INDEXING FLOOR (SEO wave B, I1): below 10
                      listings that page can answer `noindex, follow`, and a followed link to it from our
                      own analysis is the wrong signal. The superset makes `d.total` a safe test: a
                      row at the floor links a page at the floor. Below it, the name is plain text.
                      ⚠️ AS OF THE SNAPSHOT (up to a day old, load-rent-index.ts), while the page counts
                      live: the same bounded lag as D3's sitemap rule. It is a margin, not a knife edge:
                      the smallest linked row held 44 homes, on a page of at least 161 places (hoc-mon,
                      2026-09-29). */}
                  {isIndexableCount(d.total) ? (
                    <Link href={localizedHref(`/c/rentals/${d.slug}`, lang)} className="text-accent-foreground hover:underline">
                      {lang === 'vi' ? d.name : d.nameEn}
                    </Link>
                  ) : (
                    lang === 'vi' ? d.name : d.nameEn
                  )}
                  <DistrictNote d={d} />
                  {/* THE JOURNEY (task 18): this district's rent check and its homes listed now, in the explorer's own filters. Calculator
                      states and filtered lists are not pages (they canonicalise to the bare tool / `/`), so rel="nofollow". Only at the floor,
                      like the link above. */}
                  {isIndexableCount(d.total) && ' '}
                  {isIndexableCount(d.total) && (
                    <span className="mt-1 flex flex-wrap gap-x-3 text-t-meta font-semibold">
                      {/* Only while the rent check reads a state (rentCheckJourneyOn): off, this link could not open the row's district. */}
                      {rentCheckJourneyOn() && (
                        <Link href={rentCheckHref({ district: d.slug, kind: 'apartment', budget: null }, lang)} rel="nofollow" prefetch={false} className="text-accent-foreground hover:underline">
                          <Bilingual en="Check a rent" vi="Kiểm tra giá thuê" />
                        </Link>
                      )}{' '}
                      <Link href={homesHref({ district: d.slug, kind: 'apartment', budget: null }, lang)} rel="nofollow" prefetch={false} className="text-accent-foreground hover:underline">
                        <Bilingual en="Apartments listed now" vi="Căn hộ đang đăng" />
                      </Link>
                    </span>
                  )}
                </th>
                {RENT_TYPES.map((t) => <Cell key={t} s={d.cells[t]} heading={<TypeLabel t={t} />} locale={locale} />)}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="mt-4 flex flex-wrap items-center gap-x-6 gap-y-2">
        <a href="/hcmc-rent-index.csv" download className="inline-flex items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline">
          <Tr text="Download the data (CSV)" /> <ArrowRight className="h-4 w-4" />
        </a>
        <Link href={localizedHref('/c/rentals', lang)} className="inline-flex items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline">
          <Tr text="Browse every rental listing" /> <ArrowRight className="h-4 w-4" />
        </Link>
      </div>
      <p className="mt-3 max-w-prose text-sm text-body">
        <Bilingual
          en="Homes listed now can differ from these figures: the table is a daily snapshot of asking rents with repeated posts removed, while a list shows what is on offer this moment, and some homes are taken during the day. Always confirm a home is still available."
          vi="Các căn đang đăng có thể khác số liệu ở đây: bảng là số liệu chụp mỗi ngày về giá chào thuê đã loại tin đăng trùng, còn danh sách là các căn đang được đăng lúc này, và có căn đã có người thuê trong ngày. Hãy luôn hỏi lại xem căn còn trống không."
        />
      </p>
    </section>
  )
}

/**
 * Apartments by band in each district (rules v3, R-d; the Studio column since v5). The same `Cell` as the district
 * table, so a band under MIN_CELL_N prints "—" and its count, never a median of a handful.
 * ⚠️ A DISTRICT WITH NO BANDED APARTMENT AT ALL IS LEFT OUT (a row of "— 0 listings" says
 * nothing); one with any banded listing keeps its row, dashes included, so the counts stay visible.
 * ⚠️ NAMES ONLY, NO LINKS: the district table above already links each row at the indexing floor.
 * ⚠️ TWO-UP BELOW md, NOT THE DISTRICT TABLE'S THREE: four band cells in a 366px row leave ~80px each, narrower than
 * "12,000,000 ₫" (a cell's figure never wraps), so the four sit as two rows of two under the district's name.
 */
export function BedroomTable({ index, lang, locale }: { index: RentIndex; lang: string; locale: MoneyLocale }) {
  const rows = index.districts.filter((d) => APARTMENT_BANDS.some((b) => d.bands[b].n > 0))
  if (rows.length === 0) return null
  return (
    <section className="mt-12" aria-labelledby="by-bedrooms">
      <h2 id="by-bedrooms" className="h-section h-phone-section text-foreground mb-1">
        <Bilingual en="Apartment rent by bedrooms and district" vi="Giá thuê căn hộ theo số phòng ngủ và theo quận" />
      </h2>
      <p className="mb-4 max-w-prose text-sm text-body">
        <Bilingual
          en="Median monthly asking rent for apartments, by number of bedrooms. A dash means fewer listings than the publishing threshold."
          vi="Giá thuê chào trung vị mỗi tháng của căn hộ, theo số phòng ngủ. Dấu gạch nghĩa là số tin chưa đạt ngưỡng công bố."
        />
      </p>
      {/* One table at every width, restyled below md exactly like the district table above, and capped like it: one step wider
          (max-w-5xl) for its four band columns. */}
      <div className="max-w-5xl md:overflow-x-auto">
        <table className="w-full text-sm max-md:block md:min-w-[36rem]">
          <thead className="max-md:sr-only">
            <tr className="text-left text-t-meta text-muted-foreground">
              <th scope="col" className="pb-2 pr-4 font-semibold"><Tr text="District" /></th>
              {APARTMENT_BANDS.map((b) => (
                <th key={b} scope="col" className="pb-2 pl-4 text-right font-semibold"><BandLabel b={b} /></th>
              ))}
            </tr>
          </thead>
          <tbody className="max-md:block">
            {rows.map((d) => (
              <tr key={d.slug} className="border-t border-border max-md:grid max-md:grid-cols-2 max-md:gap-x-3 max-md:gap-y-2 max-md:py-3">
                <th scope="row" className="text-left align-top font-semibold text-foreground max-md:col-span-2 max-md:pb-2 md:min-w-[9rem] md:py-2 md:pr-4 xl:text-base">
                  {lang === 'vi' ? d.name : d.nameEn}
                  <DistrictNote d={d} />
                </th>
                {APARTMENT_BANDS.map((b) => <Cell key={b} s={d.bands[b]} heading={<BandLabel b={b} />} locale={locale} />)}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  )
}

/**
 * Literal `<Tr>`s, not a lookup table, so scripts/gen-ui-strings.mjs harvests them for the MT languages.
 * `commercial` (rules v3, R-a) is new copy, so it is a `<Bilingual>` pair from CS-2 (R2-7). The order
 * is the order the rules attribute a row (rent-index.ts `classify`): commercial before the price band.
 */
const EXCLUSIONS: ExclusionReason[] = ['notResidential', 'notForRent', 'currency', 'unit', 'commercial', 'belowBand', 'aboveBand', 'crossPosted']
function ExclusionLabel({ k }: { k: ExclusionReason }) {
  if (k === 'commercial') return <Bilingual en="A house with no bedroom count (counted as commercial)" vi="Nhà không ghi số phòng ngủ (xem là mặt bằng kinh doanh)" />
  if (k === 'notResidential') return <Tr text="Not an apartment, house or room (offices, vehicles, nightly stays)" />
  if (k === 'notForRent') return <Tr text="A renter looking for a place, not a place for rent" />
  if (k === 'currency') return <Tr text="Priced in a currency other than đồng" />
  if (k === 'unit') return <Tr text="Not a monthly price" />
  if (k === 'belowBand') return <Tr text="Below the monthly band" />
  if (k === 'aboveBand') return <Tr text="Above the monthly band" />
  return <Tr text="The same unit cross-posted on a second source" />
}

/**
 * One source of the snapshot (rent-index.ts `rentSources`). The storefront's name stays as stored in both languages;
 * only what kind of source it is translates — and each kind says only what its classification proves of every row
 * (rent-index.ts `RentSource`). A partner with no stored name prints its kind alone, never a member's label.
 */
function SourceLabel({ s }: { s: RentSource }) {
  if (s.kind === 'members') return <Bilingual en="listings posted by eno.vn members" vi="tin do thành viên eno.vn đăng" />
  const kind = s.kind === 'import'
    ? <Bilingual en="listings imported from that site" vi="tin được nhập từ trang đó" />
    : <Bilingual en="an official eno.vn partner's own listings" vi="tin đăng của đối tác chính thức của eno.vn" />
  if (!s.name) return kind
  return (
    <>
      <span className="font-semibold text-foreground">{s.name}</span>{' ('}{kind}{')'}
    </>
  )
}

/**
 * A source's short name beside its share (`sourceShares`): the storefront's name as stored, or for members and a nameless
 * partner the kind alone, said briefly — the sources line above says in full what each kind is.
 */
function ShareName({ s }: { s: RentSource }) {
  if (s.kind === 'members') return <Bilingual en="eno.vn members" vi="thành viên eno.vn" />
  if (!s.name) return <Bilingual en="an official eno.vn partner" vi="đối tác chính thức của eno.vn" />
  return <span className="font-semibold text-foreground">{s.name}</span>
}

/** A share as `sharePercent` gives it: a whole percent, or the two words where rounding would mislead. */
function SharePct({ n, total }: { n: number; total: number }) {
  const p = sharePercent(n, total)
  if (p === 'under1') return <Bilingual en="under 1%" vi="dưới 1%" />
  if (p === 'over99') return <Bilingual en="over 99%" vi="trên 99%" />
  return p === null ? null : <>{p}%</>
}

/**
 * The rules, rendered from the constants that apply them. `index` is null when the figures could not
 * be read: the method still renders — it is true either way — and only the counts disappear.
 *
 * ⛔ THE SOURCES ARE THE SNAPSHOT'S, NEVER A SENTENCE (owner decision 9's method fix, 2026-10-20). "Compiled from public
 * listings on Batdongsan, Nhatot, Muaban, Rever, Honeycomb and eno.vn members" stayed on the page after 16 October,
 * when four of the five stopped being imported, and said nothing of GoPlus once its rooms were most of the index. The
 * line now names `index.sources` — the sellers of the rows the figures were computed from — and nothing else; with no
 * snapshot it names none rather than guess.
 * ⛔ EACH SOURCE'S SHARE IS ITS OWN LINE, AFTER THE NAMES (owner, 2026-12-18: "disclose, don't cap" — which overrides the
 * 2026-09-27 "names only, never a count" for this one number): the share of the snapshot's counted listings, never a
 * figure per source. A separate paragraph, so the "Sources in this snapshot" line keeps its words: the teacher index's
 * freeze takes that line off this page as it is (teacher-cost-index.ts `planEdition`, `--sources`).
 * ⛔ THE 16 OCTOBER LINE IS HISTORY, so it is written, not computed: what changed that day (411a31ddc and the owner-run
 * retirement; RENT_INDEX_RULES_VERSION has the detail) and that figures from before it are not comparable. Every name
 * in it is a storefront name the code pins (IMPORT_SOURCE_NAME), and it says nothing about those sites beyond eno's own
 * import and the one flag the Nhatot.com importer reads (`company_ad`, src/lib/nhatot-listing.ts).
 * ⚠️ THE BARE-VND SENTENCE STILL NAMES Batdongsan.com.vn AND Rever.vn, ON PURPOSE: it states a rule `isMonthlyRent`
 * still applies, and every applied rule is published (rent-index.ts header); the sources line above it is what says
 * which sources a snapshot holds.
 */
export function Methodology({ index, locale, snapshot }: { index: RentIndex | null; locale: MoneyLocale; snapshot: ReactNode | null }) {
  // `?? []`: a snapshot cached before `sources` existed would otherwise throw here (the build id and the v4 key both
  // retire such an entry; this is the third belt).
  const sources = index?.sources ?? []
  // `?? []` for the same reason: a snapshot cached before the shares existed has none, and then no share line is printed.
  const shares = index && index.used > 0 ? index.sourceShares ?? [] : []
  return (
    <section className="mt-12 max-w-3xl" aria-labelledby="method">
      <h2 id="method" className="h-section h-phone-section text-foreground mb-3"><Tr text="How the index is calculated" /></h2>
      <div className="space-y-3 text-base leading-relaxed text-body">
        <p><Tr text="These are asking prices, not signed leases. Landlords and agents often agree a lower rent, so treat every figure as what the market is asking this week rather than what tenants pay." /></p>
        <p>
          <Tr text="The index is recalculated once a day from every published rental listing on eno.vn in Ho Chi Minh City." />
          {snapshot && <> <Tr text="This snapshot" />: <strong className="font-semibold text-foreground">{snapshot}</strong>.</>}
        </p>
        <p>
          {sources.length > 0 && (
            <>
              <Bilingual en="Sources in this snapshot:" vi="Nguồn của số liệu lần này:" />{' '}
              {sources.map((s, i) => (
                <span key={s.kind === 'members' ? s.kind : `${s.kind}:${s.name}`}>
                  {i > 0 && ' · '}
                  <SourceLabel s={s} />
                </span>
              ))}
              .{' '}
            </>
          )}
          <Bilingual en="The figures are always pooled and never broken down by source." vi="Số liệu luôn được gộp chung, không bao giờ tách theo nguồn." />
        </p>
        {index && shares.length > 0 && (
          <p>
            <Bilingual en="Each source's share of the listings in this snapshot:" vi="Tỷ lệ tin của từng nguồn trong số liệu lần này:" />{' '}
            {shares.map((s, i) => (
              <span key={s.source.kind === 'members' ? s.source.kind : `${s.source.kind}:${s.source.name}`}>
                {i > 0 && ' · '}
                <ShareName s={s.source} /> <SharePct n={s.n} total={index.used} />
              </span>
            ))}
            .
          </p>
        )}
        <ul className="list-disc space-y-1 pl-5">
          <li><Tr text="Only apartments, houses and rooms. Offices, vehicle hire and nightly stays are left out." /></li>
          <li><Tr text="Only monthly prices in đồng. A price without a monthly unit counts only from the two sources whose importers were checked to store monthly rent (Batdongsan.com.vn and Rever.vn)." /></li>
          <li>
            <Tr text="Monthly band" />: {money(MIN_MONTHLY_VND, locale)} – {money(MAX_MONTHLY_VND, locale)}. <Tr text="Anything outside is a typo, a deposit, a whole building or a sale price." />
          </li>
          <li>
            <Tr text="Price per square metre" />: {MIN_AREA_M2}–{count(MAX_AREA_M2, locale)} {M2} · {money(MIN_VND_PER_M2, locale)} – {money(MAX_VND_PER_M2, locale)} {PER_M2}. <Tr text="Only floor areas and results inside these ranges are used; a listing with an implausible area still counts toward the rent." />
          </li>
          <li>
            <Bilingual
              en="Apartments are also split into studios and by bedrooms: 1, 2, and 3 or more. The all-apartment figures still include every apartment."
              vi="Căn hộ còn được chia thành studio và theo số phòng ngủ: 1, 2, và từ 3 trở lên. Số liệu căn hộ chung vẫn gồm mọi căn hộ."
            />{' '}
            {/* ⛔ THE STUDIO RULE IN WORDS (rules v5, rent-index.ts `apartmentBand`): the stored type with 1 bedroom,
                or the Studio bedrooms chip — the two ways a listing's own record says it is one room. */}
            <Bilingual
              en="A studio is an apartment listed as Studio or Duplex with 1 bedroom, or with Studio as its number of bedrooms."
              vi="Studio là căn hộ được đăng với loại Studio hoặc Duplex và 1 phòng ngủ, hoặc chọn Studio ở mục số phòng ngủ."
            />{' '}
            <Bilingual
              en="Serviced and mini apartments count as apartments, in their bedroom band. Not every source labels them, so the index does not report them separately."
              vi="Căn hộ dịch vụ và căn hộ mini được tính là căn hộ, theo số phòng ngủ. Không phải nguồn nào cũng ghi rõ loại này, nên chỉ số không tách riêng."
            />
          </li>
          <li>
            <Bilingual
              en="A house with no bedroom count is counted as commercial space and left out. The number left out is listed below."
              vi="Nhà không ghi số phòng ngủ được xem là mặt bằng kinh doanh và không được tính. Số tin bị loại được ghi ở dưới."
            />
          </li>
          <li>
            <Bilingual
              en="An apartment or house posted by two different sellers counts once when their photos match."
              vi="Một căn hộ hoặc nhà nguyên căn do hai người khác nhau đăng chỉ được tính một lần khi ảnh của hai tin trùng nhau."
            />
          </li>
          <li><Tr text="Districts come from the listing's own district field. A listing naming two districts, or none we recognise, counts toward the city-wide figures only." /></li>
          <li>
            <Tr text="Minimum listings behind a published median" />: {MIN_CELL_N}. <Tr text="Below that the cell shows a dash and its count, never a median of a handful." />
          </li>
          <li><Tr text="The median is the middle asking rent; the middle half is the range between the 25th and 75th percentiles." /></li>
          <li>
            <Bilingual
              en="Nothing is trimmed: every listing inside the monthly band counts, however high or low its rent."
              vi="Không cắt bỏ số liệu nào: mọi tin nằm trong khoảng giá mỗi tháng đều được tính, dù giá cao hay thấp."
            />
          </li>
          {/* ⚠️ THE STEPS ARE THE CONSTANTS THE RULES ROUND WITH (rent-index.ts), never typed: the page
              rounds to DISPLAY_STEP_VND, ₫/m² and the CSV to ROUND_VND (rules v3). */}
          <li>
            <Bilingual
              en="Rents on this page are rounded to the nearest" // design-lint-allow: the copy word, not a radius class
              vi="Giá thuê trên trang này được làm tròn đến"
            />{' '}
            {money(DISPLAY_STEP_VND, locale)}
            <Bilingual en=", and rent per m² to the nearest" vi=", giá mỗi m² làm tròn đến" />{' '}
            {money(ROUND_VND, locale)}.{' '}
            <Bilingual en="The CSV gives each figure to the nearest" vi="Tệp CSV ghi mỗi số liệu làm tròn đến" />{' '}
            {money(ROUND_VND, locale)}.
          </li>
          <li>
            <Bilingual en="Rules version" vi="Quy tắc phiên bản" /> {RENT_INDEX_RULES_VERSION}.{' '}
            <Bilingual
              en="Figures are not comparable with snapshots made under earlier rules."
              vi="Số liệu không so sánh được với các lần tính theo quy tắc cũ."
            />
          </li>
          <li>
            <Bilingual
              en="On 16 October 2026 the sources changed: eno.vn stopped importing listings from Batdongsan.com.vn, Muaban.net, Rever.vn and Honeycomb House, and dropped Nhatot.com listings flagged as company ads. On 20 October 2026 they changed again: eno.vn stopped listing homes from Nhatot.com and added GoPlus's own listings. Figures from before either date are not comparable with later ones."
              vi="Ngày 16/10/2026, nguồn dữ liệu đã thay đổi: eno.vn ngừng nhập tin từ Batdongsan.com.vn, Muaban.net, Rever.vn và Honeycomb House, đồng thời bỏ các tin trên Nhatot.com được đánh dấu là tin của doanh nghiệp. Ngày 20/10/2026, nguồn lại thay đổi: eno.vn ngừng đăng tin từ Nhatot.com và bổ sung tin đăng của GoPlus. Số liệu trước mỗi mốc này không so sánh được với số liệu sau đó."
            />
          </li>
          {/* ⛔ RULES v5, DATED LIKE THE SOURCE CHANGES ABOVE AND AFTER THEM. Only the 1-bedroom figures stop being
              comparable: the all-apartment, 2-bedroom and 3+ figures are computed as before (rent-index.ts v5).
              ⚠️ THE DATE IS THE DAY v5 WENT LIVE — re-date both languages (and the r2 test) if it ships later. */}
          <li>
            <Bilingual
              en="From 21 October 2026 a studio or duplex room is its own band (Studio); until then one listed with 1 bedroom counted in the 1-bedroom band, so 1-bedroom figures from before that date are not comparable with later ones."
              vi="Từ ngày 21/10/2026, căn hộ studio hoặc duplex được tách thành nhóm riêng (Studio); trước đó, những căn này nếu được đăng 1 phòng ngủ thì được tính vào nhóm 1 phòng ngủ, nên số liệu 1 phòng ngủ trước ngày này không so sánh được với số liệu sau đó."
            />
          </li>
          {/* ⛔ THE NOVEMBER SOURCES AND GOPLUS'S 14 DAYS, DATED LIKE 16/20 OCTOBER (2026-12-07, before the index was pitched
              to the press): each partner's first listing (Saigon Cribs 18 Nov, Housing Saigon 21 Nov, JHouse 25 Nov) and the
              GoPlus fresh-only import's first run (1 Dec, 4249b319b: a GoPlus room is published only while GoPlus edited it
              within 14 days). ⛔ That import is off since 16 December 2026 and nothing else applies the 14 days, so the line says so
              (2027-01-01); re-word it if GoPlus is ever imported again. The teacher index's December edition is a series break for the same reason. */}
          <li>
            <Bilingual
              en="Between 18 and 25 November 2026 eno.vn added listings from three partner agencies: Saigon Cribs, Housing Saigon and JHouse. From 1 December 2026 eno.vn imported a GoPlus listing only while GoPlus had updated it in the last 14 days. Figures from before these dates are not comparable with later ones."
              vi="Từ ngày 18 đến 25/11/2026, eno.vn bổ sung tin đăng của ba đơn vị đối tác: Saigon Cribs, Housing Saigon và JHouse. Từ ngày 1/12/2026, eno.vn chỉ nhập tin của GoPlus khi GoPlus đã cập nhật tin đó trong 14 ngày gần nhất. Số liệu trước các mốc này không so sánh được với số liệu sau đó."
            />
          </li>
          {/* ⛔ DECEMBER'S MIX, DATED LIKE THE LINES ABOVE AND IN THE PAST TENSE (owner, 2026-12-18: "disclose, don't cap"; the
              method stays v5) — it is history; the share line, when a snapshot has one, says what the latest holds. It names no
              rule as unchanged beyond its own dates: the 1 December GoPlus rule in the line above is a change.
              ⚠️ NO PRICE CLAIM ABOUT THE PARTNER: its median below is over a mix that is mostly studios, so it does not show
              its homes are cheaper than like ones elsewhere (opus, gate review).
              MEASURED on that day's rows (a read-only copy, 01:08 ICT): GoPlus 4,162 of 5,160 counted listings (80.7%), with
              226 active rentals before 1 December (the fresh-only import's first run, the line above); of its listings 3,556
              are Studio, 368 1-bedroom, 208 2-bedroom and 9 3+, against 3,560 / 574 / 632 / 274 in those city-wide bands
              (99.9%, 64%, 33%, 3%), and no house — so every district's Studio cell is GoPlus's too. For the record only, the median asking
              rent of its homes 4.9M ₫, against 19.3M (Saigon Cribs), 33.0M (JHouse), 33.5M (Housing Saigon) and 14.0M (members'
              posts). The words claim those shares only, never a cause. */}
          <li>
            <Bilingual
              en="In December 2026 most listings in the index came from one partner: GoPlus grew from a few hundred listings in November to 81% of the listings counted on 18 December 2026, mostly studios and one-bedroom flats. That day it had almost every studio and about two thirds of the 1-bedroom listings, so the city-wide figures for all apartments, studios and 1 bedroom, and each district's studio figure, mostly reflected its listings; the figures for 2 bedrooms, 3 or more bedrooms and houses depended much less on it. Apart from the 1 December rule above and the end of GoPlus imports on 16 December, no rule changed up to 18 December 2026."
              vi="Trong tháng 12/2026, phần lớn tin trong chỉ số đến từ một đối tác: GoPlus tăng từ vài trăm tin trong tháng 11 lên 81% số tin được tính ngày 18/12/2026, chủ yếu là studio và căn hộ 1 phòng ngủ. Vào ngày đó, GoPlus có gần như toàn bộ tin studio và khoảng hai phần ba tin 1 phòng ngủ, nên số liệu toàn thành phố của căn hộ chung, studio và 1 phòng ngủ, cùng số liệu studio của từng quận, chủ yếu phản ánh tin của GoPlus; số liệu 2 phòng ngủ, từ 3 phòng ngủ và nhà nguyên căn ít phụ thuộc vào nguồn này hơn nhiều. Ngoài quy tắc ngày 1/12 ở trên và việc ngừng nhập tin từ GoPlus ngày 16/12, không có quy tắc nào thay đổi cho đến ngày 18/12/2026."
            />
          </li>
          <li>
            <Bilingual
              en="eno.vn stopped importing from GoPlus on 16 December 2026, so GoPlus listings in later figures are as they stood that day or earlier, and some of those homes may already be rented."
              vi="Ngày 16/12/2026, eno.vn ngừng nhập tin từ GoPlus, nên tin của GoPlus trong các số liệu sau đó giữ nguyên như ngày 16/12 hoặc trước đó, và một số căn có thể đã được thuê."
            />
          </li>
          <li><Tr text="Districts 2 and 9 were merged into Thu Duc City in 2021, but many listings still use the old names. They get their own rows and are also counted in Thu Duc City, so the district rows do not add up to the city total." /></li>
          <li><Tr text="District names are the ones listings still carry: Vietnam replaced city districts with wards in July 2025, and the city now also covers the former Binh Duong and Ba Ria–Vung Tau provinces. A listing counts when its own city field says Ho Chi Minh City; one that names no district listed here counts toward the city-wide figures only." /></li>
          <li><Tr text="A district's listings page can show more listings than its row here: it also matches the free-text address, which this index does not." /></li>
        </ul>
        {index && (
          <>
            <h3 className="pt-3 text-base font-bold text-foreground"><Tr text="What was counted" /></h3>
            <ul className="space-y-1 text-sm">
              <li>{count(index.read, locale)} · <Tr text="rental listings read" /></li>
              <li>{count(index.used, locale)} · <Tr text="listings in the index" /></li>
              {EXCLUSIONS.map((k) => (
                <li key={k}>{count(index.excluded[k], locale)} · <ExclusionLabel k={k} /></li>
              ))}
              <li>{count(index.unassigned, locale)} · <Tr text="in the index without a recognised district (city-wide figures only)" /></li>
            </ul>
          </>
        )}
      </div>
    </section>
  )
}
