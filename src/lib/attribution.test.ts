import { expect, it } from 'vitest'
import { ATTR_COOKIE, parseAttributionCookie } from './attribution'

it('a badly escaped cookie reads as no attribution', () => {
  expect(parseAttributionCookie(`a=1; ${ATTR_COOKIE}=%E0%A4%A; b=2`)).toBeNull()
})
