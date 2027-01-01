import Link from 'next/link'
import { ArrowRight } from '@/components/ui/icons'
import { Button } from '@/components/ui/button'
import { SeoArticle, P, Ul, HereLink, type ArticleContent, type ArticleSection } from './seo-article'
import { SellerListings } from './seller-listings'
import { DISTRICTS } from './listings-explorer.constants'
import { vehicleHubRelated } from '@/lib/vehicle-hub-related'
import { formatMoneyFull } from '@/lib/vnd'
import { SITE_NAME } from '@/lib/edition'
import { localizedHref } from '@/lib/lang-pinned'
import { filterLinkRel } from '@/lib/filter-link-rel'
import { BAND_MIN, RANGE_MIN, hcmcIsoDate, linkState, referenceSources, type LinkState, type PriceSummary } from '@/lib/vehicle-hub-stats'
import type { VehicleHubData, VehicleHubKind } from '@/lib/vehicle-hubs'
import { hubBooking, hubDisclosure, hubIntro, type HubCopyInput } from '@/lib/vehicle-hub-copy'
import { VEHICLE_HUB_SLUGS, VEHICLE_HUB_SUBCAT } from '@/lib/vehicle-hub-slugs'
import { hubTypeChips } from '@/lib/vehicle-hub-chips'
import { VehicleHubFilterRow } from './vehicle-hub-filter-row'
import { vietnameseTitlesFirst } from '@/lib/vehicle-hub-order'
import { bikeHubAnswer } from '@/lib/vehicle-hub-meta'

/**
 * THE HCMC VEHICLE-HIRE HUBS — four URLs, one component: {car, motorbike} × {en, vi}.
 *
 *   /car-rental-ho-chi-minh-city        ↔ /thue-xe-tu-lai-tphcm
 *   /motorbike-rental-ho-chi-minh-city  ↔ /thue-xe-may-tphcm
 *
 * ⛔ WHY THESE PAGES AND NOT THE ~6,400 LISTING PAGES. The imported reference listings copy their
 * sources' pages, so they are browsable but `noindex` (src/lib/rental-places.ts
 * `isVehicleHireReference`, applied on the PDP) and never in a sitemap (src/lib/sitemap.ts excludes
 * every `affiliateUrl` row). What eno.vn adds that no single source does — every source on one page,
 * counts, and a price summary whose method is printed — lives HERE, on four indexable URLs.
 * (OpenSEO keyword data 2026-09-28: "thuê xe tự lái" 22,200/mo KD 4, "thuê xe máy sài gòn" 5,400,
 * "car rental ho chi minh" 880 KD 0, "motorbike rental ho chi minh" 480 KD 5; Tin deep-dive the same day.)
 *
 * ⚠️ THE PROSE IS WRITTEN IN THE PAGE'S LANGUAGE, NOT THE VISITOR'S — the SeoArticle contract. A
 * Vietnamese page is Vietnamese for everyone; the English page's reader gets the English one. The
 * hreflang pair (src/lib/expat-guides.ts) is what sends each searcher to theirs.
 *
 * ⚠️ NO FAQ BLOCK (FAQ rich results ended 2026-05-07) and NO Product/Offer schema — these are rentals
 * booked elsewhere, not goods for sale here. The only JSON-LD is SeoArticle's Article node.
 *
 * ⛔ NO LEGAL CLAIM ABOUT LICENCES. Which licence a foreigner may drive on depends on nationality,
 * permit convention and vehicle class; that guide is held for legal review. One neutral sentence
 * sends the reader to the rental company instead.
 */

type Lang = 'en' | 'vi'

const SUB = VEHICLE_HUB_SUBCAT
const explorer = (kind: VehicleHubKind, extra = '') => `/?category=rentals&subcategory=${SUB[kind]}${extra}`

// The slugs live in src/lib/vehicle-hub-slugs.ts since NAV-10 (the listing page's breadcrumb links a hub
// without importing this renderer); re-exported so the four route files keep their import.
export { VEHICLE_HUB_SLUGS } from '@/lib/vehicle-hub-slugs'

