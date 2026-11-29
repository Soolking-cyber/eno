import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TOS_EFFECTIVE_AT, TOS_PREVIOUS_VERSION, TOS_VERSION } from '@/lib/site-legal'

/**
 * POST /api/profile/account-type — the two records onboarding writes about a person.
 *
 * 1. ⛔ THE SERVER COPY OF `eno_attr` ONTO THE PROFILE NEEDS THE ANALYTICS PURPOSE (consent v2).
 *    The cookie itself proves nothing: a visitor re-asked under v2 who DECLINES may still carry an
 *    `eno_attr` written under the old consent until the browser cleanup deletes it, and this route used
 *    to copy it onto their account at signup with no check at all. The gate reads the request's own
 *    consent cookie through the shared rule (src/lib/consent-value.ts), which also forces analytics off
 *    in the app.
 *
 * 2. ONBOARDING STAMPS THE TERMS VERSION IN FORCE — NOT THE NEWEST ONE. This route is the only writer
 *    of Profile.tosVersion / tosAcceptedAt, and those two columns are evidence of what a person agreed
 *    to and when (E-Transactions Law). During a notice window the newly published Terms are not yet
 *    binding, so a person onboarding then accepts the PREVIOUS version; from the in-force instant
 *    (midnight Vietnam time, src/lib/site-legal.ts) they accept the new one. Version 5 has no window
 *    (immediate, in force 29/11/2026, its publication day — owner's decision, 2026-11-29), so before that
 *    instant is the day before; the window case runs on a fixture amendment.
 */

const h = vi.hoisted(() => ({
  /** The stored profile's fields the route branches on — reset per test. */
  accountType: null as string | null,
  tosVersion: null as string | null,
  profileUpdates: [] as Record<string, unknown>[],
  afterWork: [] as Array<() => unknown>,
  capi: [] as Array<{ name: string; customData?: Record<string, unknown>; userData?: Record<string, unknown> }>,
  /** Sign in with Apple D14: CAPI configured, and the caller's token says Apple-linked. */
  capiOn: false,
  appleLinked: false,
  /** refreshShopPicturePdps calls — a switch changes the shop picture a person's listing pages print. */
  photoRefreshes: [] as unknown[][],
  /** The display name already on the stored profile — the fallback when a request sends none. */
  storedName: 'Lan' as string | null,
  /** The account's own storefront (seller.findUnique), and the credential writes a downgrade makes. */
  seller: null as { id: string; name?: string } | null,
  credentialWrites: [] as Array<{ m: string; where: unknown; data: unknown }>,
}))

vi.mock('next/server', async (orig) => ({
  ...(await orig<Record<string, unknown>>()),
  after: (fn: () => unknown) => { h.afterWork.push(fn) },
}))
vi.mock('@/lib/admin', () => ({
  getCurrentProfile: async () => ({
    id: 'p1', accountType: h.accountType, displayName: h.storedName, phone: null, tosVersion: h.tosVersion, email: 'lan@example.com',
  }),
  getCurrentProfileId: async () => 'p1',
  getAdmin: async () => null,
  getVerifiedPhone: async () => null,
  isCurrentUserAppleLinkedByClaims: async () => h.appleLinked,
}))
vi.mock('@/lib/db', () => ({
  db: {
    seller: { findUnique: async () => h.seller, create: async () => ({ id: 's1' }) },
    apiKey: { updateMany: async (a: { where: unknown; data: unknown }) => { h.credentialWrites.push({ m: 'apiKey', ...a }); return { count: 1 } } },
    webhookEndpoint: { updateMany: async (a: { where: unknown; data: unknown }) => { h.credentialWrites.push({ m: 'webhookEndpoint', ...a }); return { count: 1 } } },
    $transaction: async (ops: Promise<unknown>[]) => { h.credentialWrites.push({ m: 'transaction', where: null, data: ops.length }); return Promise.all(ops) },
    profile: { update: async ({ data }: { data: Record<string, unknown> }) => { h.profileUpdates.push(data); return {} } },
  },
}))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, remaining: 9, resetSec: 0 }) }))
vi.mock('@/lib/phone-unique', () => ({ phoneTakenByOther: async () => false }))
vi.mock('@/lib/handle', () => ({ consolidateSellerHandle: async () => {}, revertToPersonalHandle: async () => {} }))
vi.mock('@/lib/compliance/seller-publish-gate', () => ({ claimGuestStorefront: async () => ({ claimed: false }) }))
vi.mock('@/lib/trust', () => ({ initialSellerTrust: async () => ({}) }))
vi.mock('@/lib/seller-pdp-refresh', () => ({
  refreshSellerPdps: async () => {},
  refreshShopPicturePdps: async (...a: unknown[]) => { h.photoRefreshes.push(a) },
}))
vi.mock('@/lib/meta-capi', async (orig) => ({
  ...(await orig<Record<string, unknown>>()),
  metaCapiConfigured: () => h.capiOn,
  sendMetaCapiEvent: async (name: string, opts: { customData?: Record<string, unknown>; userData?: Record<string, unknown> }) => { h.capi.push({ name, customData: opts.customData, userData: opts.userData }) },
}))

