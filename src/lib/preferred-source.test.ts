// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest'

beforeEach(() => {
  vi.resetModules()
  delete window.PREFERRED_SOURCE
  document.head.querySelectorAll('script[src*="news.google.com"]').forEach((s) => s.remove())
})

type Api = { init: () => void; addPreferredSource: () => void }
/** Google's library "loads": it calls every queued callback with its api, as publisher.js does. */
const libraryLoads = (api: Api) => { for (const f of window.PREFERRED_SOURCE as unknown as Array<(a: Api) => void>) f(api) }

describe('Google\'s preferred-sources library (owner 2026-11-30: "add us … without leaving eno")', () => {
  it('loads once, in MANUAL mode (Google reads the attribute on the script tag), from news.google.com', async () => {
    const { preloadPreferredSource } = await import('./preferred-source')
    preloadPreferredSource()
    preloadPreferredSource()
    const tags = document.head.querySelectorAll<HTMLScriptElement>('script[src="https://news.google.com/swg/js/v1/publisher.js"]')
    expect(tags).toHaveLength(1)
    expect(tags[0].getAttribute('preferred-sources-control')).toBe('manual')
    expect(tags[0].async).toBe(true)
  })

  it('not ready: false, so the tick opens Google\'s page instead; ready: Google\'s own confirmation, inside the tap', async () => {
    const { preloadPreferredSource, addPreferredSourceNow } = await import('./preferred-source')
    expect(addPreferredSourceNow()).toBe(false)
    preloadPreferredSource()
    expect(addPreferredSourceNow()).toBe(false)
    const api = { init: vi.fn(), addPreferredSource: vi.fn() }
    libraryLoads(api)
    expect(api.init).not.toHaveBeenCalled() // nothing of Google's runs until the tick
    expect(addPreferredSourceNow()).toBe(true)
    expect(api.addPreferredSource).toHaveBeenCalledTimes(1)
  })

  it('a library that throws falls back (false), never breaks the tick', async () => {
    const { preloadPreferredSource, addPreferredSourceNow } = await import('./preferred-source')
    preloadPreferredSource()
    libraryLoads({ init: () => { throw new Error('x') }, addPreferredSource: () => { throw new Error('blocked') } })
    expect(addPreferredSourceNow()).toBe(false)
  })
})
