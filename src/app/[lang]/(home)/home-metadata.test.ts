import { afterEach, describe, expect, it, vi } from 'vitest'

// The suite runs as the services edition (vitest.config.ts); these strings are the marketplace's.
const edition = vi.hoisted(() => ({ services: false }))
vi.mock('@/lib/edition', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/edition')>()
  return {
    ...real,
    get IS_SERVICES() { return edition.services },
    get IS_MARKETPLACE() { return !edition.services },
    get SITE_NAME() { return edition.services ? 'eno.forum' : 'eno.vn' },
  }
})
// The `/vi` pilot's list, switched on per test (V3b); the merged constant is empty.
const pilot = vi.hoisted(() => ({ on: false }))
vi.mock('@/lib/lang-alternates', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/lang-alternates')>()
  type Args = Parameters<typeof real.langAlternatesFor>
  return {
    ...real,
    langAlternatesFor: (p: Args[0], v: Args[1], r: Args[2], o?: Args[3], l?: Args[4]) =>
      real.langAlternatesFor(p, v, r, o, l ?? (pilot.on ? { live: ['/', '/c/furniture-appliances'], retired: [] } : { live: [], retired: [] })),
  }
})
const { HOME_DESCRIPTION_VI, HOME_ROBOTS, HOME_TITLE_VI, homeMetadata, homeWebPageJsonLd } = await import('./home-metadata')
const { SITE_TITLE } = await import('@/lib/site-title')
const { MARKETPLACE_DESCRIPTION, registeredOperatorFields } = await import('@/lib/site-identity')
const { OPERATORS } = await import('@/lib/site-legal')
afterEach(() => { edition.services = false; pilot.on = false; vi.unstubAllEnvs() })

/** SEO wave B, V2 — copy sheet CS-3 V2-1 / V2-2 (approved by the owner 2026-10-01), verbatim. */
describe('homeMetadata (marketplace)', () => {
  it('the vi variant gets the Vietnamese title and description, the canonical kept', () => {
    expect(homeMetadata('vi')).toEqual({
      alternates: { canonical: '/', types: { 'text/markdown': '/index.md', 'application/atom+xml': '/feed.xml' } },
      robots: HOME_ROBOTS,
      title: 'Rao vặt miễn phí tại Việt Nam: nhà, xe, đồ cũ | eno.vn',
      description: 'eno.vn là chợ rao vặt miễn phí tại Việt Nam cho người nước ngoài và người Việt: nhà và phòng cho thuê, ô tô và xe máy, việc làm và đồ cũ.',
    })
  })

  it('the en variant sets only the canonical — the layout keeps the English title and description', () => {
    expect(homeMetadata('en')).toEqual({ alternates: { canonical: '/', types: { 'text/markdown': '/index.md', 'application/atom+xml': '/feed.xml' } }, robots: HOME_ROBOTS })
  })

  it('stays within the lengths CS-3 measured (title 60, description 142) and claims no trust', () => {
    expect([...HOME_TITLE_VI.normalize('NFC')].length).toBeLessThanOrEqual(60)
    expect([...HOME_DESCRIPTION_VI.normalize('NFC')].length).toBeLessThanOrEqual(160)
    expect(`${HOME_TITLE_VI} ${HOME_DESCRIPTION_VI}`).not.toMatch(/uy tín|tin cậy|trusted/i)
  })

  it('eno.forum keeps the layout title and description on both variants', () => {
    edition.services = true
    for (const lang of ['en', 'vi']) expect(homeMetadata(lang)).toEqual({ alternates: { canonical: '/', types: { 'text/markdown': '/index.md', 'application/atom+xml': '/feed.xml' } }, robots: HOME_ROBOTS })
  })
})