const { POST } = await import('./route')

beforeEach(() => {
  h.accountType = null
  h.tosVersion = null
  h.profileUpdates = []
  h.afterWork = []
  h.capi = []
  h.capiOn = false
  h.appleLinked = false
  h.photoRefreshes = []
  h.storedName = 'Lan'
  h.seller = null
  h.credentialWrites = []
})

// Sweep 2026-10-22: the developer surface and every key/webhook route are business-only, so a business switched to
// individual kept its partner API keys and webhooks live with no way to list or revoke them.
describe('account-type — a business switched to individual leaves no live credentials behind', () => {
  const send = (body: Record<string, unknown>) => POST(new Request('https://eno.vn/api/profile/account-type', {
    method: 'POST', body: JSON.stringify(body), headers: { 'content-type': 'application/json' },
  }))
  it('revokes its API keys and disables its webhooks', async () => {
    h.accountType = 'business'
    h.seller = { id: 's9' }
    expect((await send({ accountType: 'individual', displayName: 'Lan' })).status).toBe(200)
    // Both writes, in ONE transaction: never keys revoked with webhooks still firing because the second write failed.
    expect(h.credentialWrites).toEqual([
      { m: 'apiKey', where: { sellerId: 's9', revokedAt: null }, data: { revokedAt: expect.any(Date) } },
      { m: 'webhookEndpoint', where: { sellerId: 's9', enabled: true }, data: { enabled: false } },
      { m: 'transaction', where: null, data: 2 },
    ])
  })
  it('an individual save re-runs the cleanup — a retry heals a switch whose cleanup failed after the type changed', async () => {
    h.accountType = 'individual'
    h.seller = { id: 's9' }
    await send({ accountType: 'individual', displayName: 'Lan' })
    expect(h.credentialWrites.map((w) => w.m)).toEqual(['apiKey', 'webhookEndpoint', 'transaction'])
  })
  it('no storefront, no cleanup', async () => {
    h.accountType = 'business'
    h.seller = null
    await send({ accountType: 'individual', displayName: 'Lan' })
    expect(h.credentialWrites).toEqual([])
  })
})

describe('account-type — first-touch attribution needs the Analytics purpose', () => {
  const nowS = () => Math.floor(Date.now() / 1000)
  const v2 = (bits: string) => `v2.${bits}.${nowS() - 60}.c0ffee00-1234-4abc-8def-001122334455`
  const ATTR = `eno_attr=${encodeURIComponent(JSON.stringify({ s: 'facebook', m: 'paid-social', c: 'launch', t: '2026-09-01T00:00:00.000Z' }))}`

  async function signup(cookie: string, ua = 'Mozilla/5.0 (Macintosh)') {
    const r = await POST(new Request('https://eno.vn/api/profile/account-type', {
      method: 'POST',
      body: JSON.stringify({ accountType: 'individual', displayName: 'Lan' }),
      headers: { 'content-type': 'application/json', cookie, 'user-agent': ua },
    }))
    expect(r.status).toBe(200)
    for (const fn of h.afterWork) await fn()
  }
  const attrWrites = () => h.profileUpdates.filter((d) => 'attrSource' in d)

  it('copies eno_attr onto the profile with Analytics granted', async () => {
    await signup(`${ATTR}; eno-consent-v2=${v2('010')}`)
    expect(attrWrites()).toEqual([expect.objectContaining({ attrSource: 'facebook', attrMedium: 'paid-social', attrCampaign: 'launch' })])
  })

  it('⛔ writes NOTHING when the visitor declined (the cookie outlived the old consent)', async () => {
    await signup(`${ATTR}; eno-consent-v2=${v2('000')}`)
    expect(attrWrites()).toEqual([])
    // …and the channel does not ride along on the Meta event either.
    expect(h.capi.every((e) => !e.customData || !('source' in e.customData))).toBe(true)
  })

  it('⛔ writes NOTHING for a bare v1 "all" — that consent is asked again, not honoured', async () => {
    await signup(`${ATTR}; eno-consent=all; eno-cookie-consent=all`)
    expect(attrWrites()).toEqual([])
  })

  it('⛔ writes NOTHING with Personalization + Advertising but not Analytics', async () => {
    await signup(`${ATTR}; eno-consent-v2=${v2('101')}`)
    expect(attrWrites()).toEqual([])
  })

  it('⛔ writes NOTHING from inside the native app, whatever is stored', async () => {
    await signup(`${ATTR}; eno-consent-v2=${v2('111')}`, 'Mozilla/5.0 (iPhone) EnoNativeApp/1')
    expect(attrWrites()).toEqual([])
  })
})

