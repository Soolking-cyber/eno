import { fullLlms } from '@/lib/llms-txt'

// Built per request (2026-12-08): its counts are the marketplace's live ones (site-facts.ts, memoized 10 minutes). It was ISR
// for a day, served stale until the next visit, and an agent read "54 jobs" when there were 18. Nothing here is per-visitor.
export const dynamic = 'force-dynamic'

/** /llms-full.txt (rewritten here from that path, next.config.ts) — /llms.txt with every guide inline (the root stays a < 30,000-character index; see its builder). */
export function GET() {
  return fullLlms()
}
