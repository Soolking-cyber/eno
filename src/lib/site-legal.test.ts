import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { LEGAL_AMENDMENT, REGULATIONS_AMENDMENT } from './compliance/legal-amendment'
import {
  AFFILIATION,
  COMPANY,
  OPERATORS,
  OPERATOR_REGISTERED,
  REGULATIONS_PREVIOUS_VERSION,
  REGULATIONS_VERSION,
  TOS_EFFECTIVE_AT,
  TOS_PREVIOUS_VERSION,
  TOS_VERSION,
  tosAcceptanceStamp,
  tosInNoticeWindow,
  tosVersionInForce,
} from './site-legal'

/**
 * The legal identity, the affiliation statement, and — since the October 2026 amendment — the
 * Terms version in force and its notice window.
 *
 * The window is a LEGAL mechanism, not a UI nicety, so it is tested like one. Every failure mode is
 * SILENT: a wrong comparison, an off-by-one date or a timezone slip does not throw, fail a build or
 * look wrong on screen — it quietly records an acceptance of text that was not yet in force, or
 * binds people before the notice the texts promise has run.
 */

describe('the operator identity', () => {
  it('never asserts a company that does not exist yet', () => {
    // ⚠️ THE FLAG IS THE GATE, NOT THE PLACEHOLDER TEXT. Copy that reads "operated by X, ERC no. Y"
    // is a false statement until the certificate is in hand, and "đang cập nhật" in a field labelled
    // "registration no." does not read as a disclaimer to anyone.
    expect(OPERATOR_REGISTERED).toBe(COMPANY.registered)
    if (!OPERATOR_REGISTERED) {
      expect(COMPANY.erc).not.toMatch(/\d{6,}/)
      expect(COMPANY.name).toMatch(/đang đăng ký|registration in progress/i)
    }
  })

  it('the address in parts is the certificate\'s address, word for word', () => {
    const { address, addressParts } = OPERATORS.marketplace
    expect(addressParts && `${addressParts.street}, ${addressParts.city}, ${addressParts.country}`).toBe(address)
  })

  it('carries no invented registration number anywhere', () => {
    // A real-looking ERC or licence number in any field is a legal defect no lint can see.
    for (const value of [COMPANY.erc, COMPANY.ercIssued, COMPANY.phone, COMPANY.address]) {
      expect(value, `${value} looks like a real registration number`).not.toMatch(/^\s*\d{9,}\s*$/)
    }
  })
})

describe('the affiliation statement', () => {
  it('discloses the relationship rather than denying it', () => {
    // ⚠️ The one thing it may never say is that the sites are unrelated: one codebase, one brand,
    // one pending operator, and they cross-link. A false disclosure is worse than none.
    for (const text of [AFFILIATION.en, AFFILIATION.shortEn]) {
      expect(text).toMatch(/related/i)
      expect(text).not.toMatch(/unrelated|independent of|no connection/i)
    }
  })

  it('names no service — it ships in the marketplace bundle too', () => {
    for (const text of Object.values(AFFILIATION)) {
      expect(text, 'AFFILIATION reaches eno.vn\'s artifact; naming a service here leaks it').not.toMatch(
        /visa|thị thực|hộ chiếu|passport|PayPal|itinerary/i,
      )
    }
  })

  it('has an authored Vietnamese pass, not a machine translation of the English', () => {
    expect(AFFILIATION.vi).not.toBe(AFFILIATION.en)
    expect(AFFILIATION.vi).toMatch(/[ạảấầệếịọồộớởủữỳỹăâđêôơư]/i)
  })
})

/** Vietnam is UTC+7 with no DST, so a wall-clock time there is a fixed offset from UTC. */
const inVietnam = (isoLocal: string) => new Date(`${isoLocal}+07:00`)

/**
 * ⛔ VERSION 5 — the `related` section, which named eno.forum, withdrawn — IS IN FORCE FROM ITS PUBLICATION DAY: AN
 * IMMEDIATE AMENDMENT (owner, 2026-11-29, asked: "Immediately (Recommended)" — the 2026-10-01, 2026-10-07 and 2026-11-25
 * precedents). These pin it against the real LEGAL_AMENDMENT. Version 4 (the availability check withdrawn, immediate on
 * 25/11/2026) is the version it replaced; the window machinery is pinned on a fixture further down.
 */
