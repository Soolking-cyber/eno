import { execFileSync } from 'node:child_process'
import { createRequire } from 'node:module'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * THE RUST SERVICE'S PAGE REFRESH, on the real parts: Next's own revalidatePath and its own tags for a rendered page, and this
 * site's cache handler holding the pages. A page is "purged" when the handler no longer returns it.
 */
vi.hoisted(() => { process.env.NEXT_PUBLIC_ENO_EDITION = 'marketplace' }) // the language folders exist only there
vi.mock('@/lib/db', () => ({ db: {} }))

import 'next/dist/server/node-environment-baseline' // what Next loads first: the storage its helpers read the request from
import { workAsyncStorage } from 'next/dist/server/app-render/work-async-storage.external'
import { getImplicitTags } from 'next/dist/server/lib/implicit-tags'
import { executeRevalidates } from 'next/dist/server/revalidation-utils'
import { pagedTag } from '@/lib/category-pages'
import { isPurgePath, isPurgeTag, PURGE_PATTERNS } from '@/lib/purge-request'
import { POST } from './route'

const SECRET = 'for-tests-'.repeat(4)
const CacheHandler = createRequire(import.meta.url)(join(process.cwd(), 'cache-handler.cjs')) as new () => {
  set(key: string, value: unknown, ctx: { tags: string[] }): Promise<void>
  get(key: string): Promise<unknown>
  revalidateTag(tags: string | string[]): Promise<void>
}
let cache: InstanceType<typeof CacheHandler>

const CATEGORY = '/[lang]/c/[category]/(index)'
const DISTRICT = '/[lang]/c/[category]/[district]'
const LISTING = '/[lang]/listings/[id]/(pdp)/page'
/** Every rendered page of the test: its address inside Next, its route, and the tags the render adds itself. */
const PAGES: [string, string, string[]?][] = [
  ['/en', '/[lang]/(home)/page'], ['/vi', '/[lang]/(home)/page'],
  ['/en/schools', '/[lang]/schools/page'], ['/vi/schools', '/[lang]/schools/page'], ['/ko/schools', '/[lang]/schools/page'],
  ['/en/c/rentals', `${CATEGORY}/page`], ['/vi/c/rentals', `${CATEGORY}/page`], ['/ko/c/rentals', `${CATEGORY}/page`],
  ['/en/c/rentals/~p/2', `${CATEGORY}/~p/[page]/page`, [pagedTag('rentals')]],
  ['/vi/c/rentals/~p/2', `${CATEGORY}/~p/[page]/page`, [pagedTag('rentals')]],
  ['/en/c/rentals/d2', `${DISTRICT}/page`], ['/en/c/rentals/d2/~p/3', `${DISTRICT}/~p/[page]/page`, [pagedTag('rentals')]],
  ['/en/c/jobs', `${CATEGORY}/page`], ['/en/c/jobs/~p/2', `${CATEGORY}/~p/[page]/page`, [pagedTag('jobs')]],
  ['/en/listings/a1', LISTING], ['/vi/listings/a1', LISTING], ['/en/listings/b2', LISTING], ['/vi/listings/b2', LISTING],
  ['/en/schools/awards/2026', '/[lang]/schools/awards/[year]/page'], ['/vi/schools/awards/2026', '/[lang]/schools/awards/[year]/page'],
]

const purge = async (body: unknown, headers: Record<string, string> = {}) => {
  const store = { route: '/api/internal/purge', page: '/api/internal/purge/route', incrementalCache: cache, cacheLifeProfiles: {} }
  return workAsyncStorage.run(store as never, async () => {
    const res = await POST(new Request('http://127.0.0.1:3001/api/internal/purge', {
      method: 'POST', body: typeof body === 'string' ? body : JSON.stringify(body),
      headers: { host: '127.0.0.1:3001', 'x-eno-internal': SECRET, 'content-type': 'application/json', ...headers },
    }))
    await executeRevalidates(store as never)
    return res
  })
}
const gone = async () => {
  const out: string[] = []
  for (const [address] of PAGES) if (!(await cache.get(address))) out.push(address)
  return out.sort()
}

beforeEach(async () => {
  vi.stubEnv('ENO_INTERNAL_SECRET', SECRET); vi.stubEnv('ENO_ISR_PG', ''); vi.stubEnv('K_SERVICE', '')
  cache = new CacheHandler()
  // The handler compares whole milliseconds: a page stored in the millisecond of an earlier test's purge would count as purged.
  await new Promise((r) => setTimeout(r, 3))
  for (const [address, page, own = []] of PAGES) {
    const { tags } = await getImplicitTags(page, address, null)
    await cache.set(address, { kind: 'APP_PAGE', html: address, headers: { 'x-next-cache-tags': [...tags, ...own].join(',') } }, { tags: [] })
  }
  expect(await gone()).toEqual([])
})
afterEach(() => vi.unstubAllEnvs())

