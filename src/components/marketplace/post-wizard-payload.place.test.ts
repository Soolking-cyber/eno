import { describe, expect, it } from 'vitest'
import { placeBeforePin, placeMoved } from './post-wizard-payload'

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

describe('placeBeforePin — what "Remove pin" puts back (Opus gate 2026-12-10)', () => {
  const dn = { code: '48', name: 'Đà Nẵng' }
  const hoiAn = { code: '20410', name: 'Hội An' }
  const cleared = { province: null, ward: null, lat: 15.87 }
  it('the first pin saves the place it empties', () => {
    expect(placeBeforePin({ hadPin: false, next: cleared, place: { province: dn, ward: hoiAn } })).toEqual({ province: dn, ward: hoiAn })
  })
  it('a drag or a second tap keeps what was saved (place → pin → drag → Remove restores the place)', () => {
    expect(placeBeforePin({ hadPin: true, next: cleared, place: { province: null, ward: null } })).toBeUndefined()
  })
  it('after a Reset the next pin saves nothing to restore (place → pin → Reset → pin → Remove: no old place)', () => {
    expect(placeBeforePin({ hadPin: false, next: cleared, place: { province: null, ward: null } })).toEqual({ province: null, ward: null })
  })
  it('a pin the listing already had (an edit, a located one), dragged: the place it empties is saved (Opus gate)', () => {
    expect(placeBeforePin({ hadPin: true, next: cleared, place: { province: dn, ward: hoiAn } })).toEqual({ province: dn, ward: hoiAn })
  })
  it('the map naming the spot, or no pin at all, saves nothing', () => {
    expect(placeBeforePin({ hadPin: true, next: { province: dn, ward: hoiAn, lat: 15.87 }, place: { province: null, ward: null } })).toBeUndefined()
    expect(placeBeforePin({ hadPin: false, next: { province: null, ward: null, lat: null }, place: { province: dn, ward: hoiAn } })).toBeUndefined()
  })
})
