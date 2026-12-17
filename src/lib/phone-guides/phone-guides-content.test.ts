import { readdirSync, readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { PHONE_GUIDES } from '@/lib/phone-guides'
import { PHONE_GUIDE_REVIEWS } from '@/lib/phone-guide-reviews'
import { contentDigest } from '@/lib/teach-guides/digest'
import { SKIP_KEYS, swapStrings } from '@/lib/i18n/article-text'
import { allPhoneGuideContent, checkPhoneGuideLedger, PHONE_GUIDE_RAW, phoneGuideContent } from './content'
import { parsePhoneInline, phoneInlineText } from './inline'
import { forEachPhoneInline, forEachPhonePlain, phoneGuideSchema, type PhoneGuideDoc } from './schema'

/**
 * THE PHONE GUIDES' WORDS AS DATA (2026-12-15, step 1 of the phone-guides plan): the folder, the loader, the ledger, the schema and
 * the inline grammar. That the pages render exactly as before was checked once, by rendering all sixteen before and after; what
 * keeps holding is checked here.
 */
const DIR = 'src/content/phone-guides'
const files = readdirSync(DIR).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)).sort()
const sample = (): PhoneGuideDoc => JSON.parse(readFileSync(`${DIR}/vat-refund-phone-vietnam.json`, 'utf8'))

describe('phone guides — the folder and the loader', () => {
  it('every JSON in the folder is loaded, and nothing else', () => {
    expect(Object.keys(PHONE_GUIDE_RAW).sort()).toEqual(files)
    expect(files.length).toBeGreaterThanOrEqual(16)
    expect(allPhoneGuideContent().map((g) => g.slug).sort()).toEqual(files)
  })

  it('each is a registry guide, and its pair has its JSON too (one pair, one shape)', () => {
    for (const slug of files) {
      const e = PHONE_GUIDES.find((g) => g.slug === slug)
      expect(e, slug).toBeDefined()
      expect(files, `${slug}'s pair`).toContain(e!.pair)
    }
  })

  it('phoneGuideContent answers null for a guide that is not data (yet)', () => {
    expect(phoneGuideContent('vat-refund-phone-vietnam')?.h1).toMatch(/VAT refund/)
    expect(phoneGuideContent('no-such-guide')).toBeNull()
  })
})

describe('phone guides — the ledger', () => {
  it('one line per JSON, with its digest, language and pair — and nothing that claims a review', () => {
    expect(() => checkPhoneGuideLedger()).not.toThrow()
    expect(PHONE_GUIDE_REVIEWS.map((l) => l.slug).sort()).toEqual(files)
    for (const l of PHONE_GUIDE_REVIEWS) {
      // ⛔ No `reviewed` date: no person has reviewed the extracted text (see the ledger's header).
      expect(Object.keys(l).sort(), l.slug).toEqual(['lang', 'pair', 'reviewedDigest', 'slug'])
      expect(l.reviewedDigest).toBe(contentDigest(PHONE_GUIDE_RAW[l.slug]))
    }
  })

  it('refuses a JSON changed after its line, a missing line, a stray line and a wrong pair', () => {
    const raws = { ...PHONE_GUIDE_RAW, 'vat-refund-phone-vietnam': { ...sample(), h1: 'Claiming the VAT refund on a phone, edited' } }
    expect(() => checkPhoneGuideLedger(raws)).toThrow(/changed after its ledger line/)
    expect(() => checkPhoneGuideLedger(PHONE_GUIDE_RAW, PHONE_GUIDE_REVIEWS.filter((l) => l.slug !== 'dien-thoai-5g-gia-re'))).toThrow(/has 0 lines/)
    expect(() => checkPhoneGuideLedger(PHONE_GUIDE_RAW, [...PHONE_GUIDE_REVIEWS, { slug: 'a-guide-with-no-json', lang: 'vi', pair: 'iphone-battery-replacement-vietnam', reviewedDigest: '0000000000000000' }])).toThrow(/has no JSON/)
    const wrong = PHONE_GUIDE_REVIEWS.map((l) => (l.slug === 'vat-refund-phone-vietnam' ? { ...l, pair: 'mua-iphone-o-dau-uy-tin' } : l))
    expect(() => checkPhoneGuideLedger(PHONE_GUIDE_RAW, wrong)).toThrow(/disagrees with src\/lib\/phone-guides.ts/)
  })
})

