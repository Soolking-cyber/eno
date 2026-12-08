import { llmsIndexResponse } from '@/lib/llms-txt'

// Built per request (2026-12-08): its counts are the marketplace's live ones (site-facts.ts, memoized 10 minutes). It was ISR
// for a day, served stale until the next visit, and an agent read "54 jobs" when there were 18. Nothing here is per-visitor.
export const dynamic = 'force-dynamic'

/**
 * /llms.txt — the site's navigation index for agents. Built in src/lib/llms-txt.ts, which also builds /llms-full.txt
 * and the section files (/guides/llms.txt, /teach-in-vietnam/llms.txt): a route module may export only its handlers.
 */
export function GET() {
  return llmsIndexResponse()
}
