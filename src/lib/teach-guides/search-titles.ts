import { compactVndRange } from '@/lib/vnd'

/**
 * The ENGLISH page's search title where the guide's own title does not say first what searchers want (owner approved 2026-12-06; Reach › SEO: the salary
 * guide at #7.3 for "salary for teacher"). Here and not in the guide: a new title there is a new text, so every language folder would lose the page until it
 * was translated again and the guide reviewed again. The figure is the guide's own full-time range ({{vnd:35000000-52000000}} in its key points; search-titles.test.ts
 * fails if the guide stops saying it), in the compact form the price pages use.
 */
export const SEARCH_TITLE: Readonly<Record<string, { text: string; figure: string; description?: string; says?: readonly string[] }>> = {
  'english-teacher-salary-in-vietnam': { text: `English Teacher Salary in Vietnam: ${compactVndRange(35_000_000, 52_000_000)} a Month`, figure: '{{vnd:35000000-52000000}}',
    // The answer first in the result (owner, 2026-12-24, hub question 76); each figure is the guide's own.
    description: `Most new teachers are offered ${compactVndRange(430_000, 560_000)} an hour, about ${compactVndRange(35_000_000, 52_000_000)} a month full-time before tax. Pay by type of school, and what you keep.`,
    says: ['{{vnd:430000-560000}}'],
  },
  // 2,751 views and 47 clicks in the 28 days to 2026-12-18 (owner, 2026-12-20): most visible searches ask about a passport, an age or no degree.
  'requirements-to-teach-english-in-vietnam': {
    text: 'Requirements to teach English in Vietnam: degree, age, TEFL',
    figure: 'Neither the Labour Code nor Decree 393 sets a maximum age',
    description: 'A bachelor’s degree plus 2 years’ experience is the rule for a work permit. What that means for non-native speakers, over-50s and people with no degree.',
    says: ['a bachelor\'s degree or higher plus at least 2 years of relevant experience', 'Non-native English speakers:', 'Over 50 or 55:', 'without a degree?'],
  },
}