describe('phone guides — the schema', () => {
  const bad = (patch: (g: PhoneGuideDoc) => void) => {
    const g = sample()
    patch(g)
    return phoneGuideSchema.safeParse(g).success
  }

  it('accepts every guide as it is', () => {
    for (const slug of files) expect(phoneGuideSchema.safeParse(PHONE_GUIDE_RAW[slug]).success, slug).toBe(true)
  })

  it('refuses a key it does not know, markup in a plain field, a money token, a reserved or repeated section id, a bad link and a bad source', () => {
    expect(bad(() => {})).toBe(true)
    expect(bad((g) => Object.assign(g, { railAfter: 'who-qualifies' }))).toBe(false) // not words: page code
    expect(bad((g) => (g.intro = `${g.intro} **bold**`))).toBe(false)
    expect(bad((g) => (g.faqs[0].a = `${g.faqs[0].a} [link](/x)`))).toBe(false)
    expect(bad((g) => ((g.sections[0].blocks[0] as { text: string }).text = 'At least {{vnd:2000000}} at one shop.'))).toBe(false)
    expect(bad((g) => (g.sections[1].id = 'sources'))).toBe(false)
    expect(bad((g) => (g.sections[1].id = g.sections[0].id))).toBe(false)
    expect(bad((g) => ((g.sections[0].blocks[0] as { text: string }).text = 'See [eno.vn](https://eno.vn/iphone-18-vietnam).'))).toBe(false)
    expect(bad((g) => ((g.sections[0].blocks[0] as { text: string }).text = 'See [the guide](/Not A Path).'))).toBe(false)
    expect(bad((g) => g.sources!.push({ ...g.sources![0] }))).toBe(false)
    expect(bad((g) => (g.sources![0].url = 'http://example.org/x'))).toBe(false)
    expect(bad((g) => g.sections[0].blocks.push({ type: 'table' } as never))).toBe(false)
  })

  it('keyPoints are optional, three to six, inline', () => {
    expect(bad((g) => (g.keyPoints = ['One **point**.', 'Two, [linked](/iphone-18-vietnam).', 'Three.']))).toBe(true)
    expect(bad((g) => (g.keyPoints = ['One.', 'Two.']))).toBe(false)
    expect(bad((g) => (g.keyPoints = ['One **unclosed.', 'Two.', 'Three.']))).toBe(false)
  })

  it('images: the teach guides\' field and rules (step 3) — by SHA-256 id, a figure after a real section, once, saying what it shows; plain alt and caption', () => {
    const fig = (after: string) => ({ id: 'b'.repeat(64), w: 1600, h: 1200, alt: 'A VAT refund invoice lying beside a passport', after })
    const pics = (g: PhoneGuideDoc) => ({ hero: { id: 'a'.repeat(64), w: 1600, h: 900, alt: '', caption: 'A refund counter.' }, figures: [fig(g.sections[1].id)] })
    expect(bad((g) => (g.images = pics(g)))).toBe(true)
    expect(bad((g) => (g.images = { hero: pics(g).hero }))).toBe(true)
    expect(bad((g) => (g.images = { figures: [fig('nowhere')] }))).toBe(false)
    expect(bad((g) => (g.images = { figures: [fig(g.sections[1].id), { ...fig(g.sections[1].id), id: 'c'.repeat(64) }] }))).toBe(false)
    expect(bad((g) => (g.images = { figures: [{ ...fig(g.sections[1].id), alt: 'A receipt' }] }))).toBe(false)
    expect(bad((g) => (g.images = { hero: { ...pics(g).hero, id: 'https://example.org/x.webp' } }))).toBe(false)
    expect(bad((g) => (g.images = { hero: { ...pics(g).hero, caption: 'See [this](/x)' } }))).toBe(false)
    expect(bad((g) => Object.assign(g, { images: { ...pics(g), credit: 'x' } }))).toBe(false)
    // The alt texts and captions are words a reader sees (the plain walk) and translation sends; the ids and `after` are not.
    const g = sample()
    g.images = pics(g)
    const plain: string[] = []
    forEachPhonePlain(g, (t) => plain.push(t))
    expect(plain).toEqual(expect.arrayContaining(['A refund counter.', 'A VAT refund invoice lying beside a passport']))
    return import('../../../scripts/translate-content.mjs').then(({ leaves }) => {
      const got = leaves(g) as Set<string>
      expect([got.has('A refund counter.'), got.has('A VAT refund invoice lying beside a passport'), got.has('a'.repeat(64)), got.has(g.sections[1].id)]).toEqual([true, true, false, false])
    })
  })

  it('titles, descriptions and intros are within the limits, with room for today\'s longest', () => {
    for (const g of allPhoneGuideContent()) {
      expect(g.title.length, g.slug).toBeLessThanOrEqual(72)
      expect(g.description.length, g.slug).toBeLessThanOrEqual(260)
      expect(g.intro.length, g.slug).toBeLessThanOrEqual(600)
    }
  })
})

