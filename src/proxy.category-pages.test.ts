import { afterEach, describe, expect, it, vi } from 'vitest'
import { VI_PILOT_MARKETPLACE } from '@/lib/lang-pinned'

/**
 * ⛔ THE PROXY AND A CATEGORY'S `?page=N` (2026-12-10, src/lib/category-pages.ts). Both pages are ISR and cannot read their query,
 * so the proxy renders `?page=N` at the hidden `~p/N` route — in the visitor's language, at a `/vi` twin's and a language
 * folder's own entry — and 404s the hidden segment as a public address and a page past the cap. Page 1 is exactly as before.
 * The shipped marketplace lists (the suite's own edition is the services one, which pilots nothing).
 */
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/lang-pinned')>()
  return { ...real, pinnedRoute: (p: string, l?: Parameters<typeof real.pinnedRoute>[1]) => real.pinnedRoute(p, l ?? real.VI_PILOT_MARKETPLACE) }
})
afterEach(() => { vi.unstubAllEnvs() })

const run = async (path: string, headers: Record<string, string> = {}) => {
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  const { NextRequest } = await import('next/server')
  const { proxy } = await import('./proxy')
  const res = proxy(new NextRequest(`https://eno.vn${path}`, { headers: { host: 'eno.vn', ...headers } }))
  const target = res.headers.get('x-middleware-rewrite')
  return { status: res.status, rewrite: target ? new URL(target).pathname + new URL(target).search : null, contentLanguage: res.headers.get('content-language') }
}

describe('?page=N on a category or district page', () => {
  it('renders page N at the hidden route, in the negotiated language, the query kept', async () => {
    expect(await run('/c/jobs?page=2', { 'accept-language': 'en' })).toMatchObject({ rewrite: '/en/c/jobs/~p/2?page=2', contentLanguage: 'en' })
    expect(await run('/c/rentals/d2?page=3', { cookie: 'lang=vi' })).toMatchObject({ rewrite: '/vi/c/rentals/d2/~p/3?page=3', contentLanguage: 'vi' })
    expect((await run('/c/jobs?utm_source=fb&page=2')).rewrite).toBe('/en/c/jobs/~p/2?utm_source=fb&page=2')
  })

  it('a /vi twin and a language folder page their own entry', async () => {
    expect(VI_PILOT_MARKETPLACE.folders).toContain('ko')
    expect(await run('/vi/c/rentals?page=2', { cookie: 'lang=en' })).toMatchObject({ rewrite: '/vi/c/rentals/~p/2?page=2', contentLanguage: 'vi' })
    expect(await run('/ko/c/rentals/d2?page=4', { cookie: 'lang=en' })).toMatchObject({ rewrite: '/ko/c/rentals/d2/~p/4?page=4', contentLanguage: 'ko' })
  })

  it('page 1, no page, or not a page number: exactly the rewrite it was', async () => {
    for (const s of ['', '?page=1', '?page=0', '?page=abc', '?sort=new']) {
      expect((await run(`/c/jobs${s}`, { 'accept-language': 'en' })).rewrite, s).toBe(`/en/c/jobs${s}`)
    }
  })

  it('⛔ a page past the cap, and the hidden segment asked for by name, end on the 404 page', async () => {
    expect((await run('/c/jobs?page=200', { 'accept-language': 'en' })).rewrite).toBe('/en/c/jobs/~p/200?page=200')
    expect((await run('/c/jobs?page=201', { 'accept-language': 'en' })).rewrite).toBe('/en/~/not-found?page=201')
    expect((await run('/c/jobs/~p/2', { 'accept-language': 'en' })).rewrite).toBe('/en/~/not-found')
    expect((await run('/c/rentals/d2/%7Ep/2', { 'accept-language': 'en' })).rewrite).toBe('/en/~/not-found')
    // A /vi or folder spelling of it is no twin, so it 404s the way any such path does.
    expect((await run('/vi/c/jobs/~p/2', { 'accept-language': 'en' })).rewrite).toBe('/en/~/not-found')
  })

  it('other pages never page: their query is theirs', async () => {
    expect((await run('/all-listings?page=2', { 'accept-language': 'en' })).rewrite).toBe('/en/all-listings?page=2')
    expect((await run('/?page=2', { 'accept-language': 'en' })).rewrite).toBe('/en?page=2')
  })
})
