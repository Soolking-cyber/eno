import { describe, expect, it, vi } from 'vitest'
import { SITE_ROBOTS } from '@/lib/site-robots'

/**
 * SEO wave B, V2b (copy sheet CS-3 V2b-1…5, approved by the owner 2026-10-01): the listing page's
 * <title> and share titles follow the `[lang]` variant — `titleVi` when the row has one, the price in
 * Vietnamese grouping, "Đã bán" on a sold page — while the English variant is unchanged.
 */
const row = vi.hoisted(() => ({ current: null as Record<string, unknown> | null }))
vi.mock('./get-listing', () => ({
  getListing: async () => row.current,
  isListingViewable: async () => true,
  listingIsViewable: () => true,
}))
// A teacher listing's profile row (src/lib/teachers/page-row.ts — the ONE row the view renders, cache()d): what the
// <title> line and the search verdict read. `reads` pins that only a teacher listing reads it.
const teacher = vi.hoisted(() => ({ row: null as Record<string, unknown> | null, reads: [] as string[] }))
vi.mock('@/lib/teachers/page-row', () => ({ getTeacherPageRow: async (id: string) => { teacher.reads.push(id); return teacher.row } }))
// The pre-warmed translations (src/lib/translate.ts cachedTranslations): what the <title> reads when the H1 shows a translated
// title. `asked` records each read, so a test can pin that a title the H1 shows as written costs none.
const mt = vi.hoisted(() => ({ map: {} as Record<string, Record<string, string>>, asked: [] as { texts: string[]; langs?: readonly string[] }[] }))
vi.mock('@/lib/translate', async (orig) => ({
  ...(await orig<typeof import('@/lib/translate')>()),
  cachedTranslations: async (texts: string[], opts: { langs?: readonly string[] } = {}) => {
    mt.asked.push({ texts, langs: opts.langs })
    return Object.fromEntries(texts.filter((t) => mt.map[t]).map((t) => [t, mt.map[t]]))
  },
}))
const { generateMetadata } = await import('./page')

const base = {
  id: 'L1', title: 'Sofa 3 seats', titleVi: 'Ghế sofa 3 chỗ', verified: true, status: 'active', price: 12_000_000, currency: '₫',
  images: '[]', description: '', location: 'District 1', listingType: 'item', attributes: '{}', priceUnit: null,
  affiliateUrl: null, subcategorySlug: null, category: { name: 'Furniture', slug: 'furniture-appliances' },
}
const meta = async (lang: string, over: Record<string, unknown> = {}) => {
  row.current = { ...base, ...over }
  return generateMetadata({ params: Promise.resolve({ id: 'L1', lang }) } as never)
}

