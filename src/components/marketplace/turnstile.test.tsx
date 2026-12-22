// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render } from '@testing-library/react'

// ── A widget error is not the end of a sign-in (2026-12-22) ──────────────────────────────────────────────
// Real visitors were refused `captcha_failed` because getToken() gave up at the widget's first error, or answered
// "no token" when the button was pressed before Cloudflare's script had loaded.

type Opts = { callback: (t: string) => void; 'error-callback': (c?: string) => unknown; 'before-interactive-callback': () => void }
let opts: Opts
const api = { render: vi.fn((_el: HTMLElement, o: unknown) => { opts = o as Opts; return 'w1' }), execute: vi.fn(), reset: vi.fn(), remove: vi.fn() }
let hook: { getToken: () => Promise<string | undefined>; lastErrorRef: { current: string | null } }

async function mount() {
  vi.resetModules()
  const { useTurnstile } = await import('./turnstile')
  function Host() {
    const t = useTurnstile()
    hook = t
    return <t.Widget />
  }
  render(<Host />)
  await act(async () => { await vi.advanceTimersByTimeAsync(0) })
}
/** What a getToken() promise holds right now. */
function watch(p: Promise<string | undefined>) {
  const s = { done: false, token: undefined as string | undefined }
  void p.then((t) => { s.done = true; s.token = t })
  return s
}
const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })
const script = () => document.head.querySelector<HTMLScriptElement>('script[src*="turnstile"]')

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubEnv('NEXT_PUBLIC_TURNSTILE_SITE_KEY', 'site-key')
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  window.turnstile = api as unknown as typeof window.turnstile
  api.render.mockClear(); api.execute.mockClear()
})
afterEach(() => {
  cleanup()
  document.head.querySelectorAll('script').forEach((s) => s.remove())
  delete window.turnstile
  vi.unstubAllEnvs(); vi.restoreAllMocks(); vi.useRealTimers()
})

describe('getToken', () => {
  it.each(['300030', '600010', '110600', '110620', '200500'])('⛔ waits through %s, which Cloudflare retries by itself', async (code) => {
    await mount()
    const s = watch(hook.getToken())
    await pass(2000)
    opts['error-callback'](code)
    await pass(16_000)
    expect(s.done).toBe(false)
    opts.callback('late-token')
    await pass(0)
    expect(s).toEqual({ done: true, token: 'late-token' })
  })

  it.each(['110200', '110100', '400020', '200100', undefined])('ends at once on %s, which no retry mends', async (code) => {
    await mount()
    const s = watch(hook.getToken())
    opts['error-callback'](code)
    await pass(0)
    expect(s).toEqual({ done: true, token: undefined })
    expect(hook.lastErrorRef.current).toBe(code ?? null)
  })

  it('a widget that keeps failing still settles: 30 s from its first failure, not from its last', async () => {
    await mount()
    const s = watch(hook.getToken())
    opts['error-callback']('600010')
    for (let i = 0; i < 3; i++) { await pass(8000); opts['error-callback']('600010') }
    expect(s.done).toBe(false)
    await pass(6000)
    expect(s).toEqual({ done: true, token: undefined })
  })

  it('a failure during a visible challenge keeps the two minutes', async () => {
    await mount()
    const s = watch(hook.getToken())
    opts['before-interactive-callback']()
    opts['error-callback']('600010')
    await pass(100_000)
    expect(s.done).toBe(false)
    await pass(20_000)
    expect(s.done).toBe(true)
  })

  it('a silent widget still settles after 15 s', async () => {
    await mount()
    const s = watch(hook.getToken())
    await pass(14_900)
    expect(s.done).toBe(false)
    await pass(200)
    expect(s).toEqual({ done: true, token: undefined })
  })

  it('⛔ pressed before the script has loaded: waits for it, then mints', async () => {
    delete window.turnstile
    await mount()
    const s = watch(hook.getToken())
    await pass(3000)
    expect(s.done).toBe(false)
    window.turnstile = api as unknown as typeof window.turnstile
    script()!.onload!(new Event('load'))
    await pass(0)
    expect(api.execute).toHaveBeenCalledTimes(1)
    opts.callback('tok')
    await pass(0)
    expect(s.token).toBe('tok')
  })

  it('a script that failed to load is asked for once more at the press', async () => {
    delete window.turnstile
    await mount()
    const first = script()!
    first.remove()
    first.onerror!(new Event('error'))
    await pass(0)
    const s = watch(hook.getToken())
    await pass(0)
    expect(script()).not.toBeNull()
    script()!.onerror!(new Event('error'))
    await pass(0)
    expect(s).toEqual({ done: true, token: undefined })
  })

  it('no site key: answers at once, as before', async () => {
    vi.stubEnv('NEXT_PUBLIC_TURNSTILE_SITE_KEY', '')
    await mount()
    const s = watch(hook.getToken())
    await pass(0)
    expect(s).toEqual({ done: true, token: undefined })
  })
})
