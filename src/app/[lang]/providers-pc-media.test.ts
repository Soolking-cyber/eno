/**
 * providers.tsx freezes <MobileNav> where it is `pc:hidden` (desktop speed, 2026-11-30): its `PC_MEDIA` must be the CSS `pc`
 * variant's query, or a device would get the bar shown but frozen, or hidden but hydrated.
 */
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

describe('providers PC_MEDIA', () => {
  it('is exactly globals.css `@custom-variant pc`', () => {
    const css = readFileSync(join(process.cwd(), 'src/app/globals.css'), 'utf8')
    const tsx = readFileSync(join(process.cwd(), 'src/app/[lang]/providers.tsx'), 'utf8')
    const variant = /@custom-variant pc \(@media (.+)\);/.exec(css)?.[1]
    const constant = /const PC_MEDIA = "([^"]+)"/.exec(tsx)?.[1]
    expect(variant).toBeTruthy()
    expect(constant).toBe(variant)
  })
})
