// @vitest-environment jsdom
import * as React from 'react'
import { describe, expect, it } from 'vitest'
import { renderToString } from 'react-dom/server'
import { LanguageProvider } from '@/context/language-context'
import {
  APARTMENT_BANDS, DISPLAY_STEP_VND, MIN_CELL_N, RENT_INDEX_RULES_VERSION, RENT_TYPES, ROUND_VND,
  type DistrictRow, type RentIndex, type Stats,
} from '@/lib/rent-index'
import { formatMoneyFull } from '@/lib/vnd'
import { BedroomTable, Headline, Methodology } from './rent-index-sections'

/**
 * SEO wave B, R2: the rent-index page publishes rules v3 — the bedroom bands (city-wide row and a
 * district table), the `commercial` exclusion, and the v3 method — in English and in CS-2's approved
 * Vietnamese (2026-09-30).
 */
const empty: Stats = { n: 0, median: null, p25: null, p75: null, nArea: 0, medianPerM2: null }
const pub = (n: number, median: number): Stats => ({ n, median, p25: median - 1_000_000, p75: median + 1_000_000, nArea: 0, medianPerM2: null })
const bands = (b: Partial<Record<(typeof APARTMENT_BANDS)[number], Stats>>) =>
  Object.fromEntries(APARTMENT_BANDS.map((k) => [k, b[k] ?? empty])) as DistrictRow['bands']
const district = (slug: string, name: string, nameEn: string, b: DistrictRow['bands']): DistrictRow => ({
  slug, name, nameEn, partOf: null, total: 50,
  cells: Object.fromEntries(RENT_TYPES.map((t) => [t, empty])) as DistrictRow['cells'],
  bands: b,
})
const index: RentIndex = {
  rulesVersion: RENT_INDEX_RULES_VERSION,
  computedAt: '2026-09-30T00:00:00.000Z',
  read: 100,
  used: 80,
  excluded: { notResidential: 1, notForRent: 2, currency: 3, unit: 4, belowBand: 5, aboveBand: 6, commercial: 777, crossPosted: 8 },
  cityWide: Object.fromEntries(RENT_TYPES.map((t) => [t, empty])) as RentIndex['cityWide'],
  cityBands: bands({ studio: pub(2_377, 4_400_000), br1: pub(400, 8_600_000), br2: pub(120, 31_000_000), br3plus: { ...empty, n: MIN_CELL_N - 1 } }),
  districts: [
    // d1: one band at the threshold, one just under it, one empty.
    district('d1', 'Quận 1', 'District 1', bands({ br1: pub(MIN_CELL_N, 8_600_000), br2: { ...empty, n: MIN_CELL_N - 1 } })),
    // can-gio: no banded apartment at all — its row is left out.
    district('can-gio', 'Cần Giờ', 'Can Gio District', bands({})),
  ],
  unassigned: 0,
  sources: [{ kind: 'import', name: 'Nhatot.com' }, { kind: 'partner', name: 'GoPlus' }, { kind: 'members' }],
}

const html = (lang: 'en' | 'vi', node: React.ReactNode) => {
  const el = document.createElement('div')
  el.innerHTML = renderToString(
    <LanguageProvider initialLang={lang} initialViDict={{}}>{node}</LanguageProvider>,
  )
  return el
}
const locale = (lang: 'en' | 'vi') => (lang === 'vi' ? 'vi' : 'en') as 'en' | 'vi'
/** A row's cell for one band — the columns follow APARTMENT_BANDS (Studio first since rules v5). */
const bandCell = (cells: Element[], b: (typeof APARTMENT_BANDS)[number]) => cells[APARTMENT_BANDS.indexOf(b)]

