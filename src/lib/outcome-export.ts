// Builds one page of the Reach export (task 08): range -> load -> aggregate -> suppress -> document -> page. Testable with a fake Sql.
import {
  DEFAULT_PAGE, MAX_PAGE, aggregateCells, buildExport, decodeCursor, encodeCursor, pageRows, resolveRange, suppress,
  type ExportDoc, type ExportRow,
} from './outcome-cohorts'
import { loadCohortInput, type Sql } from './outcome-store'

export type ExportPage = Omit<ExportDoc, 'rows'> & { rows: ExportRow[]; page: { offset: number; limit: number; totalRows: number; nextCursor: string | null } }

export async function buildReachExport(
  sql: Sql,
  q: { from?: string | null; to?: string | null; limit?: string | null; cursor?: string | null; minCell: number; now: number },
): Promise<{ ok: true; body: ExportPage } | { ok: false; status: number; error: string }> {
  const range = resolveRange(q, q.now)
  if (!range.ok) return { ok: false, status: 400, error: range.error }
  let limit = DEFAULT_PAGE
  if (q.limit != null && q.limit !== '') {
    const n = Number(q.limit)
    if (!Number.isInteger(n) || n < 1) return { ok: false, status: 400, error: 'bad_limit' }
    limit = Math.min(n, MAX_PAGE)
  }
  const cur = q.cursor ? decodeCursor(q.cursor) : null
  if (q.cursor && !cur) return { ok: false, status: 400, error: 'bad_cursor' }

  const input = await loadCohortInput(sql, { from: range.from, toExclusive: range.toExclusive, now: q.now })
  const doc = buildExport({ publications: suppress(aggregateCells(input), q.minCell), weekKeys: range.weekKeys, from: range.from, toExclusive: range.toExclusive, k: q.minCell, now: q.now })
  // A cursor from a different snapshot would page across changed data: refuse so the consumer restarts from page one.
  if (cur && cur.snapshot !== doc.snapshot) return { ok: false, status: 409, error: 'snapshot_changed' }
  const offset = cur?.offset ?? 0
  const { page, next } = pageRows(doc.rows, offset, limit)
  return { ok: true, body: { ...doc, rows: page, page: { offset, limit, totalRows: doc.rows.length, nextCursor: next == null ? null : encodeCursor(next, doc.snapshot) } } }
}
