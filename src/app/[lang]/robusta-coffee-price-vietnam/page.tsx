import type { Metadata } from 'next'
import { markdownCopy } from '@/lib/markdown-copy'
import Link from 'next/link'
import { notFound } from 'next/navigation'
import { folderIndexing, langAlternatesFor } from '@/lib/lang-alternates'
import { pageShare } from '@/lib/site-identity'
import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { moneyLocale } from '@/lib/vnd'
import { Bilingual } from '@/components/marketplace/bilingual'
import { LocalizedDate } from '@/components/marketplace/localized-date'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { ViTwinLink } from '@/components/marketplace/vi-twin-link'
import { BAG_KG, CONTAINER_BAGS } from '@/lib/coffee-prices'
import { loadCoffeePrices, type CoffeePriceList } from './load-coffee-prices'
import { DATA_LICENCE_URL, LICENCE_HTML, LICENCE_TEXT } from '@/lib/data-licence'
import { chartEmbedSnippet, chartImageObject, chartPath, chartShareImage, coffeeChart } from '@/lib/infographics'
import { CiteBox } from '@/app/[lang]/hcmc-rent-index/cite-box'
import { PriceChart, PriceTable, chartLots } from './coffee-price-sections'
import { faqPageJsonLd } from './faq'
import { coffeePriceMeta } from './meta'

/**
 * /robusta-coffee-price-vietnam — the wholesale green-Robusta lots listed on eno.vn with their price per kg, per 60 kg bag and
 * per tonne, and how those prices moved (owner 2026-11-30: "we should rank number 1 wholesale coffee provider in vietnam …
 * a price chart how prices fluctuate daily"). Its `/vi` twin is the Vietnamese page (lang-pinned.ts VI_TWIN_FAMILIES):
 * the Vietnamese SERP for "cà phê nhân xanh giá sỉ" is directory pages that print no price at all.
 *
 * ⚠️ FIRST-PARTY ASKING PRICES (src/lib/coffee-prices.ts): the copy says "listed on eno.vn", never "Vietnam's price today".
 * ⛔ NO "DIRECT FROM FARM": the coffee comes through a grader (owner 2026-11-30) — "sourced in Cư M'gar, Đắk Lắk".
 * ⛔ ĐỒNG ONLY ON THE SERVER (ND 340/2025): no USD figure is rendered here; the site's reader-currency helper is client-side.
 * ⚠️ RENDERED PER REQUEST, like the rent index: a failed read is "could not be read" for one request, not a cached hour.
 * ⚠️ MARKETPLACE ONLY: the services build answers 404 and the sitemap submits it only from eno.vn.
 */
export const dynamic = 'force-dynamic'

const ORIGIN = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'
const PATH = '/robusta-coffee-price-vietnam'
const URL_ = `${ORIGIN}${PATH}`

export async function generateMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  const { lang } = await params
  await primeFolderCopy(lang)
  const list = IS_SERVICES ? null : await loadCoffeePrices()
  const { title, description } = coffeePriceMeta(list, lang)
  // ⚠️ NO LOTS → NOINDEX (gate review): a read that worked and found nothing is a price page with no prices. A failed read
  // (null) stays indexable — one bad request must not drop the page from search.
  const empty = list !== null && list.lots.length === 0
  // The share picture is the page's chart (src/lib/infographics.ts) when the page draws one; else the site's card.
  const chart = list ? coffeeChart(list, lang) : null
  const metadata: Metadata = {
    title,
    description,
    alternates: { canonical: PATH, ...(empty ? {} : markdownCopy(PATH)) },
    ...(empty ? { robots: { index: false, follow: true } } : {}),
    ...pageShare({ title, description, url: PATH, ...(chart ? { images: [chartShareImage('robusta-coffee-price-vietnam', lang, chart.alt)] } : {}) }),
  }
  const twin = langAlternatesFor(PATH, lang, metadata.robots)
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(lang, twin ? { ...metadata, alternates: twin.canonical === PATH ? { ...twin, ...markdownCopy(PATH) } : twin } : metadata)
}

