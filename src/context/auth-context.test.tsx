// @vitest-environment jsdom
/**
 * ⛔ THE ANONYMOUS-VISITOR GATE, PINNED IN BOTH DIRECTIONS.
 *
 * The change under test stops `AuthProvider` from importing `@/lib/supabase/browser` on the idle
 * timer for a visitor who has no session. Measured on production 2026-08-23 (headless chromium,
 * mobile emulation, 4x CPU throttle): that import cost **66,265 B transferred, 54,766 B (83%)
 * counted as unused** by PSI's "Reduce unused JavaScript" audit — 51% of the whole 105 KiB audit —
 * and it happened on every visit at t=0.85–1.12s.
 *
 * ⚠️ THE FAILURE MODE OF THAT SAVING IS SIGNING A REAL USER OUT, so the tests below are weighted
 * almost entirely toward the *positive* direction: one anonymous shape must skip the import, and
 * every shape a genuinely-signed-in or mid-sign-in browser can present must still take it. The
 * cookie shapes are not invented — they are the keys @supabase/ssr 0.12.4 and @supabase/auth-js
 * actually write through `document.cookie`:
 *   · `sb-<ref>-auth-token`                          the session (supabase-js `defaultStorageKey`)
 *   · `sb-<ref>-auth-token.0` / `.1` / …             chunker.js, once the session exceeds 3180 B
 *   · `sb-<ref>-auth-token-code-verifier`            auth-js helpers.js:340, legacy single slot
 *   · `sb-<ref>-auth-token-flows-code-verifier`      helpers.js:305, the pending-flow index
 *   · `sb-<ref>-auth-token-flow-<id>-code-verifier`  helpers.js:303, one per in-flight PKCE flow
 * The last three are the PKCE-mid-flight case: a browser that is *becoming* signed in holds them
 * and NO session cookie, which is exactly what a regex anchored on `-auth-token=` would miss.
 */
import React from 'react'
import { cleanup, render, screen, act } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AuthProvider, shouldBootAuth, useAuth, type AuthBootProbe, OtherDevicesNotSignedOut } from './auth-context'
import { BEFORE_SIGN_OUT_EVENT, SIGN_OUT_FLUSH_WAIT_MS, type BeforeSignOutDetail } from '@/lib/api/acting-account'
import { __resetClientSignalForTests, noteClientCreated } from '@/lib/supabase/client-signal'

/** The live project ref, so the shapes below are byte-identical to production cookie names. */
const KEY = 'sb-xihiryllwmjoouipkyhw-auth-token'

const createSupabaseBrowser = vi.hoisted(() => vi.fn())
vi.mock('@/lib/supabase/browser', () => ({ createSupabaseBrowser }))
vi.mock('next/navigation', () => ({
  useRouter: () => ({ replace: vi.fn(), push: vi.fn(), refresh: vi.fn() }),
  usePathname: () => '/',
}))
vi.mock('@/lib/analytics', () => ({ trackSignUp: vi.fn() }))
const clearDraftPhotos = vi.hoisted(() => vi.fn(() => Promise.resolve()))
vi.mock('@/lib/post-draft-photos', () => ({ clearDraftPhotos }))
// The sign-in dialog is next/dynamic: whether its import lands inside a test depends on the runner's timing (under bun test it
// does, and the real dialog needs a LanguageProvider these tests do not mount). These tests are about booting supabase-js.
vi.mock('@/components/marketplace/sign-in-dialog', () => ({ SignInDialog: () => null }))

function fakeClient() {
  return {
    auth: {
      getSession: () => Promise.resolve({ data: { session: null } }),
      onAuthStateChange: () => ({ data: { subscription: { unsubscribe: () => {} } } }),
    },
  }
}

/** jsdom keeps cookies for the whole file, so each test starts from a clean jar. */
function resetCookies(): void {
  for (const entry of document.cookie.split(';')) {
    const name = entry.split('=')[0]?.trim()
    if (name) document.cookie = `${name}=; path=/; max-age=0`
  }
}

