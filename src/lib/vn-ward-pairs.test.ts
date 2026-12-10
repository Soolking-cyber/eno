import { describe, expect, it } from 'vitest'
import { isKnownProvince, isWardOf } from './vn-ward-pairs'

describe('vn-ward-pairs — a ward of that province, from vn-units.json', () => {
  it('the wards live listings carry, in either spelling', () => {
    expect(isWardOf('Hội An', 'Đà Nẵng')).toBe(true)
    expect(isWardOf('Hoi An', 'Da Nang')).toBe(true)
    expect(isWardOf('Long Biên', 'Hà Nội')).toBe(true)
    expect(isWardOf('  hội an ', 'đà nẵng')).toBe(true)
  })

  it('never a ward with another province, and never a district that is not a ward', () => {
    expect(isWardOf('Hội An', 'Hà Nội')).toBe(false)
    expect(isWardOf('Bắc Từ Liêm', 'Hà Nội')).toBe(false)
    expect(isWardOf('Hòa Vang', 'Đà Nẵng')).toBe(false)
    expect(isWardOf('Hội An', 'Atlantis')).toBe(false)
  })

  it('the 34 provinces, by either name', () => {
    expect(isKnownProvince('Đà Nẵng')).toBe(true)
    expect(isKnownProvince('Ho Chi Minh')).toBe(true)
    expect(isKnownProvince('Ho Chi Minh City')).toBe(false)
    expect(isKnownProvince('Atlantis')).toBe(false)
  })
})
