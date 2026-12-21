import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, describe, expect, it, vi } from 'vitest'

// A marketplace module: SITE_NAME is read once, at import, from the edition. Set before the imports below run (hoisted),
// and given back after this file so the worker's next file sees its own environment.
vi.hoisted(() => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
})
afterAll(() => { vi.unstubAllEnvs() })
import { fontMetrics, woff2ToSfnt } from '@/lib/sfnt'
import type { RentIndex, Stats } from '@/lib/rent-index'
import {
  CHART_SIZE,
  RENT_CHART_ROWS,
  chartEmbedSnippet,
  chartImageObject,
  chartLang,
  chartPath,
  chartShareImage,
  coffeeChart,
  endLabels,
  COFFEE_CHART_LOTS,
  LABEL_STEP,
  parseChartFile,
  rentChart,
} from './infographics'

const stats = (n: number, median: number | null, p25: number | null = median && median * 0.7, p75: number | null = median && median * 1.4): Stats =>
  ({ n, median, p25, p75, nArea: n, medianPerM2: null })
const district = (slug: string, nameEn: string, name: string, n: number, median: number | null) =>
  ({ slug, name, nameEn, partOf: null as string | null, total: n, cells: { apartment: stats(n, median) }, bands: {} })
const index = (districts: ReturnType<typeof district>[]) =>
  ({ computedAt: '2026-12-08T19:02:16.427Z', cityWide: { apartment: stats(4132, 5_500_000) }, districts }) as unknown as RentIndex

const twenty = Array.from({ length: 20 }, (_, i) => district(`d${i + 1}`, `District ${i + 1}`, `Quận ${i + 1}`, 100 - i * 4, 5_000_000 + i * 1_234_567))

describe('chart paths', () => {
  it('names one picture per page and language; the folder languages read the English one', () => {
    expect(chartPath('hcmc-rent-index', 'en')).toBe('/og/charts/hcmc-rent-index.png')
    expect(chartPath('hcmc-rent-index', 'vi')).toBe('/og/charts/hcmc-rent-index.vi.png')
    expect(chartPath('robusta-coffee-price-vietnam', 'ko')).toBe('/og/charts/robusta-coffee-price-vietnam.png')
    expect(chartLang('zh-hans')).toBe('en')
  })
  it('reads back only its own files', () => {
    expect(parseChartFile('hcmc-rent-index.vi.png')).toEqual({ name: 'hcmc-rent-index', lang: 'vi' })
    expect(parseChartFile('robusta-coffee-price-vietnam.png')).toEqual({ name: 'robusta-coffee-price-vietnam', lang: 'en' })
    for (const bad of ['hcmc-rent-index.ko.png', 'hcmc-rent-index.jpg', 'other.png', '..%2Fhcmc-rent-index.png', 'hcmc-rent-index.png.png'])
      expect(parseChartFile(bad), bad).toBeNull()
  })
})

describe('the rent index chart', () => {
  it('keeps the districts with the most listings, highest median first, as the page rounds them', () => {
    const c = rentChart(index(twenty), 'en')!
    expect(c.rows).toHaveLength(RENT_CHART_ROWS)
    // The 14 with the most listings are d1..d14; d14 has the highest median of those.
    expect(c.rows[0].label).toBe('District 14')
    expect(c.rows.at(-1)!.label).toBe('District 1')
    expect(c.rows.map((r) => r.median)).toEqual([...c.rows.map((r) => r.median)].sort((a, b) => b - a))
    expect(c.rows.every((r) => r.median % 100_000 === 0)).toBe(true)
    expect(c.rows[0].text).toBe('21,000,000 đ')
    expect(c.max).toBe(Math.max(...c.rows.map((r) => r.p75)))
    expect(c.reference?.text).toBe('City-wide 5,500,000 đ')
    expect(c.subtitle).toMatch(/^9 December 2026\. .*The 14 districts with the most listings \(1,036\)\.$/)
    expect(c.asOf).toBe('2026-12-08T19:02:16.427Z')
  })
  it('counts a district inside a shown umbrella once (District 2 inside Thu Duc City)', () => {
    const rows = [district('thu-duc', 'Thu Duc City', 'TP. Thủ Đức', 650, 27_000_000), { ...district('d2', 'District 2 (Thu Duc)', 'Quận 2', 499, 33_000_000), partOf: 'thu-duc' }, district('d1', 'District 1', 'Quận 1', 228, 31_000_000)]
    expect(rentChart(index(rows), 'en')!.subtitle).toContain('listings (878).')
  })
  it('prints a district only where the page prints its median, and no chart with fewer than three', () => {
    const thin = index([district('a', 'A', 'A', 50, 9_000_000), district('b', 'B', 'B', 4, 8_000_000), district('c', 'C', 'C', 40, null), district('d', 'D', 'D', 30, 7_000_000)])
    expect(rentChart(thin, 'en')).toBeNull()
    expect(rentChart(index([...twenty.slice(0, 2), district('b', 'B', 'B', 4, 8_000_000)]), 'en')).toBeNull()
  })
  it('speaks Vietnamese on the Vietnamese picture: district names, đồng grouping and the date', () => {
    const c = rentChart(index(twenty), 'vi')!
    expect(c.rows[0].label).toBe('Quận 14')
    expect(c.rows[0].text).toBe('21.000.000 đ')
    expect(c.title).toBe('Giá thuê căn hộ theo quận')
    expect(c.subtitle).toMatch(/9 tháng 12,? 2026|09\/12\/2026|9 thg 12/) // CLDR 49 (Bun's ICU 79, the server) drops the comma
  })
})