describe('homeMetadata under the /vi pilot (V3b, lists on)', () => {
  it('en (the plain URL): self-canonical, reciprocal hreflang, an English card with og:url and en_US', () => {
    pilot.on = true
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    const m = homeMetadata('en')
    expect(m.alternates).toEqual({ canonical: 'https://eno.vn/', languages: { en: 'https://eno.vn/', 'vi-VN': 'https://eno.vn/vi', 'x-default': 'https://eno.vn/' }, types: { 'text/markdown': '/index.md', 'application/atom+xml': '/feed.xml' } })
    expect(m.title).toBeUndefined() // the layout's English title stays
    // The card's own short lines (an SEO checker's ranges: title 25–35, description 55–65), and eno.vn as the creator.
    expect(m.openGraph).toMatchObject({ url: 'https://eno.vn/', locale: 'en_US', title: "eno.vn — Vietnam's free classifieds", description: 'Rentals, jobs and used goods for expats and locals in Vietnam.' })
    expect(m.twitter).toMatchObject({ title: "eno.vn — Vietnam's free classifieds", site: '@enovietnam', creator: '@enovietnam' })
    // 2026-11-30: the twin's language as og:locale:alternate, and X's image carries its alt (twitter:image:alt) like og:image's.
    expect(m.openGraph).toMatchObject({ alternateLocale: ['vi_VN'], images: [{ alt: 'eno.vn — buy, sell, rent and connect in Vietnam' }] })
    expect(m.twitter).toMatchObject({ images: [{ url: '/og/share-card.jpg', alt: 'eno.vn — buy, sell, rent and connect in Vietnam' }] })
    const og = m.openGraph as { title: string; description: string }
    expect(og.title.length).toBeGreaterThanOrEqual(25); expect(og.title.length).toBeLessThanOrEqual(35)
    expect(og.description.length).toBeGreaterThanOrEqual(55); expect(og.description.length).toBeLessThanOrEqual(65)
  })

  it('vi (`/vi`): self-canonical at /vi, the Vietnamese title and a Vietnamese card with vi_VN', () => {
    pilot.on = true
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    const m = homeMetadata('vi')
    expect(m.alternates).toMatchObject({ canonical: 'https://eno.vn/vi' })
    expect(m.title).toBe(HOME_TITLE_VI)
    expect(m.openGraph).toMatchObject({ url: 'https://eno.vn/vi', locale: 'vi_VN', title: HOME_TITLE_VI, description: HOME_DESCRIPTION_VI })
    // The card described in Vietnamese on a Vietnamese page (it said it in English), on both cards; the twin is English.
    expect(m.openGraph).toMatchObject({ alternateLocale: ['en_US'], images: [{ alt: 'eno.vn — mua bán, cho thuê và kết nối tại Việt Nam' }] })
    expect(m.twitter).toMatchObject({ images: [{ alt: 'eno.vn — mua bán, cho thuê và kết nối tại Việt Nam' }] })
  })

  it('lists off: exactly V2 (no hreflang, no card)', () => {
    expect(homeMetadata('en')).toEqual({ alternates: { canonical: '/', types: { 'text/markdown': '/index.md', 'application/atom+xml': '/feed.xml' } }, robots: HOME_ROBOTS })
    expect(Object.keys(homeMetadata('vi')).sort()).toEqual(['alternates', 'description', 'robots', 'title'])
  })

  it('eno.forum: nothing, even with the list on', () => {
    pilot.on = true
    edition.services = true
    for (const lang of ['en', 'vi']) expect(homeMetadata(lang)).toEqual({ alternates: { canonical: '/', types: { 'text/markdown': '/index.md', 'application/atom+xml': '/feed.xml' } }, robots: HOME_ROBOTS })
  })
})

