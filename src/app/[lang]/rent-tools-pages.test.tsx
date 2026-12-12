// @vitest-environment jsdom
import * as React from 'react'
import { fitsTitle } from '@/lib/meta-description'
import { readFileSync } from 'node:fs'
import type { Metadata } from 'next'
import { renderToString } from 'react-dom/server'
import ts from 'typescript'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { folderLanguages } from '@/test-helpers/folder-languages'
import { VI_OVERRIDES } from '@/generated/vi-overrides'
import { EDITION_BANNED, visibleCodeText } from '@/test/edition-words'
import { RENT_TOOLS, RENT_TOOL_SLUGS, type RentToolSlug } from '@/lib/rent-tools/registry'

/**
 * THE FOUR RENT TOOL PAGES, AS RENDERED (the /hcmc-rent-index page test's harness): the h1, the FAQPage node against the
 * FAQ the page prints, a real <label> for every control, the worked example's figures in each language's grouping, the
 * links to the other tools and to the rent index / rentals in the page's language, and no licensed-services word.
 * The header and the footer are stand-ins; everything else is the real page.
 * ⚠️ `language-context` IS IMPORTED AFTER `vi.resetModules()`, like the pages (the Rent Index page test explains why).
 */
vi.mock('next/navigation', async (orig) => ({ ...(await orig<typeof import('next/navigation')>()), useRouter: () => ({ replace: () => {}, push: () => {}, refresh: () => {} }) }))
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
// /hcmc-rent-check reads the rent index snapshot: a fixed one here (District 7 prints 1-bedroom apartments and rooms).
vi.mock('@/app/[lang]/hcmc-rent-index/load-rent-index', () => {
  // Inside the factory: vi.mock is hoisted above every import, so nothing outside it may be read here.
  const stats = (n: number, p25: number, median: number, p75: number) => ({ n, p25, median, p75, nArea: 0, medianPerM2: null })
  const none = { n: 3, p25: null, median: null, p75: null, nArea: 0, medianPerM2: null }
  return { loadRentIndex: async () => ({
    known: true,
    index: {
      computedAt: '2026-12-08T01:00:00.000Z',
      districts: [{ slug: 'quan-7', name: 'Quận 7', nameEn: 'District 7', partOf: null, total: 60, cells: { apartment: stats(40, 9_000_000, 12_000_000, 16_000_000), house: none, room: stats(12, 3_500_000, 4_200_000, 5_000_000) }, bands: { studio: none, br1: stats(24, 8_040_000, 10_000_000, 12_960_000), br2: none, br3plus: none } }],
    },
  }) }
})

type PageModule = { default: (p: { params: Promise<{ lang: string }> }) => Promise<React.ReactNode>; generateMetadata: (p: { params: Promise<{ lang: string }> }) => Promise<Metadata> }
const pages = {} as Record<RentToolSlug, PageModule>
let LanguageProvider: typeof import('@/context/language-context').LanguageProvider

const load: Record<RentToolSlug, () => Promise<PageModule>> = {
  'rent-affordability-calculator': () => import('./rent-affordability-calculator/page'),
  'move-in-cost-calculator': () => import('./move-in-cost-calculator/page'),
  'rental-cost-comparison': () => import('./rental-cost-comparison/page'),
  'vietnamese-price-converter': () => import('./vietnamese-price-converter/page'),
  'hcmc-rent-check': () => import('./hcmc-rent-check/page'),
}

beforeAll(async () => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.resetModules()
  for (const s of RENT_TOOL_SLUGS) pages[s] = await load[s]()
  ;({ LanguageProvider } = await import('@/context/language-context'))
})
afterAll(() => { vi.unstubAllEnvs() })

async function render(slug: RentToolSlug, lang: 'en' | 'vi') {
  const tree = await pages[slug].default({ params: Promise.resolve({ lang }) })
  const el = document.createElement('div')
  el.innerHTML = renderToString(<LanguageProvider initialLang={lang} initialViDict={VI_OVERRIDES}>{tree}</LanguageProvider>)
  const nodes = [...el.querySelectorAll('script[type="application/ld+json"]')].map((s) => JSON.parse(s.textContent!) as Record<string, unknown>)
  return { el, nodes, text: el.textContent ?? '' }
}
const squash = (t: string | null | undefined) => (t ?? '').replace(/\s+/g, ' ').trim()
const CASES = RENT_TOOL_SLUGS.flatMap((s) => (['en', 'vi'] as const).map((l) => [s, l] as const))