describe('account-type — Meta CAPI never gets an Apple-linked email (Sign in with Apple D14)', () => {
  const signup = async () => {
    const r = await POST(new Request('https://eno.vn/api/profile/account-type', {
      method: 'POST',
      body: JSON.stringify({ accountType: 'individual', displayName: 'Lan' }),
      headers: { 'content-type': 'application/json' },
    }))
    expect(r.status).toBe(200)
    for (const fn of h.afterWork) await fn()
  }
  it('passes appleLinked from the token when CAPI is configured', async () => {
    h.capiOn = true
    h.appleLinked = true
    await signup()
    expect(h.capi.find((c) => c.name === 'CompleteRegistration')?.userData).toMatchObject({ email: 'lan@example.com', externalId: 'p1', appleLinked: true })
  })
  it('false for everyone else — and the claims are not even read while CAPI is off', async () => {
    h.capiOn = false
    h.appleLinked = true
    await signup()
    expect(h.capi.find((c) => c.name === 'CompleteRegistration')?.userData).toMatchObject({ appleLinked: false })
  })
})

describe('POST /api/profile/account-type — the Terms acceptance stamp', () => {
  /**
   * An individual RE-onboarding (accountType already set): no storefront, attribution or CAPI path, so
   * the profile write under test is the only one. The clock is pinned (Date only) per call.
   */
  async function onboardAt(at: number, post: typeof POST = POST) {
    vi.setSystemTime(at)
    const res = await post(new Request('https://eno.vn/api/profile/account-type', {
      method: 'POST',
      body: JSON.stringify({ accountType: 'individual', displayName: 'Lan' }),
      headers: { 'content-type': 'application/json' },
    }))
    expect(res.status).toBe(200)
    return h.profileUpdates.at(-1) ?? {}
  }

  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'] })
    h.accountType = 'individual'
  })
  afterEach(() => vi.useRealTimers())

  it('stamps the PREVIOUS version one millisecond before the in-force instant', async () => {
    const data = await onboardAt(TOS_EFFECTIVE_AT - 1)
    expect(data.tosVersion).toBe(TOS_PREVIOUS_VERSION)
    expect((data.tosAcceptedAt as Date).getTime()).toBe(TOS_EFFECTIVE_AT - 1)
  })

  it('stamps the NEW version from the instant', async () => {
    const data = await onboardAt(TOS_EFFECTIVE_AT)
    expect(data.tosVersion).toBe(TOS_VERSION)
    expect((data.tosAcceptedAt as Date).getTime()).toBe(TOS_EFFECTIVE_AT)
  })

  it('leaves a profile alone that already holds the version in force', async () => {
    h.tosVersion = TOS_PREVIOUS_VERSION
    const data = await onboardAt(TOS_EFFECTIVE_AT - 60_000)
    expect(data).not.toHaveProperty('tosVersion')
    expect(data).not.toHaveProperty('tosAcceptedAt')
  })

  it('re-stamps an acceptance of the previous version once the new one is in force', async () => {
    h.tosVersion = TOS_PREVIOUS_VERSION
    const data = await onboardAt(TOS_EFFECTIVE_AT + 60_000)
    expect(data.tosVersion).toBe(TOS_VERSION)
  })

  // ⛔ Version 5 (the `related` section, which named eno.forum, withdrawn) is an IMMEDIATE amendment (owner, 2026-11-29,
  // asked: "Immediately (Recommended)"): in force from midnight Vietnam time on its publication day, so onboarding on 29/11
  // accepts version 5.
  it('stamps version 5 on 29/11/2026 itself — no notice window', async () => {
    const at = Date.parse('2026-11-29T18:00:00+07:00')
    expect(TOS_EFFECTIVE_AT).toBe(Date.parse('2026-11-29T00:00:00+07:00'))
    const data = await onboardAt(at)
    expect(data.tosVersion).toBe('5')
    expect((data.tosAcceptedAt as Date).getTime()).toBe(at)
    // …and an account that accepted version 4 — or 3 — is re-stamped on its next onboarding.
    h.tosVersion = '4'
    expect((await onboardAt(at + 60_000)).tosVersion).toBe('5')
    h.tosVersion = '3'
    expect((await onboardAt(at + 120_000)).tosVersion).toBe('5')
  })

  // The default for the next amendment, on a fixture with a real window (the dates 110295be shipped: published
  // 01/10, in force 07/10): onboarding inside it accepts the PREVIOUS version — the text in force — re-stamping
  // an older acceptance with it, and the new version only from the in-force instant.
  it('with a notice window, stamps the previous version inside it and the new one from the instant', async () => {
    const WINDOW = { published: '2026-10-01', inForce: '2026-10-07' } as const
    vi.resetModules()
    vi.doMock('@/lib/compliance/legal-amendment', async (importOriginal) => {
      const real = await importOriginal<typeof import('@/lib/compliance/legal-amendment')>()
      return { ...real, LEGAL_AMENDMENT: WINDOW, AMENDED: real.amendedDates(WINDOW) }
    })
    try {
      const { POST: windowed } = await import('./route')
      const at = Date.parse('2026-10-01T18:00:00+07:00')
      const data = await onboardAt(at, windowed)
      expect(data.tosVersion).toBe(TOS_PREVIOUS_VERSION)
      expect((data.tosAcceptedAt as Date).getTime()).toBe(at)
      h.tosVersion = '1'
      expect((await onboardAt(at + 60_000, windowed)).tosVersion).toBe(TOS_PREVIOUS_VERSION)
      h.tosVersion = TOS_PREVIOUS_VERSION
      expect(await onboardAt(Date.parse('2026-10-06T23:59:59+07:00'), windowed)).not.toHaveProperty('tosVersion')
      expect((await onboardAt(Date.parse('2026-10-07T00:00:00+07:00'), windowed)).tosVersion).toBe(TOS_VERSION)
    } finally {
      vi.doUnmock('@/lib/compliance/legal-amendment')
      vi.resetModules()
    }
  })
})

