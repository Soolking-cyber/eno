// @vitest-environment jsdom
import * as React from 'react'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, render } from '@testing-library/react'
import { NAV_CATEGORIES } from '@/lib/taxonomy-nav'

/**
 * THE FOOTER IS THE MOST-REPEATED SET OF INTERNAL LINKS ON BOTH EDITIONS (~250 prerendered routes), so
 * what it points at is checked here rather than trusted.
 *
 * ⚠️ THE EDITION IS A MODULE-LEVEL CONSTANT (src/lib/edition.ts reads NEXT_PUBLIC_ENO_EDITION once, at
 * import), and vitest pins it to 'services'. So each render re-imports the footer AND the language
 * context after stubbing the env — the context has to come from the same module instance as the
 * footer's `useLanguage`, or the provider and the consumer would be two different contexts.
 */
type Edition = 'marketplace' | 'services'

async function renderFooter(edition: Edition, lang: 'en' | 'vi', props: { companyDetails?: boolean } = {}) {
  vi.resetModules()
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', edition)
  // A stored choice, so the provider's mount-time reconcile keeps `lang` instead of swapping to the
  // test runner's device language (jsdom reports en-US) — see language-context.tsx.
  const store = new Map<string, string>([['lang', lang]])
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => { store.set(k, String(v)) },
    removeItem: (k: string) => { store.delete(k) },
    clear: () => store.clear(),
    key: (i: number) => [...store.keys()][i] ?? null,
    get length() { return store.size },
  })
  const { LanguageProvider } = await import('@/context/language-context')
  // The footer's language + currency control (footer-preferences.tsx) reads the currency context, as
  // it does under the app's providers.tsx.
  const { CurrencyProvider } = await import('@/context/currency-context')
  const { Footer } = await import('./footer')
  // `initialViDict` so a Vietnamese render does not suspend on the dictionary fetch.
  const { container } = render(
    <LanguageProvider initialLang={lang} initialViDict={{}}>
      <CurrencyProvider>
        <Footer {...props} />
      </CurrencyProvider>
    </LanguageProvider>,
  )
  return { container, hrefs: [...container.querySelectorAll('a')].map((a) => a.getAttribute('href') ?? '') }
}

// FooterStats heartbeats /api/site-stats on mount; nothing here is about that.
beforeEach(() => {
  vi.stubGlobal('fetch', vi.fn(() => new Promise(() => {})))
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
})

const EDITIONS: Edition[] = ['marketplace', 'services']

describe('the operator disclosure — the home page only (owner, 2026-11-26: "have those only on home page other pages just short footer")', () => {
  it('a page other than home carries the company name and none of the registration lines', async () => {
    const { container } = await renderFooter('marketplace', 'en')
    const text = container.textContent ?? ''
    expect(text).toContain('Công ty TNHH ENO')
    for (const line of ['Head office', 'Legal representative', 'Business registration no.', 'Responsible for content', 'Ministry of Industry and Trade']) {
      expect(text, line).not.toContain(line)
    }
  })
  it('the home page (companyDetails) carries every line, in both languages', async () => {
    const en = (await renderFooter('marketplace', 'en', { companyDetails: true })).container.textContent ?? ''
    for (const line of ['Head office', 'Legal representative', 'Business registration no.', 'Responsible for content', 'Ministry of Industry and Trade']) {
      expect(en, line).toContain(line)
    }
    cleanup()
    const viText = (await renderFooter('marketplace', 'vi', { companyDetails: true })).container.textContent ?? ''
    expect(viText).toContain('GCN ĐKDN số')
  })
})
// + the shelves the second-hand focus emptied (2026-10-03) and sports (0 live since 2026-10-02). Not /c/vehicles
// since 2026-10-17: a shelf again (owner), holding people's listings (2 live, measured that day), so the grid links it.
const DEAD = [
  '/motorbikes-for-sale-vietnam', '/c/property', '/c/moving-sale', '/c/community-events',
  '/c/pets', '/c/books-stationery', '/c/hobbies-sports', '/c/sports',
]