describe('the bedroom table', () => {
  it.each(['en', 'vi'] as const)('%s: publishes only cells with n ≥ MIN_CELL_N, and skips districts with no banded apartment', (lang) => {
    const el = html(lang, <BedroomTable index={index} lang={lang} locale={locale(lang)} />)
    const rows = [...el.querySelectorAll('tbody tr')]
    expect(rows.map((r) => r.querySelector('th')!.textContent)).toEqual([lang === 'vi' ? 'Quận 1' : 'District 1'])
    const cells = [...rows[0].querySelectorAll('td')]
    expect(cells).toHaveLength(APARTMENT_BANDS.length)
    // br1 at the threshold publishes; br2 under it, br3plus and the studio band empty print the dash.
    expect(bandCell(cells, 'br1').textContent).toContain(formatMoneyFull(8_600_000, '₫', locale(lang)))
    for (const b of ['studio', 'br2', 'br3plus'] as const) expect(bandCell(cells, b).textContent, b).toContain('—')
    expect(bandCell(cells, 'br2').textContent).not.toMatch(/\d{1,3}[.,]\d{3}[.,]\d{3}/)
  })

  it('never prints a median under the threshold, even when the snapshot carries one', () => {
    const odd: RentIndex = { ...index, districts: [district('d1', 'Quận 1', 'District 1', bands({ br1: pub(MIN_CELL_N - 1, 9_900_000), br2: pub(MIN_CELL_N, 8_600_000) }))] }
    const cells = [...html('en', <BedroomTable index={odd} lang="en" locale="en" />).querySelectorAll('tbody td')]
    expect(bandCell(cells, 'br1').textContent).toContain('—')
    expect(bandCell(cells, 'br1').textContent).not.toContain('9,900,000')
    expect(bandCell(cells, 'br2').textContent).toContain('8,600,000')
    const head = html('en', <Headline index={{ ...index, cityBands: bands({ br1: pub(MIN_CELL_N - 1, 9_900_000) }) }} locale="en" />)
    expect(head.textContent).not.toContain('9,900,000')
  })

  it('notes the Thu Duc overlap on the bedroom table too', () => {
    const tt: RentIndex = { ...index, districts: [
      district('thu-duc', 'TP Thủ Đức', 'Thu Duc City', bands({ br1: pub(20, 8_000_000) })),
      { ...district('d2', 'Quận 2 (Thủ Đức)', 'District 2 (Thu Duc)', bands({ br1: pub(12, 9_000_000) })), partOf: 'thu-duc' },
    ] }
    const t = html('en', <BedroomTable index={tt} lang="en" locale="en" />).textContent!
    expect(t).toContain('All of Thu Duc City, including listings still labelled District 2 or 9')
    expect(t).toContain('also counted in Thu Duc City')
  })

  it.each(['en', 'vi'] as const)('%s: names no source', (lang) => {
    const el = html(lang, <BedroomTable index={index} lang={lang} locale={locale(lang)} />)
    expect(el.textContent).not.toMatch(/batdongsan|nhatot|chợ tốt|cho tot|muaban|rever|honeycomb/i)
  })

  it('renders CS-2 copy in both languages', () => {
    expect(html('en', <BedroomTable index={index} lang="en" locale="en" />).textContent)
      .toContain('Apartment rent by bedrooms and district')
    const vi = html('vi', <BedroomTable index={index} lang="vi" locale="vi" />).textContent!
    expect(vi).toContain('Giá thuê căn hộ theo số phòng ngủ và theo quận')
    expect(vi).toContain('Dấu gạch nghĩa là số tin chưa đạt ngưỡng công bố.')
    expect(vi).toContain('Từ 3 phòng ngủ')
  })

  it('renders nothing when no district has a banded apartment', () => {
    const none = { ...index, districts: [index.districts[1]] }
    expect(renderToString(<LanguageProvider initialLang="en" initialViDict={{}}><BedroomTable index={none} lang="en" locale="en" /></LanguageProvider>)).toBe('')
  })
})

describe('the city-wide band row', () => {
  it.each(['en', 'vi'] as const)('%s: follows the type row, one figure per band', (lang) => {
    const el = html(lang, <Headline index={index} locale={locale(lang)} />)
    const text = el.textContent!
    expect(text).toContain(lang === 'vi' ? 'Căn hộ theo số phòng ngủ' : 'Apartments by number of bedrooms')
    expect(text).toContain(formatMoneyFull(8_600_000, '₫', locale(lang)))
    expect(text).toContain(formatMoneyFull(31_000_000, '₫', locale(lang)))
    expect(text).toContain(lang === 'vi' ? '2 phòng ngủ' : '2 bedrooms')
    // A figure under the floor says so in its own place, in words (t33, 2026-11-07: both blind judges over a dash and a legend).
    // <Tr> prints its source text in this harness, in either language (the heading above reads in English here too).
    expect(text).toContain('Too few listings for a figure')
    expect(text).not.toContain(lang === 'vi' ? 'Dấu gạch nghĩa' : 'A dash means')
  })
})

