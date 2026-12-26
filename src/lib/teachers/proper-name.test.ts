import { describe, expect, it } from 'vitest'
import { properName } from './proper-name'

describe('properName', () => {
  it('capitalises only a name with no capital at all', () => {
    expect(properName('ouazdou abdellah')).toBe('Ouazdou Abdellah')
    expect(properName('đỗ anh-thư')).toBe('Đỗ Anh-Thư')
    expect(properName('Ana de la Cruz')).toBe('Ana de la Cruz')
    expect(properName('JOHN')).toBe('JOHN')
  })
})
