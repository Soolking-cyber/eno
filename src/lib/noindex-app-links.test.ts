import { describe, expect, it } from 'vitest'
import { appPageRel } from './noindex-app-links'

describe('appPageRel', () => {
  it('says nofollow for a same-site link into a noindex app page, with or without a query or a deeper path', () => {
    for (const href of ['/post', '/post?category=jobs', '/saved', '/signin?next=%2Fc', '/messages', '/dashboard/settings?tab=privacy', '/dashboard#x', '/onboard', '/account', '/disputes', '/disputes/abc'])
      expect(appPageRel(href), href).toBe('nofollow')
  })

  it('leaves every public page and every cross-site link alone', () => {
    for (const href of ['/', '/posts', '/postcards', '/saved-searches', '/c/rentals', '/guides/x', '/brands', '/disputes-explained', '/all-listings', 'https://eno.forum/post', '//eno.vn/post', 'https://eno.vn/saved', 'post'])
      expect(appPageRel(href), href).toBeUndefined()
  })
})