describe('the city-wide band row, empty', () => {
  it('is left out when no apartment carries a bedroom count', () => {
    const t = html('en', <Headline index={{ ...index, cityBands: bands({}) }} locale="en" />).textContent!
    expect(t).not.toContain('Apartments by number of bedrooms')
  })
})

describe('the v3 method', () => {
  it.each(['en', 'vi'] as const)('%s: lists the commercial exclusion with its count, and renders the version and steps from the constants', (lang) => {
    const el = html(lang, <Methodology index={index} locale={locale(lang)} snapshot="30 September 2026" />)
    const text = el.textContent!
    const commercial = [...el.querySelectorAll('li')].find((li) => li.textContent!.startsWith('777'))
    expect(commercial?.textContent).toContain(lang === 'vi' ? 'Nhà không ghi số phòng ngủ (xem là mặt bằng kinh doanh)' : 'A house with no bedroom count (counted as commercial)')
    expect(text).toContain(`${lang === 'vi' ? 'Quy tắc phiên bản' : 'Rules version'} ${RENT_INDEX_RULES_VERSION}.`)
    expect(text).toContain(formatMoneyFull(DISPLAY_STEP_VND, '₫', locale(lang)))
    expect(text).toContain(formatMoneyFull(ROUND_VND, '₫', locale(lang)))
    expect(text).toContain(lang === 'vi'
      ? 'Căn hộ dịch vụ và căn hộ mini được tính là căn hộ, theo số phòng ngủ.'
      : 'Serviced and mini apartments count as apartments, in their bedroom band.')
    // v2's exact-match cross-post rule is gone from the page.
    expect(text).not.toMatch(/same district, price and floor area/)
  })

  it('types no rule number into the copy', async () => {
    const { readFileSync } = await import('node:fs')
    const src = readFileSync('src/app/[lang]/hcmc-rent-index/rent-index-sections.tsx', 'utf8')
    expect(src).not.toMatch(/(?:en|vi)="[^"]*(?:version|phiên bản) \d/)
    expect(src).not.toMatch(/(?:en|vi)="[^"]*\d{1,3}[.,]000/)
  })
})

/**
 * ⛔ OWNER DECISION 9's METHOD FIX (2026-10-20): the methodology names the SNAPSHOT's sources, not five portals in a
 * fixed sentence that went false on 16 October, and says in one dated line what changed that day.
 */