describe('version 5, in force from its publication day', () => {
  it('has a newer version and the one it replaced, published and in force the same day', () => {
    expect(TOS_VERSION).toBe('5')
    expect(TOS_PREVIOUS_VERSION).toBe('4')
    expect(LEGAL_AMENDMENT.immediate).toBe(true)
    expect(LEGAL_AMENDMENT.published).toBe('2026-11-29')
    expect(LEGAL_AMENDMENT.inForce).toBe(LEGAL_AMENDMENT.published)
  })

  // ⛔ The Quy chế's versions 8 to 11 (all 2026-11-30, Article 14 — Google AdSense, then Google's ads for every website visitor,
  // then in the eno apps too, then the feeds' native ad placements) are Quy chế-only amendments: the Quy chế counts its own versions and moves its own record,
  // and the Terms' version, record and runtime switch stay exactly where they were. So are version 12 (2026-12-02, retention),
  // version 13 (2026-12-03, Article 14 again — more places for Google's ads) and version 14 (2026-12-08, Articles 6 and 7 — who
  // may review a seller).
  it('stays version 5 when the Quy chế moves to its version 14 on its own record', () => {
    expect(REGULATIONS_VERSION).toBe('14')
    expect(REGULATIONS_PREVIOUS_VERSION).toBe('13')
    expect(REGULATIONS_AMENDMENT.published).not.toBe(LEGAL_AMENDMENT.published)
    expect(TOS_VERSION).toBe('5')
    expect(tosVersionInForce(inVietnam('2026-11-30T18:00:00'))).toBe('5')
    expect(tosInNoticeWindow(inVietnam('2026-11-30T18:00:00'))).toBe(false)
  })

  it('takes effect at midnight in Vietnam on 29/11/2026 — 17:00 UTC the day before', () => {
    expect(TOS_EFFECTIVE_AT).toBe(Date.parse('2026-11-29T00:00:00+07:00'))
    expect(new Date(TOS_EFFECTIVE_AT).toISOString()).toBe('2026-11-28T17:00:00.000Z')
  })

  it('is the version in force all of 29/11 and from then on', () => {
    for (const at of ['2026-11-29T00:00:00', '2026-11-29T18:00:00', '2026-12-04T23:59:59', '2026-12-05T00:00:00', '2027-06-01T00:00:00']) {
      expect(tosVersionInForce(inVietnam(at)), at).toBe('5')
    }
    // Version 4 — in force from 25/11/2026 — up to the last instant of 28/11.
    for (const at of ['2026-11-25T18:00:00', '2026-11-28T23:59:59']) expect(tosVersionInForce(inVietnam(at)), at).toBe('4')
    expect(tosVersionInForce(new Date(TOS_EFFECTIVE_AT - 1))).toBe('4')
  })

  it('has no notice window at any instant', () => {
    for (const at of ['2026-11-28T23:59:59', '2026-11-29T00:00:00', '2026-11-29T18:00:00', '2026-12-02T12:00:00', '2026-12-04T23:59:59', '2026-12-05T00:00:00']) {
      expect(tosInNoticeWindow(inVietnam(at)), at).toBe(false)
    }
    expect(tosInNoticeWindow(new Date('nonsense'))).toBe(false)
  })

  it('stamps version 5 on acceptance from 29/11, and re-stamps an account that accepted version 4, 3, 2 or 1', () => {
    const now = inVietnam('2026-11-29T18:30:00')
    expect(tosAcceptanceStamp(null, now)).toEqual({ tosAcceptedAt: now, tosVersion: '5' })
    expect(tosAcceptanceStamp('4', now)).toEqual({ tosAcceptedAt: now, tosVersion: '5' })
    expect(tosAcceptanceStamp('3', now)).toEqual({ tosAcceptedAt: now, tosVersion: '5' })
    expect(tosAcceptanceStamp('2', now)).toEqual({ tosAcceptedAt: now, tosVersion: '5' })
    expect(tosAcceptanceStamp('1', now)).toEqual({ tosAcceptedAt: now, tosVersion: '5' })
    expect(tosAcceptanceStamp('5', now)).toEqual({})
    // …and version 4 one millisecond before the instant.
    const before = new Date(TOS_EFFECTIVE_AT - 1)
    expect(tosAcceptanceStamp(null, before)).toEqual({ tosAcceptedAt: before, tosVersion: '4' })
  })
})