describe('every rent tool page, in both languages', () => {
  it.each(CASES)('%s (%s): one h1, the tool’s name, and the answer before the calculator', async (slug, lang) => {
    const { el } = await render(slug, lang)
    const h1s = el.querySelectorAll('h1')
    expect(h1s).toHaveLength(1)
    expect(squash(h1s[0].textContent)).toBe(RENT_TOOLS[slug].label[lang])
    const intro = h1s[0].nextElementSibling!
    expect(intro.tagName).toBe('P')
    expect(squash(intro.textContent).length).toBeGreaterThan(120)
    expect(intro.compareDocumentPosition(el.querySelector('form')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it.each(CASES)('%s (%s): the FAQPage node is the FAQ the page prints, word for word', async (slug, lang) => {
    const { el, nodes } = await render(slug, lang)
    expect(nodes.map((n) => n['@type'])).toEqual(['FAQPage'])
    const faq = nodes[0] as { mainEntity: { name: string; acceptedAnswer: { text: string } }[] }
    const shown = [...el.querySelector('section[aria-labelledby="faq"]')!.querySelectorAll('h3')].map((q) => ({ name: squash(q.textContent), text: squash(q.nextElementSibling!.textContent) }))
    expect(faq.mainEntity.map((e) => ({ name: e.name, text: e.acceptedAnswer.text }))).toEqual(shown)
    expect(shown.length).toBeGreaterThanOrEqual(3)
    expect(shown.length).toBeLessThanOrEqual(5)
    for (const s of shown) expect(s.text.length, s.name).toBeGreaterThan(40)
  })

  it.each(CASES)('%s (%s): every control has a real <label>, and none relies on a placeholder', async (slug, lang) => {
    const { el } = await render(slug, lang)
    // Base UI's select and radio group keep a hidden form input beside the control a person uses (aria-hidden, out of the tab order):
    // the control itself is named through aria-labelledby (rent-tool-fields.tsx). The hidden inputs are not controls anyone meets.
    const all = [...el.querySelectorAll('input, select, textarea')]
    // Only Base UI's own (its generated id): a real field marked aria-hidden by mistake still needs its label.
    for (const c of all.filter((x) => x.getAttribute('aria-hidden') === 'true')) {
      expect(c.getAttribute('tabindex'), c.outerHTML).toBe('-1')
      expect(c.getAttribute('id') ?? '', c.outerHTML).toMatch(/^base-ui-/)
    }
    const controls = all.filter((x) => x.getAttribute('aria-hidden') !== 'true')
    expect(controls.length).toBeGreaterThan(0)
    // …and the select and radio controls those inputs stand beside are named by a real label.
    for (const c of el.querySelectorAll('[role="combobox"], [role="radiogroup"]')) {
      const by = c.getAttribute('aria-labelledby')
      expect(by, c.outerHTML.slice(0, 120)).toBeTruthy()
      expect(squash(el.querySelector(`#${by}`)?.textContent).length, by!).toBeGreaterThan(2)
    }
    for (const c of controls) {
      const id = c.getAttribute('id')
      expect(id, c.outerHTML).toBeTruthy()
      const label = el.querySelector(`label[for="${id}"]`)
      expect(label, `no <label for="${id}">`).not.toBeNull()
      expect(squash(label!.textContent).length, id!).toBeGreaterThan(2)
      expect(c.hasAttribute('placeholder'), id!).toBe(false)
    }
    const ids = controls.map((c) => c.id)
    expect(new Set(ids).size).toBe(ids.length)
  })

  it.each(CASES)('%s (%s): how it works, a worked example, the JavaScript line; no NaN, no stray placeholder, no services word', async (slug, lang) => {
    const { el, text } = await render(slug, lang)
    expect(el.querySelector('section[aria-labelledby="how"]')).not.toBeNull()
    expect(el.querySelector('section[aria-labelledby="example"]')).not.toBeNull()
    expect(text).toContain(lang === 'vi' ? 'cần bật JavaScript' : 'needs JavaScript')
    expect(text).toContain(lang === 'vi' ? 'không được lưu hay gửi đi' : 'Nothing you type is stored or sent')
    expect(text).not.toMatch(/NaN|Infinity|undefined|\{[a-zA-Z0-9_]+\}/)
    expect(text).not.toMatch(EDITION_BANNED)
  })

  it.each(CASES)('%s (%s): links the other three tools and the right pages, at the page’s own language', async (slug, lang) => {
    const { el } = await render(slug, lang)
    const more = el.querySelector('section[aria-labelledby="more"]')!
    const hrefs = [...more.querySelectorAll('a')].map((a) => a.getAttribute('href'))
    const v = lang === 'vi' ? '/vi' : ''
    for (const other of RENT_TOOL_SLUGS.filter((s) => s !== slug)) expect(hrefs).toContain(`${v}/${other}`)
    expect(hrefs).not.toContain(`${v}/${slug}`)
    expect(hrefs).toContain(`${v}/c/rentals`)
    if (slug !== 'vietnamese-price-converter') expect(hrefs).toContain(`${v}/hcmc-rent-index`)
  })

  it.each(CASES)('%s (%s): the head names this variant’s URL, with reciprocal hreflang', async (slug, lang) => {
    const m = await pages[slug].generateMetadata({ params: Promise.resolve({ lang }) })
    expect(m.alternates).toEqual({
      canonical: lang === 'vi' ? `/vi/${slug}` : `/${slug}`,
      languages: { en: `/${slug}`, 'vi-VN': `/vi/${slug}`, ...folderLanguages(`/${slug}`), 'x-default': `/${slug}` },
    })
    // Within a result's width (serp-width.ts): " | eno.vn" while it fits, the tool's own words when it does not.
    expect(fitsTitle(String(m.title), 70)).toBe(true)
    expect(String(m.description).length).toBeGreaterThanOrEqual(100)
    expect(String(m.description).length).toBeLessThanOrEqual(160)
    expect((m.openGraph as { url?: string }).url).toBe(lang === 'vi' ? `/vi/${slug}` : `/${slug}`)
  })

  it.each(['en', 'vi'] as const)('%s: a rent-check STATE is noindex, with the bare tool of ITS OWN language as canonical and no hreflang set', async (lang) => {
    // `langAlternatesFor` answers null for a noindex page, which used to leave a Vietnamese state pointing at the ENGLISH tool.
    const { rentToolMetadata } = await import('@/components/marketplace/rent-tool-page')
    const { rentCheckRobots } = await import('@/lib/rental-journey')
    const meta = { title: { en: 'Check a rent', vi: 'Kiểm tra giá thuê' }, description: { en: 'd', vi: 'd' } }
    const own = lang === 'vi' ? '/vi/hcmc-rent-check' : '/hcmc-rent-check'
    const state = rentToolMetadata('hcmc-rent-check', lang, meta, rentCheckRobots(new URLSearchParams('district=d1&priceMax=12000000')))
    expect(state.robots).toEqual({ index: false, follow: true })
    expect(state.alternates).toEqual({ canonical: own }) // the canonical only: a noindex page carries no language set
    expect((state.openGraph as { url?: string }).url).toBe(own)
    const bare = rentToolMetadata('hcmc-rent-check', lang, meta, rentCheckRobots(new URLSearchParams('')))
    expect(bare.robots).toBeUndefined()
    expect(bare.alternates?.canonical).toBe(own)
  })

  it.each(RENT_TOOL_SLUGS)('%s: the Vietnamese render is Vietnamese — none of the English FAQ is left in it', async (slug) => {
    const en = await render(slug, 'en')
    const vi = await render(slug, 'vi')
    const qs = [...en.el.querySelectorAll('h3')].map((q) => squash(q.textContent))
    for (const q of qs) expect(vi.text, q).not.toContain(q)
  })

  it.each(RENT_TOOL_SLUGS)('%s: every Vietnamese FAQ answer is its own words, not an English fallback', async (slug) => {
    const answers = async (lang: 'en' | 'vi') => [...(await render(slug, lang)).el.querySelector('section[aria-labelledby="faq"]')!.querySelectorAll('h3 + p')].map((p) => squash(p.textContent))
    const [en, vi] = [await answers('en'), await answers('vi')]
    en.forEach((a, i) => expect(vi[i], a).not.toBe(a))
  })

  /**
   * ⛔ A PAIR WHOSE TWO HALVES NAME DIFFERENT `{placeholders}` PRINTS ITS ENGLISH ON THE VIETNAMESE PAGE: fillTemplate
   * falls back to the English template when the sets differ (src/lib/i18n/placeholders.ts) — which is exactly how one FAQ
   * answer of the converter shipped in English to /vi in the first draft. Every authored pair in these files, as an
   * `{ en, vi }` object or a `tr(en, vi)` / `t(en, vi)` call, is read with the TypeScript parser and compared.
   */
  it('every authored pair in the tool files names the same placeholders in both languages', () => {
    const files = [
      ...RENT_TOOL_SLUGS.flatMap((s) => ['page.tsx', 'copy.ts', 'calculator.tsx'].map((f) => `src/app/[lang]/${s}/${f}`)),
      'src/components/marketplace/rent-tool-page.tsx', 'src/components/marketplace/rent-tool-fields.tsx', 'src/lib/rent-tools/registry.ts',
    ]
    const holes = (t: string) => [...t.matchAll(/\{([A-Za-z_]\w*)\}/g)].map((m) => m[1]).sort().join(',')
    const strOf = (n: ts.Node | undefined) => (n && (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) ? n.text : null)
    let pairs = 0
    const bad: string[] = []
    for (const file of files) {
      const sf = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true, file.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
      const check = (en: string | null, vi: string | null) => {
        if (en == null || vi == null) return
        pairs++
        if (holes(en) !== holes(vi)) bad.push(`${file}: "${en}" / "${vi}"`)
      }
      const visit = (n: ts.Node) => {
        if (ts.isObjectLiteralExpression(n)) {
          const prop = (k: string) => n.properties.find((p): p is ts.PropertyAssignment => ts.isPropertyAssignment(p) && ts.isIdentifier(p.name) && p.name.text === k)?.initializer
          check(strOf(prop('en')), strOf(prop('vi')))
        }
        if (ts.isCallExpression(n) && ts.isIdentifier(n.expression) && ['tr', 't'].includes(n.expression.text)) check(strOf(n.arguments[0]), strOf(n.arguments[1]))
        n.forEachChild(visit)
      }
      visit(sf)
    }
    expect(pairs).toBeGreaterThan(150)
    expect(bad).toEqual([])
  })

  /**
   * ⛔ GATE ROUND 2: "Home A/B/C" were built as `Home ${letter}` at run time, which the string harvest cannot see, so the
   * nine machine-translated languages printed them in English. They are authored pairs now, and in the warm catalogue.
   */
  it('the homes’ names are authored pairs the harvest sees — never built from a template at run time', () => {
    const catalogue = readFileSync('src/generated/ui-strings.ts', 'utf8')
    for (const n of ['Home A', 'Home B', 'Home C', 'Home C (optional)']) expect(catalogue, n).toContain(`"${n}"`)
    for (const f of ['page.tsx', 'calculator.tsx', 'copy.ts']) {
      const src = readFileSync(`src/app/[lang]/rental-cost-comparison/${f}`, 'utf8')
      expect(src, f).not.toMatch(/`(?:Home|Căn) \$\{/)
      expect(src, f).not.toContain("'Home {x}'")
    }
  })

  it.each(CASES)('%s (%s): money fields open the full keyboard (inputmode text), so 15tr and 500k can be typed', async (slug, lang) => {
    const { el } = await render(slug, lang)
    const MONTHS = new Set(['mi-deposit', 'mi-advance', 'rc-months'])
    for (const i of el.querySelectorAll('input:not([aria-hidden="true"])')) if (!MONTHS.has(i.id)) expect(i.getAttribute('inputmode'), i.id).toBe('text')
    for (const i of el.querySelectorAll('input')) expect(i.getAttribute('inputmode'), i.id).not.toBe('tel')
  })

  it('no source file of the four pages names a licensed-services surface', () => {
    for (const s of RENT_TOOL_SLUGS) {
      for (const f of ['page.tsx', 'copy.ts', 'calculator.tsx']) {
        expect(visibleCodeText(`src/app/[lang]/${s}/${f}`), `${s}/${f}`).not.toMatch(EDITION_BANNED)
      }
    }
    expect(visibleCodeText('src/components/marketplace/rent-tool-page.tsx')).not.toMatch(EDITION_BANNED)
    expect(visibleCodeText('src/components/marketplace/rent-tool-fields.tsx')).not.toMatch(EDITION_BANNED)
  })

  it('the services build answers 404 on every tool — they are marketplace pages', async () => {
    vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'services')
    vi.resetModules()
    try {
      for (const s of RENT_TOOL_SLUGS) {
        const services = await load[s]()
        await expect(services.default({ params: Promise.resolve({ lang: 'en' }) }), s).rejects.toThrow('NEXT_HTTP_ERROR_FALLBACK;404')
      }
    } finally {
      vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
    }
  })
})

/** Each page's worked example: the figures the server prints, in each language's grouping. */
const exampleText = async (slug: RentToolSlug, lang: 'en' | 'vi') => squash((await render(slug, lang)).el.querySelector('section[aria-labelledby="example"]')!.textContent)

describe('/rent-affordability-calculator', () => {
  it('the example: 25,000,000 đ pay and 8,500,000 đ rent → 34%, 16,500,000 đ left, between the two marks', async () => {
    const en = await exampleText('rent-affordability-calculator', 'en')
    for (const s of ['25,000,000 đ', '8,500,000 đ', '34%', '16,500,000 đ', '7,500,000 đ', '10,000,000 đ', 'above the 30% mark and within the 40% mark']) expect(en).toContain(s)
    const vi = await exampleText('rent-affordability-calculator', 'vi')
    for (const s of ['25.000.000 đ', '8.500.000 đ', '34%', '16.500.000 đ']) expect(vi).toContain(s)
  })
  it('names 30% and 40% as rules of thumb, never as a Vietnamese standard', async () => {
    const { text } = await render('rent-affordability-calculator', 'en')
    expect(text).toContain('rules of thumb, not a Vietnamese standard or rule')
    expect(text).not.toMatch(/recommended|you should spend|the standard is/i)
    const vi = await render('rent-affordability-calculator', 'vi')
    expect(vi.text).toContain('không phải tiêu chuẩn hay quy định ở Việt Nam')
  })
  it('the copy that types the example’s band agrees with the arithmetic', async () => {
    const { affordability } = await import('@/lib/rent-tools/calc')
    const { EXAMPLE } = await import('./rent-affordability-calculator/copy')
    expect(affordability(EXAMPLE.pay, EXAMPLE.rent).band).toBe('upTo40')
  })
})

describe('/move-in-cost-calculator', () => {
  it('the example: 24 + 12 + 2 + 5 million at signing, then 12 million a month from month 2', async () => {
    const en = await exampleText('move-in-cost-calculator', 'en')
    for (const s of ['24,000,000 đ', '12,000,000 đ', '2,000,000 đ', '5,000,000 đ', '43,000,000 đ', 'Each month from month 2']) expect(en).toContain(s)
    const vi = await exampleText('move-in-cost-calculator', 'vi')
    for (const s of ['24.000.000 đ', '43.000.000 đ', 'từ tháng thứ 2']) expect(vi).toContain(s)
  })
  it('the month counts typed into the copy are the example’s', async () => {
    const { EXAMPLE, INTRO } = await import('./move-in-cost-calculator/copy')
    expect(EXAMPLE.depositMonths).toBe(2)
    expect(EXAMPLE.advanceMonths).toBe(1)
    expect(INTRO.en).toContain('2 months’ deposit, 1 month paid in advance')
    expect(INTRO.vi).toContain('cọc 2 tháng, trả trước 1 tháng')
  })
  it('makes no claim about what is typical, and says to use the contract', async () => {
    const { text } = await render('move-in-cost-calculator', 'en')
    expect(text).not.toMatch(/\btypical(ly)?\b|\bnormally\b|\busually\b|\bstandard\b|\bcommon(ly)?\b/i)
    expect(text).toContain('Use the figures your contract states')
  })
})

describe('/rental-cost-comparison', () => {
  it('the example ranks B, A, C — the lowest rent is the dearest — and keeps the deposit out of the totals', async () => {
    const en = await exampleText('rental-cost-comparison', 'en')
    const { el } = await render('rental-cost-comparison', 'en')
    const ranking = [...el.querySelectorAll('section[aria-labelledby="example"] ol li')].map((li) => squash(li.textContent))
    expect(ranking).toEqual(['Home B · 141,600,000 đ', 'Home A · 144,000,000 đ · 2,400,000 đ more', 'Home C · 150,000,000 đ · 8,400,000 đ more'])
    expect(en).toContain('The deposits are not in these totals')
    const vi = await render('rental-cost-comparison', 'vi')
    expect([...vi.el.querySelectorAll('section[aria-labelledby="example"] ol li')].map((li) => squash(li.textContent))[0]).toBe('Căn B · 141.600.000 đ')
  })
  it('calls the deposit’s return an assumption, not a promise', async () => {
    const { text } = await render('rental-cost-comparison', 'en')
    expect(text).toContain('That is an assumption, not a promise')
    const vi = await render('rental-cost-comparison', 'vi')
    expect(vi.text).toContain('Đây chỉ là giả định, không phải cam kết')
  })
  it('the example table says 12 months because the example is 12 months', async () => {
    const { EXAMPLE } = await import('./rental-cost-comparison/copy')
    expect(EXAMPLE.months).toBe(12)
    expect(readFileSync('src/app/[lang]/rental-cost-comparison/page.tsx', 'utf8')).toContain("'Total over 12 months'")
  })
})

describe('/vietnamese-price-converter', () => {
  it('the examples are the parser’s own readings, refusals included', async () => {
    const en = await exampleText('vietnamese-price-converter', 'en')
    for (const s of ['15,000,000 đ', '1,500,000,000 đ', '800,000 đ', '15,500,000 đ', '2,300,000,000 đ', 'mười lăm triệu năm trăm nghìn đồng', 'hai tỷ ba trăm triệu đồng']) expect(en).toContain(s)
    expect(en).toContain('Two readings: 15,500,000 đ if the digits continue the unit, or 15,050,000 đ if they are the next unit')
    expect(en).toContain('Two readings: 1,500,000,000 đ if the separator groups thousands, or 1,500,000 đ if it is a decimal point')
    const vi = await exampleText('vietnamese-price-converter', 'vi')
    for (const s of ['15.000.000 đ', '1.500.000.000 đ', '15.500.000 đ', 'Có hai cách hiểu: 15.500.000 đ']) expect(vi).toContain(s)
  })
})

describe('/hcmc-rent-check', () => {
  it('prints the snapshot’s figures at the index’s steps, the example cell first, and only the kinds the district prints', async () => {
    const { text } = await render('hcmc-rent-check', 'en')
    expect(squash(text)).toContain('For a 1-bedroom apartment in District 7, the middle half of 24 listings on eno.vn ask 8,000,000 đ to 13,000,000 đ a month, and the median is 10,000,000 đ (8 December 2026)')
    expect(squash(text)).toContain('1 bedroom')
    expect(squash(text)).not.toContain('2 bedrooms') // printed by no district
    const vi = squash((await render('hcmc-rent-check', 'vi')).text)
    expect(vi).toContain('Với căn hộ 1 phòng ngủ ở Quận 7, một nửa ở giữa của 24 tin trên eno.vn chào thuê từ 8.000.000 đ đến 13.000.000 đ mỗi tháng')
  })
  it('a rent is below, within or above the printed range, as the listing page says it', async () => {
    const { rentPosition } = await import('@/lib/rent-check')
    const cell = { low: 8_000_000, median: 10_000_000, high: 13_000_000, n: 24 }
    expect([7_999_999, 8_000_000, 13_000_000, 13_000_001].map((r) => rentPosition(cell, r))).toEqual(['below', 'within', 'within', 'above'])
  })
})


describe('/hcmc-rent-check, review 1 (2026-12-08)', () => {
  it('a kind the district does not print is said, never read against another kind’s figures', async () => {
    vi.resetModules() // one module graph for the provider and the checker
    const { RentChecker } = await import('./hcmc-rent-check/calculator')
    const { LanguageProvider } = await import('@/context/language-context')
    const data = { asOf: '2026-12-08T01:00:00.000Z', districts: [
      { slug: 'a', en: 'A', vi: 'A', cells: { br2: { low: 15_000_000, median: 17_000_000, high: 20_000_000, n: 30 } } },
      { slug: 'b', en: 'B', vi: 'B', cells: { studio: { low: 6_000_000, median: 7_000_000, high: 8_000_000, n: 30 } } },
    ] }
    const html = renderToString(<LanguageProvider initialLang="en" initialViDict={VI_OVERRIDES}><RentChecker data={data} start={{ district: 'b', kind: 'br2' }} /></LanguageProvider>)
    expect(html).toContain('Too few listings of this kind here for a figure')
    expect(html).not.toContain('6,000,000')
  })
})
