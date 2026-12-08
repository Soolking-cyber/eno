import 'server-only'

/**
 * The two public agent-readiness scores ucp.eno.vn quotes (owner, 2026-12-09: "mention manufact leaderboard ora leaderboard"),
 * read LIVE from each scorer's public API, so the page never states a number the scorer no longer shows. ISR: once an hour.
 *
 * ⛔ SCORES, NEVER A RANK. Vietnam's Law on Advertising art. 8 bans "nhất / số một / #1" without legal proof, so the page quotes
 * each score with its date and a link to the scorer's own page, and never a leaderboard position.
 * ⚠️ A FAILED READ FALLS BACK TO THE LAST VALUE CHECKED BY HAND (dated), not to nothing: the band keeps its shape, and the
 * date it shows says how old the number is.
 */
export type AgentScore = { score: number; max: number; grade?: string; checkedAt: string; href: string }
export type AgentScores = { ora: AgentScore; manufact: AgentScore }

const ORA_PAGE = 'https://ora.ai/score/eno.vn'
const MANUFACT_PAGE = 'https://manufact.com/leaderboard/eno-vn-partner-api'
// Checked by hand 2026-12-09 from the same two APIs.
const FALLBACK: AgentScores = {
  ora: { score: 100, max: 100, grade: 'A+', checkedAt: '2026-12-08T14:49:59Z', href: ORA_PAGE },
  manufact: { score: 92, max: 100, checkedAt: '2026-12-08T19:50:38Z', href: MANUFACT_PAGE },
}

async function json(url: string): Promise<unknown> {
  const res = await fetch(url, { next: { revalidate: 3600 }, signal: AbortSignal.timeout(2500), headers: { accept: 'application/json' } })
  if (!res.ok) throw new Error(String(res.status))
  return res.json()
}
const num = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) && v >= 0 && v <= 100 ? v : null)
// Printed on the page, so only a plain letter grade (A+, B-…) gets through, never free text.
const grade = (v: unknown) => (typeof v === 'string' && /^[A-F][+-]?$/.test(v) ? v : undefined)
const date = (v: unknown) => (typeof v === 'string' && !Number.isNaN(Date.parse(v)) ? v : null)

export async function loadAgentScores(): Promise<AgentScores> {
  const [ora, manufact] = await Promise.all([
    json('https://ora.ai/api/score/eno.vn').then((d) => {
      const o = d as { score?: unknown; maxScore?: unknown; grade?: unknown; scannedAt?: unknown }
      const score = num(o.score), max = num(o.maxScore) ?? 100, at = date(o.scannedAt)
      return score != null && max > 0 && score <= max && at ? { score, max, grade: grade(o.grade), checkedAt: at, href: ORA_PAGE } : FALLBACK.ora
    }).catch(() => FALLBACK.ora),
    json('https://cloud.manufact.com/api/v1/public/catalog/eno-vn-partner-api').then((d) => {
      const o = d as { quality?: { displayScore?: unknown; score?: unknown }; audit?: { completedAt?: unknown } }
      const score = num(o.quality?.displayScore) ?? num(o.quality?.score), at = date(o.audit?.completedAt)
      // Its page shows whole points out of 100; anything else means the API changed scale, so keep the dated hand value.
      return score != null && Number.isInteger(score) && score >= 10 && at ? { score, max: 100, checkedAt: at, href: MANUFACT_PAGE } : FALLBACK.manufact
    }).catch(() => FALLBACK.manufact),
  ])
  return { ora, manufact }
}
