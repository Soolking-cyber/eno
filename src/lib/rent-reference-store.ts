// SQL for the rent reference asset (task 21): raw SQL on two NEW append-only tables (scripts/rent-reference-ddl.mjs). The `Sql` seam lets tests use a pool.
import { describeChange, digestOf, verifyAggregate, type RefAggregate, type RefChange } from './rent-reference'
import type { Sql } from './outcome-store'

export type Approval = { id: number; revision: string; kind: 'initial' | 'correction'; approvedBy: string; approvedAt: string; supersedes: string | null; change: Partial<RefChange>; reason: string }

type ApprovalRow = { id: string | number; revision: string; kind: 'initial' | 'correction'; approved_by: string; approved_at: Date; supersedes: string | null; change: Partial<RefChange>; reason: string }
const toApproval = (r: ApprovalRow): Approval => ({
  id: Number(r.id), revision: r.revision, kind: r.kind, approvedBy: r.approved_by, approvedAt: new Date(r.approved_at).toISOString(),
  supersedes: r.supersedes, change: r.change ?? {}, reason: r.reason,
})

/** Stores a computed revision (idempotent: the same contents are the same revision). Refuses an aggregate that does not verify. */
export async function saveRevision(sql: Sql, agg: RefAggregate, actor: string): Promise<{ created: boolean }> {
  const problems = verifyAggregate(agg)
  if (problems.length) throw new Error(`aggregate does not verify: ${problems[0]}`)
  const n = await sql.exec(
    `INSERT INTO rent_reference_revision (revision, digest, as_of, rules_version, aggregate, created_by) VALUES ($1,$2,$3,$4,$5::jsonb,$6) ON CONFLICT (revision) DO NOTHING`,
    [agg.revision, digestOf(agg), agg.period.asOf, agg.rulesVersion, JSON.stringify(agg), actor],
  )
  return { created: n > 0 }
}

export async function getRevision(sql: Sql, revision: string): Promise<RefAggregate | null> {
  const r = await sql.query<{ aggregate: RefAggregate }>(`SELECT aggregate FROM rent_reference_revision WHERE revision = $1`, [revision])
  return r[0]?.aggregate ?? null
}

/** The newest computed revision, approved or not. */
export async function latestRevision(sql: Sql): Promise<RefAggregate | null> {
  const r = await sql.query<{ aggregate: RefAggregate }>(`SELECT aggregate FROM rent_reference_revision ORDER BY created_at DESC, revision DESC LIMIT 1`)
  return r[0]?.aggregate ?? null
}

/** The revision the public page shows: the latest APPROVED one, with its approval record. Null until a person approves one. */
export async function currentApproved(sql: Sql): Promise<{ aggregate: RefAggregate; approval: Approval } | null> {
  const r = await sql.query<ApprovalRow & { aggregate: RefAggregate }>(
    `SELECT a.*, v.aggregate FROM rent_reference_approval a JOIN rent_reference_revision v USING (revision) ORDER BY a.approved_at DESC, a.id DESC LIMIT 1`)
  return r[0] ? { aggregate: r[0].aggregate, approval: toApproval(r[0]) } : null
}

/** An approved revision by id (older ones stay downloadable so an old citation can still be reproduced). Unapproved: null. */
export async function approvedRevision(sql: Sql, revision: string): Promise<RefAggregate | null> {
  const r = await sql.query<{ aggregate: RefAggregate }>(
    `SELECT v.aggregate FROM rent_reference_approval a JOIN rent_reference_revision v USING (revision) WHERE a.revision = $1`, [revision])
  return r[0]?.aggregate ?? null
}

/** The correction history, newest first: every approval with what changed and why. Append-only. */
export async function approvalHistory(sql: Sql, limit = 50): Promise<Approval[]> {
  const r = await sql.query<ApprovalRow>(`SELECT * FROM rent_reference_approval ORDER BY approved_at DESC, id DESC LIMIT ${Math.min(Math.max(1, limit | 0), 200)}`)
  return r.map(toApproval)
}

export const MIN_REASON = 10
export type ApproveResult = { ok: true; approval: Approval } | { ok: false; error: 'unknown_revision' | 'already_approved' | 'reason_required' | 'does_not_verify' | 'not_newer' }

/**
 * A PERSON APPROVES A REVISION (who, when, which). The first approval is `initial`; every later one is a `correction` that must say why
 * (>= MIN_REASON characters) and records what changed against the revision it replaces. Re-approving an approved revision, approving one
 * older than the current, or approving one that no longer verifies is refused.
 */
export async function approveRevision(sql: Sql, input: { revision: string; actor: string; reason?: string }): Promise<ApproveResult> {
  const agg = await getRevision(sql, input.revision)
  if (!agg) return { ok: false, error: 'unknown_revision' }
  if (verifyAggregate(agg).length) return { ok: false, error: 'does_not_verify' }
  const cur = await currentApproved(sql)
  if (cur?.aggregate.revision === agg.revision || (await approvedRevision(sql, agg.revision))) return { ok: false, error: 'already_approved' }
  const reason = (input.reason ?? '').trim()
  if (cur) {
    if (agg.period.asOf < cur.aggregate.period.asOf) return { ok: false, error: 'not_newer' }
    if (reason.length < MIN_REASON) return { ok: false, error: 'reason_required' }
  }
  const change = cur ? describeChange(cur.aggregate, agg) : {}
  const rows = await sql.query<ApprovalRow>(
    `INSERT INTO rent_reference_approval (revision, kind, approved_by, supersedes, change, reason) VALUES ($1,$2,$3,$4,$5::jsonb,$6) RETURNING *`,
    [agg.revision, cur ? 'correction' : 'initial', input.actor, cur?.aggregate.revision ?? null, JSON.stringify(change), cur ? reason : reason],
  )
  return { ok: true, approval: toApproval(rows[0]) }
}
