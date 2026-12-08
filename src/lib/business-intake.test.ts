import { describe, expect, it } from 'vitest'
import { INTAKE_MIN_FILL_MS, intakeMessage, normaliseVnPhone, normaliseWebsite, parseContact, validateIntake } from './business-intake'

describe('business intake (ucp.eno.vn) — the rules the form and the server share', () => {
  it('reads a shop address the way people type it', () => {
    expect(normaliseWebsite('shop.vn')).toBe('https://shop.vn/')
    expect(normaliseWebsite('  https://www.facebook.com/cuahang ')).toBe('https://www.facebook.com/cuahang')
    expect(normaliseWebsite('shopee.vn/myshop?x=1')).toBe('https://shopee.vn/myshop?x=1')
    expect(normaliseWebsite('http://cửahàng.vn')).toMatch(/^http:\/\/xn--/)
  })

  it('refuses what is not a public web address', () => {
    for (const bad of ['', 'hello', 'localhost', 'http://10.0.0.1', 'javascript:alert(1)', 'ftp://shop.vn', 'shop .vn', 'https://u:p@shop.vn', 'x'.repeat(301) + '.vn', 42, null]) {
      expect(normaliseWebsite(bad), String(bad).slice(0, 30)).toBeNull()
    }
  })

  it('takes a Vietnamese mobile or landline in any common spelling, and nothing else', () => {
    expect(normaliseVnPhone('0912 345 678')).toBe('+84912345678')
    expect(normaliseVnPhone('+84 912.345.678')).toBe('+84912345678')
    expect(normaliseVnPhone('84-912-345-678')).toBe('+84912345678')
    expect(normaliseVnPhone('(028) 3823 4567')).toBe('+842838234567')
    expect(normaliseVnPhone('0112345678')).toBeNull() // no mobile network starts 1
    expect(normaliseVnPhone('+1 415 555 0100')).toBeNull()
    expect(normaliseVnPhone('091234567')).toBeNull()
  })

  it('a contact is an email or a phone', () => {
    expect(parseContact('Owner@Shop.VN ')).toEqual({ kind: 'email', value: 'owner@shop.vn' })
    expect(parseContact('0987654321')).toEqual({ kind: 'phone', value: '+84987654321' })
    expect(parseContact('owner@shop')).toBeNull()
    expect(parseContact('call me')).toBeNull()
  })

  it('validates the whole form, consent required', () => {
    const ok = { website: 'shop.vn', contact: '0987654321', consent: true, lang: 'ko', ms: 9000 }
    expect(validateIntake(ok)).toMatchObject({ ok: true, website: 'https://shop.vn/', lang: 'ko', name: null })
    expect(validateIntake({ ...ok, website: 'nope' })).toEqual({ ok: false, error: 'website' })
    expect(validateIntake({ ...ok, contact: '' })).toEqual({ ok: false, error: 'contact' })
    expect(validateIntake({ ...ok, consent: 'yes' })).toEqual({ ok: false, error: 'consent' })
    expect(validateIntake({ ...ok, lang: '<script>' })).toMatchObject({ ok: true, lang: 'en' })
  })

  it('a filled hidden field is a bot: dropped, never an error; a too-fast form is asked again, never dropped', () => {
    const ok = { website: 'shop.vn', contact: '0987654321', consent: true, ms: 9000 }
    expect(validateIntake({ ...ok, hp: 'https://spam.example' })).toEqual({ ok: 'drop' })
    expect(validateIntake({ ...ok, ms: INTAKE_MIN_FILL_MS - 1 })).toEqual({ ok: false, error: 'too_fast' })
    // A bot that also gets the fields wrong is still only dropped: it learns nothing about the rules.
    expect(validateIntake({ hp: 'x' })).toEqual({ ok: 'drop' })
  })

  it('the row staff read names the shop, the contact and the page language', () => {
    const r = validateIntake({ website: 'shop.vn', contact: 'a@b.vn', consent: true, name: '  Gốm   Bát Tràng ', lang: 'vi', ms: 5000 })
    if (r.ok !== true) throw new Error('expected ok')
    expect(intakeMessage(r)).toBe("Business sign-up from ucp.eno.vn: import this shop's products\nWebsite: https://shop.vn/\nBusiness: Gốm Bát Tràng\nEmail: a@b.vn\nPage language: vi")
  })
})
