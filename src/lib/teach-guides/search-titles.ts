import { compactVndRange } from '@/lib/vnd'

/**
 * The ENGLISH page's search title where the guide's own title does not say first what searchers want (owner approved 2026-12-06; Reach › SEO: the salary
 * guide at #7.3 for "salary for teacher"). Here and not in the guide: a new title there is a new text, so every language folder would lose the page until it
 * was translated again and the guide reviewed again. The figure is the guide's own full-time range ({{vnd:35000000-52000000}} in its key points; search-titles.test.ts
 * fails if the guide stops saying it), in the compact form the price pages use.
 */
export const SEARCH_TITLE: Readonly<Record<string, { text: string; figure: string }>> = {
  'english-teacher-salary-in-vietnam': { text: `English Teacher Salary in Vietnam: ${compactVndRange(35_000_000, 52_000_000)} a Month`, figure: '{{vnd:35000000-52000000}}' },
}
