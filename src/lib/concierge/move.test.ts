// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest'

vi.mock('@/lib/explorer-presence', () => ({ explorerMounted: () => true }))
const { moveInPlace } = await import('./move')
const areas: unknown[] = []
const on = (e: Event) => { areas.push((e as CustomEvent).detail) }
window.addEventListener('eno:set-area', on)
afterEach(() => { areas.length = 0; window.history.replaceState(null, '', '/') })

it('a search that names no place leaves "near you" alone for the guide; the mascot\'s counts everywhere, so it goes', () => {
  const u = new URL('/?category=rentals', window.location.origin)
  expect(moveInPlace(u)).toBe(true)
  expect(areas).toEqual([])
  expect(moveInPlace(u, true)).toBe(true)
  expect(areas).toEqual([{ province: null, ward: null, nearby: null }])
})
it('another page is not this one\'s to move', () => {
  window.history.replaceState(null, '', '/about')
  expect(moveInPlace(new URL('/?q=x', window.location.origin), true)).toBe(false)
})
