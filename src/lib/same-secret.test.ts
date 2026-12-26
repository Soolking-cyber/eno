import { describe, expect, it } from 'vitest'
import { sameSecret } from './same-secret'

describe('sameSecret', () => {
  it('accepts only the exact value', () => {
    expect(sameSecret('abc123', 'abc123')).toBe(true)
    for (const wrong of ['abc124', 'xbc123', 'abc12', 'abc1234', 'abc123\0', 'ABC123', '']) expect(sameSecret(wrong, 'abc123'), JSON.stringify(wrong)).toBe(false)
  })
  it('refuses a missing value, and never matches an empty secret', () => {
    expect(sameSecret(null, 'abc')).toBe(false)
    expect(sameSecret(undefined, 'abc')).toBe(false)
    expect(sameSecret('', '')).toBe(false)
  })
})
