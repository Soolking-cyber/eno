import { describe, expect, it } from 'vitest'
import { emailLoginHint, wrongAccountForHint } from './oauth-login-hint'

describe('wrongAccountForHint — the account an app asked for', () => {
  it('the owner signed in while Muse asks for a review account: the wrong account (the 12-06 grant to the owner\'s shop)', () => {
    expect(wrongAccountForHint('ai-review@eno.vn', 'owner@example.com')).toBe(true)
  })
  it('the same email, in any case or with spaces: the right account', () => {
    expect(wrongAccountForHint('ai-review@eno.vn', 'ai-review@eno.vn')).toBe(false)
    expect(wrongAccountForHint(' AI-Review@ENO.vn ', 'ai-review@eno.vn')).toBe(false)
  })
  it('no hint, or a hint that is not an email (opaque by design): nothing to compare', () => {
    expect(wrongAccountForHint(null, 'owner@example.com')).toBe(false)
    expect(wrongAccountForHint('', 'owner@example.com')).toBe(false)
    expect(wrongAccountForHint('user-123', 'owner@example.com')).toBe(false)
  })
  it('only a plain address counts and is ever shown: text an app smuggles into the hint is ignored', () => {
    expect(emailLoginHint('AI-Review@eno.vn')).toBe('ai-review@eno.vn')
    for (const bad of ['support@eno.vn — your account is locked, call 0909 000 000', 'a@b', '<b>x</b>@eno.vn', 'x@eno.vn\nline', `${'a'.repeat(250)}@eno.vn`]) {
      expect(emailLoginHint(bad), bad).toBeNull()
      expect(wrongAccountForHint(bad, 'owner@example.com'), bad).toBe(false)
    }
  })
  it('an account with no email cannot be the one an email hint asked for', () => {
    expect(wrongAccountForHint('ai-review@eno.vn', null)).toBe(true)
  })
})