describe('listing <title> by variant (V2b)', () => {
  it('vi: titleVi and the Vietnamese price, in <title>, og:title and twitter:title', async () => {
    const m = await meta('vi')
    expect(m.title).toMatch(/^Ghế sofa 3 chỗ — 12\.000\.000 đ \| /)
    expect((m.openGraph as { title: string }).title).toBe('Ghế sofa 3 chỗ — 12.000.000 đ')
    expect((m.twitter as { title: string }).title).toBe('Ghế sofa 3 chỗ — 12.000.000 đ')
  })

  it('en: unchanged — the source title and the English price', async () => {
    const m = await meta('en')
    expect(m.title).toMatch(/^Sofa 3 seats — 12,000,000 đ \| /)
    expect((m.openGraph as { title: string }).title).toBe('Sofa 3 seats — 12,000,000 đ')
  })

  it('vi without titleVi (null or empty) keeps the source title', async () => {
    expect((await meta('vi', { titleVi: null })).title).toMatch(/^Sofa 3 seats — 12\.000\.000 đ \| /)
    expect((await meta('vi', { titleVi: '' })).title).toMatch(/^Sofa 3 seats — /)
  })

  it('sold: "Đã bán" on vi, "Sold" on en', async () => {
    expect((await meta('vi', { status: 'sold' })).title).toMatch(/^Ghế sofa 3 chỗ — Đã bán \| /)
    expect((await meta('en', { status: 'sold' })).title).toMatch(/^Sofa 3 seats — Sold \| /)
  })

  it('og:description leads with the same price format as og:title when the seller wrote a body (review)', async () => {
    expect((await meta('vi', { description: 'Good condition' })).openGraph).toMatchObject({ description: expect.stringMatching(/^12\.000\.000 đ · Good condition\. /) })
    expect((await meta('en', { description: 'Good condition' })).openGraph).toMatchObject({ description: expect.stringMatching(/^12,000,000 đ · Good condition\. /) })
  })

  it('a filled description names the price once, in the variant\'s grouping, and og:description does not repeat it (review 2026-11-20)', async () => {
    const vi = await meta('vi', { description: 'Good condition' })
    // Price first since 2026-11-25 (Seobility crawl 7: an importer's units share one long text — 209 duplicate descriptions).
    expect(vi.description).toMatch(/^12\.000\.000 đ · Good condition\. /)
    expect(String(vi.description).match(/12\.000\.000/g)).toHaveLength(1)
    expect(vi.description).not.toMatch(/12,000,000/)
    expect(String(vi.description).length).toBeLessThanOrEqual(155)
    const og = String((vi.openGraph as { description?: string }).description)
    expect(og.match(/12\.000\.000/g)).toHaveLength(1)
    expect(og).not.toMatch(/12,000,000/)
    expect(og.length).toBeLessThanOrEqual(160)
  })

  it('two listings with one long seller text and different prices get different descriptions (Seobility crawl 7)', async () => {
    const body = 'Apartment for rent at Gateway Thao Dien, District 2, Ho Chi Minh City: 1 bedroom, 1 bathroom, 60 m². Features. Accessible · Building staff · Elevator · Gym · Pool · Security'
    const a = (await meta('en', { description: body, price: 13_600_000 })).description
    const b = (await meta('en', { description: body, price: 14_200_000 })).description
    expect(a).not.toBe(b)
    expect(a).toMatch(/^13,600,000 đ/)
  })

  it('no price: just the title', async () => {
    expect((await meta('vi', { price: 0 })).title).toMatch(/^Ghế sofa 3 chỗ \| /)
  })

  it('the description keeps the source title, and names this site, not "eno.vn" (claim 8)', async () => {
    const m = await meta('vi')
    // Since Bing's 2026-11-20 "too short": the composed line, then the site's own line (src/lib/meta-description.ts).
    expect(m.description).toBe('Sofa 3 seats — 12,000,000 đ, Furniture in District 1 on eno.forum. Free classifieds for expats and locals in Vietnam.') // the suite runs as the services edition (vitest.config.ts)
    expect(m.description).not.toMatch(/eno\.vn/)
  })
})

/**
 * ⛔ THE ENGLISH <title> NAMES THE LISTING AS ITS ENGLISH H1 DOES (Seobility crawl 10, 2026-11-26): a title the H1 shows translated
 * (detect-lang titleShownTranslatedInEnglish) takes its pre-warmed `en` translation in <title> (the share card keeps the source); with no
 * translation the H1 shows the source, and so does the <title>. An English source, the English slot of a bilingual row and a
 * teacher's name are read as written, with no translation read at all.
 */