/**
 * AN IMMEDIATE AMENDMENT — THE OWNER'S WAIVER (version 2's, 2026-10-01: "just change now we dont have users
 * so its safe to implement just new terms no need for announcement"). Loaded against version 2's own dates,
 * which the module no longer carries: in force from midnight Vietnam time on its publication day, no window.
 */
describe('an immediate amendment (version 2’s dates)', () => {
  const NOW = { published: '2026-10-01', inForce: '2026-10-01', immediate: true } as const
  let L: typeof import('./site-legal')

  beforeAll(async () => {
    vi.resetModules()
    vi.doMock('./compliance/legal-amendment', async (importOriginal) => {
      const real = await importOriginal<typeof import('./compliance/legal-amendment')>()
      return { ...real, LEGAL_AMENDMENT: NOW, AMENDED: real.amendedDates(NOW) }
    })
    L = await import('./site-legal')
  })
  afterAll(() => {
    vi.doUnmock('./compliance/legal-amendment')
    vi.resetModules()
  })

  it('is in force all of its publication day and from then on', () => {
    expect(L.TOS_EFFECTIVE_AT).toBe(Date.parse('2026-10-01T00:00:00+07:00'))
    for (const at of ['2026-10-01T00:00:00', '2026-10-01T18:00:00', '2026-10-07T00:00:00']) {
      expect(L.tosVersionInForce(inVietnam(at)), at).toBe(L.TOS_VERSION)
    }
    expect(L.tosVersionInForce(inVietnam('2026-09-30T23:59:59'))).toBe(L.TOS_PREVIOUS_VERSION)
  })

  it('has no notice window at any instant', () => {
    for (const at of ['2026-09-30T23:59:59', '2026-10-01T00:00:00', '2026-10-01T18:00:00', '2026-10-06T12:00:00']) {
      expect(L.tosInNoticeWindow(inVietnam(at)), at).toBe(false)
    }
  })
})

/**
 * THE WINDOW MACHINERY — THE DEFAULT FOR THE NEXT AMENDMENT. Loaded against a fixture with a real window
 * (published 01/10, in force 07/10: the dates 110295be shipped), because the module's own amendment no
 * longer has one. The window is a LEGAL mechanism, not a UI nicety, so it is tested like one. Every
 * failure mode is SILENT: a wrong comparison, an off-by-one date or a timezone slip does not throw, fail
 * a build or look wrong on screen — it quietly records an acceptance of text that was not yet in force,
 * or binds people before the notice the texts promise has run.
 */
