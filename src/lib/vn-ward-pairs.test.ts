import { describe, expect, it } from 'vitest'
import { isKnownProvince, isWardOf, PROVINCE_ALIASES, provinceOf, wardOf } from './vn-ward-pairs'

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

describe('provinceOf — the province a stored city names (owner 2026-12-10)', () => {
  it('the vn-units names in either spelling, whatever the accents or case', () => {
    expect(provinceOf('Đà Nẵng')).toBe('Đà Nẵng')
    expect(provinceOf('da nang')).toBe('Đà Nẵng')
    expect(provinceOf('Ha Noi')).toBe('Hà Nội')
    expect(provinceOf('Khanh Hoa')).toBe('Khánh Hoà')
  })

  it('the partner API\'s "Ho Chi Minh City" and the other names a city goes by', () => {
    for (const c of ['Ho Chi Minh City', 'TP. Hồ Chí Minh', 'TP.HCM', 'Saigon', 'Sài Gòn']) expect(provinceOf(c)).toBe('Hồ Chí Minh')
    expect(provinceOf('Hanoi')).toBe('Hà Nội')
    expect(provinceOf('Nha Trang')).toBe('Khánh Hoà')
    expect(provinceOf('Phu Quoc')).toBe('An Giang')
    expect(provinceOf('Buôn Ma Thuột')).toBe('Đắk Lắk')
    expect(provinceOf('Hoi An')).toBe('Đà Nẵng')
  })

  it('a province the 2025 reform merged away names the one it joined', () => {
    expect(provinceOf('Quảng Nam')).toBe('Đà Nẵng')
    expect(provinceOf('Bình Dương')).toBe('Hồ Chí Minh')
    expect(provinceOf('Bà Rịa - Vũng Tàu')).toBe('Hồ Chí Minh')
    expect(provinceOf('Kiên Giang')).toBe('An Giang')
  })

  it('every alias lands on a real province', () => {
    for (const k of Object.keys(PROVINCE_ALIASES)) expect(provinceOf(k), k).not.toBeNull()
  })

  it('nothing else does', () => {
    expect(provinceOf('Atlantis')).toBeNull()
    expect(provinceOf('')).toBeNull()
    expect(provinceOf(null)).toBeNull()
  })
})

describe('wardOf — the ward\'s own name', () => {
  it('either spelling gives the Vietnamese name; another province or a non-ward gives null', () => {
    expect(wardOf('Hoi An', 'Da Nang')).toBe('Hội An')
    expect(wardOf('hội an', 'Đà Nẵng')).toBe('Hội An')
    expect(wardOf('Hội An', 'Hà Nội')).toBeNull()
    expect(wardOf('Bắc Từ Liêm', 'Hà Nội')).toBeNull()
  })
})