describe('the English <title> of a title the H1 shows translated', () => {
  const VI_TITLE = 'Căn Hộ 1 Phòng Ngủ Ngay Landmark 81'
  const EN_TITLE = '1-Bedroom Apartment Right at Landmark 81'
  it('a Vietnamese source with an English translation: the translation in <title>; the share card keeps the seller\'s words', async () => {
    mt.map = { [VI_TITLE]: { en: EN_TITLE } }
    mt.asked = []
    const m = await meta('en', { title: VI_TITLE, titleVi: null, price: 11_500_000 })
    expect(m.title).toMatch(/^1-Bedroom Apartment Right at Landmark 81 — 11,500,000 đ/)
    // A link-preview scraper gets the English variant: its card is the source, never a machine translation (page.tsx shareTitle).
    expect((m.openGraph as { title: string }).title).toBe('Căn Hộ 1 Phòng Ngủ Ngay Landmark 81 — 11,500,000 đ')
    expect((m.twitter as { title: string }).title).toBe('Căn Hộ 1 Phòng Ngủ Ngay Landmark 81 — 11,500,000 đ')
    expect(mt.asked).toEqual([{ texts: [VI_TITLE], langs: ['en'] }])
  })
  it('no translation yet: the source, as the H1 shows it', async () => {
    mt.map = {}
    expect((await meta('en', { title: VI_TITLE, titleVi: null, price: 11_500_000 })).title).toMatch(/^Căn Hộ 1 Phòng Ngủ Ngay Landmark 81 — /)
  })
  it('an English source, and the English slot of a bilingual row: as written, nothing read', async () => {
    mt.map = { 'Sofa 3 seats': { en: 'WRONG' }, 'Tây Thạnh Ward studio': { en: 'WRONG' } }
    mt.asked = []
    expect((await meta('en')).title).toMatch(/^Sofa 3 seats — /)
    expect((await meta('en', { title: 'Tây Thạnh Ward studio', titleVi: 'Studio phường Tây Thạnh' })).title).toMatch(/^Tây Thạnh Ward studio — /)
    expect(mt.asked).toEqual([])
  })
  it('the Vietnamese variant still reads only its own language', async () => {
    mt.map = { 'Sofa 3 seats': { vi: 'Sofa ba chỗ' } }
    mt.asked = []
    expect((await meta('vi', { titleVi: null })).title).toMatch(/^Sofa ba chỗ — 12\.000\.000 đ/)
    expect(mt.asked).toEqual([{ texts: ['Sofa 3 seats'], langs: ['vi'] }])
    mt.map = {}
  })
})

/**
 * ⛔ A TEACHER PROFILE'S <title> (SEO plan P1 item 14, owner 2026-10-20): "<Name> — <subjects> teacher, <City> | site",
 * from the PROFILE ROW the page renders (src/lib/teachers/search-title.ts) — the h1's name, what they teach, the city they
 * live in; a missing field left out. ⛔ A teacher abroad is never placed in Vietnam (the 2026-10-08 rule), and no price
 * ever rides on the title or the share card.
 */
