import { describe, expect, it } from 'vitest'
import { VI_PILOT_MARKETPLACE } from './lang-pinned'
import { aiStripShown as shown } from './ai-apps-strip'

const aiStripShown = (p: string | null) => shown(p, VI_PILOT_MARKETPLACE)

describe('the ChatGPT | Claude strip above the header (owner 2026-12-20)', () => {
  it('shows on the pages people browse and read, in every language folder', () => {
    for (const p of ['/', '/vi', '/c/rentals', '/vi/c/rentals', '/listings/abc', '/s/jhouse', '/jhouse', '/guides/free-classifieds-vietnam',
      '/huong-dan/trang-web-thue-nha-cho-nguoi-nuoc-ngoai', '/tools', '/hcmc-rent-index', '/schools', '/help', '/brands', '/ko/c/rentals', '/posts-guide'])
      expect(aiStripShown(p), p).toBe(true)
  })
  it('stays off task pages: account, messages, posting, editing, app sign-in, disputes, reports, appeals, admin, teacher forms', () => {
    for (const p of ['/dashboard', '/dashboard/settings', '/vi/dashboard', '/messages', '/messages/x', '/post', '/post/facebook', '/vi/post',
      '/listings/abc/edit', '/oauth/authorize', '/disputes/1', '/reports/1', '/appeal/1', '/admin', '/teachers/edit', '/teachers/join', '/ko/messages',
      '/en/messages', '/en/dashboard', '/en/post', '/en/listings/abc/edit'])
      expect(aiStripShown(p), p).toBe(false)
  })
  it('no path, no strip', () => {
    expect(aiStripShown(null)).toBe(false)
  })
})
