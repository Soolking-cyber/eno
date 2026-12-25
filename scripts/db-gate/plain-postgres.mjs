/**
 * Preloaded into our DDL scripts when they build the CI template on a plain Postgres: leaves out the statements that need
 * extensions it does not have: pg_cron runs the sweeps, and pgvector serves one index, on ListingImageHash.
 */
import pg from 'pg'

const query = pg.Client.prototype.query
pg.Client.prototype.query = function (text, ...rest) {
  if (typeof text === 'string') {
    if (/\bfrom\s+cron\.|\bcron\.(un)?schedule/i.test(text)) return query.call(this, 'select 1 where false')
    text = text
      .replace(/create\s+extension\s+if\s+not\s+exists\s+(vector|pg_cron)\b[^;]*/gi, 'select 1')
      .replace(/create\s+index[^;]*\busing\s+hnsw\b[^;]*/gi, 'select 1')
  }
  return query.call(this, text, ...rest)
}