describe('homeWebPageJsonLd', () => {
  it('the marketplace home is a WebPage in the variant\'s language, named by its title, inside the site and about eno', () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    expect(homeWebPageJsonLd('en', new Date('2026-11-30T03:00:00Z'))).toEqual({
      '@context': 'https://schema.org', '@type': 'WebPage', '@id': 'https://eno.vn/#webpage', url: 'https://eno.vn/',
      name: SITE_TITLE, inLanguage: 'en', description: MARKETPLACE_DESCRIPTION, datePublished: '2026-08-14', dateModified: '2026-11-30T03:00:00.000Z',
      isPartOf: { '@id': 'https://eno.vn/#website' }, about: { '@id': 'https://eno.vn/#organization' },
      breadcrumb: { '@type': 'BreadcrumbList', itemListElement: [{ '@type': 'ListItem', position: 1, name: 'Home', item: 'https://eno.vn/' }] },
    })
    expect(homeWebPageJsonLd('vi')).toMatchObject({ name: HOME_TITLE_VI, inLanguage: 'vi', url: 'https://eno.vn/' })
    // The name is the title the variant shows: homeMetadata sets one only on vi, else the layout's SITE_TITLE stands.
    expect(homeWebPageJsonLd('vi').name).toBe(homeMetadata('vi').title)
  })
  it('says what the page is in the variant\'s own meta description, when it was published and when this HTML was rendered', () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    expect(homeWebPageJsonLd('vi').description).toBe(homeMetadata('vi').description)
    expect(homeWebPageJsonLd('vi').description).toBe(HOME_DESCRIPTION_VI)
    // The English home sets no description of its own: the layout's default (MARKETPLACE_DESCRIPTION) is its meta description.
    expect(homeMetadata('en').description).toBeUndefined()
    expect(homeWebPageJsonLd('en').description).toBe(MARKETPLACE_DESCRIPTION)
    const before = Date.now()
    const at = Date.parse(homeWebPageJsonLd('en').dateModified as string)
    expect(at).toBeGreaterThanOrEqual(before - 1000)
    expect(at).toBeLessThanOrEqual(Date.now())
    // The operator's formation date (HOME_PUBLISHED), on both variants: never before the publisher existed, never after the
    // render it is printed in.
    for (const lang of ['en', 'vi']) {
      const published = homeWebPageJsonLd(lang).datePublished as string
      expect(published).toBe((registeredOperatorFields(OPERATORS.marketplace) as { foundingDate?: string }).foundingDate)
      expect(Date.parse(published)).toBeLessThan(Date.parse(homeWebPageJsonLd(lang).dateModified as string))
    }
  })
  it('the home page carries its breadcrumb trail (one step: itself), in the variant\'s language, at its own url', () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    const crumb = (lang: string) => (homeWebPageJsonLd(lang).breadcrumb as { itemListElement: { name: string; item: string }[] }).itemListElement
    expect(crumb('vi')).toEqual([{ '@type': 'ListItem', position: 1, name: 'Trang chủ', item: homeWebPageJsonLd('vi').url }])
    expect(crumb('en')[0].item).toBe(homeWebPageJsonLd('en').url)
  })
  it('under the /vi pilot each variant is its own page: its own canonical url, and an @id that follows it', () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    pilot.on = true
    const en = homeWebPageJsonLd('en'), vin = homeWebPageJsonLd('vi')
    expect(vin.url).not.toBe(en.url)
    expect(en['@id']).toBe(`${en.url}#webpage`)
    expect(vin['@id']).toBe(`${vin.url}#webpage`)
    expect(vin.url).toMatch(/^https:\/\/eno\.vn\//)
    expect(en.url).toMatch(/^https:\/\/eno\.vn\//)
    expect(vin.url).toBe(new URL(homeMetadata('vi').alternates?.canonical as string).href)
    expect(en.url).toBe(new URL(homeMetadata('en').alternates?.canonical as string).href)
  })
  it('on eno.forum: its own origin, the shared title, no @id references (those nodes are marketplace only)', () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://www.eno.forum')
    edition.services = true
    const n = homeWebPageJsonLd('vi')
    expect(n).toMatchObject({ '@type': 'WebPage', url: 'https://www.eno.forum/', inLanguage: 'vi' })
    expect(n.name).not.toBe(HOME_TITLE_VI)
    expect(n).not.toHaveProperty('isPartOf')
    expect(n).not.toHaveProperty('about')
  })
})
