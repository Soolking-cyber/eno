import { db } from '@/lib/db'
import { logoKey } from '@/lib/map-points'
import { jobSchoolId } from './job-match'
import { normEmployer } from './logic'
import { schoolLogo } from './logos'

/** One job as the map asks about it: the employer the posting names, and the city it is in. */
export type LogoJob = { employer: string; city: string | null }

/**
 * The ways one posting writes one school: as it stands, without a closing "(SSV)", and past a leading "CIS - ".
 * ⛔ Each is still matched EXACTLY against the alias table (logic.ts normEmployer), never as a part of a longer name.
 */
export function employerNames(employer: string): string[] {
  const bare = employer.replace(/\s*\([^()]*\)\s*$/, '')
  const past = bare.replace(/^[A-Z]{2,6}\s+[-–]\s+/, '')
  return [...new Set([employer, bare, past])].filter(Boolean)
}

/**
 * The logos of employers we already show on /schools (owner, 2026-10-05), by `logoKey`: `<slug>.webp?v=<stamp>`. The same rule
 * as a job page's school link (job-match.ts): an HCMC job whose employer is exactly one school's name, never a generic one.
 * An employer without one is absent: ⛔ never a look-alike, never a logo we have not reviewed. A failed read costs the logos only.
 */
export async function jobLogos(jobs: readonly LogoJob[]): Promise<Record<string, string>> {
  const names = [...new Set(jobs.flatMap((j) => employerNames(j.employer).map(normEmployer)))].filter(Boolean)
  if (!names.length) return {}
  try {
    const rows = await db.schoolAlias.findMany({ where: { alias: { in: names }, school: { status: 'active' } }, select: { alias: true, school: { select: { slug: true } } } })
    const byAlias = new Map(rows.map((r) => [r.alias, r.school.slug]))
    const out: Record<string, string> = {}
    for (const j of jobs) {
      const slug = employerNames(j.employer).map((employer) => jobSchoolId({ employer, sellerId: '', city: j.city }, new Map(), byAlias)).find(Boolean)
      const stamp = slug && schoolLogo(slug)
      if (stamp) out[logoKey(j.employer, j.city)] = `${slug}.webp?v=${stamp}`
    }
    return out
  } catch {
    return {}
  }
}