const count = (n: number, lang: Lang) => new Intl.NumberFormat(lang === 'vi' ? 'vi-VN' : 'en-US').format(n)
const money = (n: number, lang: Lang) => formatMoneyFull(n, '₫', lang)
const date = (d: Date, lang: Lang) =>
  new Intl.DateTimeFormat(lang === 'vi' ? 'vi-VN' : 'en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }).format(d)

/**
 * A stored district → the explorer's chip slug and a label in the page's language, if it has one.
 * ⚠️ THE SOURCES SPELL ONE PLACE SEVERAL WAYS — "Quận Thủ Đức", "TP Thủ Đức" and "Thành Phố Thủ Đức"
 * are all Thu Duc City; "Quận Bình Tân" is the chip named "Bình Tân". So the administrative prefix is
 * stripped before matching, and `mergeDistricts` adds up every spelling that resolves to one chip.
 */
const PLACE_PREFIX = /^(quận|huyện|thị xã|thành phố|tp\.?)\s+/i
function districtChip(stored: string, lang: Lang): { slug: string | null; label: string } {
  const candidates = [stored, stored.replace(PLACE_PREFIX, '')].map((x) => x.trim().toLowerCase())
  const d = DISTRICTS.find((x) =>
    candidates.some((s) => x.name.toLowerCase() === s || x.nameEn.toLowerCase() === s || x.match?.some((m) => m.toLowerCase() === s)))
  if (!d) return { slug: null, label: stored }
  return { slug: d.slug, label: lang === 'vi' ? d.name : d.nameEn }
}

/** Every spelling of one place counted once, largest first, at most `limit`. */
export function mergeDistricts(raw: { district: string; count: number }[], lang: Lang, limit = 8) {
  const m = new Map<string, { slug: string | null; label: string; count: number }>()
  for (const r of raw) {
    const chip = districtChip(r.district, lang)
    const key = chip.slug ?? chip.label
    const cur = m.get(key) ?? { ...chip, count: 0 }
    cur.count += r.count
    m.set(key, cur)
  }
  return [...m.values()].sort((a, b) => b.count - a.count).slice(0, limit)
}

/** One summary line, in words, with n always shown. */
function summaryText(s: PriceSummary, per: string, lang: Lang): React.ReactNode {
  if (s.n === 0) return lang === 'vi' ? <>hiện chưa có xe nào</> : <>none listed right now</>
  if (s.kind === 'too-few') {
    return lang === 'vi'
      ? <>chỉ có {count(s.n, lang)} xe — quá ít để tính giá tiêu biểu</>
      : <>only {count(s.n, lang)} listed — too few to summarise</>
  }
  // A range is bold as a span, not <strong>: two rows (per day, per month) or two kinds of bike often share an end, and the
  // same amount strong twice is "duplicate bold" to Seobility (crawl 10). The median keeps <strong>: it is the figure to scan for.
  if (s.kind === 'range') {
    return lang === 'vi'
      ? <>từ <span className="font-bold">{money(s.min, lang)}</span> đến <span className="font-bold">{money(s.max, lang)}</span>/{per} ({count(s.n, lang)} xe; chưa đủ {BAND_MIN} xe để tính trung vị)</>
      : <>from <span className="font-bold">{money(s.min, lang)}</span> to <span className="font-bold">{money(s.max, lang)}</span> a {per} ({count(s.n, lang)} listed; under {BAND_MIN}, so no median)</>
  }
  return lang === 'vi'
    ? <>từ {money(s.min, lang)}, trung vị <strong>{money(s.median, lang)}/{per}</strong>; một nửa số xe nằm trong khoảng {money(s.p25, lang)}–{money(s.p75, lang)} ({count(s.n, lang)} xe)</>
    : <>from {money(s.min, lang)}, median <strong>{money(s.median, lang)} a {per}</strong>; the middle half run {money(s.p25, lang)}–{money(s.p75, lang)} ({count(s.n, lang)} listed)</>
}

function Grid({ data, lang }: { data: VehicleHubData; lang: Lang }) {
  const noun = data.kind === 'car' ? (lang === 'vi' ? 'xe ô tô' : 'cars') : (lang === 'vi' ? 'xe máy' : 'motorbikes')
  return (
    <>
      <div className="mt-4">
        <SellerListings
          // The Vietnamese page opens on Vietnamese titles: the same cards, each half in rank order (vehicle-hub-order.ts).
          listings={lang === 'vi' ? vietnameseTitlesFirst(data.listings) : data.listings}
          sortable={data.total > 1}
          /* Sort and Show more stay on this page (E-SORT / C1-DEADEND retired the link-out `sortBase`):
             they page over the same set the "See all" link opens — rentals › this vehicle subcategory. */
          serverScope={{ params: { category: 'rentals', subcategory: SUB[data.kind] }, total: data.total, pageSize: Math.max(1, data.listings.length) }}
        />
      </div>
      <div className="mt-6">
        {/* whitespace-normal ON THE PRIMITIVE (a class on the child is concatenated, not merged — CLAUDE.md):
            the base is nowrap, and the Vietnamese label overflowed a 360px screen by 39px (measured). */}
        <Button asChild variant="cta" size="none" className="rounded-2xl gap-1.5 whitespace-normal text-left">
          <Link href={localizedHref(explorer(data.kind), lang)} rel={filterLinkRel(explorer(data.kind))} prefetch={false} className="px-5 py-2.5">
            {lang === 'vi' ? `Xem tất cả ${count(data.total, lang)} ${noun}, có bộ lọc` : `See all ${count(data.total, lang)} ${noun} with filters`}{' '}
            <ArrowRight className="h-4 w-4" />
          </Link>
        </Button>
      </div>
    </>
  )
}

/**
 * THE SHOPS SIDE BY SIDE (OpenSEO audit 2026-11-26: Google's first page for "thuê xe máy sài gòn" is shops leading with a price,
 * and a "top 10 shops" list; this page, with the shops' own prices, said only "too few to summarise"). Each shop's live bikes and
 * the lowest day and month price it lists, from the same rows as the figures below it (vehicle-hub-stats.ts shopLines).
 * ⚠️ ONE TABLE AT EVERY WIDTH, rows become blocks below md with each cell naming its column: the guides' table
 * (teach-guide-body.tsx GuideTable), so a phone never scrolls a table sideways. A shop's name links its storefront.
 */
function ShopTable({ data, lang }: { data: VehicleHubData; lang: Lang }) {
  const vi = lang === 'vi'
  const heads = vi ? ['Cửa hàng', 'Số xe', 'Thuê ngày, từ', 'Thuê tháng, từ'] : ['Shop', 'Bikes', 'A day, from', 'A month, from']
  const cell = (n: number | null) => (n == null ? '–' : money(n, lang))
  return (
    <figure className="mt-5 max-w-3xl">
      <table className="w-full text-sm max-md:block">
        <thead className="max-md:sr-only">
          <tr className="text-left text-foreground">
            {heads.map((h, i) => <th key={h} scope="col" className={`pb-2 pr-4 align-bottom font-semibold${i === 0 ? ' md:min-w-40' : ''}`}>{h}</th>)}
          </tr>
        </thead>
        <tbody className="max-md:block">
          {data.shops.map((s) => (
            <tr key={s.href ?? 'others'} className="border-t border-border max-md:block max-md:py-3">
              <th scope="row" className="text-left align-top font-semibold text-foreground max-md:block md:min-w-40 md:py-2 md:pr-4">
                {s.href && s.name
                  ? <Link href={localizedHref(s.href, lang)} prefetch={false} className="hover:underline">{s.name}</Link>
                  : vi ? `Tin khác trên ${SITE_NAME}` : `Other posts on ${SITE_NAME}`}
              </th>
              {[count(s.count, lang), cell(s.dayFrom), cell(s.monthFrom)].map((v, i) => (
                <td key={heads[i + 1]} className="align-top text-body max-md:mt-1 max-md:block md:py-2 md:pr-4">
                  <span className="mr-1.5 text-xs font-semibold text-muted-foreground md:hidden">{heads[i + 1]}:</span>{v}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </figure>
  )
}

/** What each model costs a day and a month (vehicle-hub-stats.ts modelLines), each name the link to the bike at that price. */
function ModelTable({ data, lang }: { data: VehicleHubData; lang: Lang }) {
  const vi = lang === 'vi'
  const heads = vi ? ['Mẫu xe', 'Thuê ngày', 'Thuê tháng'] : ['Model', 'A day', 'A month']
  const cell = (n: number | null) => (n == null ? '–' : money(n, lang))
  return (
    <figure className="mt-5 max-w-3xl">
      <table className="w-full text-sm">
        <thead>
          <tr className="text-left text-foreground">
            {heads.map((h) => <th key={h} scope="col" className="pb-2 pr-4 align-bottom font-semibold">{h}</th>)}
          </tr>
        </thead>
        <tbody>
          {data.models.map((m) => (
            <tr key={m.name} className="border-t border-border">
              <th scope="row" className="py-2 pr-4 text-left align-top font-semibold text-foreground">
                <Link href={localizedHref(m.href, lang)} prefetch={false} className="hover:underline">{m.name}</Link>
              </th>
              <td className="py-2 pr-4 align-top text-body">{cell(m.day)}</td>
              <td className="py-2 align-top text-body">{cell(m.month)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </figure>
  )
}

/** "A", "A and B", "A, B, and C" — the linked sources only (vehicle-hub-stats.ts referenceSources). */
function joinNames(names: string[], lang: Lang): string {
  // ⚠️ AT MOST THREE NAMES: this string is printed in the intro, the disclosure AND the booking
  // paragraph, so fifteen shops would be the same fifteen-name list three times on one screen (opus).
  if (names.length > 3) {
    const more = names.length - 2
    return lang === 'vi' ? `${names.slice(0, 2).join(', ')} và ${more} nguồn khác` : `${names.slice(0, 2).join(', ')} and ${more} others`
  }
  if (names.length <= 2) return names.join(lang === 'vi' ? ' và ' : ' and ')
  return `${names.slice(0, -1).join(', ')}${lang === 'vi' ? ' và ' : ', and '}${names[names.length - 1]}`
}

function provenance(data: VehicleHubData, lang: Lang): ArticleSection {
  const state = linkState(data.total, data.linked)
  const from = joinNames(referenceSources(data.sources), lang)
  const refNote = lang === 'vi'
    ? state === 'all'
      ? 'Mỗi tin là một tin tham khảo: nội dung và giá do nguồn đăng, và nút trên trang dẫn thẳng tới trang đặt xe của nguồn đó. '
      : state === 'some' ? `Tin từ ${from} là tin tham khảo: nội dung và giá do nguồn đăng, và nút trên trang dẫn tới trang đặt xe của nguồn; các tin còn lại do cửa hàng cho thuê và chủ xe đăng trên ${SITE_NAME}. ` : ''
    : state === 'all'
      ? 'Each one is a reference listing: the details and the price are the source’s, and its button goes straight to the source’s booking page. '
      : state === 'some' ? `Listings from ${from} are reference listings: the details and price are the source’s, and the button goes to its booking page; the rest are posted on ${SITE_NAME} by rental shops and owners. ` : ''
  return {
    id: lang === 'vi' ? 'nguon-du-lieu' : 'where-this-comes-from',
    title: lang === 'vi' ? 'Dữ liệu lấy từ đâu' : 'Where these listings come from',
    body: (
      <>
        <Ul>
          {/* ⛔ ONLY SOURCES WHOSE ROWS BOOK ELSEWHERE ARE NAMED. A person who posts a scooter on the site
              is not a "source", and printing their name on an indexable page is exactly what
              vehicle-hub-copy.ts promises not to do — they are one count line below (opus, 2026-09-29). */}
          {data.sources.filter((s) => s.linkedCount > 0).map((s) => (
            <li key={s.name}>
              <strong>{s.name}</strong> — {count(s.linkedCount, lang)} {lang === 'vi' ? 'tin' : s.linkedCount === 1 ? 'listing' : 'listings'}
            </li>
          ))}
          {data.total - data.linked > 0 && (
            <li>
              {lang === 'vi'
                ? <>{count(data.total - data.linked, lang)} tin do cửa hàng cho thuê và chủ xe đăng trên {SITE_NAME}</>
                : <>{count(data.total - data.linked, lang)} posted on {SITE_NAME} by rental shops and owners</>}
            </li>
          )}
        </Ul>
        {refNote || data.linked > 0 || data.lastChange ? <P>
          {/* ⛔ THE WEEKLY RE-CHECK IS THE IMPORT'S (the SEO pass the owner asked for, 2026-11-15): with no linked row — every
              bike posted on eno by its shop since 2026-11-04 — nothing is re-checked against a source, so the page must not
              say it is; on a partly linked hub it is said of the reference listings only (commit-gate review). */}
          {lang === 'vi'
            ? <>{refNote}{state === 'all' ? 'Danh sách được đối chiếu lại với các nguồn mỗi tuần; tin nào nguồn gỡ xuống thì được ẩn khỏi trang này.' : state === 'some' ? 'Các tin tham khảo được đối chiếu lại với nguồn mỗi tuần; tin nào nguồn gỡ xuống thì được ẩn khỏi trang này.' : ''}{data.lastChange ? <>{data.linked > 0 ? ' ' : ''}Lần cập nhật gần nhất được ghi nhận: {date(data.lastChange, lang)}.</> : null}</>
            : <>{refNote}{state === 'all' ? 'The list is re-checked against the sources every week, and a listing the source takes down is hidden here.' : state === 'some' ? 'The reference listings are re-checked against their sources every week, and one the source takes down is hidden here.' : ''}{data.lastChange ? <>{data.linked > 0 ? ' ' : ''}Most recent change recorded: {date(data.lastChange, lang)}.</> : null}</>}
        </P> : null}
        <P>
          {lang === 'vi'
            ? <>Cách tính giá ở trên: chỉ dùng giá niêm yết của các tin đang hiển thị; giá theo ngày và theo tháng tính riêng, không bao giờ suy ra từ nhau.{data.kind === 'motorbike' ? ' Giá theo ngày gồm cả giá một ngày mà cửa hàng niêm yết cho xe có giá trên thẻ tính theo tháng.' : ''} Nhóm có từ {BAND_MIN} xe trở lên thì ghi trung vị và khoảng của một nửa số xe ở giữa; nhóm từ {RANGE_MIN} đến {BAND_MIN - 1} xe chỉ ghi giá thấp nhất và cao nhất; ít hơn nữa thì không ghi. Giá làm tròn tới 1.000 đ.{data.linked > 0 ? ' Một chiếc xe đăng trên hai nguồn sẽ được đếm hai lần, vì các nguồn không công bố thông tin để nhận ra điều đó.' : ''}{data.kind === 'motorbike' && data.linked > 0 ? ' Cửa hàng báo giá bằng đô la Mỹ được quy đổi theo tỷ giá ngày nhập, và trang của từng xe ghi rõ giá gốc.' : ''}</>
            : <>How the prices above are worked out: only the listed prices of the listings shown here; day and month prices are kept separate and never derived from each other.{data.kind === 'motorbike' ? ' The day figures include the day price a shop lists for a bike whose card shows its month price.' : ''} A group of {BAND_MIN} or more gets a median and the range of its middle half; {RANGE_MIN} to {BAND_MIN - 1} gets only its lowest and highest price; fewer gets no figure. Prices are shown to the nearest 1,000 đ.{data.linked > 0 ? ' A vehicle listed on two sources is counted twice — the sources do not publish anything that would let us tell.' : ''}{data.kind === 'motorbike' && data.linked > 0 ? ' Shops that quote in US dollars are converted at the rate on the day of import, and each listing shows the shop’s own figure.' : ''}</>}
        </P>
      </>
    ),
  }
}

/** The licence rule both hubs state, sourced there (UN treaty record, Law 36/2024 Article 57). */
const IDP_GUIDE = { en: '/guides/international-driving-permit-vietnam', vi: '/huong-dan/bang-lai-xe-quoc-te-lai-xe-o-viet-nam' } as const

function carSections(data: VehicleHubData, lang: Lang): ArticleSection[] {
  const c = Object.fromEntries(data.cohorts.map((x) => [x.key, x.summary]))
  const per = lang === 'vi' ? 'ngày' : 'day'
  const vi = lang === 'vi'
  return [
    {
      id: vi ? 'xe-dang-cho-thue' : 'cars-available-now',
      title: vi ? 'Xe đang cho thuê' : 'Cars available now',
      body: <Grid data={data} lang={lang} />,
    },
    {
      id: vi ? 'gia-thue-mot-ngay' : 'what-a-day-costs',
      title: vi ? 'Thuê xe tự lái một ngày giá bao nhiêu' : 'What a day of self-drive hire costs',
      body: (
        <>
          <Ul>
            <li>{vi ? 'Tất cả xe' : 'All cars'}: {summaryText(c.all, per, lang)}.</li>
            <li>{vi ? 'Xe 4–5 chỗ' : '4–5 seats'}: {summaryText(c['seats-4-5'], per, lang)}.</li>
            <li>{vi ? 'Xe 7 chỗ' : '7 seats'}: {summaryText(c['seats-7'], per, lang)}.</li>
            <li>{vi ? 'Xe điện VinFast' : 'VinFast electric'}: {summaryText(c.vinfast, per, lang)}.</li>
          </Ul>
          <P>
            {/* "The booking page" is a linked source's (2026-11-17: with Mioto and BonbonCar retired, the cars are eno's rental
                partners', booked in chat). */}
            {data.linked > 0
              ? (vi
                ? 'Đây là giá thuê theo ngày mà nguồn niêm yết, trước khuyến mãi của họ. Tiền cọc, phí giao xe, giới hạn số km và bảo hiểm do từng nguồn quy định — xem trên trang đặt xe trước khi quyết định.'
                : 'These are the day rates each source lists, before its own discounts. Deposit, delivery fee, mileage limit and insurance are set by each source — check them on the booking page before you commit.')
              : (vi
                ? 'Đây là giá thuê theo ngày mà cửa hàng hoặc chủ xe niêm yết, trước khuyến mãi của họ. Tiền cọc, phí giao xe, giới hạn số km và bảo hiểm khác nhau tùy nơi — hỏi qua tin nhắn trước khi đặt xe.'
                : 'These are the day rates each shop or owner lists, before its own discounts. Deposit, delivery fee, mileage limit and insurance differ from one to the next — ask in chat before you book.')}
          </P>
        </>
      ),
    },
    {
      id: vi ? 'chon-theo-loai-xe' : 'by-size',
      title: vi ? 'Chọn theo loại xe' : 'By size: 4–5 seats, 7 seats or electric',
      body: (
        <Ul>
          <li>
            <HereLink href={explorer('car', '&attr_seats=4')}>{vi ? 'Xe 4 chỗ' : '4-seat cars'}</HereLink>{' '}
            {vi ? 'và' : 'and'} <HereLink href={explorer('car', '&attr_seats=5')}>{vi ? 'xe 5 chỗ' : '5-seat cars'}</HereLink>{' '}
            — {count(data.counts['seats-4-5'] ?? 0, lang)} {vi ? 'xe, hợp đi trong thành phố và đi hai, ba người.' : 'between them; the easiest to park in the city.'}
          </li>
          <li>
            <HereLink href={explorer('car', '&attr_seats=7')}>{vi ? 'Xe 7 chỗ' : '7-seat cars'}</HereLink>{' '}
            — {count(data.counts['seats-7'] ?? 0, lang)} {vi ? 'xe, cho gia đình hoặc chuyến đi xa có nhiều hành lý.' : 'for a family or a trip out of the city with luggage.'}
          </li>
          <li>
            <HereLink href={explorer('car', '&q=vinfast')}>{vi ? 'Xe điện VinFast' : 'VinFast electric cars'}</HereLink>{' '}
            — {count(data.counts.vinfast ?? 0, lang)} {vi ? 'xe. Hỏi nguồn về pin khi nhận xe và trạm sạc trên đường đi.' : 'listed. Ask the source how charged the battery will be at pickup and where you can charge on your route.'}
          </li>
        </Ul>
      ),
    },
    ...(data.districts.length > 0
      ? [{
          id: vi ? 'xe-o-dau' : 'where-the-cars-are',
          title: vi ? 'Xe ở khu vực nào' : 'Where the cars are',
          body: (
            <>
              <P>
                {vi
                  ? 'Nơi chủ xe để xe. Nhiều xe có giao tận nơi (có phí), nên xe ở quận khác vẫn có thể tới chỗ bạn.'
                  : 'Where each car is parked. Many can be delivered for a fee, so a car in another district can still come to you.'}
              </P>
              <Ul>
                {mergeDistricts(data.districts, lang).map((d) => (
                  <li key={d.slug ?? d.label}>
                    {d.slug ? <HereLink href={explorer('car', `&district=${d.slug}`)}>{d.label}</HereLink> : d.label} — {count(d.count, lang)} {vi ? 'xe' : d.count === 1 ? 'car' : 'cars'}
                  </li>
                ))}
              </Ul>
            </>
          ),
        }]
      : []),
    {
      id: vi ? 'dat-xe-the-nao' : 'how-booking-works',
      title: vi ? 'Đặt xe như thế nào' : 'How booking works',
      body: (
        <>
          <P>
            {hubBooking(hubCopy(data, lang))}
          </P>
        </>
      ),
    },
    {
      id: vi ? 'giay-to-tu-lai' : 'can-foreigners-rent',
      title: vi ? 'Thuê xe tự lái cần bằng lái gì' : 'Can foreigners rent a car in Ho Chi Minh City?',
      body: (
        <P>
          {vi
            ? <>Người Việt cần giấy phép lái xe ô tô còn hạn. Người nước ngoài cần bằng lái Việt Nam, hoặc <HereLink href={IDP_GUIDE.vi}>bằng lái quốc tế theo Công ước Viên 1968</HereLink> kèm bằng gốc; bằng quốc tế của Mỹ, Canada, Úc, Nhật và Ấn Độ không thuộc diện này. Không có bằng hợp lệ thì chọn <HereLink href="/huong-dan/thue-xe-o-to-tu-lai-hay-co-tai-xe-tphcm">xe có tài xế</HereLink>.</>
            : <>Yes. To drive yourself you need a Vietnamese licence, or <HereLink href={IDP_GUIDE.en}>an international permit under the 1968 Vienna Convention</HereLink> with your home licence. Permits from the US, Canada, Australia, Japan and India do not count. Without a valid licence, hire <HereLink href="/guides/car-rental-with-driver-ho-chi-minh-city">a car with a driver</HereLink>.</>}
        </P>
      ),
    },
    provenance(data, lang),
  ]
}

function bikeSections(data: VehicleHubData, lang: Lang): ArticleSection[] {
  const c = Object.fromEntries(data.cohorts.map((x) => [x.key, x.summary]))
  const vi = lang === 'vi'
  const day = vi ? 'ngày' : 'day'
  const month = vi ? 'tháng' : 'month'
  const hasDaily = (data.counts.daily ?? 0) > 0
  const hasMonthly = (data.counts.monthly ?? 0) > 0
  return [
    {
      id: vi ? 'xe-dang-cho-thue' : 'motorbikes-available-now',
      title: vi ? 'Xe máy đang cho thuê' : 'Motorbikes available now',
      body: <Grid data={data} lang={lang} />,
    },
    // The models people search this page for, with a day price no card shows (owner, 2026-12-20).
    ...(data.models.length ? [{
      id: vi ? 'gia-theo-mau-xe' : 'prices-by-model',
      title: vi ? 'Giá thuê theo mẫu xe' : 'Rental price by model',
      body: <ModelTable data={data} lang={lang} />,
    }] : []),
    // Side by side only where there is a choice: one shop is its own storefront's table.
    ...(data.shops.filter((s) => s.name).length >= 2 ? [{
      id: vi ? 'so-sanh-cua-hang' : 'the-shops',
      title: vi ? 'So sánh các cửa hàng cho thuê xe máy' : 'The rental shops, side by side',
      body: (
        <>
          <ShopTable data={data} lang={lang} />
          <P>
            {vi
              ? 'Giá thấp nhất mỗi cửa hàng niêm yết cho các xe đang hiển thị ở đây. Tiền cọc, giấy tờ và phí giao xe do từng cửa hàng quy định: xem trang của từng xe hoặc nhắn tin hỏi cửa hàng.'
              : 'The lowest price each shop lists for the bikes shown here. Deposit, papers and delivery are set by each shop: see each bike’s page or message the shop.'}
          </P>
          {/* What an AI answer quoted of a rival and could not find here (Claude's round, 2026-12-29): the shop's own published terms, as in its guide. */}
          {data.shops.some((x) => x.name === 'The Extra Mile') && (
            <P>
              {vi
                ? <><strong>The Extra Mile</strong> không giữ hộ chiếu, nhận tiền cọc hoàn lại (4.000.000 đ với Honda Vision) và giao xe miễn phí đến các quận trung tâm khi thuê trong thành phố từ 3 ngày, theo trang web của cửa hàng tháng 12/2026. <HereLink href="/huong-dan/thue-xe-may-sai-gon-the-extra-mile-gia-tien-coc">Giá, tiền cọc và khu vực giao xe</HereLink>.</>
                : <><strong>The Extra Mile</strong> does not hold your passport, takes a refundable deposit (4,000,000 đ on a Honda Vision) and delivers free to central districts on city rentals of 3 days or more, according to its website in December 2026. <HereLink href="/guides/the-extra-mile-motorbike-rental">Its prices, deposit and delivery areas</HereLink>.</>}
            </P>
          )}
        </>
      ),
    }] : []),
    {
      id: vi ? 'gia-thue-xe-may' : 'what-it-costs',
      title: vi ? 'Thuê xe máy giá bao nhiêu' : 'What a motorbike costs to rent',
      body: (
        <>
          {/* The same rule for the day: a hub with no bike priced by the day prints no "By the day" block of "none listed". */}
          {hasDaily ? (
            <>
              <P>{vi ? 'Thuê theo ngày:' : 'By the day:'}</P>
              <Ul>
                <li>{vi ? 'Tất cả xe' : 'All bikes'}: {summaryText(c['daily-all'], day, lang)}.</li>
                <li>{vi ? 'Xe ga (tự động)' : 'Automatic scooters'}: {summaryText(c['daily-automatic'], day, lang)}.</li>
                <li>{vi ? 'Xe số và xe côn tay' : 'Manual and semi-automatic'}: {summaryText(c['daily-manual'], day, lang)}.</li>
              </Ul>
            </>
          ) : null}
          {/* ⛔ NO "NONE LISTED" THREE TIMES (the SEO pass the owner asked for, 2026-11-15). A page titled "by the day or the
              month" printed "Thuê theo tháng: hiện chưa có xe nào" on three lines. With no row PRICED by the month (periodOf —
              the one count the period bullet and its filter link use too, so the two never disagree) the block is one sentence;
              the month cohort itself is still never derived from a day price (vehicle-hub-stats.ts). */}
          {hasMonthly ? (
            <>
              <P>{vi ? 'Thuê theo tháng:' : 'By the month:'}</P>
              <Ul>
                <li>{vi ? 'Tất cả xe' : 'All bikes'}: {summaryText(c['monthly-all'], month, lang)}.</li>
                <li>{vi ? 'Xe ga (tự động)' : 'Automatic scooters'}: {summaryText(c['monthly-automatic'], month, lang)}.</li>
                <li>{vi ? 'Xe số và xe côn tay' : 'Manual and semi-automatic'}: {summaryText(c['monthly-manual'], month, lang)}.</li>
              </Ul>
            </>
          ) : null}
          <P>
            {hasMonthly
              ? vi
                ? 'Giá theo tháng không phải giá ngày nhân ba mươi: đó là giá riêng mà cửa hàng niêm yết cho thuê dài hạn. Tiền cọc, giấy tờ cần để lại và phí giao xe do từng cửa hàng quy định.'
                : 'A month price is not a day price times thirty: it is the separate long-term rate the shop lists. Deposit, the documents a shop keeps and any delivery fee are set by each shop.'
              : vi
                ? 'Thuê theo tháng: chưa xe nào ở đây niêm yết giá riêng theo tháng; nhắn tin hỏi cửa hàng giá thuê dài ngày. Tiền cọc, giấy tờ cần để lại và phí giao xe do từng cửa hàng quy định.'
                : 'By the month: no bike here is priced by the month yet; message the shop for a longer-rental rate. Deposit, the documents a shop keeps and any delivery fee are set by each shop.'}
          </P>
        </>
      ),
    },
    {
      id: vi ? 'chon-xe' : 'automatic-or-manual',
      title: vi ? 'Xe ga hay xe số, thuê ngày hay thuê tháng' : 'Automatic or manual, by the day or the month',
      body: (
        <Ul>
          <li>
            <HereLink href={explorer('motorbike', '&attr_transmission=automatic')}>{vi ? 'Xe ga' : 'Automatic scooters'}</HereLink>{' '}
            — {count(data.counts.automatic ?? 0, lang)} {vi ? 'xe; dễ đi nhất trong phố đông.' : 'listed; the easiest thing to ride in city traffic.'}
          </li>
          <li>
            <HereLink href={explorer('motorbike', '&attr_transmission=manual')}>{vi ? 'Xe số và côn tay' : 'Manual and semi-automatic bikes'}</HereLink>{' '}
            — {count(data.counts.manual ?? 0, lang)} {vi ? 'xe; hợp người đã quen xe và các chuyến đi xa.' : 'listed; for experienced riders and longer trips.'}
          </li>
          {/* Each period's half only when that period has bikes: "priced by the month — 0 bikes" linked an empty filter
              (2026-11-15), and the day half keeps its link when no bike is priced by the month (commit-gate review). */}
          {hasDaily || hasMonthly ? (
            <li>
              {hasDaily ? (
                <>
                  <HereLink href={explorer('motorbike', '&attr_rentalPeriod=daily')}>{vi ? 'Thuê theo ngày' : 'Priced by the day'}</HereLink>{' '}
                  — {count(data.counts.daily ?? 0, lang)} {vi ? 'xe' : data.counts.daily === 1 ? 'bike' : 'bikes'}{hasMonthly ? '; ' : '.'}
                </>
              ) : null}
              {hasMonthly ? (
                <>
                  <HereLink href={explorer('motorbike', '&attr_rentalPeriod=monthly')}>{hasDaily ? (vi ? 'thuê theo tháng' : 'priced by the month') : (vi ? 'Thuê theo tháng' : 'Priced by the month')}</HereLink>{' '}
                  — {count(data.counts.monthly ?? 0, lang)} {vi ? 'xe.' : data.counts.monthly === 1 ? 'bike.' : 'bikes.'}
                </>
              ) : null}
            </li>
          ) : null}
        </Ul>
      ),
    },
    {
      id: vi ? 'dat-xe-the-nao' : 'how-booking-works',
      title: vi ? 'Đặt xe như thế nào' : 'How booking works',
      body: (
        <>
          <P>
            {hubBooking(hubCopy(data, lang))}
          </P>
        </>
      ),
    },
    {
      id: vi ? 'giay-to-tien-coc' : 'licence-and-deposit',
      title: vi ? 'Thuê xe máy cần giấy tờ gì, đặt cọc bao nhiêu' : 'Licence and deposit: what you need to rent a motorbike',
      body: (
        <Ul>
          <li>
            {vi
              ? <>Bằng lái: hạng A1 cấp từ năm 2025 cho xe đến 125 cc, xe lớn hơn cần hạng A; bằng A1 cấp trước đó vẫn đi được xe dưới 175 cc. Người nước ngoài dùng được <HereLink href={IDP_GUIDE.vi}>bằng lái quốc tế theo Công ước Viên 1968</HereLink> có hạng xe máy, kèm bằng gốc; bằng quốc tế của Mỹ, Canada, Úc, Nhật và Ấn Độ không thuộc diện này.</>
              : <>Licence: a class A1 issued since 2025 covers a bike up to 125 cc, and anything bigger needs class A; an older A1 still covers bikes under 175 cc. Foreigners can ride on <HereLink href={IDP_GUIDE.en}>an international permit under the 1968 Vienna Convention</HereLink> that covers motorbikes, with their home licence. Permits from the US, Canada, Australia, Japan and India do not count.</>}
          </li>
          <li>
            {vi
              ? <>Tiền cọc: luật không ấn định, mỗi cửa hàng tự đặt. <HereLink href="/huong-dan/thue-xe-may-sai-gon-kinh-nghiem">Đặt cọc bằng tiền, không để lại căn cước</HereLink>: luật cấm giữ thẻ căn cước trái quy định.</>
              : <>Deposit: no law sets it, so each shop decides. <HereLink href="/guides/renting-a-motorbike-in-ho-chi-minh-city">Leave cash rather than your passport</HereLink>.</>}
          </li>
        </Ul>
      ),
    },
    provenance(data, lang),
  ]
}

/** The inputs every piece of trust copy is built from: counts, not source names (vehicle-hub-copy.ts). */
function hubCopy(data: VehicleHubData, lang: Lang): HubCopyInput {
  return { kind: data.kind, lang, state: linkState(data.total, data.linked), n: count(data.total, lang), from: joinNames(referenceSources(data.sources), lang), site: SITE_NAME }
}

export function vehicleHubContent(data: VehicleHubData, lang: Lang, published: string): ArticleContent {
  const slug = VEHICLE_HUB_SLUGS[data.kind][lang]
  const other = VEHICLE_HUB_SLUGS[data.kind][lang === 'vi' ? 'en' : 'vi']
  const vi = lang === 'vi'
  const isCar = data.kind === 'car'
  const copy = hubCopy(data, lang)
  // A bike's price right after what the page is (bikeHubAnswer): the answer, not only the promise of one.
  const intro = isCar ? hubIntro(copy) : [hubIntro(copy), bikeHubAnswer(data, lang)].filter(Boolean).join(' ')
  const disclosure = hubDisclosure(copy)
  const { facet, types } = hubTypeChips(data)

  return {
    eyebrow: isCar ? (vi ? 'Thuê xe tự lái · TP.HCM' : 'Car hire · Ho Chi Minh City') : (vi ? 'Thuê xe máy · TP.HCM' : 'Motorbike hire · Ho Chi Minh City'),
    h1: isCar
      ? vi ? 'Cho thuê xe tự lái TP.HCM: ô tô 4–7 chỗ, giá theo ngày' : 'Car rental in Ho Chi Minh City: self-drive cars and what a day costs'
      : vi ? 'Thuê xe máy Sài Gòn: xe ga, xe số, thuê theo ngày hoặc theo tháng' : 'Motorbike rental in Ho Chi Minh City: scooters by the day or the month',
    intro,
    // NAV-9: Filters · Map · type chips under the lede, the way the district hubs have them (A13). Not on an
    // empty hub — with nothing live there is nothing to filter, and the page is noindex until stock returns.
    ...(data.total > 0 ? { ledeRow: <VehicleHubFilterRow kind={data.kind} facet={facet} types={types} lang={lang} /> } : {}),
    canonical: `/${slug}`,
    listing: true,
    adsMax: 4,
    // A landing page over live listings, not a written guide: no byline.
    byline: false,
    published,
    // Ho Chi Minh City's calendar day, the same clock the printed "most recent change" uses (review, 2026-09-29).
    ...(data.lastChange ? { updated: hcmcIsoDate(data.lastChange) } : {}),
    lang,
    alternate: { lang: lang === 'vi' ? 'en' : 'vi', href: `/${other}` },
    ...(disclosure ? { disclosure } : {}),
    sections: isCar ? carSections(data, lang) : bikeSections(data, lang),
    // The guides about renting this vehicle, then the other hub (vehicle-hub-related.ts), not every marketplace guide.
    related: vehicleHubRelated(data.kind, lang),
    // ⛔ EMPTY ON PURPOSE: no FAQPage JSON-LD (FAQ rich results ended 2026-05-07; see the header).
    faqs: [],
  }
}

export function VehicleHub({ data, lang, published }: { data: VehicleHubData; lang: Lang; published: string }) {
  return <SeoArticle content={vehicleHubContent(data, lang, published)} />
}
