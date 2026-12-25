import { beforeEach, describe, expect, it, vi } from 'vitest'

// Google's return: whatever the state or the cookie holds, the visitor is redirected, never shown an error.
const h = vi.hoisted(() => ({ exchange: vi.fn(async () => ({ ok: false })) }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/supabase/server', () => ({ createSupabaseServer: async () => ({}) }))
vi.mock('@/lib/auth-finish', async () => {
  const { NextResponse } = await import('next/server')
  return { authRedirect: (to: string) => NextResponse.redirect(to), finishSignIn: async () => null }
})
vi.mock('@/lib/auth/google-oauth', () => ({
  canonicalAuthOrigin: () => 'https://eno.vn',
  exchangeCodeForIdToken: h.exchange,
  stateMatches: (a: string, b?: string) => a === b,
  txCookieName: (s: string) => `eno_g_${s.slice(0, 12)}`,
}))

const { GET } = await import('./route')

const STATE = 's'.repeat(43)
const COOKIE = `eno_g_${STATE.slice(0, 12)}`
const call = (state: string, cookie?: string) =>
  GET(new Request(`https://eno.vn/auth/google/callback?code=C&state=${state}`, { headers: cookie ? { cookie } : {} }))

beforeEach(() => { h.exchange.mockClear() })

describe('Google callback', () => {
  it.each([
    ['a cookie holding valid JSON null', STATE, `${COOKIE}=null`],
    ['a cookie whose fields are not text', STATE, `${COOKIE}=${encodeURIComponent(JSON.stringify({ s: STATE, n: 1, v: 2, next: { a: 1 } }))}`],
    ['a line break in the state', 'ab%0Acd', undefined],
    ['a bracket in the state', '((((', undefined],
  ])('%s: back to the sign-in form, nothing exchanged', async (_n, state, cookie) => {
    const r = await call(state, cookie)
    expect(r.headers.get('location')).toBe('https://eno.vn/signin?g=fallback&next=%2F')
    expect(h.exchange).not.toHaveBeenCalled()
  })

  it('our own state and cookie go on to the exchange', async () => {
    await call(STATE, `${COOKIE}=${encodeURIComponent(JSON.stringify({ s: STATE, n: 'n', v: 'v', next: '/post' }))}`)
    expect(h.exchange).toHaveBeenCalledWith('C', 'https://eno.vn', 'v')
  })
})
