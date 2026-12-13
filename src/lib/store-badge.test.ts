import { existsSync, readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { STORE_BADGE_SIZE, storeBadge, storeBadgeHtml } from './store-badge'

describe('the store badge', () => {
  it('is a plain, followed link to the shop’s own address', () => {
    expect(storeBadgeHtml('https://goplus.eno.vn', 'en')).toBe(
      '<a href="https://goplus.eno.vn"><img src="https://eno.vn/badges/on-eno.svg" alt="Find us on eno.vn" width="130" height="48"></a>',
    )
  })

  it('is Vietnamese for a Vietnamese seller, English for everyone else', () => {
    expect(storeBadgeHtml('https://goplus.eno.vn', 'vi')).toContain('on-eno-vi.svg" alt="Có mặt trên eno.vn"')
    expect(storeBadgeHtml('https://goplus.eno.vn', 'ko')).toContain('on-eno.svg"')
  })

  it('an address cannot break out of the code another site pastes', () => {
    expect(storeBadgeHtml('https://eno.vn/x"><script>', 'en')).toContain('href="https://eno.vn/x&quot;&gt;&lt;script&gt;"')
  })

  it.each(['en', 'vi'])('the %s picture exists, at the size the code states', (lang) => {
    const file = `public${storeBadge(lang).src}`
    expect(existsSync(file)).toBe(true)
    expect(readFileSync(file, 'utf8')).toContain(`width="${STORE_BADGE_SIZE.width}" height="${STORE_BADGE_SIZE.height}"`)
  })
})
