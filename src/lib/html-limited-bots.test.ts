import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { HTML_LIMITED_BOT_UA_RE } from 'next/dist/shared/lib/router/utils/html-bots'
import { CRAWLER_UAS, PERSON_UAS } from './__fixtures__/user-agents'
import { HTML_LIMITED_BOTS } from './html-limited-bots'

describe('crawlers get the page’s title and canonical in <head>', () => {
  it('is the list the build uses', () => {
    expect(readFileSync('next.config.ts', 'utf8')).toMatch(/^ {2}htmlLimitedBots: HTML_LIMITED_BOTS,$/m)
  })

  it('still holds every crawler Next waits for by default (the setting replaces that list)', () => {
    expect(HTML_LIMITED_BOTS.source.startsWith(`${HTML_LIMITED_BOT_UA_RE.source}|`)).toBe(true)
  })

  it.each(['Googlebot', 'bingbot', 'GPTBot', 'OAI-SearchBot', 'PerplexityBot', 'ClaudeBot', 'Applebot', 'meta-externalagent', 'coccocbot', 'DuckDuckBot', 'YandexBot', 'Baiduspider'])('%s', (bot) => {
    expect(HTML_LIMITED_BOTS.test(CRAWLER_UAS[bot])).toBe(true)
  })

  it.each(['Claude-SearchBot', 'ChatGPT-User/1.0', 'Perplexity-User/1.0', 'Claude-User'])('%s, by its short name', (ua) => {
    expect(HTML_LIMITED_BOTS.test(ua)).toBe(true)
  })

  it.each(Object.entries(PERSON_UAS))('a person is not a crawler: %s', (_, ua) => {
    expect(HTML_LIMITED_BOTS.test(ua)).toBe(false)
  })
})
