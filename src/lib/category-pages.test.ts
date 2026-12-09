import { describe, expect, it } from 'vitest'
import type { Metadata } from 'next'
import { SITE_NAME } from './edition'
import { CATEGORY_PAGE_SIZE, MAX_CATEGORY_PAGE, categoryPageHref, categoryPageNumber, categoryRenderPath, lastCategoryPage, pagedCategoryHead } from './category-pages'

/**
 * ⛔ A CATEGORY'S NEXT PAGE IS A REAL URL (2026-12-10, Netlify AXIS: agents stopped at a category's first 24 listings). The pure
 * half: which internal path the proxy renders `?page=N` at, and the head each page carries — canonical, robots, hreflang,
 * rel=prev/next and the title.
 */
const q = (s: string) => new URLSearchParams(s)

describe('categoryRenderPath — where the proxy renders a public path', () => {
  it('a category or district page with ?page=N (N ≥ 2) renders at its hidden ~p/N route', () => {
    expect(categoryRenderPath('/c/jobs', q('page=2'))).toBe('/c/jobs/~p/2')
    expect(categoryRenderPath('/c/rentals/d2', q('page=23'))).toBe('/c/rentals/d2/~p/23')
    // Other parameters ride along in the query; the page is the only one that moves into the path.
    expect(categoryRenderPath('/c/jobs', q('utm_source=x&page=3'))).toBe('/c/jobs/~p/3')
    expect(categoryRenderPath('/c/jobs', q(`page=${MAX_CATEGORY_PAGE}`))).toBe(`/c/jobs/~p/${MAX_CATEGORY_PAGE}`)
  })

  it('page 1, no page, and a value that is not a page number stay page 1, exactly as before', () => {
    for (const s of ['', 'page=1', 'page=0', 'page=01', 'page=-2', 'page=abc', 'page=2.5', 'page=', 'sort=new']) {
      expect(categoryRenderPath('/c/jobs', q(s)), s).toBe('/c/jobs')
    }
  })

  it('a page past the cap is a 404 (null), however many digits', () => {
    expect(categoryRenderPath('/c/jobs', q(`page=${MAX_CATEGORY_PAGE + 1}`))).toBeNull()
    expect(categoryRenderPath('/c/rentals/d2', q('page=99999999999999999999'))).toBeNull()
  })

  it('⛔ the internal segment has no public address: a /c path naming ~p is a 404, raw or encoded', () => {
    for (const p of ['/c/jobs/~p/2', '/c/rentals/d2/~p/2', '/c/jobs/~p', '/c/jobs/%7Ep/2', '/c/jobs/%7ep/2']) {
      expect(categoryRenderPath(p, q('')), p).toBeNull()
      expect(categoryRenderPath(p, q('page=3')), p).toBeNull()
    }
  })

  it('every other path is untouched, ?page or not', () => {
    for (const p of ['/', '/c', '/listings/abc', '/all-listings', '/c/jobs/d2/extra', '/s/shop', '/~/not-found', '/sellers/x', '/ko/c/jobs']) {
      expect(categoryRenderPath(p, q('page=2')), p).toBe(p)
    }
  })
})

describe('the page number, the last page, the address', () => {
  it('categoryPageNumber: 1 with no param; 2..MAX from the route; anything else null', () => {
    expect(categoryPageNumber(undefined)).toBe(1)
    expect(categoryPageNumber('2')).toBe(2)
    expect(categoryPageNumber(String(MAX_CATEGORY_PAGE))).toBe(MAX_CATEGORY_PAGE)
    for (const raw of ['1', '0', '02', 'x', '', String(MAX_CATEGORY_PAGE + 1), '9999999']) expect(categoryPageNumber(raw), raw).toBeNull()
  })

  it('lastCategoryPage: 24 a page, at least 1, at most the cap (200: /c/rentals, the deepest, is ~193)', () => {
    expect(CATEGORY_PAGE_SIZE).toBe(24)
    expect(MAX_CATEGORY_PAGE).toBe(200)
    expect(lastCategoryPage(4_632)).toBe(193)
    expect(lastCategoryPage(0)).toBe(1)
    expect(lastCategoryPage(24)).toBe(1)
    expect(lastCategoryPage(26)).toBe(2)
    expect(lastCategoryPage(554)).toBe(24)
    expect(lastCategoryPage(1_000_000)).toBe(MAX_CATEGORY_PAGE)
  })

  it('categoryPageHref: page 1 is the page itself, page N its ?page=N', () => {
    expect(categoryPageHref('/c/jobs', 1)).toBe('/c/jobs')
    expect(categoryPageHref('/vi/c/rentals/d2', 3)).toBe('/vi/c/rentals/d2?page=3')
    expect(categoryPageHref('https://eno.vn/c/jobs', 2)).toBe('https://eno.vn/c/jobs?page=2')
  })
})

