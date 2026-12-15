import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { NAMES_BROWSE, browseQuery, servesBrowse } from './browse-route'
import { explorerUrlMasks, readExplorerUrl, isSeededFeed } from './explorer-url'

const q = (s: string) => new URLSearchParams(s)
const load = (headers: Record<string, string> = { 'sec-fetch-dest': 'document' }, method = 'GET') => ({ method, headers: new Headers(headers) })
const S26 = 'category=electronics&subcategory=phones-tablets&brand=samsung&line=Galaxy+S26'

beforeEach(() => { vi.stubEnv('ENO_BROWSE_SSR', '1') })
afterEach(() => { vi.unstubAllEnvs() })

describe('which links are rendered with their own results', () => {
  it.each([S26, 'category=rentals&province=79&homes=1', 'q=iphone', 'category=electronics&priceMin=150000&priceMax=1500000', 'sort=price-low', `${S26}&utm_source=zalo&fbclid=x`, 'category=rentals&subcategory=apartment-rental&attr_bedrooms=2'])('%s', (s) => {
    expect(browseQuery(q(s))).toBe(true)
    // Never a link the home page would have answered with its own rows.
    expect(explorerUrlMasks(s)).toBe(true)
    expect(isSeededFeed(readExplorerUrl(s))).toBe(false)
  })
  it.each(['', 'utm_source=zalo', 'q=', 'category=', 'category=rentals&province=79&ward=26734', 'category=rentals&view=map', 'q=sofa&match=any', 'focus=abc&category=jobs',
    'category=a&category=b', `q=${'x'.repeat(600)}`])('not %s', (s) => { expect(browseQuery(q(s))).toBe(false) })
})

describe('⛔ the switch and the request', () => {
  it('only a reader\'s page load of the home page, and only with the switch on', () => {
    expect(servesBrowse(load(), '/', q(S26))).toBe(true)
    vi.stubEnv('ENO_BROWSE_SSR', '')
    expect(servesBrowse(load(), '/', q(S26))).toBe(false)
  })
  it.each([
    ['a crawler or a script (no Sec-Fetch-Dest)', load({})],
    ['an in-app navigation', load({ 'sec-fetch-dest': 'empty', rsc: '1' })],
    ['a prefetch', load({ 'sec-fetch-dest': 'document', rsc: '1' })],
    ['a write', load({ 'sec-fetch-dest': 'document' }, 'POST')],
  ])('not %s', (_n, req) => { expect(servesBrowse(req, '/', q(S26))).toBe(false) })
  it('no other page', () => { expect(servesBrowse(load(), '/c/rentals', q(S26))).toBe(false) })
  it('the hidden route has no public address', () => {
    for (const p of ['/~browse', '/~browse/', '/%7Ebrowse', '/%7ebrowse/x']) expect(NAMES_BROWSE.test(p), p).toBe(true)
    for (const p of ['/browse', '/c/~p/2', '/~browser']) expect(NAMES_BROWSE.test(p), p).toBe(false)
  })
})