function Probe() {
  const { user, loading, openSignIn } = useAuth()
  return (
    <button type="button" onClick={() => openSignIn()}>
      {loading ? 'loading' : user ? 'in' : 'out'}
    </button>
  )
}

/** Render the provider and run past the 1500ms fallback trigger (jsdom has no requestIdleCallback,
 *  so the provider takes the setTimeout branch — the same branch Safari takes). */
async function mountAndIdle(): Promise<void> {
  render(<AuthProvider><Probe /></AuthProvider>)
  await act(async () => { vi.advanceTimersByTime(5000) })
}

beforeEach(() => {
  vi.useFakeTimers()
  createSupabaseBrowser.mockReset()
  createSupabaseBrowser.mockImplementation(fakeClient)
  resetCookies()
  __resetClientSignalForTests()
})

afterEach(() => {
  // ⚠️ EXPLICIT — this suite runs without vitest `globals`, so Testing Library's automatic
  // cleanup never registers and every render would stack in the same document.body.
  cleanup()
  vi.useRealTimers()
})

describe('AuthProvider — anonymous visitors never boot supabase-js', () => {
  it('does NOT import the client for a jar holding only the app\'s own guest cookies', async () => {
    // What an anonymous production load actually leaves behind: the language cookie
    // (language-context.tsx:42), the consent level (lib/consent.ts:47) and, for an ad click, the
    // first-touch attribution cookie (lib/attribution.ts:114). None of them start with `sb-`.
    document.cookie = 'lang=en; path=/'
    document.cookie = 'eno-consent=all; path=/'
    document.cookie = 'eno_attr=meta.cpc; path=/'
    await mountAndIdle()
    expect(createSupabaseBrowser).not.toHaveBeenCalled()
    // ⚠️ AND IT RESOLVES, rather than sitting on `loading` forever. A gate that skipped the boot
    // without settling the state would hang every `loading`-gated consumer in the app.
    expect(screen.getByRole('button').textContent).toBe('out')
  })

  it('⛔ a touch, a key, a scroll alone no longer boot it (speed plan item 7: 66 KB + 141–388 ms landed on that touch)', async () => {
    document.cookie = 'lang=en; path=/'
    await mountAndIdle()
    for (const type of ['pointerdown', 'keydown', 'touchstart', 'scroll', 'focus', 'pageshow']) {
      await act(async () => { window.dispatchEvent(new Event(type)) })
    }
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')) })
    expect(createSupabaseBrowser).not.toHaveBeenCalled()
    expect(screen.getByRole('button').textContent).toBe('out')
  })

  it.each(['pointerdown', 'keydown', 'focus', 'pageshow'])('…but once a session cookie appears (signed in in another tab), a %s boots it', async (type) => {
    document.cookie = 'lang=en; path=/'
    await mountAndIdle()
    await act(async () => { window.dispatchEvent(new Event(type)) })
    expect(createSupabaseBrowser).not.toHaveBeenCalled()
    document.cookie = `${KEY}=base64-aaa; path=/`
    await act(async () => { window.dispatchEvent(new Event(type)) })
    expect(createSupabaseBrowser).toHaveBeenCalledTimes(1)
  })

  it('…and so does returning to the tab', async () => {
    document.cookie = 'lang=en; path=/'
    await mountAndIdle()
    document.cookie = `${KEY}=base64-aaa; path=/`
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')) })
    expect(createSupabaseBrowser).toHaveBeenCalledTimes(1)
  })

  it('⛔ a Supabase client created anywhere in the document boots it — the sign-in form before its first call', async () => {
    document.cookie = 'lang=en; path=/'
    await mountAndIdle()
    expect(createSupabaseBrowser).not.toHaveBeenCalled()
    await act(async () => { noteClientCreated() })
    expect(createSupabaseBrowser).toHaveBeenCalledTimes(1)
  })

  it('⛔ …even one created BEFORE the provider mounted (a child effect runs first): the signal replays', async () => {
    document.cookie = 'lang=en; path=/'
    noteClientCreated()
    await mountAndIdle()
    expect(createSupabaseBrowser).toHaveBeenCalledTimes(1)
  })

  it('⛔ a getSession() that answers null AFTER SIGNED_IN does not sign the visitor back out', async () => {
    document.cookie = 'lang=en; path=/'
    let resolveSession: (v: { data: { session: null } }) => void = () => {}
    createSupabaseBrowser.mockImplementation(() => ({
      auth: {
        getSession: () => new Promise((r) => { resolveSession = r }),
        onAuthStateChange: (cb: (event: string, session: unknown) => void) => {
          queueMicrotask(() => cb('SIGNED_IN', { user: { id: 'u1' } }))
          return { data: { subscription: { unsubscribe: () => {} } } }
        },
      },
    }))
    await mountAndIdle()
    await act(async () => { noteClientCreated() })
    expect(screen.getByRole('button').textContent).toBe('in')
    await act(async () => { resolveSession({ data: { session: null } }) })
    expect(screen.getByRole('button').textContent).toBe('in')
  })

  it('boots when the sign-in dialog is opened, so onAuthStateChange exists before the OTP lands', async () => {
    document.cookie = 'lang=en; path=/'
    await mountAndIdle()
    expect(createSupabaseBrowser).not.toHaveBeenCalled()
    // openSignIn() — the same call every gated action in the app makes.
    await act(async () => { screen.getByRole('button').click() })
    expect(createSupabaseBrowser).toHaveBeenCalledTimes(1)
  })

  it('boots when a feature dispatches eno:require-signin (visual-search fires it off a 401)', async () => {
    document.cookie = 'lang=en; path=/'
    await mountAndIdle()
    expect(createSupabaseBrowser).not.toHaveBeenCalled()
    await act(async () => { window.dispatchEvent(new CustomEvent('eno:require-signin')) })
    expect(createSupabaseBrowser).toHaveBeenCalledTimes(1)
  })
})