describe('Footer links', () => {
  for (const edition of EDITIONS) {
    for (const lang of ['en', 'vi'] as const) {
      it(`${edition}/${lang}: links none of the empty, noindexed destinations measured on 2026-09-27`, async () => {
        const { hrefs } = await renderFooter(edition, lang)
        for (const dead of DEAD) expect(hrefs, dead).not.toContain(dead)
      })

    }
  }

  for (const lang of ['en', 'vi'] as const) {
    it(`marketplace/${lang}: links the rentals category and the guides that replaced them`, async () => {
      const { hrefs, container } = await renderFooter('marketplace', lang)
      expect(hrefs).toContain(lang === 'vi' ? '/vi/c/rentals' : '/c/rentals')
      expect(container.textContent).toContain(lang === 'vi' ? 'Căn hộ cho thuê tại TP.HCM' : 'Apartments for rent in Ho Chi Minh City')
      expect(hrefs).toContain('/renting-an-apartment-vietnam-foreigner')
      expect(hrefs).toContain(lang === 'vi' ? '/vi/hcmc-rent-index' : '/hcmc-rent-index')
      expect(container.textContent).toContain(lang === 'vi' ? 'Chỉ số giá thuê nhà TP.HCM' : 'HCMC Rent Index')
      // A bilingual pair: the href follows the language. The used-iPhone guide since 2026-10-03.
      expect(hrefs).toContain(lang === 'vi' ? '/kinh-nghiem-mua-iphone-cu' : '/buying-a-used-iphone-vietnam')
      expect(hrefs).not.toContain(lang === 'vi' ? '/buying-a-used-iphone-vietnam' : '/kinh-nghiem-mua-iphone-cu')
      expect(container.textContent).toContain(lang === 'vi' ? 'Kinh nghiệm mua iPhone cũ' : 'Buying a used iPhone in Vietnam')
      for (const href of ['/best-place-to-buy-iphone-vietnam', '/mua-iphone-o-dau-uy-tin']) expect(hrefs).not.toContain(href)
      // The guides hub in the reader's language (2026-11-22: Search Console had it "unknown to Google").
      expect(hrefs).toContain(lang === 'vi' ? '/huong-dan' : '/guides')
      expect(hrefs).not.toContain(lang === 'vi' ? '/guides' : '/huong-dan')
      // The tools hub in the reader's language (OpenSEO audit 2026-12-07: only the guides hubs linked it).
      expect(hrefs).toContain(lang === 'vi' ? '/vi/tools' : '/tools')
      expect(container.textContent).toContain(lang === 'vi' ? 'Công cụ khi thuê, mua và chuyển nhà' : 'Tools for renting, buying and moving')
      // The teacher-ranked school directory (2026-10-04).
      expect(hrefs).toContain(lang === 'vi' ? '/vi/schools' : '/schools')
      expect(container.textContent).toContain(lang === 'vi' ? 'Trường ở Sài Gòn do giáo viên xếp hạng' : 'Saigon schools ranked by teachers')
      // The teacher library's hub, linked from nowhere outside its own guides until 2026-10-18 (teacher visibility plan).
      // English-only: the Vietnamese label says so, and the link declares the target's language.
      const hub = container.querySelector('a[href="/teach-in-vietnam"]')
      expect(hub?.textContent).toBe(lang === 'vi' ? 'Dạy tiếng Anh tại Việt Nam (tiếng Anh)' : 'Teach English in Vietnam')
      expect(hub?.getAttribute('hreflang')).toBe('en')
    })

    // ⚠️ Not on eno.forum: there they would promote eno.forum's duplicate copies of eno.vn's pages
    // (self-canonical, indexable) before the owner decides the cross-host canonicals.
    it(`services/${lang}: does not promote the forum's copies of the rentals page or the guides`, async () => {
      const { hrefs, container } = await renderFooter('services', lang)
      expect(container.textContent).not.toContain(lang === 'vi' ? 'Căn hộ cho thuê tại TP.HCM' : 'Apartments for rent in Ho Chi Minh City')
      for (const href of ['/renting-an-apartment-vietnam-foreigner', '/buying-a-used-iphone-vietnam', '/kinh-nghiem-mua-iphone-cu', '/schools', '/guides', '/huong-dan']) {
        expect(hrefs).not.toContain(href)
      }
      // eno.forum 308s the teacher library to eno.vn (next.config.ts): a footer link there would be a redirect.
      expect(hrefs.filter((h) => h.startsWith('/teach-in-vietnam'))).toEqual([])
    })

    // ⛔ Harder than the copies above: /hcmc-rent-index is notFound() on eno.forum, so this would be a 404.
    it(`services/${lang}: never links the rent index, which 404s on eno.forum`, async () => {
      const { hrefs } = await renderFooter('services', lang)
      expect(hrefs.filter((h) => h.startsWith('/hcmc-rent-index'))).toEqual([])
    })
  }

  it('renders the new labels in Vietnamese on a Vietnamese page', async () => {
    const { container } = await renderFooter('marketplace', 'vi')
    expect(container.textContent).toContain('Căn hộ cho thuê tại TP.HCM')
    expect(container.textContent).toContain('Kinh nghiệm thuê căn hộ cho người nước ngoài')
  })

  // ⚠️ /jobs-vietnam-expats is the English teaching jobs board since 2026-10-18 (teacher visibility plan B2): the anchor
  // names what it lists, on both editions — "Jobs in Vietnam for expats" promised work the page no longer lists.
  for (const edition of EDITIONS) {
    for (const lang of ['en', 'vi'] as const) {
      it(`${edition}/${lang}: names the jobs landing for what it lists — English teaching jobs`, async () => {
        const { container } = await renderFooter(edition, lang)
        const anchors = [...container.querySelectorAll('a[href="/jobs-vietnam-expats"]')].map((a) => a.textContent)
        expect(anchors).toEqual([lang === 'vi' ? 'Việc làm giáo viên tiếng Anh tại Việt Nam' : 'English teaching jobs in Vietnam'])
        expect(container.textContent).not.toMatch(/Jobs in Vietnam for expats|Việc làm cho người nước ngoài/)
      })
    }
  }

  it('still links every category that is not deliberately hidden', async () => {
    const { FOOTER_HIDDEN_CATEGORIES } = await import('./footer')
    const { hrefs } = await renderFooter('marketplace', 'en')
    for (const c of NAV_CATEGORIES) {
      if (FOOTER_HIDDEN_CATEGORIES.has(c.slug)) continue
      expect(hrefs).toContain(`/c/${c.slug}`)
    }
  })

  /**
   * ⛔ OWNER, 2026-10-10: "put find a teacher to number 4 everywhere so rentals jobs services and then electronics".
   * Read across the two columns: Rentals | Jobs, Services | Find a teacher, Electronics | … — the rest in the
   * order NAV_CATEGORIES (TAXONOMY) gives them, which is deliberately not reordered (category-lead.ts).
   */
  it('leads the Explore links with Rentals, Jobs, Services, Find a teacher, Electronics on both editions', async () => {
    const { FOOTER_HIDDEN_CATEGORIES } = await import('./footer')
    for (const edition of EDITIONS) {
      const { container } = await renderFooter(edition, 'en')
      const heading = [...container.querySelectorAll('[role="heading"][aria-level="3"]')].find((h) => h.textContent === 'Explore')
      const links = [...(heading?.parentElement?.querySelectorAll('ul a') ?? [])].map((a) => [a.getAttribute('href'), a.textContent])
      // ⛔ eno.forum links eno.vn's /c/teachers directly — the forum 308s its own there (src/lib/teachers/surface.ts).
      const teachers = edition === 'services' ? 'https://eno.vn/c/teachers' : '/c/teachers'
      expect(links.slice(0, 5), edition).toEqual([
        ['/c/rentals', 'Rentals'], ['/c/jobs', 'Jobs'], ['/c/services', 'Services'], [teachers, 'Find a teacher'], ['/c/electronics', 'Electronics'],
      ])
      const lead = new Set(['rentals', 'jobs', 'services', 'teachers', 'electronics'])
      const rest = NAV_CATEGORIES.filter((c) => !FOOTER_HIDDEN_CATEGORIES.has(c.slug) && !lead.has(c.slug)).map((c) => `/c/${c.slug}`)
      expect(links.slice(5).map(([href]) => href), edition).toEqual(rest)
      cleanup()
    }
  })

  /**
   * ⛔ THE FOOTER IS ON EVERY FORUM PAGE, SO IT MUST LINK NO PAGE THE FORUM 308s TO eno.vn (owner decision 6, 2026-10-20):
   * a teacher page is eno.vn's own URL there (src/lib/teachers/surface.ts — whose test pins `isTeacherSurfacePath` to the
   * forum's real redirect rules). eno.vn's footer keeps every relative link it had.
   */
  it('⛔ eno.forum links no page it 308s to eno.vn; eno.vn keeps its relative /c/teachers', async () => {
    const { isTeacherSurfacePath } = await import('@/lib/teachers/surface')
    for (const lang of ['en', 'vi'] as const) {
      const forum = await renderFooter('services', lang)
      expect(forum.hrefs.filter((h) => h.startsWith('/') && isTeacherSurfacePath(h.split(/[?#]/)[0])), lang).toEqual([])
      expect(forum.hrefs, lang).toContain('https://eno.vn/c/teachers')
      cleanup()
      const vn = await renderFooter('marketplace', lang)
      expect(vn.hrefs, lang).toContain('/c/teachers')
      expect(vn.hrefs.filter((h) => h.startsWith('https://eno.vn/')), lang).toEqual([])
      cleanup()
    }
  })

  it('every hidden slug is a real category — a rename cannot leave a dead entry behind', async () => {
    const { FOOTER_HIDDEN_CATEGORIES } = await import('./footer')
    const slugs = new Set(NAV_CATEGORIES.map((c) => c.slug))
    for (const s of FOOTER_HIDDEN_CATEGORIES) expect(slugs.has(s), s).toBe(true)
  })

  // One anchor per SOCIALS entry, each with a mark and its own label — so a channel added to the list
  // without a SOCIAL_ICON / socialAria entry fails here and not on a live page.
  it('links every channel, rel="me" exactly where socials.ts claims the identity', async () => {
    const { SOCIALS } = await import('@/lib/socials')
    const { container } = await renderFooter('marketplace', 'en')
    for (const s of SOCIALS) {
      const a = container.querySelector(`a[href="${s.href}"]`)
      expect(a, s.key).not.toBeNull()
      expect(a?.querySelector('svg'), s.key).not.toBeNull()
      expect(a?.getAttribute('aria-label'), s.key).toMatch(/^ENO on /)
      expect(a?.getAttribute('rel')?.split(' ').includes('me'), s.key).toBe(s.me === true)
    }
    expect(container.querySelector('a[href="https://www.linkedin.com/company/eno-vn/"]')?.getAttribute('aria-label')).toBe('ENO on LinkedIn')
  })

  // Owner, 2026-11-27: "link telegram chat and whatsap business line 0772007921". Contact lines, so no rel="me".
  it('links the Telegram chat and the WhatsApp Business line, labelled in both languages', async () => {
    const want = { 'https://t.me/eno_vn': ['ENO on Telegram', 'ENO trên Telegram'], 'https://wa.me/84772007921': ['ENO on WhatsApp', 'ENO trên WhatsApp'] }
    for (const [i, lang] of (['en', 'vi'] as const).entries()) {
      const { container } = await renderFooter('marketplace', lang)
      for (const [href, labels] of Object.entries(want)) {
        const a = container.querySelector(`a[href="${href}"]`)
        expect(a, href).not.toBeNull()
        expect(a?.getAttribute('aria-label'), href).toBe(labels[i])
        expect(a?.getAttribute('target'), href).toBe('_blank')
        expect(a?.getAttribute('rel'), href).toBe('noopener noreferrer')
        expect(a?.querySelector('svg[aria-hidden="true"]'), href).not.toBeNull()
      }
      cleanup()
    }
  })

  it('labels the LinkedIn mark in Vietnamese on a Vietnamese page', async () => {
    const { container } = await renderFooter('marketplace', 'vi')
    expect(container.querySelector('a[href="https://www.linkedin.com/company/eno-vn/"]')?.getAttribute('aria-label')).toBe('ENO trên LinkedIn')
  })

  it('⛔ carries no services vocabulary on the marketplace edition, in either language', async () => {
    for (const lang of ['en', 'vi'] as const) {
      const { container, hrefs } = await renderFooter('marketplace', lang)
      const text = `${container.textContent} ${hrefs.join(' ')}`
      expect(text).not.toMatch(/visa|passport|VietKite|PayPal|itinerar|thị thực|hộ chiếu|lịch trình|xuất nhập cảnh/i)
      cleanup()
    }
  })

  // ⚠️ THE CONTACT PAGE, NOT A mailto: (C-CONTACT, 2026-09-29) — /contact existed and nothing linked it.
  it('"Contact us" goes to /contact on both editions', async () => {
    for (const edition of EDITIONS) {
      const { container } = await renderFooter(edition, 'en')
      const contact = [...container.querySelectorAll('a')].find((a) => a.textContent === 'Contact us')
      expect(contact?.getAttribute('href'), edition).toBe('/contact')
      cleanup()
    }
  })

  /**
   * ⛔ THE PHONE ROWS ARE LOAD-BEARING ON ui/disclosure's data-slot NAMES. globals.css hides
   * `#app-footer [data-slot=disclosure-header]` and forces every `[data-slot=disclosure-panel]` open from
   * 40rem; if either name changed, the desktop footer would collapse into five closed groups. And the
   * closed panels must still hold every link (until-found), or the crawl paths go with them.
   */
  it('renders each link group as a disclosure row whose closed panel still holds its links', async () => {
    const { container, hrefs } = await renderFooter('marketplace', 'en')
    const headers = container.querySelectorAll('#app-footer [data-slot=disclosure-header]')
    const panels = container.querySelectorAll('#app-footer [data-slot=disclosure-panel]')
    expect(headers.length).toBe(5) // Explore + the four columns (Community is empty on both editions)
    expect(panels.length).toBe(5)
    // Each group keeps a static level-3 heading for sm+, and the row's header is a level-3 heading too — both role=heading,
    // not <h3> tags since 2026-11-26 (ui/disclosure: the footer added 5 document headings to every page's count).
    expect([...headers].every((h) => h.getAttribute('role') === 'heading' && h.getAttribute('aria-level') === '3')).toBe(true)
    for (const href of ['/c/rentals', '/help', '/about', '/post', '/hcmc-rent-index']) expect(hrefs).toContain(href)
    // "Apartments for rent in Ho Chi Minh City" is the city's page, not the whole country's (2026-12-23).
    expect(hrefs).toContain('/c/rentals/ho-chi-minh-city')
    for (const p of panels) expect(p.querySelectorAll('a').length, p.textContent ?? '').toBeGreaterThan(0)
    // ⛔ Never `hidden` (Seobility crawl 7, 2026-11-25: it skipped every link under hidden / until-found): a phone collapses a
    // closed group by CSS alone (ui/disclosure `collapse="below-sm"`).
    for (const p of panels) {
      expect(p.hasAttribute('hidden'), p.textContent ?? '').toBe(false)
      expect(p.getAttribute('data-collapse')).toBe('below-sm')
    }
  })

  /**
   * ⛔ THE DESKTOP OVERRIDE HAS TO WIN BEFORE HYDRATION, NOT ONLY AFTER. React SSRs a closed panel as a
   * plain `hidden=""` (it only knows the boolean); ui/disclosure writes `until-found` in a client
   * effect. Until then Tailwind preflight's `[hidden]:where(:not([hidden='until-found']))` hides it with
   * a LAYERED !important, which beats any normal declaration and any unlayered !important. Measured at
   * 1280 with the JS chunks blocked, an unlayered `display: block` left all five lists display:none,
   * with the footer at 711px, then 1,048px after hydration. Only a same-layer !important with the higher
   * (id) specificity outranks it.
   */
  it('forces the desktop panels open in @layer base with !important, so they show before hydration', () => {
    const css = readFileSync(join(__dirname, '../../app/globals.css'), 'utf8')
    expect(css).toMatch(
      /@layer base \{\s*@media \(min-width: 40rem\) \{\s*#app-footer \[data-slot=disclosure-panel\] \{ display: block !important; \}/,
    )
  })

  // quality-01 (2026-10-04): the Shortcuts "Map" link went to the English-pinned plain `/` on a Vietnamese page.
  it('the Map link keeps a Vietnamese reader in Vietnamese (localizedHref)', async () => {
    const vi = await renderFooter('marketplace', 'vi')
    expect(vi.hrefs).toContain('/vi?view=map')
    expect(vi.hrefs).not.toContain('/?view=map')
    cleanup()
    const en = await renderFooter('marketplace', 'en')
    expect(en.hrefs).toContain('/?view=map')
  })

  // Search Console 2026-12-28: robots.txt blocks both, and every page's footer linked them followed.
  it('Map and Dispute resolution, closed by robots.txt, are nofollow; a real page stays followed', async () => {
    const { container } = await renderFooter('marketplace', 'en')
    const relOf = (href: string) => container.querySelector(`a[href="${href}"]`)?.getAttribute('rel')
    expect(relOf('/?view=map')).toBe('nofollow')
    expect(relOf('/disputes')).toBe('nofollow')
    expect(relOf('/brands')).toBeNull()
  })

  // GSC 2026-12-22: the Vietnamese pages Google had not met were linked in English from every Vietnamese page's footer.
  it('a Vietnamese page’s footer links the Vietnamese copies, an English one the plain pages', async () => {
    const pages = ['/help', '/c/rentals', '/schools', '/hcmc-rent-index']
    const vi = await renderFooter('marketplace', 'vi')
    for (const p of pages) {
      expect(vi.hrefs).toContain(`/vi${p}`)
      expect(vi.hrefs).not.toContain(p)
    }
    // The English-only teacher library names its language and stays where it is.
    expect(vi.hrefs).toContain('/teach-in-vietnam')
    cleanup()
    const en = await renderFooter('marketplace', 'en')
    for (const p of pages) expect(en.hrefs).toContain(p)
  })

  // quality-11 (2026-10-04): the legal row's links are 44px tall on a phone by REAL height — never tap-44,
  // whose hit areas would overlap between the wrapped rows (globals.css, "PREFER NOT NEEDING IT").
  it('the legal row links are 44px tall below sm, with no tap-44 pseudo-element', async () => {
    const { container } = await renderFooter('marketplace', 'en')
    // `/regulations` is also in the About column, so the row is found from `/terms`, which is only here.
    const row = container.querySelector('a[href="/terms"]')!.parentElement!
    expect(row.className).toContain('max-sm:gap-y-0')
    const links = [...row.querySelectorAll('a')]
    expect(links.map((a) => a.getAttribute('href'))).toEqual(['/terms', '/privacy', '/regulations', '/returns', '/account-deletion'])
    for (const a of links) {
      expect(a.className, a.getAttribute('href')!).toContain('max-sm:min-h-11')
      expect(a.className, a.getAttribute('href')!).not.toMatch(/\btap-4/)
    }
  })

  // Both stores are live (App Store since 2026-11-07); each link names its store for globals.css, which shows a phone
  // only its own (owner, 2026-11-08) — a desktop keeps both. Never a "coming soon" chip (O-04).
  it('links both stores, each tagged with its store, and no "coming soon" chip', async () => {
    for (const lang of ['en', 'vi'] as const) {
      const { container } = await renderFooter('marketplace', lang)
      expect(container.textContent).not.toMatch(/coming soon|sắp có/)
      expect(container.querySelector('a[data-store="ios"]')?.getAttribute('href')).toBe('https://apps.apple.com/vn/app/eno-marketplace/id6819638569')
      expect(container.querySelector('a[data-store="play"]')?.getAttribute('href')).toMatch(/^https:\/\/play\.google\.com\//)
      cleanup()
    }
  })
  it('globals.css hides the other store on a phone, by the pre-paint os class', () => {
    const css = readFileSync(join(process.cwd(), 'src/app/globals.css'), 'utf8')
    expect(css).toMatch(/html\.os-ios \[data-store="play"\],\s*html\.os-android \[data-store="ios"\] \{\s*display: none !important;/)
  })

  // G-LANG: a guest's only way to change language or currency. Both editions, both languages.
  it('offers a language and a currency control to every visitor', async () => {
    for (const edition of EDITIONS) {
      const { container } = await renderFooter(edition, 'en')
      const group = container.querySelector('#app-footer [role=group][aria-label="Language and currency"]')
      expect(group, edition).not.toBeNull()
      expect(group?.textContent).toContain('English')
      expect(group?.textContent).toContain('₫')
      cleanup()
    }
  })

  // The hub's path comes from an import-free module: importing the teach registry instead would pull all 41 guides'
  // content (1.4 MB of JSON) into a component that ships on every page. site-links.test.ts scans every client module.
  it('links the teacher hub through the import-free hub-path module', async () => {
    const { TEACH_BASE } = await import('@/lib/teach-guides/registry')
    const { TEACH_HUB_PATH } = await import('@/lib/teach-guides/hub-path')
    expect(TEACH_HUB_PATH).toBe(TEACH_BASE)
    expect(readFileSync(join(__dirname, '../../lib/teach-guides/hub-path.ts'), 'utf8')).not.toMatch(/^\s*import\b/m)
    expect(readFileSync(join(__dirname, 'footer.tsx'), 'utf8')).toMatch(/import \{ TEACH_HUB_PATH \} from '@\/lib\/teach-guides\/hub-path'/)
  })
})
