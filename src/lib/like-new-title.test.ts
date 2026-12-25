import { describe, expect, it } from 'vitest'
import { likeNewTitle } from './card-title'

describe('likeNewTitle', () => {
  it('drops "Pre-Owned" and keeps the claim, at the very end only', () => {
    expect(likeNewTitle('iPhone 15 128GB Pre-Owned Likenew')).toBe('iPhone 15 128GB, like new')
    expect(likeNewTitle('iPhone 15 128GB (Pre-owned Like New)')).toBe('iPhone 15 128GB, like new')
  })
  it('leaves every other title as it is', () => {
    for (const t of ['iPhone 15 like new', 'Pre-Owned Likenew iPhone 15', 'Pre-Owned Likenew', 'iPhone 15 Pre-Owned', 'iPhone 15, Pre-Owned Likenew', 'iPhone 15 | Pre-Owned Likenew', 'iPhone 15 (128GB Pre-Owned Like New)']) expect(likeNewTitle(t)).toBe(t)
  })
})
