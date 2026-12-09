import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { FAQS, faqPageJsonLd } from './faq'
import { coffeePriceMeta } from './meta'
import type { CoffeePriceList } from './load-coffee-prices'

/** The source without its comments: the rules below are about what renders, and the comments name what is forbidden. */
const code = (f: string) =>
  readFileSync(join(__dirname, f), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|[^:])\/\/.*$/gm, '$1')
const PAGE = code('page.tsx')
const SECTIONS = code('coffee-price-sections.tsx')

describe('/robusta-coffee-price-vietnam', () => {
  it('renders every FAQ pair as a literal <Bilingual> (the JSON-LD and the page say the same thing)', () => {
    // Built from parts: a literal `<Bilingual en="…"` in this file would be harvested into ui-strings by gen-ui-strings.mjs.
    const pair = (en: string, vi: string) => ['<Bilingual', 'en=' + JSON.stringify(en), 'vi=' + JSON.stringify(vi), '/>'].join(' ')
    for (const f of FAQS) {
      expect(PAGE, f.q).toContain(pair(f.q, f.qVi))
      expect(PAGE, f.a).toContain(pair(f.a, f.aVi))
    }
    expect((faqPageJsonLd('vi').mainEntity as { name: string }[])[0].name).toBe(FAQS[0].qVi)
  })

  it('⛔ claims no farm-direct origin and no market benchmark (owner 2026-11-30); the data is CC BY 4.0 (owner 2026-12-09)', () => {
    for (const src of [PAGE, SECTIONS, JSON.stringify(FAQS)]) expect(src).not.toMatch(/direct from (the )?farm|farm[- ]direct|trực tiếp từ (nông trại|vườn)/i)
    expect(PAGE).toContain('license: DATA_LICENCE_URL,')
    expect(PAGE).toContain('sourced in Cư M’gar, Đắk Lắk')
  })

  it('offers "Cite this data" with the chart (owner 2026-12-09), only with lots, and the Dataset points at it', () => {
    expect(PAGE).toMatch(/\{cite && <CiteBox url=\{URL_\} htmlSnippet=\{cite\.htmlSnippet\} citation=\{cite\.citation\} chart=\{cite\.chart\} \/>\}/)
    expect(PAGE).toMatch(/const cite = list\?\.lots\.length/)
    expect(PAGE.match(/usageInfo: `\$\{vi \? `\$\{ORIGIN\}\/vi\$\{PATH\}` : URL_\}#cite`/g)).toHaveLength(2)
    // The snippet's one link is the brand (decision 9), and it is English on both languages.
    expect(PAGE).toContain('(<a href="${URL_}">${SITE_NAME}</a>, ${LICENCE_HTML})')
  })

  it('⛔ prints no USD figure on the server (ND 340/2025)', () => {
    for (const src of [PAGE, SECTIONS]) expect(src).not.toMatch(/USD|\$\{?\s*usd|'\$'/i)
  })

  it('the meta states the commercial range per kg and per bag, and says "listed on", never the Vietnam price', () => {
    const list: CoffeePriceList = {
      pricedAt: '2026-11-21T02:06:46.806Z',
      lastChangeAt: null,
      readAt: '2026-11-30T03:00:00.000Z',
      lots: [
        { id: 'a', title: 'S13', titleVi: null, sellerName: 'eno Trading', kind: 'commercial', price: 106_000, perBag: 6_360_000, perTonne: 106_000_000, series: [] },
        { id: 'b', title: 'S18', titleVi: null, sellerName: 'eno Trading', kind: 'commercial', price: 114_000, perBag: 6_840_000, perTonne: 114_000_000, series: [] },
        { id: 'c', title: 'Anaerobic', titleVi: null, sellerName: 'eno Trading', kind: 'specialty', price: 287_000, perBag: 17_220_000, perTonne: 287_000_000, series: [] },
      ],
    }
    const en = coffeePriceMeta(list, 'en')
    expect(en.description).toContain("eno Trading's wholesale green Robusta listed on")
    expect(en.description).toMatch(/106,000.*114,000/)
    expect(en.description).not.toContain('287')
    expect(en.title).toMatch(/Green Robusta Coffee Price per kg, Vietnam \(Nov 2026\)/) // dated by the read, not the lots' creation
    expect(en.description).toContain('30 Nov 2026')
    const vi = coffeePriceMeta(list, 'vi')
    expect(vi.title).toMatch(/^Giá cà phê nhân xanh Robusta bán sỉ theo kg, tháng 11\/2026/)
    expect(vi.description).toContain('bao 60 kg')
    expect(coffeePriceMeta(null, 'en').description).not.toMatch(/\d{3},\d{3}/)
  })
})
