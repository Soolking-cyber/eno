import { describe, expect, it, vi } from 'vitest'
import { createRequire } from 'node:module'

/**
 * ⛔ A PAGE PAST A SCOPE'S LAST IS A 404 KEPT A MINUTE (category-pages-server.ts, 2026-12-10). Measured with Next's own
 * unstable_cache inside the store an ISR render runs in (`prerender-legacy`), not a mock of it: the render's revalidate — what
 * the stored 404 is kept for — drops from the page's 21600 to 60, and the answer is the 404.
 */
vi.mock('server-only', () => ({}))

const require = createRequire(import.meta.url)
// Next's storage reads the global its server sets up before any render.
;(globalThis as { AsyncLocalStorage?: unknown }).AsyncLocalStorage ??= require('node:async_hooks').AsyncLocalStorage
const { workAsyncStorage } = require('next/dist/server/app-render/work-async-storage.external.js')
const { workUnitAsyncStorage } = require('next/dist/server/app-render/work-unit-async-storage.external.js')
const { isHTTPAccessFallbackError, getAccessFallbackHTTPStatus } = require('next/dist/client/components/http-access-fallback/http-access-fallback.js')

const isrRender = (revalidate: number) => {
  const incrementalCache = { generateSimpleCacheKey: async (k: string) => k, get: async () => null, set: async () => {}, isOnDemandRevalidate: false }
  const work = {
    route: '/[lang]/c/[category]/(index)/~p/[page]', page: '/[lang]/c/[category]/(index)/~p/[page]/page', incrementalCache,
    nextFetchId: 1, isOnDemandRevalidate: false, isDraftMode: false, pendingRevalidates: {}, isStaticGeneration: true,
  }
  const unit = { type: 'prerender-legacy', phase: 'render', revalidate, expire: Infinity, stale: Infinity, tags: null, implicitTags: { tags: [], expirationsByCacheKind: new Map() }, rootParams: {} }
  return { unit, run: (fn: () => Promise<unknown>) => workAsyncStorage.run(work, () => workUnitAsyncStorage.run(unit, fn)) }
}

describe('pastLastPage', () => {
  it('answers the 404 and leaves the ISR render a 60-second revalidate (the page\'s own is 6 h)', async () => {
    const { PAST_LAST_REVALIDATE, pastLastPage } = await import('./category-pages-server')
    expect(PAST_LAST_REVALIDATE).toBe(60)
    const render = isrRender(21600)
    const err = await render.run(() => pastLastPage()).catch((e: unknown) => e)
    expect(isHTTPAccessFallbackError(err)).toBe(true)
    expect(getAccessFallbackHTTPStatus(err)).toBe(404)
    expect(render.unit.revalidate).toBe(60)
  })

  it('tagPagedRender: the render carries its category\'s tag (what a purge of that category expires) and keeps its ISR window', async () => {
    const { tagPagedRender } = await import('./category-pages-server')
    const render = isrRender(21600)
    ;(render.unit as { tags: string[] | null }).tags = ['_N_T_/en/c/teachers/~p/2']
    await render.run(() => tagPagedRender('teachers'))
    expect(render.unit.tags).toEqual(['_N_T_/en/c/teachers/~p/2', 'c-paged:teachers'])
    expect(render.unit.revalidate).toBe(21600)
  })

  it('never lengthens a render that is already shorter', async () => {
    const { pastLastPage } = await import('./category-pages-server')
    const render = isrRender(30)
    await render.run(() => pastLastPage()).catch(() => undefined)
    expect(render.unit.revalidate).toBe(30)
  })
})