describe('the method names the snapshot\'s sources', () => {
  const sourceLine = (el: HTMLElement) =>
    [...el.querySelectorAll('p')].find((p) => /Sources in this snapshot|Nguồn của số liệu lần này/.test(p.textContent!))?.textContent ?? null

  it.each(['en', 'vi'] as const)('%s: names exactly the snapshot\'s sources, store names as stored', (lang) => {
    const line = sourceLine(html(lang, <Methodology index={index} locale={locale(lang)} snapshot="20 October 2026" />))
    expect(line).toBe(lang === 'vi'
      ? 'Nguồn của số liệu lần này: Nhatot.com (tin được nhập từ trang đó) · GoPlus (tin đăng của đối tác chính thức của eno.vn) · tin do thành viên eno.vn đăng. Số liệu luôn được gộp chung, không bao giờ tách theo nguồn.'
      : 'Sources in this snapshot: Nhatot.com (listings imported from that site) · GoPlus (an official eno.vn partner\'s own listings) · listings posted by eno.vn members. The figures are always pooled and never broken down by source.')
  })

  it.each(['en', 'vi'] as const)('%s: a partner with no stored name is still named a partner, never members', (lang) => {
    const nameless: RentIndex = { ...index, sources: [{ kind: 'partner', name: '' }] }
    const line = sourceLine(html(lang, <Methodology index={nameless} locale={locale(lang)} snapshot="20 October 2026" />))
    expect(line).toBe(lang === 'vi'
      ? 'Nguồn của số liệu lần này: tin đăng của đối tác chính thức của eno.vn. Số liệu luôn được gộp chung, không bao giờ tách theo nguồn.'
      : 'Sources in this snapshot: an official eno.vn partner\'s own listings. The figures are always pooled and never broken down by source.')
  })

  it('names no source the snapshot does not hold — the old five-portal sentence is gone', () => {
    const one: RentIndex = { ...index, sources: [{ kind: 'partner', name: 'GoPlus' }] }
    for (const lang of ['en', 'vi'] as const) {
      const line = sourceLine(html(lang, <Methodology index={one} locale={locale(lang)} snapshot="20 October 2026" />))!
      expect(line).toContain('GoPlus')
      expect(line).not.toMatch(/batdongsan|nhatot|muaban|rever|honeycomb|thành viên|members/i)
    }
    const text = html('en', <Methodology index={index} locale="en" snapshot="20 October 2026" />).textContent!
    expect(text).not.toContain('Compiled from public listings on Batdongsan, Nhatot, Muaban, Rever, Honeycomb')
  })

  it.each(['en', 'vi'] as const)('%s: with no snapshot, or nothing counted, it names no source and still says the figures are pooled', (lang) => {
    for (const idx of [null, { ...index, sources: [] }]) {
      const el = html(lang, <Methodology index={idx} locale={locale(lang)} snapshot={null} />)
      expect(sourceLine(el)).toBeNull()
      expect(el.textContent).toContain(lang === 'vi' ? 'Số liệu luôn được gộp chung, không bao giờ tách theo nguồn.' : 'The figures are always pooled and never broken down by source.')
    }
  })

  /**
   * ⛔ EACH SOURCE'S SHARE, ITS OWN LINE AFTER THE NAMES (owner, 2026-12-18: "disclose, don't cap"): the names line keeps
   * its words (the teacher index's freeze takes it off the page), and the shares are of the counted listings, largest first.
   */
  const shareLine = (el: Element) =>
    [...el.querySelectorAll('p')].find((p) => /share of the listings|Tỷ lệ tin của từng nguồn/.test(p.textContent!))?.textContent ?? null
  const shared: RentIndex = {
    ...index,
    used: 5_160,
    sourceShares: [
      { source: { kind: 'partner', name: 'GoPlus' }, n: 4_162 }, { source: { kind: 'partner', name: 'Housing Saigon' }, n: 511 },
      { source: { kind: 'import', name: 'Nhatot.com' }, n: 478 }, { source: { kind: 'members' }, n: 9 },
    ],
  }

  it.each(['en', 'vi'] as const)('%s: prints each source\'s share of the counted listings after the names line, which keeps its words', (lang) => {
    const el = html(lang, <Methodology index={shared} locale={locale(lang)} snapshot="18 December 2026" />)
    expect(shareLine(el)).toBe(lang === 'vi'
      ? 'Tỷ lệ tin của từng nguồn trong số liệu lần này: GoPlus 81% · Housing Saigon 10% · Nhatot.com 9% · thành viên eno.vn dưới 1%.'
      : 'Each source\'s share of the listings in this snapshot: GoPlus 81% · Housing Saigon 10% · Nhatot.com 9% · eno.vn members under 1%.')
    expect(sourceLine(el)).toBe(sourceLine(html(lang, <Methodology index={index} locale={locale(lang)} snapshot="18 December 2026" />)))
    expect(sourceLine(el)).not.toMatch(/%/)
    // Right after the names, in the same paragraph run.
    const ps = [...el.querySelectorAll('p')].map((p) => p.textContent ?? '')
    expect(ps.indexOf(shareLine(el)!)).toBe(ps.indexOf(sourceLine(el)!) + 1)
    expect(ps.indexOf(sourceLine(el)!)).toBeGreaterThanOrEqual(0)
  })

  it.each(['en', 'vi'] as const)('%s: no share line without a snapshot, without shares (one cached before them) or with nothing counted', (lang) => {
    for (const idx of [null, index, { ...shared, used: 0 }, { ...shared, sourceShares: [] }]) {
      expect(shareLine(html(lang, <Methodology index={idx} locale={locale(lang)} snapshot={null} />))).toBeNull()
    }
  })

  it.each(['en', 'vi'] as const)('%s: a partner with no stored name is named by its kind beside its share', (lang) => {
    const el = html(lang, <Methodology index={{ ...shared, used: 4, sourceShares: [{ source: { kind: 'partner', name: '' }, n: 4 }] }} locale={locale(lang)} snapshot={null} />)
    expect(shareLine(el)).toContain(lang === 'vi' ? 'đối tác chính thức của eno.vn 100%' : 'an official eno.vn partner 100%')
  })

  /**
   * ⛔ DECEMBER'S MIX, DATED (owner, 2026-12-18): what the 18 December rows showed — GoPlus 81% of the counted listings,
   * which figures follow it — and that the method did not change. Last of the dated lines.
   */
  it.each(['en', 'vi'] as const)('%s: dates December 2026\'s mix in one line, after the November one, and says the method is unchanged', (lang) => {
    const items = [...html(lang, <Methodology index={index} locale={locale(lang)} snapshot="18 December 2026" />).querySelectorAll('li')]
      .map((li) => li.textContent!)
    const nov = items.findIndex((t) => t.startsWith(lang === 'vi' ? 'Từ ngày 18 đến 25/11/2026' : 'Between 18 and 25 November 2026'))
    expect(nov).toBeGreaterThan(0)
    // History in the past tense, dated with its year; it points at no other line (the share line is not always there), names
    // no rule as unchanged beyond its own dates, and makes no price claim about the partner (opus, gate review).
    expect(items[nov + 1]).toBe(lang === 'vi'
      ? 'Trong tháng 12/2026, phần lớn tin trong chỉ số đến từ một đối tác: GoPlus tăng từ vài trăm tin trong tháng 11 lên 81% số tin được tính ngày 18/12/2026, chủ yếu là studio và căn hộ 1 phòng ngủ. Vào ngày đó, GoPlus có gần như toàn bộ tin studio và khoảng hai phần ba tin 1 phòng ngủ, nên số liệu toàn thành phố của căn hộ chung, studio và 1 phòng ngủ, cùng số liệu studio của từng quận, chủ yếu phản ánh tin của GoPlus; số liệu 2 phòng ngủ, từ 3 phòng ngủ và nhà nguyên căn ít phụ thuộc vào nguồn này hơn nhiều. Ngoài quy tắc ngày 1/12 ở trên và việc ngừng nhập tin từ GoPlus ngày 16/12, không có quy tắc nào thay đổi cho đến ngày 18/12/2026.'
      : 'In December 2026 most listings in the index came from one partner: GoPlus grew from a few hundred listings in November to 81% of the listings counted on 18 December 2026, mostly studios and one-bedroom flats. That day it had almost every studio and about two thirds of the 1-bedroom listings, so the city-wide figures for all apartments, studios and 1 bedroom, and each district\'s studio figure, mostly reflected its listings; the figures for 2 bedrooms, 3 or more bedrooms and houses depended much less on it. Apart from the 1 December rule above and the end of GoPlus imports on 16 December, no rule changed up to 18 December 2026.')
    // The import is off since 16 December 2026: the page may not say a 14-day rule still applies (2027-01-01).
    expect(items[nov + 2]).toBe(lang === 'vi'
      ? 'Ngày 16/12/2026, eno.vn ngừng nhập tin từ GoPlus, nên tin của GoPlus trong các số liệu sau đó giữ nguyên như ngày 16/12 hoặc trước đó, và một số căn có thể đã được thuê.'
      : 'eno.vn stopped importing from GoPlus on 16 December 2026, so GoPlus listings in later figures are as they stood that day or earlier, and some of those homes may already be rented.')
    expect(items[nov]).not.toMatch(/counts only while|chỉ được tính khi/)
    // The method did not move: still the same rules version, printed from the constant.
    expect(items.join(' ')).toContain(`${lang === 'vi' ? 'Quy tắc phiên bản' : 'Rules version'} ${RENT_INDEX_RULES_VERSION}.`)
  })

  it.each(['en', 'vi'] as const)('%s: states the 16 and 20 October 2026 source changes in one line, beside the version', (lang) => {
    const items = [...html(lang, <Methodology index={index} locale={locale(lang)} snapshot="20 October 2026" />).querySelectorAll('li')]
      .map((li) => li.textContent!)
    const at = items.findIndex((t) => t.startsWith(lang === 'vi' ? 'Ngày 16/10/2026' : 'On 16 October 2026'))
    expect(at).toBeGreaterThan(0)
    expect(items[at - 1]).toContain(`${lang === 'vi' ? 'Quy tắc phiên bản' : 'Rules version'} ${RENT_INDEX_RULES_VERSION}.`)
    expect(items[at]).toContain(lang === 'vi'
      ? 'Số liệu trước mỗi mốc này không so sánh được với số liệu sau đó.'
      : 'Figures from before either date are not comparable with later ones.')
    // It names the storefronts as the code pins them: the four that stopped on 16 October, Nhatot.com (filtered that day,
    // gone on 20 October) and GoPlus (added on 20 October).
    for (const name of ['Batdongsan.com.vn', 'Muaban.net', 'Rever.vn', 'Honeycomb House', 'Nhatot.com', 'GoPlus']) expect(items[at]).toContain(name)
    // Word for word: WHAT happened is the claim — eno.vn STOPPED importing four sites and DROPPED Nhatot.com's company
    // ads. A flipped verb ("started importing") kept every name and the closing sentence, and passed (verify pass).
    expect(items[at]).toBe(lang === 'vi'
      ? 'Ngày 16/10/2026, nguồn dữ liệu đã thay đổi: eno.vn ngừng nhập tin từ Batdongsan.com.vn, Muaban.net, Rever.vn và Honeycomb House, đồng thời bỏ các tin trên Nhatot.com được đánh dấu là tin của doanh nghiệp. Ngày 20/10/2026, nguồn lại thay đổi: eno.vn ngừng đăng tin từ Nhatot.com và bổ sung tin đăng của GoPlus. Số liệu trước mỗi mốc này không so sánh được với số liệu sau đó.'
      : 'On 16 October 2026 the sources changed: eno.vn stopped importing listings from Batdongsan.com.vn, Muaban.net, Rever.vn and Honeycomb House, and dropped Nhatot.com listings flagged as company ads. On 20 October 2026 they changed again: eno.vn stopped listing homes from Nhatot.com and added GoPlus\'s own listings. Figures from before either date are not comparable with later ones.')
  })
})