describe('AuthProvider — every signed-in / mid-sign-in cookie shape still boots', () => {
  const shapes: Array<[string, string]> = [
    ['the session cookie', `${KEY}=base64-eyJhY2Nlc3NfdG9rZW4iOiJ4In0`],
    ['a chunked session (chunker.js writes `${key}.${i}`)', `${KEY}.0=base64-aaa; ${KEY}.1=bbb`],
    ['a session under a DIFFERENT project ref', 'sb-someotherprojectref-auth-token=base64-aaa'],
    ['PKCE mid-flight: legacy verifier only, no session', `${KEY}-code-verifier=base64-ddd`],
    ['PKCE mid-flight: a per-flow verifier slot', `${KEY}-flow-3b8ee57b9a6000f16d22d8288df0140f-code-verifier=base64-aaa`],
    ['PKCE mid-flight: the pending-flow index', `${KEY}-flows-code-verifier=base64-ccc`],
    ['a legacy auth-helpers pair', 'sb-access-token=aaa; sb-refresh-token=bbb'],
    ['the session cookie behind other cookies', `lang=en; eno-consent=all; ${KEY}=base64-aaa`],
  ]

  for (const [name, jar] of shapes) {
    it(`boots for ${name}`, async () => {
      for (const c of jar.split(';')) document.cookie = `${c.trim()}; path=/`
      await mountAndIdle()
      expect(createSupabaseBrowser).toHaveBeenCalledTimes(1)
    })
  }
})

/**
 * The predicate on its own, where the signals that are not cookies (URL, route, native) can be
 * driven directly — jsdom cannot be navigated to `/auth/escape` or handed a Capacitor bridge.
 */