describe('with a notice window (the default)', () => {
  const WINDOW = { published: '2026-10-01', inForce: '2026-10-07' } as const
  const { published, inForce } = WINDOW
  const dayBefore = '2026-10-06'
  let L: typeof import('./site-legal')

  beforeAll(async () => {
    vi.resetModules()
    vi.doMock('./compliance/legal-amendment', async (importOriginal) => {
      const real = await importOriginal<typeof import('./compliance/legal-amendment')>()
      return { ...real, LEGAL_AMENDMENT: WINDOW, AMENDED: real.amendedDates(WINDOW) }
    })
    L = await import('./site-legal')
  })
  afterAll(() => {
    vi.doUnmock('./compliance/legal-amendment')
    vi.resetModules()
  })

  it('takes effect at midnight in Vietnam on the in-force date', () => {
    expect(L.TOS_EFFECTIVE_AT).toBe(Date.parse(`${inForce}T00:00:00+07:00`))
    // 17:00 UTC the day before — the instant a UTC date-string comparison would have missed by 7 hours.
    expect(new Date(L.TOS_EFFECTIVE_AT).toISOString()).toBe(`${dayBefore}T17:00:00.000Z`)
  })

  it('is the PREVIOUS version from publication until the instant', () => {
    expect(L.tosVersionInForce(inVietnam(`${published}T00:00:00`))).toBe(L.TOS_PREVIOUS_VERSION)
    expect(L.tosVersionInForce(inVietnam(`${published}T12:00:00`))).toBe(L.TOS_PREVIOUS_VERSION)
    expect(L.tosVersionInForce(inVietnam(`${dayBefore}T23:59:59`))).toBe(L.TOS_PREVIOUS_VERSION)
  })

  it('switches exactly at midnight in Vietnam, not at UTC midnight', () => {
    expect(L.tosVersionInForce(new Date(L.TOS_EFFECTIVE_AT - 1))).toBe(L.TOS_PREVIOUS_VERSION)
    expect(L.tosVersionInForce(new Date(L.TOS_EFFECTIVE_AT))).toBe(L.TOS_VERSION)
    // Half past midnight in Hanoi is still the previous UTC day: the old UTC-string implementation
    // returned the PREVIOUS version here, for seven hours of the date the pages name as in force.
    expect(L.tosVersionInForce(inVietnam(`${inForce}T00:30:00`))).toBe(L.TOS_VERSION)
    expect(L.tosVersionInForce(new Date(`${inForce}T00:00:00Z`))).toBe(L.TOS_VERSION)
  })

  it('stays the new version afterwards', () => {
    expect(L.tosVersionInForce(inVietnam(`${inForce}T09:00:00`))).toBe(L.TOS_VERSION)
    expect(L.tosVersionInForce(inVietnam('2027-06-01T00:00:00'))).toBe(L.TOS_VERSION)
  })

  it('survives the inputs that broke the string comparison, failing toward more notice', () => {
    expect(L.tosVersionInForce(new Date('nonsense'))).toBe(L.TOS_PREVIOUS_VERSION)
    expect(L.tosVersionInForce(new Date('+010000-01-01T00:00:00Z'))).toBe(L.TOS_VERSION)
  })

  it('opens the window at publication and closes it at the instant', () => {
    expect(L.tosInNoticeWindow(inVietnam(`${published}T00:00:00`))).toBe(true)
    expect(L.tosInNoticeWindow(inVietnam(`${published}T08:00:00`))).toBe(true)
    expect(L.tosInNoticeWindow(new Date(L.TOS_EFFECTIVE_AT - 1))).toBe(true)
    expect(L.tosInNoticeWindow(new Date(L.TOS_EFFECTIVE_AT))).toBe(false)
    // Before the publication day nothing is published, so there is nothing to give notice of.
    expect(L.tosInNoticeWindow(inVietnam('2026-09-30T23:59:59'))).toBe(false)
  })

  it('leaves at least 5 clear days between publication and the instant', () => {
    // Publication day not counted (Civil Code 2015 Art 147–148): published 01/10 → 02/10–06/10 → 07/10.
    const fromEndOfPublicationDay = L.TOS_EFFECTIVE_AT - Date.parse(`${published}T00:00:00+07:00`) - 86_400_000
    expect(fromEndOfPublicationDay / 86_400_000).toBeGreaterThanOrEqual(5)
  })

  it('records the version IN FORCE, never the newest, during the window', () => {
    const now = inVietnam(`${published}T15:00:00`)
    expect(L.tosAcceptanceStamp(null, now)).toEqual({ tosAcceptedAt: now, tosVersion: L.TOS_PREVIOUS_VERSION })
    // An acceptance of an even older version is re-stamped — with the version in force, not the newest.
    expect(L.tosAcceptanceStamp('1', now)).toEqual({ tosAcceptedAt: now, tosVersion: L.TOS_PREVIOUS_VERSION })
    // Already holding the version in force: nothing is re-stamped.
    expect(L.tosAcceptanceStamp(L.TOS_PREVIOUS_VERSION, now)).toEqual({})
  })

  it('records the new version from the instant, and re-stamps an older acceptance', () => {
    const now = new Date(L.TOS_EFFECTIVE_AT)
    expect(L.tosAcceptanceStamp(null, now)).toEqual({ tosAcceptedAt: now, tosVersion: L.TOS_VERSION })
    expect(L.tosAcceptanceStamp(L.TOS_PREVIOUS_VERSION, now)).toEqual({ tosAcceptedAt: now, tosVersion: L.TOS_VERSION })
    expect(L.tosAcceptanceStamp(L.TOS_VERSION, now)).toEqual({})
  })

  it('stamps the time and the version from ONE clock read', () => {
    // One millisecond before the instant: the version and the timestamp must describe the same moment.
    const now = new Date(L.TOS_EFFECTIVE_AT - 1)
    const stamp = L.tosAcceptanceStamp(undefined, now)
    expect(stamp.tosAcceptedAt).toBe(now)
    expect(stamp.tosVersion).toBe(L.tosVersionInForce(now))
  })
})