// Owner, 2026-10-15: a person's shop shows their photo, a business's never (src/lib/storefront-avatar.ts) — on listing
// pages cached for 30 days, so a switch must refresh them; re-sending the same type must not.
describe('account-type — a switch refreshes the shop picture on the listing pages', () => {
  const send = (body: Record<string, unknown>) => POST(new Request('https://eno.vn/api/profile/account-type', {
    method: 'POST', body: JSON.stringify(body), headers: { 'content-type': 'application/json' },
  }))

  it('business → individual: refreshed, with the profile as it was', async () => {
    h.accountType = 'business'
    expect((await send({ accountType: 'individual', displayName: 'Lan' })).status).toBe(200)
    expect(h.photoRefreshes).toEqual([['p1', { avatarUrl: null, accountType: 'business' }, 'accountType.photo']])
  })

  it('no switch, no refresh', async () => {
    h.accountType = 'individual'
    expect((await send({ accountType: 'individual', displayName: 'Lan' })).status).toBe(200)
    expect(h.photoRefreshes).toEqual([])
  })
})

describe('⛔ account-type — no contact details in a public name (security review 2026-10-22, item 32)', () => {
  // The display name and the business name (which becomes the storefront's title) were stored unscreened here, while
  // PATCH /api/profile refuses the same display name. Same rules and codes now — for what the request SUBMITS.
  async function choose(body: Record<string, unknown>) {
    const r = await POST(new Request('https://eno.vn/api/profile/account-type', {
      method: 'POST', body: JSON.stringify(body), headers: { 'content-type': 'application/json' },
    }))
    return { status: r.status, body: await r.json() }
  }

  it.each([
    [{ accountType: 'individual', displayName: 'Lan 0901 234 567' }, 'no_phone_in_name'],
    [{ accountType: 'individual', displayName: 'lan@example.com' }, 'no_contact_in_name'],
    [{ accountType: 'business', displayName: 'Lan', businessName: 'Lan Phone Shop zalo: lanshop', phone: '0901234567' }, 'no_contact_in_name'],
    [{ accountType: 'business', displayName: 'Lan', businessName: 'Shop 0901 234 567', phone: '0901234567' }, 'no_phone_in_name'],
  ])('%j → 400 %s, and nothing is written', async (body, code) => {
    expect(await choose(body)).toEqual({ status: 400, body: { error: code } })
    expect(h.profileUpdates).toEqual([])
  })

  it('a clean business name goes through', async () => {
    expect((await choose({ accountType: 'business', displayName: 'Lan', businessName: 'Lan Phone Shop', phone: '0901234567' })).status).toBe(200)
  })

  it('the STORED fallback is not screened: an older profile whose name is an email can still choose a type', async () => {
    h.storedName = 'lan@example.com'
    expect((await choose({ accountType: 'individual' })).status).toBe(200)
  })
})