describe('shouldBootAuth', () => {
  const anon: AuthBootProbe = {
    cookie: 'lang=en; eno-consent=all',
    hash: '',
    search: '',
    pathname: '/',
    userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X) AppleWebKit/605.1.15',
    capacitorNative: false,
  }
  const probe = (over: Partial<AuthBootProbe>): AuthBootProbe => ({ ...anon, ...over })

  it('is false for a plain anonymous visitor on a plain page', () => {
    expect(shouldBootAuth(anon)).toBe(false)
  })

  it('is false when the jar is completely empty', () => {
    expect(shouldBootAuth(probe({ cookie: '' }))).toBe(false)
  })

  it.each([
    ['session', `${KEY}=base64-aaa`],
    ['chunk 0', `${KEY}.0=base64-aaa`],
    ['chunk 10 (two digits)', `${KEY}.10=base64-aaa`],
    ['legacy code verifier', `${KEY}-code-verifier=base64-ddd`],
    ['flow verifier slot', `${KEY}-flow-cde94e035580e50df42d6d16fc8bc011-code-verifier=base64-bbb`],
    ['flows index', `${KEY}-flows-code-verifier=base64-ccc`],
    ['other project ref', 'sb-otherref-auth-token=base64-aaa'],
    ['legacy sb-access-token', 'sb-access-token=aaa'],
    ['not first in the jar', `lang=en; ${KEY}=base64-aaa`],
    ['first in the jar', `${KEY}=base64-aaa; lang=en`],
  ])('is true for a %s cookie', (_label, cookie) => {
    expect(shouldBootAuth(probe({ cookie }))).toBe(true)
  })

  /**
   * ⚠️ THE ANCHOR IS LOAD-BEARING. Without `(?:^|;\s*)` any cookie whose VALUE happened to contain
   * `sb-` would boot the client for every anonymous visitor and silently undo the whole saving —
   * a failure nothing would ever alert on, because the app would still work perfectly.
   */
  it.each([
    ['a value containing sb-', 'ref=partner-sb-auth-token'],
    ['a name merely ending in sb-something', 'websb-auth-token=1'],
    ['a name containing sb- mid-string', 'x_sb-auth-token=1'],
  ])('is false for %s', (_label, cookie) => {
    expect(shouldBootAuth(probe({ cookie }))).toBe(false)
  })

  it.each([
    ['implicit-flow fragment', { hash: '#access_token=abc&refresh_token=def&expires_in=3600' }],
    ['a refresh token alone in the fragment', { hash: '#refresh_token=def' }],
    ['a provider error in the fragment', { hash: '#error=access_denied&error_description=nope' }],
    ['a PKCE code in the query', { search: '?code=8bd0d3b7-1c9e' }],
    ['a magic-link token_hash', { search: '?token_hash=pkce_abc&type=magiclink' }],
    ['the /signin page', { pathname: '/signin' }],
    ['the browser-escape handoff page', { pathname: '/auth/escape' }],
    ['the OAuth callback', { pathname: '/auth/callback' }],
    ['the Capacitor WebView', { capacitorNative: true }],
    ['the iOS embedded tabs WebView', { userAgent: 'Mozilla/5.0 (iPhone) EnoNativeTabs' }],
    ['the Capacitor UA marker', { userAgent: 'Mozilla/5.0 (iPhone) EnoNativeApp/1' }],
  ])('is true on %s even with an empty cookie jar', (_label, over) => {
    expect(shouldBootAuth(probe({ cookie: '', ...over }))).toBe(true)
  })

  /** ⚠️ Route matching must not widen to look-alikes; those pages mount no auth surface. */
  it.each(['/signin-help', '/authors', '/authors/jane', '/saved', '/messages/abc'])(
    'is false on the look-alike route %s',
    (pathname) => {
      expect(shouldBootAuth(probe({ cookie: '', pathname }))).toBe(false)
    },
  )

  it('is true for /auth and /signin with no trailing segment', () => {
    expect(shouldBootAuth(probe({ cookie: '', pathname: '/auth' }))).toBe(true)
    expect(shouldBootAuth(probe({ cookie: '', pathname: '/signin' }))).toBe(true)
  })

  /** A listing id that merely contains the word is not an auth signal. */
  it('is false for an unrelated query param that only mentions a token', () => {
    expect(shouldBootAuth(probe({ cookie: '', search: '?q=access_token' }))).toBe(false)
  })
})