describe('phone guides — the inline grammar', () => {
  it('bold, links in and out, and plain text', () => {
    expect(parsePhoneInline('A **bold** word, [a guide](/vat-refund-phone-vietnam) and [Apple](https://checkcoverage.apple.com/).')).toEqual([
      { t: 'text', v: 'A ' },
      { t: 'bold', children: [{ t: 'text', v: 'bold' }] },
      { t: 'text', v: ' word, ' },
      { t: 'link', href: '/vat-refund-phone-vietnam', label: 'a guide', external: false },
      { t: 'text', v: ' and ' },
      { t: 'link', href: 'https://checkcoverage.apple.com/', label: 'Apple', external: true },
      { t: 'text', v: '.' },
    ])
  })

  it('a placeholder in brackets is text ("Settings › [name]"), and a broken link still throws', () => {
    expect(parsePhoneInline('Settings › [name] must show no Apple account')).toEqual([{ t: 'text', v: 'Settings › [name] must show no Apple account' }])
    expect(phoneInlineText('**1. iCloud.** Cài đặt › [tên] phải trống')).toBe('1. iCloud. Cài đặt › [tên] phải trống')
    expect(parsePhoneInline('[plans](/?category=services&subcategory=esim)')).toEqual([{ t: 'link', href: '/?category=services&subcategory=esim', label: 'plans', external: false }])
    expect(() => parsePhoneInline('[plans](/?category=tickets-travel&subcategory=visa-runs)')).toThrow(/bad internal href/)
    expect(() => parsePhoneInline('[plans](/?category=services&subcategory=esim&x=1)')).toThrow(/bad internal href/)
    expect(() => parsePhoneInline('[plans](/x?category=services&subcategory=esim)')).toThrow(/bad internal href/)
    expect(() => parsePhoneInline('see [the guide] (/vat-refund-phone-vietnam)')).toThrow(/neither a \[text\]\(href\) link nor a plain placeholder/)
    expect(() => parsePhoneInline('see [**x**]')).toThrow()
    expect(() => parsePhoneInline('a [ with no close')).toThrow(/no "\]"/)
    expect(() => parsePhoneInline('a stray ] here')).toThrow(/stray/)
    expect(() => parsePhoneInline('**unclosed')).toThrow(/unclosed/)
    expect(() => parsePhoneInline('**a [link](/x)**')).toThrow(/inside \*\*bold\*\*/)
    expect(() => parsePhoneInline('{{vnd:2000000}}')).toThrow(/token/)
  })

  it('a bold run keeps its edge space, as the page had it ("and in** Settings › About phone**")', () => {
    expect(parsePhoneInline('in** Settings › About phone**.')).toEqual([
      { t: 'text', v: 'in' },
      { t: 'bold', children: [{ t: 'text', v: ' Settings › About phone' }] },
      { t: 'text', v: '.' },
    ])
  })
})

describe('phone guides — the translation machinery reads the words and only the words', () => {
  it('every reader string is a leaf translate-content.mjs sends; no id, slug, type or source is', async () => {
    const { leaves } = await import('../../../scripts/translate-content.mjs')
    for (const g of allPhoneGuideContent()) {
      const got = leaves(PHONE_GUIDE_RAW[g.slug]) as Set<string>
      const want: string[] = []
      forEachPhonePlain(g, (t) => want.push(t))
      forEachPhoneInline(g, (t) => want.push(t))
      for (const t of want) expect(got.has(t), `${g.slug}: ${t.slice(0, 60)}`).toBe(true)
      for (const s of g.sections) expect(got.has(s.id), `${g.slug}: id ${s.id}`).toBe(false)
      expect(got.has(g.slug)).toBe(false)
      for (const s of g.sources ?? []) expect(got.has(s.name) || got.has(s.url), `${g.slug}: source ${s.url}`).toBe(false)
      expect(SKIP_KEYS.has('sources')).toBe(true)
    }
  })

  it('swapStrings swaps a translated sentence and leaves the rest of the document as it was', () => {
    const g = sample()
    const h1 = g.h1
    const swapped = swapStrings(g, { [h1]: 'Hoàn thuế VAT (bản dịch)' })
    expect(swapped.h1).toBe('Hoàn thuế VAT (bản dịch)')
    expect(swapped.sections).toEqual(g.sections)
    expect(swapped.sources).toEqual(g.sources)
  })
})