describe('pagedCategoryHead — canonical, robots, hreflang, prev/next, title', () => {
  const base: Metadata = {
    // The suite's edition is the services one (vitest.config.ts): the title's suffix is whatever SITE_NAME says.
    title: `Jobs in Vietnam: Teaching, Hospitality, Sales | ${SITE_NAME}`,
    description: '26 jobs.',
    alternates: { canonical: 'https://eno.vn/c/jobs', languages: { en: 'https://eno.vn/c/jobs', 'vi-VN': 'https://eno.vn/vi/c/jobs', 'x-default': 'https://eno.vn/c/jobs' } },
    openGraph: { title: 'Jobs', url: 'https://eno.vn/c/jobs' },
  }

  it('page 1 of several: unchanged but for rel=next — the canonical stays the plain page', () => {
    const md = pagedCategoryHead(base, 1, 2, 'en')
    expect(md.alternates).toEqual(base.alternates)
    expect(md.title).toBe(base.title)
    expect(md.pagination).toEqual({ next: 'https://eno.vn/c/jobs?page=2' })
    expect(md.robots).toBeUndefined()
  })

  it('a single page: exactly the head it was (no prev, no next)', () => {
    expect(pagedCategoryHead(base, 1, 1, 'en')).toBe(base)
  })

  it('page 2: self-canonical, every hreflang and og:url its page 2, prev to page 1, next to page 3, the page in the title', () => {
    const md = pagedCategoryHead(base, 2, 3, 'en')
    expect(md.alternates?.canonical).toBe('https://eno.vn/c/jobs?page=2')
    expect(md.alternates?.languages).toEqual({ en: 'https://eno.vn/c/jobs?page=2', 'vi-VN': 'https://eno.vn/vi/c/jobs?page=2', 'x-default': 'https://eno.vn/c/jobs?page=2' })
    expect((md.openGraph as { url?: string }).url).toBe('https://eno.vn/c/jobs?page=2')
    expect(md.pagination).toEqual({ previous: 'https://eno.vn/c/jobs', next: 'https://eno.vn/c/jobs?page=3' })
    expect(md.title).toBe(`Jobs in Vietnam: Teaching, Hospitality, Sales — page 2 | ${SITE_NAME}`)
    // …and in the description and the share card's title, so the series is not one description 200 times.
    expect(md.description).toBe('Page 2: 26 jobs.')
    expect((md.openGraph as { title?: string }).title).toBe('Jobs — page 2')
    // Page 1 keeps its own words.
    expect(pagedCategoryHead(base, 1, 3, 'en').description).toBe('26 jobs.')
  })

  it('the last page: prev only; a Vietnamese page says "trang" and keeps its /vi canonical', () => {
    const vi: Metadata = { ...base, title: `Việc làm | ${SITE_NAME}`, alternates: { ...base.alternates, canonical: 'https://eno.vn/vi/c/jobs' } }
    const md = pagedCategoryHead(vi, 3, 3, 'vi')
    expect(md.pagination).toEqual({ previous: 'https://eno.vn/vi/c/jobs?page=2' })
    expect(md.alternates?.canonical).toBe('https://eno.vn/vi/c/jobs?page=3')
    expect(md.title).toBe(`Việc làm — trang 3 | ${SITE_NAME}`)
    expect(md.description).toBe('Trang 3: 26 jobs.')
  })

  it('⛔ the robots are page 1\'s on every page: a noindex, follow category stays noindex, follow on page 2; an indexable one stays indexable', () => {
    const noindex: Metadata = { ...base, robots: { index: false, follow: true }, alternates: { canonical: 'https://eno.vn/c/pets' } }
    const md = pagedCategoryHead(noindex, 2, 2, 'en')
    expect(md.robots).toEqual({ index: false, follow: true })
    expect(md.alternates).toEqual({ canonical: 'https://eno.vn/c/pets?page=2' })
    expect(pagedCategoryHead(base, 2, 2, 'en').robots).toBeUndefined()
  })
})
