import { describe, expect, it } from 'vitest'
import { placeMoved } from './post-wizard-payload'

describe('placeMoved — a hand-picked other place drops the pin (2026-12-10)', () => {
  const dn = { code: '48', name: 'Đà Nẵng' }
  const hoiAn = { code: '20410', name: 'Hội An' }
  it('the same city and ward keep it', () => {
    expect(placeMoved({ province: dn, ward: hoiAn }, { province: dn, ward: hoiAn })).toBe(false)
    expect(placeMoved({ province: dn, ward: hoiAn }, { province: { ...dn }, ward: { ...hoiAn, name: 'Hoi An' } })).toBe(false)
    expect(placeMoved({ province: null, ward: null }, { province: null, ward: null })).toBe(false)
    // A pin the map could not name: the seller naming its place keeps the point.
    expect(placeMoved({ province: null, ward: null }, { province: dn, ward: hoiAn })).toBe(false)
  })
  it('another ward, another city, or a ward cleared drops it', () => {
    expect(placeMoved({ province: dn, ward: hoiAn }, { province: dn, ward: { code: '20260', name: 'Cẩm Lệ' } })).toBe(true)
    expect(placeMoved({ province: dn, ward: hoiAn }, { province: { code: '01', name: 'Hà Nội' }, ward: null })).toBe(true)
    expect(placeMoved({ province: dn, ward: hoiAn }, { province: dn, ward: null })).toBe(true)
  })
  it('a ward known only by name (a geolocated one with no code) compares by name — the same ward from the list keeps the pin', () => {
    expect(placeMoved({ province: dn, ward: { code: '', name: 'Hội An' } }, { province: dn, ward: { code: '', name: 'Hội An' } })).toBe(false)
    expect(placeMoved({ province: dn, ward: { code: '', name: 'Hội An' } }, { province: dn, ward: hoiAn })).toBe(false)
    expect(placeMoved({ province: dn, ward: { code: '', name: 'Hội An' } }, { province: dn, ward: { code: '20260', name: 'Cẩm Lệ' } })).toBe(true)
    // The geocoder's own spellings of the same ward (Opus gate, round 2).
    expect(placeMoved({ province: dn, ward: { code: '', name: 'Phường Hội An' } }, { province: dn, ward: hoiAn })).toBe(false)
    expect(placeMoved({ province: dn, ward: { code: '', name: 'Hoi An Ward' } }, { province: dn, ward: hoiAn })).toBe(false)
    expect(placeMoved({ province: { code: '', name: 'Thành phố Đà Nẵng' }, ward: hoiAn }, { province: dn, ward: hoiAn })).toBe(false)
  })
})