function jsonLd(list: CoffeePriceList | null, lang: string): Record<string, unknown>[] {
  const vi = lang === 'vi'
  const nodes: Record<string, unknown>[] = [
    {
      '@context': 'https://schema.org',
      '@type': 'BreadcrumbList',
      itemListElement: [
        { '@type': 'ListItem', position: 1, name: vi ? 'Cà phê nhân xanh bán sỉ' : 'Wholesale green coffee', item: `${ORIGIN}/wholesale-green-coffee-vietnam` },
        { '@type': 'ListItem', position: 2, name: vi ? 'Giá cà phê nhân xanh' : 'Green Robusta prices', item: vi ? `${ORIGIN}/vi${PATH}` : URL_ },
      ],
    },
  ]
  if (!list?.lots.length) return nodes
  nodes.push(faqPageJsonLd(lang))
  const chart = coffeeChart(list, lang)
  /**
   * ⚠️ NO `license` (the rent index's rule R-f): nothing here grants an open licence. ⚠️ NO `temporalCoverage`: the series
   * starts at each lot's own creation, so any single range would be invented; `dateModified` is what is known.
   */
  nodes.push({
    '@context': 'https://schema.org',
    '@type': 'Dataset',
    name: vi ? `Bảng giá cà phê Robusta nhân xanh bán sỉ của eno Trading trên ${SITE_NAME}` : `eno Trading wholesale green Robusta prices on ${SITE_NAME}`,
    description: vi
      ? `Giá chào bán theo kg (đồng) của các lô cà phê Robusta nhân xanh bán sỉ eno Trading đang đăng trên ${SITE_NAME}, kèm giá mỗi bao ${BAG_KG} kg, mỗi tấn và lịch sử thay đổi giá theo ngày. Giá người bán đưa ra, không phải giá thị trường.`
      : `Asking price per kg in Vietnamese đồng of the wholesale green Robusta lots eno Trading lists on ${SITE_NAME}, with the price per ${BAG_KG} kg bag, per tonne and each lot's daily price history. A seller's asking prices, not a market benchmark.`,
    url: vi ? `${ORIGIN}/vi${PATH}` : URL_,
    creator: { '@type': 'Organization', name: SITE_NAME, url: ORIGIN },
    // CC BY 4.0 (owner, 2026-12-09; src/lib/data-licence.ts), written out in the page's cite box, as on the rent index.
    license: DATA_LICENCE_URL,
    usageInfo: `${vi ? `${ORIGIN}/vi${PATH}` : URL_}#cite`,
    isAccessibleForFree: true,
    dateModified: list.pricedAt,
    spatialCoverage: { '@type': 'Place', name: 'Đắk Lắk, Vietnam' },
    variableMeasured: ['asking price per kg (VND)', `price per ${BAG_KG} kg bag (VND)`, 'price per tonne (VND)'],
    keywords: ['Robusta', 'green coffee', 'cà phê nhân xanh', 'Vietnam', 'Đắk Lắk', 'wholesale coffee price'],
    // The page's chart as a picture, only when the page draws one, under the same licence.
    ...(chart ? { image: chartImageObject({ origin: ORIGIN, name: 'robusta-coffee-price-vietnam', lang, chart, usageInfo: `${vi ? `${ORIGIN}/vi${PATH}` : URL_}#cite` }) } : {}),
  })
  return nodes
}