describe('AuthProvider — signOut leaves nothing of the seller behind on a shared device', () => {
  /** Node 25 ships its own global `localStorage` that shadows jsdom's and has no working methods
   *  without --localstorage-file, so the suite stubs one (as favorites-context.test.tsx does). */
  function memoryStorage(): Storage {
    const map = new Map<string, string>()
    return {
      get length() { return map.size },
      key: (i: number) => [...map.keys()][i] ?? null,
      getItem: (k: string) => (map.has(k) ? map.get(k)! : null),
      setItem: (k: string, v: string) => { map.set(k, String(v)) },
      removeItem: (k: string) => { map.delete(k) },
      clear: () => { map.clear() },
    } as Storage
  }
  beforeEach(() => { vi.stubGlobal('localStorage', memoryStorage()) })
  afterEach(() => { vi.unstubAllGlobals() })

  function SignOutProbe() {
    const { signOut } = useAuth()
    return <button type="button" onClick={() => { void signOut() }}>sign out</button>
  }

  describe('"Sign out" ends this browser only: a phone stays signed in when a laptop signs out', () => {
    function ScopeProbe({ opts }: { opts?: unknown }) {
      const { signOut } = useAuth()
      return <button type="button" onClick={() => { void (signOut as (o?: unknown) => Promise<void>)(opts) }}>sign out</button>
    }
    it.each([
      ['no option at all', undefined, 'local'],
      ['a click event handed straight to it by an onClick', { type: 'click', target: {} }, 'local'],
      ['an explicit local', { scope: 'local' }, 'local'],
      ['an explicit global, the only way to end every device', { scope: 'global' }, 'global'],
    ])('%s', async (_, opts, scope) => {
      const signOut = vi.fn(() => Promise.resolve({ error: null }))
      createSupabaseBrowser.mockImplementation(() => ({ auth: { ...fakeClient().auth, signOut } }))
      render(<AuthProvider><ScopeProbe opts={opts} /></AuthProvider>)
      await act(async () => { screen.getByRole('button').click() })
      await act(async () => { await vi.dynamicImportSettled() })
      expect(signOut).toHaveBeenCalledWith({ scope })
    })

    it('⛔ tells the server first, with the session’s own token and NO cookie — and a server that never answers does not hold the sign-out', async () => {
      const order: string[] = []
      const inits: Array<RequestInit | undefined> = []
      const signOut = vi.fn(() => { order.push('signed out'); return Promise.resolve({ error: null }) })
      createSupabaseBrowser.mockImplementation(() => ({ auth: { ...fakeClient().auth, getSession: () => Promise.resolve({ data: { session: { access_token: 'tok' } } }), signOut } }) as never)
      vi.stubGlobal('fetch', vi.fn((url: string, init?: RequestInit) => {
        if (String(url) !== '/api/auth/signed-out') return Promise.resolve(new Response('{}'))
        order.push('note'); inits.push(init)
        return new Promise(() => {}) // never answers
      }))
      render(<AuthProvider><ScopeProbe /></AuthProvider>)
      await act(async () => { screen.getByRole('button').click() })
      await act(async () => { await vi.dynamicImportSettled() })
      expect(order).toEqual(['note', 'signed out'])
      // Asserted HERE, not inside the fake fetch: the note swallows what its fetch throws. A cookie would let the answer set a new session.
      expect(inits).toEqual([{ method: 'POST', keepalive: true, credentials: 'omit', headers: { authorization: 'Bearer tok' } }])
    })
    it('⛔ a token that cannot be read in time (a refresh on a bad connection) holds the sign-out one second at most', async () => {
      const signOut = vi.fn(() => Promise.resolve({ error: null }))
      let boot = true // the provider's own first read answers; the sign-out's never does
      createSupabaseBrowser.mockImplementation(() => ({ auth: { ...fakeClient().auth, getSession: () => (boot ? Promise.resolve({ data: { session: null } }) : new Promise(() => {})), signOut } }) as never)
      render(<AuthProvider><ScopeProbe /></AuthProvider>)
      await act(async () => { await vi.dynamicImportSettled() })
      boot = false
      await act(async () => { screen.getByRole('button').click(); await vi.dynamicImportSettled() })
      expect(signOut).not.toHaveBeenCalled()
      await act(async () => { await vi.advanceTimersByTimeAsync(1_000) })
      expect(signOut).toHaveBeenCalledWith({ scope: 'local' })
    })

    function Failing({ opts, onError }: { opts?: { scope: 'global' | 'local' }; onError: (e: unknown) => void }) {
      const { signOut } = useAuth()
      return <button type="button" onClick={() => { signOut(opts).catch(onError) }}>sign out</button>
    }
    const failing = async (opts?: { scope: 'global' | 'local' }) => {
      const onError = vi.fn()
      createSupabaseBrowser.mockImplementation(() => ({ auth: { ...fakeClient().auth, signOut: () => Promise.resolve({ error: new Error('network') }) } }))
      localStorage.setItem('eno-listing-draft', '{"title":"kept"}')
      render(<AuthProvider><Failing opts={opts} onError={onError} /></AuthProvider>)
      await act(async () => { screen.getByRole('button').click() })
      await act(async () => { await vi.dynamicImportSettled() })
      return onError
    }
    it('"all devices" that failed says so, and this device is still cleaned: the library has signed it out either way', async () => {
      const onError = await failing({ scope: 'global' })
      expect(onError.mock.calls[0][0]).toBeInstanceOf(OtherDevicesNotSignedOut)
      expect(localStorage.getItem('eno-listing-draft')).toBeNull()
    })
    it('a plain sign-out that failed carries on as it always has', async () => {
      const onError = await failing()
      expect(onError).not.toHaveBeenCalled()
      expect(localStorage.getItem('eno-listing-draft')).toBeNull()
    })
  })

  it('drops the unpublished /post draft: the text in localStorage AND the photos in IndexedDB', async () => {
    createSupabaseBrowser.mockImplementation(() => ({
      auth: { ...fakeClient().auth, signOut: () => Promise.resolve({ error: null }) },
    }))
    clearDraftPhotos.mockClear()
    localStorage.setItem('eno-listing-draft', JSON.stringify({ savedAt: Date.now(), title: 'iPhone 13', photoCount: 3 }))
    render(<AuthProvider><SignOutProbe /></AuthProvider>)
    await act(async () => { screen.getByRole('button').click() })
    await act(async () => { await vi.dynamicImportSettled() })
    expect(localStorage.getItem('eno-listing-draft')).toBeNull()
    expect(clearDraftPhotos).toHaveBeenCalledTimes(1)
  })

  it('⛔ drops the inbox and thread caches under their REAL names, the AI chat, the teacher draft and the rental basket', async () => {
    createSupabaseBrowser.mockImplementation(() => ({
      auth: { ...fakeClient().auth, signOut: () => Promise.resolve({ error: null }) },
    }))
    // The names chat-context.tsx actually writes (sign-out used to clear `eno-convos` / `eno-thr:` only).
    localStorage.setItem('eno-convos-v2', JSON.stringify({ userId: 'u1', list: [{ id: 'c1' }] }))
    localStorage.setItem('eno-thr2:c1', JSON.stringify({ userId: 'u1', data: {} }))
    localStorage.setItem('eno:ai_chat_v1', JSON.stringify([{ role: 'user', content: 'a flat in D2' }]))
    localStorage.setItem('eno.teacherDraft.v1', JSON.stringify({ name: 'A' }))
    localStorage.setItem('eno:rental-check:v1', JSON.stringify({ v: 1, items: [] }))
    localStorage.setItem('eno:rental-check-draft:v1', JSON.stringify({ requirements: 'pets' }))
    localStorage.setItem('eno-theme', 'dark') // a device preference — stays
    render(<AuthProvider><SignOutProbe /></AuthProvider>)
    await act(async () => { screen.getByRole('button').click() })
    await act(async () => { await vi.dynamicImportSettled() })
    for (const k of ['eno-convos-v2', 'eno-thr2:c1', 'eno:ai_chat_v1', 'eno.teacherDraft.v1', 'eno:rental-check:v1', 'eno:rental-check-draft:v1']) {
      expect(localStorage.getItem(k), k).toBeNull()
    }
    expect(localStorage.getItem('eno-theme')).toBe('dark')
  })

  // ⛔ A delete or an offer answer still inside its 5s undo window must go out as THIS account, so the
  // announcement comes before the session is touched (src/lib/api/acting-account.ts).
  it('⛔ announces the sign-out (BEFORE_SIGN_OUT_EVENT) before the session goes', async () => {
    const order: string[] = []
    createSupabaseBrowser.mockImplementation(() => ({
      auth: { ...fakeClient().auth, signOut: () => { order.push('session signed out'); return Promise.resolve({ error: null }) } },
    }))
    const onEvent = () => order.push('announced')
    window.addEventListener(BEFORE_SIGN_OUT_EVENT, onEvent)
    try {
      render(<AuthProvider><SignOutProbe /></AuthProvider>)
      await act(async () => { screen.getByRole('button').click() })
      await act(async () => { await vi.dynamicImportSettled() })
    } finally { window.removeEventListener(BEFORE_SIGN_OUT_EVENT, onEvent) }
    expect(order).toEqual(['announced', 'session signed out'])
  })

  it('⛔ keeps the session until a write flushed at sign-out has answered', async () => {
    const order: string[] = []
    createSupabaseBrowser.mockImplementation(() => ({
      auth: { ...fakeClient().auth, signOut: () => { order.push('session signed out'); return Promise.resolve({ error: null }) } },
    }))
    let answer = () => {}
    const onEvent = (e: Event) => {
      (e as CustomEvent<BeforeSignOutDetail>).detail.waitFor(new Promise<void>((resolve) => { answer = () => { order.push('write answered'); resolve() } }))
    }
    window.addEventListener(BEFORE_SIGN_OUT_EVENT, onEvent)
    try {
      render(<AuthProvider><SignOutProbe /></AuthProvider>)
      await act(async () => { screen.getByRole('button').click() })
      await act(async () => { await vi.advanceTimersByTimeAsync(500) })
      expect(order).toEqual([]) // still waiting for the write
      await act(async () => { answer(); await vi.advanceTimersByTimeAsync(0) })
      await act(async () => { await vi.dynamicImportSettled() })
    } finally { window.removeEventListener(BEFORE_SIGN_OUT_EVENT, onEvent) }
    expect(order).toEqual(['write answered', 'session signed out'])
  })

  it('a write that never answers holds the sign-out for SIGN_OUT_FLUSH_WAIT_MS, not forever', async () => {
    const order: string[] = []
    createSupabaseBrowser.mockImplementation(() => ({
      auth: { ...fakeClient().auth, signOut: () => { order.push('session signed out'); return Promise.resolve({ error: null }) } },
    }))
    const onEvent = (e: Event) => { (e as CustomEvent<BeforeSignOutDetail>).detail.waitFor(new Promise(() => {})) }
    window.addEventListener(BEFORE_SIGN_OUT_EVENT, onEvent)
    try {
      render(<AuthProvider><SignOutProbe /></AuthProvider>)
      await act(async () => { screen.getByRole('button').click() })
      await act(async () => { await vi.advanceTimersByTimeAsync(SIGN_OUT_FLUSH_WAIT_MS - 100) })
      expect(order).toEqual([])
      await act(async () => { await vi.advanceTimersByTimeAsync(200) })
      await act(async () => { await vi.dynamicImportSettled() })
    } finally { window.removeEventListener(BEFORE_SIGN_OUT_EVENT, onEvent) }
    expect(order).toEqual(['session signed out'])
  })
})