const lot = (id: string, title: string, kind: string, prices: number[]) => ({
  id, title, titleVi: null, kind, price: prices.at(-1)!,
  series: prices.map((price, i) => ({ day: `2026-11-${String(10 + i).padStart(2, '0')}`, price })),
})

describe('the coffee chart', () => {
  it('draws the commercial lots that moved, as the page does, and nothing when none moved', () => {
    const list = { pricedAt: '2026-12-01T00:00:00Z', lots: [
      lot('a', 'Robusta S18 wet polished', 'commercial', [95_000, 96_000]),
      lot('b', 'Robusta defect lot', 'commercial', [60_000, 62_000]),
      lot('c', 'Fine Robusta honey', 'specialty', [180_000, 190_000]),
      lot('d', 'Robusta S16', 'commercial', [90_000, 90_000]),
    ] }
    const c = coffeeChart(list, 'en')!
    expect(c.series.map((s) => s.legend)).toEqual(['1  Robusta S18 wet polished: 96,000 đ'])
    expect([c.lo, c.hi]).toEqual([95_000, 96_000])
    expect(c.subtitle).toContain('as listed on eno.vn')
    expect(c.subtitle).not.toMatch(/Vietnam's price|farm/i)
    expect(coffeeChart({ ...list, lots: [list.lots[3]] }, 'en')).toBeNull()
  })
  it('draws at most ten lots, numbered as the page numbers them, and says how many more there are', () => {
    const many = { pricedAt: '2026-12-01T00:00:00Z', lots: Array.from({ length: 15 }, (_, i) => lot(`l${i}`, `Robusta lot ${i + 1}`, 'commercial', [90_000 + i, 91_000 + i])) }
    const c = coffeeChart(many, 'en')!
    expect(c.series).toHaveLength(10)
    expect(c.series[9].legend).toMatch(/^10  Robusta lot 10:/)
    expect(c.more).toBe('+5 more lots on eno.vn')
    expect(c.alt).toContain('10 of 15 wholesale')
    expect(coffeeChart(many, 'vi')!.alt).toContain('10 trong số 15 lô')
    expect(coffeeChart({ ...many, lots: many.lots.slice(0, 2) }, 'en')!.more).toBeNull()
  })
  it('names a lot by its grade, the part of the seller title before " - "', () => {
    const list = { pricedAt: '2026-12-01T00:00:00Z', lots: [lot('a', 'Robusta S18 Clean 2% Black & Broken - Robusta Coffee Screen 18, Dak Lak', 'commercial', [95_000, 86_000])] }
    expect(coffeeChart(list, 'en')!.series[0].legend).toBe('1  Robusta S18 Clean 2% Black & Broken: 86,000 đ')
  })
  it('tells apart two lots of the same grade by the end of their titles', () => {
    const list = { pricedAt: '2026-12-01T00:00:00Z', lots: [
      lot('a', 'Robusta Clean 25% Black & Broken - Robusta Coffee Screen 16 Dak Lak', 'commercial', [95_000, 58_000]),
      lot('b', 'Robusta Clean 25% Black & Broken - Robusta Coffee Screen 13 Gia Lai', 'commercial', [95_000, 73_000]),
    ] }
    const [one, two] = coffeeChart(list, 'en')!.series.map((s) => s.legend)
    expect(one).not.toBe(two.replace(/^2/, '1').replace('73,000', '58,000'))
    expect(one).toBe('1  Robusta Clean 25… Screen 16 Dak Lak: 58,000 đ')
    expect(two).toMatch(/Gia Lai: 73,000 đ$/)
  })
  it('stacks line-end numbers so none overlap, and keeps the column on the plot', () => {
    // Eleven lots ending within a few đồng of each other on the same day (the live chart, 2026-12-09).
    const series = Array.from({ length: 11 }, (_, i) => ({ n: i + 1, legend: '', points: [{ day: '2026-12-09', price: 86_000 + (i % 3) * 100 }] }))
    const labels = endLabels(series, () => 900, (v) => 300 - (v - 86_000) / 10, 320)
    const tops = labels.map((l) => l.top).sort((a, b) => a - b)
    for (let i = 1; i < tops.length; i++) expect(tops[i] - tops[i - 1]).toBeGreaterThanOrEqual(LABEL_STEP)
    expect(tops.at(-1)! + LABEL_STEP).toBeLessThanOrEqual(320)
    // The cap's sum: ten numbers fit the plot five legend lines and the "more" line leave (route: 372 − 30 − 6 × 22 − 8).
    expect(COFFEE_CHART_LOTS * LABEL_STEP).toBeLessThanOrEqual(372 - 30 - 6 * Math.round(16 * 1.35) - 8)
    expect(tops[0]).toBeGreaterThanOrEqual(0)
  })
  it('drops what the face cannot draw from seller text, and clips a long name before its price', () => {
    const list = { pricedAt: '2026-12-01T00:00:00Z', lots: [lot('a', 'Robusta ☕ S18 grade one, wet polished, export quality, Cư M’gar', 'commercial', [95_000, 96_000])] }
    const c = coffeeChart(list, 'en', (ch) => ch !== '☕')!
    expect(c.series[0].legend).not.toContain('☕')
    expect(c.series[0].legend).toMatch(/…: 96,000 đ$/)
  })
})

describe('what the pages say about the picture', () => {
  const chart = rentChart(index(twenty), 'en')!
  it('describes it under CC BY 4.0 (owner, 2026-12-09): the licence, the page that explains it, credit and creator', () => {
    const node = chartImageObject({ origin: 'https://eno.vn', name: 'hcmc-rent-index', lang: 'en', chart, usageInfo: 'https://eno.vn/hcmc-rent-index#cite' })
    expect(node).toMatchObject({ license: 'https://creativecommons.org/licenses/by/4.0/', acquireLicensePage: 'https://eno.vn/hcmc-rent-index#cite' })
    expect(node).toMatchObject({
      '@type': 'ImageObject',
      contentUrl: 'https://eno.vn/og/charts/hcmc-rent-index.png',
      creator: { '@id': 'https://eno.vn/#organization' },
      creditText: 'eno.vn',
      copyrightNotice: '© 2026 ENO Company Limited',
      usageInfo: 'https://eno.vn/hcmc-rent-index#cite',
      width: 1200,
      height: 630,
    })
    expect(chartImageObject({ origin: 'https://eno.vn', name: 'robusta-coffee-price-vietnam', lang: 'vi', chart })).not.toHaveProperty('usageInfo')
  })
  it('gives the share card its size and words', () => {
    expect(chartShareImage('hcmc-rent-index', 'vi', 'x')).toEqual({ url: '/og/charts/hcmc-rent-index.vi.png', ...CHART_SIZE, alt: 'x' })
  })
  it('embeds the English picture with one credit link, which says eno.vn (decision 9: a brand anchor), and the licence beside it', () => {
    const html = chartEmbedSnippet({ origin: 'https://eno.vn', name: 'hcmc-rent-index', pageUrl: 'https://eno.vn/hcmc-rent-index', alt: 'Chart: "rents"' })
    expect(html.match(/<a /g)).toHaveLength(2)
    expect(html).toContain('<p>Source: <a href="https://eno.vn/hcmc-rent-index">eno.vn</a>, <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a></p>')
    expect(html).toContain('src="https://eno.vn/og/charts/hcmc-rent-index.png"')
    expect(html).toContain('alt="Chart: &quot;rents&quot;"')
    expect(html).not.toMatch(/<a [^>]*>\s*<img/)
  })
})

describe('the face draws every character the charts print', () => {
  const face = (f: string) => fontMetrics(woff2ToSfnt(readFileSync(join(process.cwd(), 'src', 'fonts', f))))
  const faces = [face('open-runde-bold.woff2'), face('open-runde-regular.woff2')]
  it('in English and Vietnamese, with every district name the index knows', async () => {
    const { DISTRICTS } = await import('@/components/marketplace/listings-explorer.constants')
    // Every curated district (rent-index.ts CURATED), so each name the bars can print is checked, not a sample.
    const named = DISTRICTS.filter((d) => d.slug !== 'all').map((d, i) => district(d.slug, d.nameEn, d.name, 50 + i, 6_000_000 + i * 100_000))
    expect(named.length).toBeGreaterThan(RENT_CHART_ROWS)
    const texts: string[] = []
    for (const lang of ['en', 'vi']) {
      const r = rentChart(index(named), lang)!
      texts.push(r.eyebrow, r.title, r.subtitle, r.source, r.reference!.text, ...r.rows.flatMap((x) => [x.label, x.text]))
      texts.push(...named.flatMap((d) => [d.name, d.nameEn]))
      const c = coffeeChart({ pricedAt: '2026-12-01T00:00:00Z', lots: [lot('a', 'Robusta S18', 'commercial', [95_000, 96_000])] }, lang)!
      texts.push(c.eyebrow, c.title, c.subtitle, c.source, c.loText, c.hiText, c.firstDay, c.lastDay, ...c.series.map((s) => s.legend), 'eno.vn', '…')
    }
    const missing = [...new Set(texts.join(''))].filter((ch) => ch.trim() && faces.some((f) => f.advance(ch) === undefined))
    expect(missing).toEqual([])
  })
})