export default async function CoffeePricePage({ params }: { params: Promise<{ lang: string }> }) {
  if (IS_SERVICES) notFound()
  const { lang } = await params
  await primeFolderCopy(lang)
  const locale = moneyLocale(lang)
  const list = await loadCoffeePrices()
  const commercial = list?.lots.filter((l) => l.kind === 'commercial') ?? []
  const specialty = list?.lots.filter((l) => l.kind === 'specialty') ?? []
  const opts: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }
  const dateOf = (iso: string) => (
    <LocalizedDate iso={iso} options={opts} enText={new Date(iso).toLocaleDateString('en-GB', opts)} viText={new Date(iso).toLocaleDateString('vi-VN', opts)} />
  )
  const moved = chartLots(commercial).length > 0
  /**
   * "Cite this data" (owner, 2026-12-09: "decision yes for coffee page"): the rent index's box, its terms and its rules — the
   * snippet and the citation are ENGLISH on both languages (pasted into other people's articles), dated in Ho Chi Minh City
   * time from the read, and the snippet's one link is the brand. The chart is offered to embed when the page draws one.
   */
  const hcmc = (opts: Intl.DateTimeFormatOptions) => new Date(list?.readAt ?? Date.now()).toLocaleDateString('en-GB', { ...opts, timeZone: 'Asia/Ho_Chi_Minh' })
  const citedOn = hcmc({ day: 'numeric', month: 'long', year: 'numeric' })
  const cite = list?.lots.length
    ? {
        htmlSnippet: `Wholesale green Robusta prices, ${hcmc({ month: 'long', year: 'numeric' })} (<a href="${URL_}">${SITE_NAME}</a>, ${LICENCE_HTML})`,
        citation: `${SITE_NAME} (${citedOn.slice(-4)}). eno Trading wholesale green Robusta prices, ${citedOn}. ${URL_} ${LICENCE_TEXT}`,
        chart: (() => {
          const shown = coffeeChart(list, lang), en = coffeeChart(list, 'en')
          return shown && en ? { src: chartPath('robusta-coffee-price-vietnam', lang), alt: shown.alt, snippet: chartEmbedSnippet({ origin: ORIGIN, name: 'robusta-coffee-price-vietnam', pageUrl: URL_, alt: en.alt }) } : undefined
        })(),
      }
    : null

  return (
    <div className="flex min-h-page flex-col blob-bg">
      {jsonLd(list, lang).map((node, i) => (
        <script key={i} type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(node).replace(/</g, '\\u003c') }} />
      ))}
      <Header />
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-10 pb-16">
        <h1 className="h-display text-pretty text-foreground">
          <Bilingual en="Green Robusta coffee prices, wholesale" vi="Giá cà phê nhân xanh Robusta bán sỉ" />
        </h1>
        <p className="mt-4 max-w-prose text-base leading-relaxed text-body">
          <Bilingual
            en="What eno Trading’s wholesale green Robusta on eno.vn costs: every lot’s asking price per kilogram, per 60 kg bag and per tonne, in đồng, and how those prices have moved. Graded green (unroasted) coffee sourced in Cư M’gar, Đắk Lắk, sold from one bag."
            vi="Giá chào bán cà phê Robusta nhân xanh bán sỉ của eno Trading trên eno.vn: từng lô theo kg, theo bao 60 kg và theo tấn, bằng đồng, cùng diễn biến giá. Cà phê nhân xanh (chưa rang) đã phân loại, có nguồn gốc từ Cư M’gar, Đắk Lắk, bán từ một bao."
          />
        </p>
        {list && list.lots.length === 0 ? (
          <p className="mt-3 text-sm text-body"><Bilingual en="No wholesale lots are listed right now." vi="Hiện chưa có lô hàng bán sỉ nào được đăng." /></p>
        ) : list ? (
          <p className="mt-3 text-sm text-body">
            <Bilingual en="Prices as listed on" vi="Giá niêm yết ngày" /> {dateOf(list.readAt)}
            {' · '}
            {list.lastChangeAt ? (
              <>
                <Bilingual en="last price change" vi="lần đổi giá gần nhất" /> {dateOf(list.lastChangeAt)}
              </>
            ) : (
              <Bilingual en="no price change since the lots were listed" vi="chưa đổi giá kể từ khi đăng" />
            )}
          </p>
        ) : (
          <p className="mt-3 text-sm text-body"><Bilingual en="The prices could not be read just now. Please try again in a minute." vi="Hiện chưa đọc được bảng giá. Vui lòng thử lại sau ít phút." /></p>
        )}

        {commercial.length > 0 && (
          <section className="mt-10" aria-labelledby="commercial">
            <h2 id="commercial" className="h-section text-foreground"><Bilingual en="Commercial grades" vi="Hàng thương mại" /></h2>
            <p className="mt-2 max-w-prose text-sm text-body">
              <Bilingual en="Screened (S18, S16, S13), wet-polished or clean, sold by black & broken ratio, cheapest first." vi="Đã sàng (sàng 18, 16, 13), đánh bóng ướt hoặc làm sạch, phân loại theo tỷ lệ đen vỡ, giá thấp trước." />
            </p>
            <PriceTable lots={commercial} lang={lang} locale={locale} caption={<Bilingual en="Commercial grades" vi="Hàng thương mại" />} />
            <h3 className="mt-8 text-base font-bold text-foreground"><Bilingual en="How the prices moved" vi="Diễn biến giá" /></h3>
            {moved ? (
              <PriceChart lots={commercial} lang={lang} locale={locale} />
            ) : (
              <p className="mt-2 max-w-prose text-sm text-body">
                <Bilingual
                  en="No graded commercial lot has changed price in the last 90 days, so there is nothing to chart yet. When one does, its price line appears here, one line per lot."
                  vi="Chưa lô hàng thương mại đã phân loại nào đổi giá trong 90 ngày qua, nên chưa có gì để vẽ biểu đồ. Khi có lô đổi giá, đường giá của lô đó sẽ hiện ở đây, mỗi lô một đường."
                />
              </p>
            )}
          </section>
        )}

        {specialty.length > 0 && (
          <section className="mt-10" aria-labelledby="specialty">
            <h2 id="specialty" className="h-section text-foreground"><Bilingual en="Specialty lots" vi="Hàng đặc sản" /></h2>
            <p className="mt-2 max-w-prose text-sm text-body">
              <Bilingual en="Honey, natural and anaerobic processing: small harvests, priced several times a commercial lot." vi="Chế biến honey, tự nhiên và lên men yếm khí: sản lượng nhỏ, giá gấp nhiều lần hàng thương mại." />
            </p>
            <PriceTable lots={specialty} lang={lang} locale={locale} caption={<Bilingual en="Specialty lots" vi="Hàng đặc sản" />} />
          </section>
        )}

        <section className="mt-12 max-w-prose" aria-labelledby="order">
          <h2 id="order" className="h-section text-foreground"><Bilingual en="Minimum order, bags and containers" vi="Đơn tối thiểu, bao và container" /></h2>
          <p className="mt-3 text-sm leading-relaxed text-body">
            <Bilingual
              en="eno Trading sells every lot from one {bag} kg bag, the standard jute export bag for green coffee, and packs 50 kg PP bags on request. A 20 ft container holds {bags} bags, or 19.2 tonnes. Delivery terms are by arrangement: message eno Trading with your volume and destination for a quote."
              vi="eno Trading bán mọi lô từ một bao {bag} kg, bao đay tiêu chuẩn cho cà phê nhân xuất khẩu, và đóng bao PP 50 kg theo yêu cầu. Một container 20 feet chứa {bags} bao, tức 19,2 tấn. Điều kiện giao hàng theo thỏa thuận: nhắn tin cho eno Trading số lượng và nơi nhận để được báo giá."
              values={{ bag: String(BAG_KG), bags: String(CONTAINER_BAGS) }}
            />
          </p>
          <p className="mt-3 text-sm">
            <Link href="/wholesale-green-coffee-vietnam" className="font-semibold text-accent-foreground hover:underline">
              <Bilingual en="Screen sizes, defect grades and what a spec sheet should say" vi="Cỡ sàng, tỷ lệ đen vỡ và một bảng thông số cần ghi gì" />
            </Link>
          </p>
        </section>

        <section className="mt-12" aria-labelledby="faq">
          <h2 id="faq" className="h-section text-foreground mb-4"><Bilingual en="Frequently asked questions" vi="Câu hỏi thường gặp" /></h2>
          {/* ⚠️ LITERAL <Bilingual>s, so scripts/gen-ui-strings.mjs harvests them; ./faq.ts holds the same pairs for the JSON-LD
              and coffee-price-page.test.ts fails when the two drift. */}
          <div className="grid grid-cols-1 gap-x-14 gap-y-5 lg:grid-cols-2">
            <div>
              <h3 className="text-sm font-bold text-foreground"><Bilingual en="What is the minimum order for green coffee on eno.vn?" vi="Đơn hàng tối thiểu khi mua cà phê nhân xanh trên eno.vn là bao nhiêu?" /></h3>
              <p className="mt-1 text-sm leading-relaxed text-body"><Bilingual en="One bag. eno Trading sells every lot from one 60 kg bag, the standard jute export bag for green coffee, and packs 50 kg PP bags on request. A 20 ft container holds 320 bags, or 19.2 tonnes." vi="Một bao. eno Trading bán mọi lô từ một bao 60 kg, bao đay tiêu chuẩn cho cà phê nhân xuất khẩu, và đóng bao PP 50 kg theo yêu cầu. Một container 20 feet chứa 320 bao, tức 19,2 tấn." /></p>
            </div>
            <div>
              <h3 className="text-sm font-bold text-foreground"><Bilingual en="How much does a 60 kg bag cost?" vi="Một bao 60 kg giá bao nhiêu?" /></h3>
              <p className="mt-1 text-sm leading-relaxed text-body"><Bilingual en="Sixty times the price per kilogram. The table gives the per-bag and per-tonne figure for every lot, worked out from the listed price per kilogram." vi="Bằng 60 lần giá mỗi kg. Bảng trên trang ghi giá mỗi bao và mỗi tấn của từng lô, tính từ giá niêm yết theo kg." /></p>
            </div>
            <div>
              <h3 className="text-sm font-bold text-foreground"><Bilingual en="Why do green coffee prices change from day to day?" vi="Vì sao giá cà phê nhân thay đổi hằng ngày?" /></h3>
              <p className="mt-1 text-sm leading-relaxed text-body"><Bilingual en="Robusta is a world commodity: its price follows the London futures market, the Vietnamese harvest (the main crop is picked from November to January), the weather in the Central Highlands and the dollar against the đồng, and sellers reprice as those move. The table gives each lot’s seven-day change; the chart draws the graded lots’ changes over 90 days." vi="Robusta là hàng hóa toàn cầu: giá đi theo sàn kỳ hạn London, vụ thu hoạch ở Việt Nam (vụ chính hái từ tháng 11 đến tháng 1), thời tiết Tây Nguyên và tỷ giá đô la với đồng, và người bán điều chỉnh giá theo đó. Bảng ghi mức thay đổi 7 ngày của từng lô; biểu đồ vẽ các lần đổi giá của hàng đã phân loại trong 90 ngày." /></p>
            </div>
            <div>
              <h3 className="text-sm font-bold text-foreground"><Bilingual en="Are these the prices farmers are paid?" vi="Đây có phải giá thu mua của nông dân không?" /></h3>
              <p className="mt-1 text-sm leading-relaxed text-body"><Bilingual en="No. They are sellers’ asking prices for graded, cleaned green coffee: screened, sorted and checked for moisture and defects. The daily farm-gate price Vietnamese news sites publish is for ungraded coffee (cà phê nhân xô), so it is lower and not the same product." vi="Không. Đây là giá chào bán của người bán cho cà phê nhân đã phân loại và làm sạch: đã qua sàng, lọc và kiểm tra độ ẩm, hạt lỗi. Giá thu mua hằng ngày mà báo chí đăng là giá cà phê nhân xô chưa phân loại, nên thấp hơn và không cùng loại hàng." /></p>
            </div>
            <div>
              <h3 className="text-sm font-bold text-foreground"><Bilingual en="Why are the prices in đồng?" vi="Vì sao giá tính bằng đồng?" /></h3>
              <p className="mt-1 text-sm leading-relaxed text-body"><Bilingual en="This is coffee sold in Vietnam, and Vietnamese law requires domestic prices in đồng. Green coffee is traded abroad per tonne: the per-tonne column is the kilogram price times 1,000." vi="Đây là cà phê bán tại Việt Nam, và pháp luật Việt Nam yêu cầu niêm yết giá trong nước bằng đồng. Cà phê nhân được giao dịch quốc tế theo tấn: cột giá mỗi tấn bằng giá mỗi kg nhân 1.000." /></p>
            </div>
          </div>
        </section>

        {cite && <CiteBox url={URL_} htmlSnippet={cite.htmlSnippet} citation={cite.citation} chart={cite.chart} />}

        <ViTwinLink path={PATH} lang={lang} name="Giá cà phê nhân xanh Robusta bán sỉ" />
      </main>
      <Footer />
    </div>
  )
}