/**
 * ⛔ RULES v5 (2026-10-21): a studio or duplex room is its own band, Studio — shown first wherever the bands are, defined
 * in the method in both languages, and dated in one line after the 16 and 20 October source changes.
 */
describe('rules v5: the Studio band on the page', () => {
  it.each(['en', 'vi'] as const)('%s: the city-wide band row has four figures, Studio first, on a four-up ruled band', (lang) => {
    const el = html(lang, <Headline index={index} locale={locale(lang)} />)
    const row = [...el.querySelectorAll('div.grid')].at(-1)!
    expect(row.className).toContain('md:grid-cols-4')
    const figures = [...row.children]
    expect(figures).toHaveLength(4)
    expect(figures.map((f) => f.querySelector('p')!.textContent)).toEqual(
      lang === 'vi' ? ['Studio', '1 phòng ngủ', '2 phòng ngủ', 'Từ 3 phòng ngủ'] : ['Studio', '1 bedroom', '2 bedrooms', '3 or more bedrooms'],
    )
    expect(figures[0].textContent).toContain(formatMoneyFull(4_400_000, '₫', locale(lang)))
    expect(figures[0].textContent).toContain(lang === 'vi' ? '2.377' : '2,377')
    // ⚠️ THE MEASURED SIZE STEP-DOWN (`Figure`'s `four`): with the type row's sizes 12 band figures wrapped or overflowed at
    // 768px, so each band figure's median steps down from md and is full size again at xl, on a tighter gutter. Without
    // this a refactor that drops `four` keeps four columns and passes everything else. Under the floor the figure is words
    // since 2026-11-06 (a 30px dash read as a loading bar), at 14px since 2026-11-07 (a 16px dash lost the t33 blind round to
    // the words), so there is no step-down to make.
    let medians = 0
    for (const f of figures) {
      expect(f.className).toContain('md:px-4')
      const ps = f.querySelectorAll('p')
      const value = ps[1]
      // A median has digits in either language; the words under the floor have none.
      if (!/\d/.test(value.textContent ?? '')) expect(value.className).toContain('text-sm')
      else { medians++; expect(value.className).toContain('md:text-xl md:max-xl:tracking-normal lg:text-2xl xl:text-t-figure') }
      // Every count at its figure's foot, so the band's counts are level (2026-11-07 audit).
      expect(ps[ps.length - 1].className).toContain('md:mt-auto')
    }
    expect(medians).toBeGreaterThan(0)
    // The type row above keeps its three columns and its sizes.
    const typeRow = [...el.querySelectorAll('div.grid')][0]
    expect(typeRow.className).toContain('md:grid-cols-3')
    for (const f of typeRow.children) {
      const value = f.querySelectorAll('p')[1]
      expect(value.className).toContain(/\d/.test(value.textContent ?? '') ? 'md:text-2xl md:max-lg:tracking-normal lg:text-t-figure' : 'text-sm')
    }
  })

  it.each(['en', 'vi'] as const)('%s: the bedroom table has a Studio column first, and keeps a district whose only banded flats are studios', (lang) => {
    const studiosOnly: RentIndex = { ...index, districts: [district('d12', 'Quận 12', 'District 12', bands({ studio: pub(862, 4_200_000) }))] }
    const el = html(lang, <BedroomTable index={studiosOnly} lang={lang} locale={locale(lang)} />)
    // The band headers (the first, "District", is a <Tr> this harness leaves in English).
    expect([...el.querySelectorAll('thead th')].slice(1).map((th) => th.textContent)).toEqual(
      lang === 'vi' ? ['Studio', '1 phòng ngủ', '2 phòng ngủ', 'Từ 3 phòng ngủ'] : ['Studio', '1 bedroom', '2 bedrooms', '3 or more bedrooms'],
    )
    const cells = [...el.querySelectorAll('tbody td')]
    expect(bandCell(cells, 'studio').textContent).toContain(formatMoneyFull(4_200_000, '₫', locale(lang)))
    expect(bandCell(cells, 'br1').textContent).toContain('—')
    // Below md the four cells sit two by two under the district's name, each labelled.
    const tr = el.querySelector('tbody tr')!
    expect(tr.className).toContain('max-md:grid-cols-2')
    expect(tr.querySelector('th')!.className).toContain('max-md:col-span-2')
    expect(bandCell(cells, 'studio').querySelector('span')!.textContent).toBe('Studio')
  })

  it.each(['en', 'vi'] as const)('%s: the method defines Studio and dates the change in one line, after the source changes', (lang) => {
    const items = [...html(lang, <Methodology index={index} locale={locale(lang)} snapshot="21 October 2026" />).querySelectorAll('li')]
      .map((li) => li.textContent!)
    const bandsLine = items.find((t) => t.startsWith(lang === 'vi' ? 'Căn hộ còn được chia' : 'Apartments are also split'))!
    expect(bandsLine).toContain(lang === 'vi'
      ? 'Căn hộ còn được chia thành studio và theo số phòng ngủ: 1, 2, và từ 3 trở lên. Số liệu căn hộ chung vẫn gồm mọi căn hộ. Studio là căn hộ được đăng với loại Studio hoặc Duplex và 1 phòng ngủ, hoặc chọn Studio ở mục số phòng ngủ.'
      : 'Apartments are also split into studios and by bedrooms: 1, 2, and 3 or more. The all-apartment figures still include every apartment. A studio is an apartment listed as Studio or Duplex with 1 bedroom, or with Studio as its number of bedrooms.')
    const sources = items.findIndex((t) => t.startsWith(lang === 'vi' ? 'Ngày 16/10/2026' : 'On 16 October 2026'))
    // Word for word: the date, the band, what it counted as until then, and that only the 1-bedroom figures break.
    expect(items[sources + 1]).toBe(lang === 'vi'
      ? 'Từ ngày 21/10/2026, căn hộ studio hoặc duplex được tách thành nhóm riêng (Studio); trước đó, những căn này nếu được đăng 1 phòng ngủ thì được tính vào nhóm 1 phòng ngủ, nên số liệu 1 phòng ngủ trước ngày này không so sánh được với số liệu sau đó.'
      : 'From 21 October 2026 a studio or duplex room is its own band (Studio); until then one listed with 1 bedroom counted in the 1-bedroom band, so 1-bedroom figures from before that date are not comparable with later ones.')
    // The old "split by bedrooms: 1, 2, and 3 or more" sentence, which a Studio column would contradict, is gone.
    expect(items.join(' ')).not.toContain(lang === 'vi' ? 'Căn hộ còn được chia theo số phòng ngủ' : 'Apartments are also split by bedrooms')
  })
})
