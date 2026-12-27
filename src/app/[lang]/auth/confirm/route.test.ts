import { beforeEach, describe, expect, it, vi } from 'vitest'

/** /auth/confirm asks GoTrue only for a link this server signed (src/lib/auth/link-signature.ts). */
const h = vi.hoisted(() => ({ asked: [] as unknown[] }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/supabase/server', () => ({ createSupabaseServer: async () => ({ auth: { verifyOtp: async (a: unknown) => { h.asked.push(a); return { data: { user: { id: 'u' } }, error: null } } } }) }))
vi.mock('@/lib/auth-finish', () => ({ authRedirect: (to: string) => new Response(null, { status: 303, headers: { location: to } }), finishSignIn: () => new Response('in') }))

process.env.SUPABASE_SECRET_KEY = 'test-secret'
const { GET } = await import('./route')
const { signSignInLink } = await import('@/lib/auth/link-signature')
const open = (q: Record<string, string>) => GET(new Request(`https://eno.vn/auth/confirm?${new URLSearchParams(q)}`))
const HASH = 'a'.repeat(56)

beforeEach(() => { h.asked = [] })

describe('/auth/confirm', () => {
  it('a link we signed signs in', async () => {
    const res = await open({ token_hash: HASH, type: 'magiclink', sig: signSignInLink(HASH, 'magiclink')!, next: '/' })
    expect(await res.text()).toBe('in')
    expect(h.asked).toEqual([{ type: 'magiclink', token_hash: HASH }])
  })

  it('⛔ no signature, a wrong one, or one for another hash or type: refused, and GoTrue is not asked', async () => {
    const sig = signSignInLink(HASH, 'magiclink')!
    for (const q of [
      { token_hash: HASH, type: 'magiclink' },
      { token_hash: HASH, type: 'magiclink', sig: 'x' },
      { token_hash: HASH, type: 'magiclink', sig: sig.slice(0, -1) + (sig.endsWith('A') ? 'B' : 'A') },
      { token_hash: 'b'.repeat(56), type: 'magiclink', sig },
      { token_hash: HASH, type: 'signup', sig },
    ]) expect((await open(q as Record<string, string>)).status).toBe(303)
    expect(h.asked).toEqual([])
  })

  it('without a key nothing signs and nothing passes', () => {
    const was = process.env.SUPABASE_SECRET_KEY
    delete process.env.SUPABASE_SECRET_KEY
    expect(signSignInLink(HASH, 'magiclink')).toBeNull()
    process.env.SUPABASE_SECRET_KEY = was
  })
})
