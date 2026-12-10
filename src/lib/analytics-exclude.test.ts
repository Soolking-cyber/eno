// @vitest-environment jsdom
// @vitest-environment-options {"url": "https://eno.vn/"}
import { afterEach, describe, expect, it } from 'vitest'
import { analyticsExcluded, isProductionHost, isStaffBrowser, markStaffBrowser } from './analytics-exclude'

// GA must not count staff browsers or preview hosts (2026-12-10: staff and a localhost preview were most of what GA saw).
describe('isProductionHost', () => {
  it('the site and every subdomain of it', () => {
    for (const h of ['eno.vn', 'www.eno.vn', 'teacher.eno.vn', 'ucp.eno.vn', 'saigoncribs.eno.vn', 'ENO.VN', 'eno.vn.']) {
      expect(isProductionHost(h, 'eno.vn')).toBe(true)
    }
  })

  it('⛔ never a preview or a look-alike host', () => {
    for (const h of ['localhost', '127.0.0.1', '[::1]', '192.168.1.20', 'eno.test', 'noteno.vn', 'eno.vn.evil.com', 'eno.forum']) {
      expect(isProductionHost(h, 'eno.vn')).toBe(false)
    }
  })
})

describe('the staff mark', () => {
  afterEach(() => localStorage.clear())

  it('is off until an admin page sets it, and stays on in that browser', () => {
    expect(isStaffBrowser()).toBe(false)
    expect(analyticsExcluded()).toBe(false) // eno.vn, not staff: counted
    markStaffBrowser()
    expect(isStaffBrowser()).toBe(true)
    expect(analyticsExcluded()).toBe(true)
  })
})
