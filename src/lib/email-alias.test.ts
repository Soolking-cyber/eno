import { describe, expect, it } from 'vitest'
import { canonicalEmail, isAliasEmail } from './email-alias'

// 2026-12-12: support@eno.vn is its own mailbox and its own account (the eno Trading store). While it was aliased to
// support@eno.forum, an emailed sign-in code for support@eno.vn was minted for the eno.forum account and mailed to the
// eno.forum mailbox, so the eno Trading account could not sign in by email.
describe('email aliases', () => {
  it('support@eno.vn is its own account: not rewritten, not an alias', () => {
    expect(canonicalEmail('support@eno.vn')).toBe('support@eno.vn')
    expect(isAliasEmail('support@eno.vn')).toBe(false)
  })
  it('support@eno.forum and any other address pass through unchanged', () => {
    for (const e of ['support@eno.forum', 'alex@eno.vn', 'someone@example.com']) {
      expect(canonicalEmail(e)).toBe(e)
      expect(isAliasEmail(e)).toBe(false)
    }
  })
})