const T_LISTING = { title: 'Jane Doe', titleVi: null, listingType: 'teacher', price: 0, category: { name: 'Teachers', slug: 'teachers' } }
const T_ROW = {
  fullName: 'Jane Doe', bio: Array.from({ length: 30 }, (_, i) => `w${i}`).join(' '), videoUrl: null, videoOnRequest: false, hideFromSearch: false,
  subjects: ['general-english', 'ielts'], teachLanguages: [],
  livesIn: 'city', currentCity: 'ho-chi-minh-city', currentDistrictKey: 'd7', currentProvince: null, teachAreas: ['online', 'd7'],
}
const tmeta = async (lang: string, over: Record<string, unknown> = {}, listing: Record<string, unknown> = {}) => {
  teacher.row = { ...T_ROW, ...over }
  return meta(lang, { ...T_LISTING, city: 'Hồ Chí Minh', ...listing })
}
describe('a teacher profile\'s <title>', () => {
  it('"<Name> — IELTS & English teacher, Ho Chi Minh City" — and in Vietnamese — no price ever', async () => {
    // 61 characters with " | eno.vn": over 60, so the site's name goes (Seobility, 2026-11-23); the teacher's words stay whole.
    expect((await tmeta('en')).title).toBe('Jane Doe — IELTS & English teacher, Ho Chi Minh City')
    expect((await tmeta('vi')).title).toBe('Jane Doe — Giáo viên IELTS và tiếng Anh tại TP. Hồ Chí Minh') // over 60 with the site's name
  })
  it('the name is the h1\'s — the profile\'s fullName', async () => {
    expect((await tmeta('en', { fullName: 'Jane A. Doe' })).title).toMatch(/^Jane A\. Doe — /)
  })
  it('⛔ a teacher whose card states a salary or a rate: the link preview never carries it (2026-10-11 — shares)', async () => {
    const m = await tmeta('vi', {}, { price: 40_000_000, priceUnit: 'VND/month', currency: '₫', description: 'I love phonics.' })
    const og = m.openGraph as { title?: string; description?: string }
    expect(og.title).toBe('Jane Doe')
    expect(og.description).not.toMatch(/40[.,]000[.,]000/)
    expect(String(m.description)).not.toMatch(/40[.,]000[.,]000/)
    expect(String(m.title)).not.toMatch(/40[.,]000[.,]000|₫|(?<!\p{L})đ(?!\p{L})/u)
  })
  it('⛔ a teacher abroad: no place, never "in Vietnam" — and a profile with no subject reads "Teacher"', async () => {
    const abroad = { livesIn: 'abroad', currentCity: '', currentDistrictKey: null, teachAreas: ['online'] }
    expect((await tmeta('en', abroad, { city: '', location: 'Not in Vietnam yet · Online' })).title).toMatch(/^Jane Doe — IELTS & English teacher \| /)
    expect((await tmeta('vi', { ...abroad, subjects: [] }, { city: '' })).title).toMatch(/^Jane Doe — Giáo viên \| /)
    expect((await tmeta('en', { ...abroad, subjects: [] }, { city: '' })).title).not.toMatch(/Vietnam/)
  })
  it('a broken row (no profile): the listing\'s title and "Teacher" — and it is left out of search', async () => {
    teacher.row = null
    const m = await meta('en', { ...T_LISTING, city: 'Hồ Chí Minh' })
    expect(m.title).toMatch(/^Jane Doe — Teacher \| /)
    expect(m.robots).toEqual({ index: false, follow: true })
  })
})

/**
 * ⛔ THE SEARCH VERDICT ON THE ROBOTS TAG (owner decisions 7 and 14, 2026-10-20 — src/lib/teachers/search-floor.ts):
 * `noindex, follow` under the floor (About under 30 words and no intro video), for a masked name, or once the teacher hid
 * the profile from search engines; the default otherwise. Only a teacher listing reads a profile row.
 */
describe('a teacher profile\'s robots tag', () => {
  it('30 words of About: indexable (no robots override)', async () => {
    expect((await tmeta('en')).robots).toEqual(SITE_ROBOTS)
  })
  it('29 words and no video: noindex, follow', async () => {
    expect((await tmeta('en', { bio: Array.from({ length: 29 }, () => 'w').join(' ') })).robots).toEqual({ index: false, follow: true })
  })
  it('an intro video the page plays lifts it — the profile\'s or the listing\'s; a private one does not', async () => {
    expect((await tmeta('en', { bio: '', videoUrl: 'https://x/v.mp4' })).robots).toEqual(SITE_ROBOTS)
    expect((await tmeta('en', { bio: '' }, { video: 'https://x/l.mp4' })).robots).toEqual(SITE_ROBOTS)
    expect((await tmeta('en', { bio: '', videoUrl: 'https://x/v.mp4', videoOnRequest: true })).robots).toEqual({ index: false, follow: true })
  })
  it('⛔ a masked name, or the teacher\'s own switch: noindex, follow — whatever else the profile holds', async () => {
    expect((await tmeta('en', { fullName: 'nn***', videoUrl: 'https://x/v.mp4' })).robots).toEqual({ index: false, follow: true })
    expect((await tmeta('vi', { hideFromSearch: true, videoUrl: 'https://x/v.mp4' })).robots).toEqual({ index: false, follow: true })
  })
  it('a listing that is not a teacher never reads a profile row, and keeps its own rule', async () => {
    teacher.reads = []
    expect((await meta('en')).robots).toEqual(SITE_ROBOTS)
    expect(teacher.reads).toEqual([])
    await tmeta('en')
    expect(teacher.reads).toEqual(['L1'])
  })
})
