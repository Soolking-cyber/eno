import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { isReservedHandle } from '@/lib/handle-format'
import { contentDigest } from '@/lib/teach-guides/digest'
import { moneyText, parseInline } from '@/lib/teach-guides/inline'
import { teachGuideSchema } from '@/lib/teach-guides/schema'
import { pinnedPair, pinnedRoute, pinnedVariant } from '@/lib/lang-pinned'
import { EDITION_BANNED } from '@/test/edition-words'
import { GUIDE_CONTENT } from './content.generated'
import { editionSlug } from './content'
import { bannedWordIn, blankException, GUIDE_BANNED, GUIDE_EXCEPTIONS } from './edition'
import { GUIDES, guideDates, guidePath, isGuideLive, liveGuides, type GuideEntry } from './registry'

const ROOT = process.cwd()
const entry = (extra: Partial<GuideEntry> = {}): GuideEntry => ({ slug: 'a-guide', lang: 'en', published: '2026-11-04', ...extra })
const VN_NOON = new Date('2026-11-04T05:00:00Z')
const content = { 'a-guide': {} }

describe('the general guide library', () => {
  it('needs a person\'s review, its day, and its text in the build', () => {
    expect(isGuideLive(entry(), VN_NOON, content)).toBe(false)
    expect(isGuideLive(entry({ reviewed: '2026-11-04' }), VN_NOON, content)).toBe(true)
    expect(isGuideLive(entry({ reviewed: '2026-11-04', published: '2026-11-05' }), VN_NOON, content)).toBe(false)
    expect(isGuideLive(entry({ reviewed: '2026-11-05' }), VN_NOON, content)).toBe(false)
    expect(isGuideLive(entry({ reviewed: '2026-11-04', slug: 'no-text' }), VN_NOON, content)).toBe(false)
  })

  it('has one address per language, and dates a guide by the day it went live', () => {
    expect(guidePath(entry())).toBe('/guides/a-guide')
    expect(guidePath(entry({ lang: 'vi' }))).toBe('/huong-dan/a-guide')
    expect(guideDates(entry({ published: '2026-11-04', reviewed: '2026-11-06' })).published).toBe('2026-11-06')
    expect(guideDates(entry({ reviewed: '2026-11-04', updated: '2026-11-20' })).updated).toBe('2026-11-20')
    expect(guideDates(entry({ updated: '2026-11-05', reviewed: '2026-11-10' })), 'edited before it went live').toEqual({ published: '2026-11-10' })
  })

  it('the address pins the language for everyone, and nothing else is caught by it', () => {
    expect(pinnedRoute('/guides/a-guide')).toEqual({ variant: 'en', internalPath: '/guides/a-guide' })
    expect(pinnedRoute('/huong-dan/thue-xe-dien')).toEqual({ variant: 'vi', internalPath: '/huong-dan/thue-xe-dien' })
    expect(pinnedVariant('/guides'), 'the list of them').toBe('en')
    expect(pinnedVariant('/huong-dan'), 'the list of them').toBe('vi')
    for (const other of ['/guides/', '/huong-dan/', '/guides/a/b', '/guides/A', '/guides/a_b', '/guide/x', '/guides/%2e%2e']) expect(pinnedVariant(other), other).toBeNull()
    expect(pinnedPair('/guides/a-guide'), 'pinned by its address, so no entry in the fixed list to read').toBeNull()
  })

  it('no shop can take its address', () => {
    for (const h of ['guides', 'huong-dan', 'huongdan', 'huong_dan']) expect(isReservedHandle(h), h).toBe(true)
  })

  it('registry and content are one to one, and content.generated.ts matches the directory (bun scripts/gen-guides.mjs)', () => {
    const dir = readdirSync(join(ROOT, 'src/content/guides')).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)).sort()
    expect(Object.keys(GUIDE_CONTENT).sort()).toEqual(dir)
    expect(GUIDES.map((e) => e.slug).sort()).toEqual(dir)
  })

  it('the rule enforced at build time is the edition rule itself, and catches Vietnamese', () => {
    expect(GUIDE_BANNED.source).toBe(EDITION_BANNED.source)
    expect(GUIDE_BANNED.flags).toBe(EDITION_BANNED.flags)
    for (const w of ['visa', 'e-visa', 'thị thực', 'thẻ tạm trú', 'nhập cảnh', 'PayPal']) expect(bannedWordIn(`Một câu có ${w} ở đây`), w).not.toBeNull()
    // A tenant's registration may be said since 2026-12-25 (owner); the card may not.
    for (const w of ['đăng ký tạm trú', 'khai báo tạm trú', 'gia hạn đăng ký tạm trú', 'temporary residence registration', 'temporary-residence-registration-renters-vietnam']) expect(bannedWordIn(w), w).toBeNull()
    for (const w of ['temporary residence card', 'temporary-residence-card', 'the TRC', 'residence permit', 'giấy phép tạm trú', 'dịch vụ gia hạn tạm trú', 'temporary residence extension', 'extend your temporary residence']) expect(bannedWordIn(w), w).not.toBeNull()
  })

  it('it reads what a reader would see, however the file spells it', () => {
    expect(bannedWordIn({ a: ['fine', { b: 'first line\nvisa on the second' }] }), 'after a newline').toBe('visa')
    expect(bannedWordIn('**vi**sa and Pay**Pal**'), 'split by bold').toBe('visa')
    expect(bannedWordIn('thị thực'.normalize('NFD')), 'decomposed Vietnamese').toBe('thị thực')
    expect(bannedWordIn('Pay[Pal](https://example.com) here'), 'split by a link').toMatch(/paypal/i)
    expect(bannedWordIn('vi\u00adsa'), 'split by a soft hyphen').toBe('visa')
    expect(bannedWordIn('see [the office](https://example.com/visa)'), 'in an address').toBe('visa')
    for (const hidden of ['/residence-card', 'residence-**card**', 'entry_permit']) expect(bannedWordIn(hidden), hidden).not.toBeNull()
    expect(bannedWordIn('https://eno.vn/huong-dan/thue-xe-dien-vinfast-tphcm')).toBeNull()
    expect(bannedWordIn('vi\u2063sa'), 'any character nobody sees').toBe('visa')
    // One of these wrongly caught would fail the build.
    for (const fine of ['hành vi sai trái', 'hành vi sa thải', 'di truyền', 'xác định cư dân', 'thue-kho-luu-tru', 'thue-xe-may-sai-gon-kinh-nghiem', 'kho lưu trữ', 'tuyen-giao-vien-nuoc-ngoai', 'cho-nguoi-nuoc-ngoai-thue-nha-tphcm']) expect(bannedWordIn(fine), fine).toBeNull()
    expect(bannedWordIn({ a: 'renting a motorbike in Ho Chi Minh City' })).toBeNull()
  })

  it('the edition rule holds over every guide and registry value', () => {
    expect(GUIDES.map((e) => e.slug).filter((t) => bannedWordIn(t, editionSlug(t)))).toEqual([])
    for (const slug of Object.keys(GUIDE_CONTENT)) expect(bannedWordIn(JSON.parse(readFileSync(join(ROOT, `src/content/guides/${slug}.json`), 'utf8')), editionSlug(slug)), slug).toBeNull()
  })

  describe('one guide\'s exception (owner, 2026-12-09: the partner\'s name and the TRC), and nothing wider', () => {
    const SLUG = 'evisa-saigon-work-permit-and-trc-ho-chi-minh-city'
    const ALLOWED = ['Evisa Saigon', '[the shop](/evisasaigon)', 'TRC', 'temporary residence card', 'residence card', 'thẻ tạm trú']
    const STILL = ['visa', 'e-visa', 'evisa.gov.vn', 'immigration', 'residence permit', 'giấy phép tạm trú', 'gia hạn tạm trú', 'temporary residence extension', 'PayPal']
    const say = (w: string) => `Một câu có ${w} ở đây`

    it('is this one guide alone', () => {
      expect([...GUIDE_EXCEPTIONS.keys()]).toEqual([SLUG])
      // The table's own keys only: a slug named like an object's built-in property finds no exception either.
      for (const other of ['a-guide', 'constructor', 'evisa-saigon', `${SLUG}-2`]) expect(blankException('Evisa Saigon and a TRC', other), other).toBe('Evisa Saigon and a TRC')
    })

    it('lets that guide name the partner, its shop address and the card, however the file spells them', () => {
      for (const w of ALLOWED) expect(bannedWordIn(say(w), SLUG), w).toBeNull()
      for (const w of ['TRCs', 'Temporary Residence Cards', 'a TRC-holder', 'EVISA SAIGON', 'Thẻ tạm trú', 'thẻ tạm trú'.normalize('NFD'), '**TRC**', '[Evisa Saigon](/evisasaigon)', 'temporary-residence-card', "Evisa Saigon's team", '**Evisa Saigon**', '(Evisa Saigon)', 'Evisa Saigon, then',
        'Evisa Saigon.', 'Evisa Saigonのサービス', '通过Evisa Saigon办理', '「Evisa Saigon」', 'Evisa Saigon은', 'ผ่าน Evisa Saigonได้', 'Evisa Saigon—a licensed agency', '«Evisa Saigon»', '„Evisa Saigon“', '¿Evisa Saigon?', '_Evisa Saigon_', '`Evisa Saigon`', '»Evisa Saigon«', 'Evisa Saigon，次に', 'Evisa Saigonのサービスです。次に', 'ผ่าน Evisa Saigonได้ 2.5']) {
        expect(bannedWordIn(say(w), SLUG), w).toBeNull()
      }
      // A whole guide, as content.ts reads it, and its own address.
      expect(bannedWordIn({ slug: SLUG, h1: 'Evisa Saigon: work permit and TRC in Ho Chi Minh City', faqs: [{ q: 'What is a TRC?', a: 'A temporary residence card (thẻ tạm trú).' }], related: [] }, SLUG)).toBeNull()
      expect(bannedWordIn(SLUG, SLUG)).toBeNull()
      // A Vietnamese twin's own address may end with the name: a slug is read as a string of its own (content.ts), never inside a sentence.
      expect(bannedWordIn('giay-phep-lao-dong-va-the-tam-tru-evisa-saigon', SLUG)).toBeNull()
      // Blanked, not rewritten: a phrase leaves a space, never the replace() offset a pattern without a group would hand over.
      expect(blankException('Một câu có TRC ở đây', SLUG)).toBe('Một câu có   ở đây')
      expect(blankException('[Evisa Saigon](/evisasaigon)', SLUG)).toBe('[ ] ')
    })

    it('still refuses every other banned word inside that guide, beside an allowed one too', () => {
      for (const w of STILL) {
        expect(bannedWordIn(say(w), SLUG), w).not.toBeNull()
        expect(bannedWordIn(`Evisa Saigon and the TRC: ${w}`, SLUG), `${w} beside the allowed phrases`).not.toBeNull()
      }
      expect(bannedWordIn('[Evisa Saigon](https://evisa.gov.vn)', SLUG), 'the government site behind an allowed name').toMatch(/evisa/i)
      expect(bannedWordIn('a residence permit card', SLUG)).toMatch(/residence permit/i)
      expect(bannedWordIn('evisa', SLUG)).toMatch(/evisa/i)
      expect(bannedWordIn('e-visa saigon', SLUG)).not.toBeNull()
      // Narrowed on review (2026-12-09): the name never inside an address, the shop only as a link's target, and only a temporary residence card.
      for (const w of ['[Evisa Saigon](https://evisasaigon.com)', 'see evisasaigon.com', 'https://evisa-saigon.vn', 'Evisa Saigon.com', '/evisasaigon', 'https://eno.vn/evisasaigon', 'a permanent residence card',
        'Write to evisa-saigon@gmail.com', '[map](https://www.google.com/maps/search/?api=1&query=evisa-saigon)', '[x](https://example.com/#evisa-saigon)', 'Evisa Saigon (/evisasaigon) is open',
        '[x](https://example.com/guide-evisa-saigon)', '[map](https://www.google.com/maps/search/?api=1&query=x-evisa-saigon)', 'https://site.com/~evisa-saigon', 'https://site.com/a,evisa_saigon/page',
        'permanent **residence card**', 'permanent-residence card', 'permanent _residence card_', 'https://zalo.me/vn_evisa_saigon', '[x](https://example.com/hcm_evisa-saigon)',
        'Zalo: evisa_saigon', 'Zalo: vn_evisa_saigon', 'evisa-saigon', 'evisa_saigon', '[x](evisa-saigon)', 'evisa-saigon:8080', 'evisa saigon[.]com', 'evisa saigon。vn', 'Evisa Saigonđa.vn', 'Evisa-Saigon office',
        'Evisa Saigon\u200b.vn', 'Evisa Saigon\u00ad.vn', 'Evisa Saigona\u0301.vn', 'Evisa Saigon．vn', 'Evisa Saigon｡vn', 'Evisa Saigon＠gmail.com', 'Evisa Saigon .com', 'Evisa Saigon(.)com', 'Evisa Saigon/vn', 'Evisa Saigon . com', 'Evisa Saigon \u200b.com', 'evisa\nsaigon.com', 'Evisa Saigon-vn',
        'Zalo: evisa\ufeffsaigon', 'Evisa Saigon网.com', 'Evisa Saigonก.com', 'Evisa Saigon.中国', 'Evisa Saigon.\ufeffcom', 'Evisa Saigon) .com',
        'Evisa Saigon\u202e moc.', 'Evisa Saigon \u202emoc.', 'Evisa Saigon \u034f.com', 'Evisa Saigon \ufe0f.com', 'Evisa Saigon网[.]com', 'Evisa Saigon\u3164.com'])
        expect(bannedWordIn(say(w), SLUG), w).not.toBeNull()
      for (const w of ['itinerary', 'overstay', 'border run', 'entry permit', 'exit permit', 'thị thực', 'nhập cảnh']) expect(bannedWordIn(say(w), SLUG), w).not.toBeNull()
    })

    it('every other slug, and no slug, still fails on the partner\'s name and on TRC', () => {
      for (const slug of [undefined, 'a-guide', 'evisa-saigon']) {
        for (const w of ['Evisa Saigon', 'TRC', '/evisasaigon', 'thẻ tạm trú', 'temporary residence card']) expect(bannedWordIn(say(w), slug), `${w} in ${slug}`).not.toBeNull()
      }
      expect(bannedWordIn(SLUG), 'the address, read as any other guide\'s').not.toBeNull()
    })

    it('reaches its Vietnamese twin only through a pair both lines name, in two languages', () => {
      const en: GuideEntry = { slug: SLUG, lang: 'en', published: '2026-12-09', pair: 'evisa-saigon-the-tam-tru' }
      const vi: GuideEntry = { slug: 'evisa-saigon-the-tam-tru', lang: 'vi', published: '2026-12-09', pair: SLUG }
      expect(editionSlug(SLUG, [en, vi])).toBe(SLUG)
      expect(editionSlug(vi.slug, [en, vi])).toBe(SLUG)
      expect(editionSlug(vi.slug, [{ ...en, pair: undefined }, vi]), 'one-way').toBe(vi.slug)
      expect(editionSlug(vi.slug, [en, { ...vi, lang: 'en' }]), 'same language').toBe(vi.slug)
      expect(editionSlug('other-guide', [en, vi, { slug: 'other-guide', lang: 'vi', published: '2026-12-09', pair: 'x' }])).toBe('other-guide')
      expect(editionSlug('not-listed', [en, vi])).toBe('not-listed')
    })
  })

  it('money follows the article\'s language everywhere inline text allows it, and the default stays English', () => {
    expect(moneyText(150000, undefined, 'vi')).toBe('150.000 đ')
    expect(moneyText(150000, 200000, 'vi')).toBe('150.000–200.000 đ')
    expect(moneyText(150000)).toBe('150,000 đ')
    expect(parseInline('**Giá {{vnd:150000}}**', 'vi')).toEqual([{ t: 'bold', children: [{ t: 'text', v: 'Giá ' }, { t: 'money', text: '150.000 đ' }] }])
    expect(parseInline('{{vnd:150000}}')).toEqual([{ t: 'money', text: '150,000 đ' }])
  })

  it('a Vietnamese guide passes the real schema and digest, and prints its money in Vietnamese', () => {
    const para = 'Thuê xe ở đây khá đơn giản, và những bước kiểm tra dưới đây quan trọng hơn việc chọn cửa hàng nào, vì một vết xước không được ghi lại có thể tốn tiền khi trả xe và mất nhiều thời gian để giải quyết với chủ xe sau đó.'
    const doc = {
      slug: 'thue-xe-dien-vinfast-tphcm', title: 'Thuê xe điện VinFast ở TP.HCM: giá và cọc', description: 'Giá thuê xe điện VinFast ở TP.HCM, tiền cọc, giấy tờ cần có và những điều nên kiểm tra trước khi nhận xe để tránh mất tiền khi trả xe.',
      h1: 'Thuê xe điện VinFast ở TP.HCM', eyebrow: 'Đi lại', intro: 'Hầu hết cửa hàng yêu cầu tiền cọc và bản sao giấy tờ. Bài này nói rõ giá, cọc và những điều nên kiểm tra trước khi nhận xe.',
      keyPoints: ['Chụp ảnh mọi vết xước.', 'Giá từ {{vnd:150000}} một ngày.', '**Tiền cọc {{vnd:2000000}}** là phổ biến.'],
      sections: [1, 2, 3, 4].map((i) => ({ id: `phan-${i}`, title: `Phần ${i}`, blocks: [{ type: 'p', text: para }, { type: 'p', text: para }, { type: 'p', text: para }] })),
      faqs: [{ q: 'Có cần bằng lái không?', a: 'Có, bạn cần bằng lái phù hợp với loại xe mà bạn thuê.' }],
      sources: [{ title: 'Luật Trật tự, an toàn giao thông đường bộ', publisher: 'Chính phủ Việt Nam', url: 'https://vanban.chinhphu.vn/x' }],
      related: [], lastChecked: '2026-11-04',
    }
    const parsed = teachGuideSchema.safeParse(doc)
    expect(parsed.success, JSON.stringify(parsed.error?.issues?.slice(0, 3))).toBe(true)
    expect(contentDigest(doc)).toMatch(/^[0-9a-f]{16}$/)
    expect(bannedWordIn(doc)).toBeNull()
    expect(parseInline(doc.keyPoints[1], 'vi')).toContainEqual({ t: 'money', text: '150.000 đ' })
  })

  it('the index lists each guide, so it reaches the standalone build', async () => {
    const { renderIndex } = await import('../../../scripts/gen-guides.mjs')
    const out = renderIndex(['thue-xe', 'rent-a-bike'])
    expect(out).toContain("import g0 from '@/content/guides/thue-xe.json'")
    expect(out).toContain("'rent-a-bike': g1,")
    expect(renderIndex([])).toContain('Record<string, unknown>> = {\n}')
  })

  it('every slug has the shape the address pins, so no guide can escape its language', () => {
    for (const e of GUIDES) expect(pinnedVariant(guidePath(e)), e.slug).toBe(e.lang)
  })

  it('every registry date is a real date, every pair exists and points back, and only live guides are offered', () => {
    for (const e of GUIDES) {
      for (const d of [e.published, e.reviewed, e.updated, e.released]) if (d) expect(new Date(`${d}T00:00:00Z`).toISOString().slice(0, 10), e.slug).toBe(d)
      if (e.pair) {
        const other = GUIDES.find((x) => x.slug === e.pair)
        expect(other?.pair, e.slug).toBe(e.slug)
        expect(other?.lang, e.slug).not.toBe(e.lang)
      }
    }
    expect(liveGuides().every((e) => !!e.reviewed)).toBe(true)
  })
})
