import { describe, expect, it } from 'vitest'
import { intakeMessage, validateIntake } from './business-intake'
import { CLOSED_LEAD_STATUSES, isLeadStatus, leadRank, leadStatusOf, parseLead, zaloHref } from './partner-leads'

// ── Admin › Partners reads back exactly what the ucp.eno.vn form saved ───────────────────────────────────────────────

const saved = (input: Record<string, unknown>) => {
  const r = validateIntake({ ms: 8000, consent: true, lang: 'vi', ...input })
  if (r.ok !== true) throw new Error('fixture refused')
  return { message: intakeMessage(r), url: r.website, email: r.contact.kind === 'email' ? r.contact.value : null }
}
const row = (over: Partial<{ status: string; message: string; url: string | null; email: string | null }>) => ({
  id: 'c1', status: 'open', createdAt: new Date('2026-12-09T03:00:00Z'), message: '', url: null, email: null, ...over,
})

describe('parseLead', () => {
  it('a phone sign-up: website, business name, phone, page language', () => {
    const l = parseLead(row(saved({ website: 'shop.vn', name: 'Cà phê Mộc', contact: '0987 654 321' })))
    expect(l).toMatchObject({ website: 'https://shop.vn/', business: 'Cà phê Mộc', phone: '+84987654321', email: null, lang: 'vi', status: 'open' })
  })

  it('an email sign-up with no business name', () => {
    const l = parseLead(row(saved({ website: 'https://facebook.com/mocshop', contact: 'Owner@Shop.vn' })))
    expect(l).toMatchObject({ website: 'https://facebook.com/mocshop', business: null, email: 'owner@shop.vn', phone: null })
  })

  it('falls back to the message when the url and email columns are empty', () => {
    const l = parseLead(row({ message: 'Business sign-up\nWebsite: https://a.vn/\nEmail: a@a.vn\nPage language: en' }))
    expect(l).toMatchObject({ website: 'https://a.vn/', email: 'a@a.vn', lang: 'en' })
  })
})

describe('statuses', () => {
  it('accepts only the four lead statuses', () => {
    for (const s of ['open', 'contacted', 'imported', 'declined']) expect(isLeadStatus(s)).toBe(true)
    for (const s of ['resolved', 'OPEN', '', null, 3]) expect(isLeadStatus(s)).toBe(false)
  })

  it("Feedback's own 'resolved' reads as Imported; anything unknown as New", () => {
    expect(leadStatusOf('resolved')).toBe('imported')
    expect(leadStatusOf('weird')).toBe('open')
  })

  it('every status that reads as Imported or Not a fit is in the closed list (the page caps only those)', () => {
    for (const raw of ['open', 'contacted', 'imported', 'declined', 'resolved', 'weird']) {
      const s = leadStatusOf(raw)
      expect((CLOSED_LEAD_STATUSES as readonly string[]).includes(raw)).toBe(s === 'imported' || s === 'declined')
    }
  })

  it('New sorts before Contacted before the closed ones', () => {
    expect(leadRank('open')).toBeLessThan(leadRank('contacted'))
    expect(leadRank('contacted')).toBeLessThan(leadRank('imported'))
  })
})

describe('zaloHref', () => {
  it('dials the number as at home', () => {
    expect(zaloHref('+84987654321')).toBe('https://zalo.me/0987654321')
    expect(zaloHref('+842838234567')).toBe('https://zalo.me/02838234567')
  })
  it('refuses anything else', () => {
    expect(zaloHref('0987654321')).toBeNull()
    expect(zaloHref('+1 555 0100')).toBeNull()
  })
})
