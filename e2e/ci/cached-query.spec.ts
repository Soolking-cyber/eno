import { test, expect } from '@playwright/test'

// ─────────────────────────────────────────────────────────────────────────────
// A CACHED PAGE NEVER CARRIES ANOTHER VISITOR'S QUERY (scripts/patch-next-ssg-query.mjs, 2026-12-21).
//
// Next rendered a page it caches with the request's URL and query in the RSC payload (row 0's `c` and `q`), and kept it
// under the path alone: on the live site `/c/property?q=zqlivecheck2` answered with a page holding `zqlivecheck1`, and
// `/signin` held the first visitor's `?next=` path. The patch renders a cached page without the query. Two visitors here,
// two searches, and neither page may hold either; a page that is NOT cached still gets its query.
//
// ⛔ Fixture-backed like the rest of e2e/ci (scripts/ci-fixtures.ts). Never point E2E_CI_BASE at production.
// ─────────────────────────────────────────────────────────────────────────────

// A category page is rendered on its FIRST request and cached (generateStaticParams returns []), so the first request here must
// be the one that makes it, or this proves nothing: one category per attempt (playwright.config.ts retries once), none that
// another spec loads, and the first answer must be a MISS.
const CATEGORY_PER_ATTEMPT = ['/c/books-stationery', '/c/food-drink']
const EN = { headers: { 'accept-language': 'en' } }

test('a cached page holds no visitor\'s query', async ({ request }, testInfo) => {
  const path = CATEGORY_PER_ATTEMPT[testInfo.retry]
  expect(path, 'no category left for this attempt').toBeTruthy()
  const run = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`
  const first = `zqfirst${run}`
  const second = `zqsecond${run}`

  const a = await request.get(`${path}?q=${first}`, EN)
  expect(a.status()).toBe(200)
  expect(a.headers()['x-nextjs-cache'], `${path} was already cached: this run cannot show the leak`).toBe('MISS')
  expect((await a.text()).includes(first), `${path}: the cached render kept the request's own query`).toBe(false)

  const b = await request.get(`${path}?q=${second}`, EN)
  expect(b.status()).toBe(200)
  expect(b.headers()['x-nextjs-cache']).toBe('HIT')
  const bHtml = await b.text()
  expect(bHtml.includes(first), `${path}: the second visitor's page holds the first visitor's search`).toBe(false)
  expect(bHtml.includes(second), `${path}: a cache hit holds the request's query`).toBe(false)

  const plain = await (await request.get(path, EN)).text()
  expect(plain.includes(first) || plain.includes(second), `${path}: the plain page holds a visitor's search`).toBe(false)
})

// The other side: a page rendered per request still gets its URL and query (Next writes them into every render). If a later
// Next treated these renders as cached too, the patch would hide the query from pages that read it.
test('a page rendered per request still carries its own query', async ({ request }) => {
  const marker = `zqdyn${Date.now().toString(36)}`
  const r = await request.get(`/teachers/join?zqdyn=${marker}`, EN)
  expect(r.status()).toBe(200)
  expect(r.headers()['cache-control'] ?? '', '/teachers/join is no longer rendered per request: pick another page').toMatch(/no-store/)
  expect((await r.text()).includes(marker), 'a per-request render lost its query').toBe(true)
})
