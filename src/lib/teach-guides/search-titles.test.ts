import { describe, expect, it } from 'vitest'
import { SITE_NAME } from '@/lib/edition'
import { withinResult } from '@/lib/site-identity'
import { teachGuideContent } from './content'
import { SEARCH_TITLE } from './search-titles'

describe('the English search titles (owner approved 2026-12-06)', () => {
  it('each one names a figure its guide still says, and fits a result', () => {
    for (const [slug, t] of Object.entries(SEARCH_TITLE)) {
      expect(JSON.stringify(teachGuideContent(slug))).toContain(t.figure)
      for (const s of t.says ?? []) expect(JSON.stringify(teachGuideContent(slug)), s).toContain(s)
      expect(t.text.length).toBeLessThanOrEqual(60)
      const shown = withinResult(`${t.text} | ${SITE_NAME}`, t.description ?? '')
      expect(shown.title.startsWith(t.text)).toBe(true)
      expect(shown.description).toBe(t.description ?? '')
    }
    expect(SEARCH_TITLE['english-teacher-salary-in-vietnam'].text).toBe('English Teacher Salary in Vietnam: 35M–52M đ a Month')
  })
})
