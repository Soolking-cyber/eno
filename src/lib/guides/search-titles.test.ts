import { describe, expect, it } from 'vitest'
import { SITE_NAME } from '@/lib/edition'
import { withinResult } from '@/lib/site-identity'
import { guideContent } from './content'
import { GUIDE_SEARCH } from './search-titles'

describe('what Google shows for a library guide (owner, 2026-12-20)', () => {
  it.each(Object.entries(GUIDE_SEARCH))('%s: the guide says it, and a result shows all of it', (slug, t) => {
    const text = JSON.stringify(guideContent(slug))
    for (const s of t.says) expect(text, s).toContain(s)
    const shown = withinResult(`${t.title} | ${SITE_NAME}`, t.description)
    expect(shown.title.startsWith(t.title)).toBe(true)
    expect(shown.description).toBe(t.description)
  })
})
