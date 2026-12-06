import { describe, expect, it } from 'vitest'
import { teachGuideContent } from './content'
import { SEARCH_TITLE } from './search-titles'

describe('the English search titles (owner approved 2026-12-06)', () => {
  it('each one names a figure its guide still says, and fits a result', () => {
    for (const [slug, t] of Object.entries(SEARCH_TITLE)) {
      expect(JSON.stringify(teachGuideContent(slug))).toContain(t.figure)
      expect(t.text.length).toBeLessThanOrEqual(60)
    }
    expect(SEARCH_TITLE['english-teacher-salary-in-vietnam'].text).toBe('English Teacher Salary in Vietnam: 35M–52M đ a Month')
  })
})
