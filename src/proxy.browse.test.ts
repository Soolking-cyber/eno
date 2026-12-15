import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/edition', async (importOriginal) => ({ ...(await importOriginal<typeof import('@/lib/edition')>()), IS_SERVICES: false, IS_MARKETPLACE: true }))

const { NextRequest } = await import('next/server')
const { proxy } = await import('./proxy')

/** A filtered home link, where the proxy renders it (src/lib/browse-route.ts has the rule; this is the wiring). */
const where = (url: string, headers: Record<string, string> = {}) => {
  const res = proxy(new NextRequest(url, { headers: { host: new URL(url).host, 'sec-fetch-dest': 'document', ...headers } }))
  const to = res.headers.get('x-middleware-rewrite')
  return to ? new URL(to).pathname + new URL(to).search : null
}
const Q = '?category=electronics&brand=samsung&line=Galaxy+S26'

beforeEach(() => { vi.stubEnv('ENO_BROWSE_SSR', '1'); vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn') })
afterEach(() => { vi.unstubAllEnvs() })

describe('a filtered link on eno.vn', () => {
  it('renders at the hidden route in the reader\'s language, its query kept', () => {
    expect(where(`https://eno.vn/${Q}`, { 'accept-language': 'en' })).toBe(`/en/~browse${Q}`)
    expect(where(`https://eno.vn/${Q}`, { cookie: 'lang=vi' })).toMatch(/^\/(en|vi)\/~browse\?/)
  })
  it('renders the cached home page while the switch is off, and for everything that is not a reader\'s page load', () => {
    expect(where(`https://eno.vn/${Q}`, { 'sec-fetch-dest': 'empty' })).toBe(`/en${Q}`)
    vi.stubEnv('ENO_BROWSE_SSR', '')
    expect(where(`https://eno.vn/${Q}`)).toBe(`/en${Q}`)
  })
  it('the bare home page and every other page are untouched', () => {
    expect(where('https://eno.vn/')).toBe('/en')
    expect(where('https://eno.vn/c/rentals?category=electronics')).toBe('/en/c/rentals?category=electronics')
  })
  it('a shop\'s own host is untouched: its filters are the shop\'s', () => {
    expect(where(`https://sdcstore.eno.vn/${Q}`) ?? '').not.toContain('~browse')
  })
  it('the hidden route has no public address', () => {
    for (const p of ['/~browse', '/%7Ebrowse']) expect(where(`https://eno.vn${p}${Q}`), p).not.toContain('browse?')
  })
})
