import { readdirSync } from 'node:fs'
import { join } from 'node:path'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ rows: [] as unknown[], writes: [] as unknown[][], fail: null as Error | null, written: null as number | null }))
vi.mock('@/lib/log', () => ({ logError: () => {} }))
vi.mock('@/lib/db', () => ({
  db: {
    $queryRaw: async () => { if (h.fail) throw h.fail; return h.rows },
    $executeRaw: async (_s: TemplateStringsArray, ...v: unknown[]) => { if (h.fail) throw h.fail; h.writes.push(v); return h.written ?? (v[0] as unknown[] | undefined)?.length ?? 0 },
  },
}))
const { countedPath, visitKey } = await import('./shared')
const { recordVisit, visitsTo, flushVisits, __resetPageVisits } = await import('./store')

beforeEach(() => { h.rows = []; h.writes = []; h.fail = null; h.written = null; __resetPageVisits() })
const key = (path: unknown, host = 'eno.vn') => visitKey(host, 'eno.vn', path)

describe('what a page is called', () => {
  it('one name per page, with the site in front on a subdomain', () => {
    expect([key('/'), key('/guides/x/'), key('/guides/x', 'www.eno.vn'), key('/', 'ucp.eno.vn'), key('/', 'partner.eno.vn:443'), key('/c/rentals', 'jhouse.eno.vn')])
      .toEqual(['/', '/guides/x', '/guides/x', 'ucp:/', 'partner:/', 'jhouse:/c/rentals'])
  })
  it('private pages, other sites and made-up addresses have none', () => {
    for (const p of ['/admin', '/messages/abc', '/account', '/dashboard/ads', '/post', '/signin', '/teachers/edit', '/listings/abc/edit', '/classroom/join/CODE', '/unsubscribe', '/reports/1', '//evil', 'guides', '/a?b=1', '/<script>', `/${'a'.repeat(200)}`, 3, null]) expect(key(p), String(p)).toBeNull()
    expect(key('/teachers/join'), 'the teachers\' public sign-up page').toBe('/teachers/join')
    expect(key('/', 'evil.example')).toBeNull()
    expect(key('/', 'a.b.eno.vn')).toBeNull()
    expect(key('/postcards'), 'only whole words are private').toBe('/postcards')
    expect(visitKey('eno.vn', '', '/')).toBeNull()
  })
})

describe('every page with somebody\'s id or code in its address', () => {
  // A new one is private until it is written here: the list in shared.ts only knows the pages of 14 December 2026.
  const PUBLIC = ['all-listings/[page]', 'c/[category]', 'gia/[slug]', 'guides/[slug]', 'hcmc-teacher-cost-pay-index/[edition]', 'help/[id]', 'huong-dan/[slug]', 'listings/[id]/(pdp)',
    'price/[slug]', 'regulations/changes/[part]', 's/[handle]', 'schools/[slug]', 'schools/awards/[year]', 'sellers/[id]', 'teach-in-vietnam/[slug]', 'tools/[slug]', '[handle]', '[...rest]']
  it('is either public on purpose or never counted', () => {
    const root = join(process.cwd(), 'src/app/[lang]')
    const pages = (readdirSync(root, { recursive: true }) as string[]).filter((f) => /(^|\/)page\.tsx$/.test(f)).map((f) => f.replace(/\/?page\.tsx$/, ''))
    const dynamic = pages.filter((f) => f.includes('[') && !PUBLIC.some((p) => f === p || f.startsWith(`${p}/`)))
    expect(dynamic.length).toBeGreaterThan(5)
    expect(dynamic.filter((f) => countedPath(`/${f.replace(/\/?\([^)]*\)/g, '').replace(/\[[^\]]*\]/g, 'x1')}`) !== null)).toEqual([])
  })
})

describe('counting', () => {
  const UA = 'Mozilla/5.0 (iPhone) AppleWebKit Safari/604'
  it('a reload inside half an hour is the same visit; another page, another reader or a later hour is not', async () => {
    const t = Date.now()
    expect(recordVisit('/a', '1.1.1.1', UA, t)).toBe(true)
    expect(recordVisit('/a', '1.1.1.1', UA, t + 60_000)).toBe(false)
    expect(recordVisit('/b', '1.1.1.1', UA, t)).toBe(true)
    expect(recordVisit('/a', '2.2.2.2', UA, t)).toBe(true)
    expect(recordVisit('/a', '1.1.1.1', UA, t + 31 * 60_000)).toBe(true)
    h.rows = [{ n: BigInt(10) }]
    expect(await visitsTo('/a'), 'what is stored and what still waits').toBe(13)
  })
  it('an email visit counts for the page and, apart, for the email', async () => {
    recordVisit('ucp:/', '1.1.1.1', UA)
    recordVisit('ucp:/#mail', '1.1.1.1', UA)
    expect(await flushVisits()).toBe(2)
    expect(h.writes).toEqual([[['ucp:/', 'ucp:/#mail'], [1, 1], 100_000], [400]]) // and once a day, the pages nobody opens any more
    expect(await flushVisits(), 'written once').toBe(0)
  })
  it('when the table is full the least opened pages make room, not at every write, and nothing is counted twice', async () => {
    recordVisit('/a', '1.1.1.1', UA)
    recordVisit('/made-up', '1.1.1.1', UA)
    h.written = 1
    expect(await flushVisits()).toBe(1)
    expect(h.writes.slice(1)).toEqual([[20_000], [400]])
    recordVisit('/made-up-2', '1.1.1.1', UA)
    h.written = 0
    expect(await flushVisits()).toBe(0)
    expect(h.writes).toHaveLength(4)
    expect(await flushVisits()).toBe(0)
    expect(h.writes).toHaveLength(4)
  })
  it('a failed write is tried again; without the table the visits are dropped, and no number is shown', async () => {
    recordVisit('/a', '1.1.1.1', UA)
    h.fail = new Error('connection lost')
    expect(await flushVisits()).toBe(0)
    h.fail = null
    expect(await flushVisits()).toBe(1)
    expect(h.writes[0]).toEqual([['/a'], [1], 100_000])
    recordVisit('/b', '1.1.1.1', UA)
    h.fail = new Error('relation "page_visits" does not exist')
    expect(await visitsTo('/b')).toBe(0)
    await flushVisits()
    h.fail = null
    expect(await flushVisits()).toBe(0)
  })
})
