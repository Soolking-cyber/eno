// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('./consent', () => ({ hasAnalyticsConsent: () => true }))
vi.mock('./analytics-exclude', () => ({ analyticsExcluded: () => false }))

const { beaconLanding, beaconAction, beaconRevoke } = await import('./outcome-beacon')
const { beaconJourney } = await import('./rental-journey-beacon')

let fetchMock: ReturnType<typeof vi.fn>, sendBeacon: ReturnType<typeof vi.fn>
beforeEach(() => {
  sessionStorage.clear()
  fetchMock = vi.fn(async () => ({ ok: true })); sendBeacon = vi.fn(() => true)
  vi.stubGlobal('fetch', fetchMock)
  Object.defineProperty(navigator, 'sendBeacon', { value: sendBeacon, configurable: true })
})
afterEach(() => { vi.unstubAllEnvs(); vi.unstubAllGlobals() })

describe('browser outcome beacons follow the build-time public flag', () => {
  it('flag off (default): no request and no sessionStorage write from landing, action or journey', () => {
    const set = vi.spyOn(Storage.prototype, 'setItem')
    beaconLanding(); beaconAction('listing', 'abc'); beaconJourney('empty_result', 'd1', 'br1')
    expect(fetchMock).not.toHaveBeenCalled()
    expect(sendBeacon).not.toHaveBeenCalled()
    expect(set).not.toHaveBeenCalled()
    expect(sessionStorage.length).toBe(0)
    set.mockRestore()
  })
  it('flag off: a revoke is still sent, with the id when this tab has one and without it otherwise (the server purges by profile)', async () => {
    const body = async () => JSON.parse(await (sendBeacon.mock.calls.at(-1)![1] as Blob).text())
    beaconRevoke()
    expect(sendBeacon).toHaveBeenCalledTimes(1)
    expect(await body()).toEqual({ op: 'revoke' })
    sessionStorage.setItem('eno_osid', 'a'.repeat(32))
    beaconRevoke()
    expect(sendBeacon).toHaveBeenCalledTimes(2)
    expect(await body()).toEqual({ op: 'revoke', sid: 'a'.repeat(32) })
    expect(sessionStorage.getItem('eno_osid')).toBeNull()
  })
  it('flag on: landing stores the id and sends once', () => {
    vi.stubEnv('NEXT_PUBLIC_OUTCOME_SESSIONS', '1')
    beaconLanding()
    expect(sessionStorage.getItem('eno_osid')).toMatch(/^[0-9a-f]{32}$/)
    expect(sendBeacon).toHaveBeenCalledTimes(1)
    beaconJourney('empty_result', 'd1', 'br1')
    expect(sendBeacon).toHaveBeenCalledTimes(2)
  })
})