describe('a path', () => {
  it('/schools: both languages and the folder copy', async () => {
    const res = await purge({ paths: ['/schools'] })
    expect([res.status, await res.json(), res.headers.get('cache-control')]).toEqual([200, { purged: 1 }, 'private, no-store'])
    expect(await gone()).toEqual(['/en/schools', '/ko/schools', '/vi/schools'])
  })
  it('a category: its languages, folders and ?page=2, and no other category', async () => {
    await purge({ paths: ['/c/rentals'] })
    expect(await gone()).toEqual(['/en/c/rentals', '/en/c/rentals/d2/~p/3', '/en/c/rentals/~p/2', '/ko/c/rentals', '/vi/c/rentals', '/vi/c/rentals/~p/2'])
  })
  it('one listing and the home page, named twice: each purged once, the other listing kept', async () => {
    expect(await (await purge({ paths: ['/listings/a1', '/', '/listings/a1'] })).json()).toEqual({ purged: 2 })
    expect(await gone()).toEqual(['/en', '/en/listings/a1', '/vi', '/vi/listings/a1'])
  })
})

describe('a pattern', () => {
  it('every allowed pattern purges the pages it names', async () => {
    const expected: Record<string, RegExp> = { '/listings/[id]': /\/listings\//, '/c/[category]': /\/c\//, '/schools/awards/[year]': /\/awards\// }
    expect(Object.keys(expected).sort()).toEqual(Object.keys(PURGE_PATTERNS).sort())
    for (const [path, type] of Object.entries(PURGE_PATTERNS)) {
      const before = await gone()
      expect((await purge({ patterns: [{ path, type }] })).status).toBe(200)
      expect((await gone()).filter((a) => !before.includes(a)), path).toEqual(PAGES.map(([a]) => a).filter((a) => expected[path].test(a)).sort())
    }
  })
  it('⛔ the other type matches no page, so it is refused', async () => {
    for (const [path, type] of Object.entries(PURGE_PATTERNS)) {
      expect((await purge({ patterns: [{ path, type: type === 'page' ? 'layout' : 'page' }] })).status, path).toBe(400)
    }
  })
  it('every pattern the app purges for a public page is allowed here', () => {
    const calls = execFileSync('git', ['grep', '-hE', '(revalidatePublicPath|purge)\\(.*\\[', '--', 'src/*.ts', 'src/*.tsx', ':!*.test.*'], { encoding: 'utf8' })
    const used = new Set([...calls.matchAll(/^[^*\n]*\b(?:revalidatePublicPath|purge)\((?:'|`\$\{AWARDS_PATH\})(\/[^'`]*\[[^'`]*)['`]/gm)].map((m) => m[1]))
    used.delete('/admin/users/[id]')
    expect([...used].sort()).toEqual(['/[year]', '/c/[category]', '/listings/[id]'])
  }, 30_000)
})

describe('a tag', () => {
  it('the later pages of one category', async () => {
    await purge({ tags: [pagedTag('jobs')] })
    expect(await gone()).toEqual(['/en/c/jobs/~p/2'])
  })
  it('only the two kinds the app purges', () => {
    for (const ok of ['browse-home', 'c-paged:rentals', 'c-paged:furniture-appliances']) expect(isPurgeTag(ok), ok).toBe(true)
    for (const no of ['', 'c-paged:', 'c-paged:a b', 'c-paged:A', 'hcmc-rent-index', '_N_T_/layout', '_N_T_/en', 'browse-home ']) expect(isPurgeTag(no), no).toBe(false)
  })
})

describe('⛔ refused as a whole, and nothing is purged', () => {
  it('paths that would purge nothing, or are not a public path', () => {
    for (const ok of ['/', '/search', '/c/teachers/d7', '/listings/cmA_1-x', '/schools/a.b']) expect(isPurgePath(ok), ok).toBe(true)
    for (const no of ['', 'schools', '//schools', '/schools/', '/schools?page=2', '/schools#x', '/a//b', '/../x', '/a/..', '/c/[category]', '/c/x/~p/2',
      '/en', '/vi/schools', '/ko/schools', '/zh-hans/schools', '/zh-Hans/schools', '/api/me', '/a%2Fb', '/a b', '/a\n', '/é', `/${'a'.repeat(256)}`]) expect(isPurgePath(no), no).toBe(false)
  })
  it('one bad entry, no entry, an unknown key, too many, not JSON', async () => {
    const bodies = [
      { paths: ['/schools', '/vi/schools'] }, { paths: ['/schools'], tags: ['_N_T_/layout'] }, { paths: ['/schools'], patterns: [{ path: '/[lang]', type: 'layout' }] },
      {}, { paths: [] }, { paths: ['/schools'], extra: 1 }, { paths: Array.from({ length: 3001 }, (_, i) => `/listings/x${i}`) }, { paths: '/schools' }, null, 'not json',
    ]
    for (const body of bodies) expect((await purge(body)).status, JSON.stringify(body)?.slice(0, 60)).toBe(400)
    expect((await purge({ paths: ['/schools'], extra: 'x'.repeat(300_000) })).status).toBe(413)
    expect(await gone()).toEqual([])
  })
  it('without the secret, or through the public proxy', async () => {
    const refused: Record<string, string>[] = [{ 'x-eno-internal': 'wrong' }, { 'x-real-ip': '203.0.113.9' }, { host: 'eno.vn' }]
    for (const headers of refused) {
      expect((await purge({ paths: ['/schools'] }, headers)).status).toBe(401)
    }
    expect(await gone()).toEqual([])
  })
})
