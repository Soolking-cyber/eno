import type { Orderable } from '@prisma/orm-postgres/orm-client'
import type { Model8 } from '@/lib/db8-where'
import contractJson from '@/prisma/contract.json'
import type { ModelName } from './from7'

/**
 * PRISMA 7 `orderBy` → PRISMA 8 `.orderBy(...)` (docs/prisma8-move.md, 2026-12-20). The feed engine (feed-window.ts) and
 * its callers pass ORDER ARRAYS around as values — `[{ rankScore: 'desc' }, { id: 'desc' }]` — so, as with filters
 * (where8From7), they are compiled rather than rewritten at every call site:
 *
 *   db8.orm.public.Listing.where(…).orderBy(orderBy8From7('Listing', [{ rankScore: 'desc' }, { id: 'desc' }]))
 *
 * Covered, and measured against Prisma 7 (order7.test.ts): an object or an array of objects, each with EXACTLY ONE scalar
 * column (Prisma 7 refuses more), `'asc' | 'desc'` or, on a nullable column, `{ sort, nulls?: 'first' | 'last' }`.
 * Without `nulls` both clients
 * leave it to Postgres (NULLs last ascending, first descending). Anything else THROWS — a relation column, `_count`, a
 * list, JSON or boolean column, an unknown field or direction — rather than ordering some other way; a group's count is ordered in
 * JS (brand-category.ts), Prisma 8 cannot order groups by it.
 */
type Dir = 'asc' | 'desc'
type Nulls = 'first' | 'last'
type OrderItem = ReturnType<Orderable['asc']>
export type OrderBy8<M extends ModelName> = Array<(m: Model8<M>) => OrderItem>

type FieldDef = { many?: unknown; nullable?: boolean; type: { codecId?: string } }
type ModelDef = { fields: Record<string, FieldDef> }
const MODELS = (contractJson as unknown as { domain: { namespaces: { public: { models: Record<string, ModelDef> } } } })
  .domain.namespaces.public.models

const isPlain = (v: unknown): v is Record<string, unknown> =>
  v !== null && typeof v === 'object' && !Array.isArray(v) && [Object.prototype, null].includes(Object.getPrototypeOf(v))

export function orderBy8From7<M extends ModelName>(model: M, order: unknown): OrderBy8<M> {
  const def = MODELS[model]
  if (!def) throw new Error(`orderBy8From7: no model ${model} in the contract`)
  const items = Array.isArray(order) ? order : [order]
  if (!items.length) throw new Error(`orderBy8From7(${model}): an empty order — leave .orderBy() out instead`)
  return items.map((item, i) => {
    const where = `orderBy8From7(${model})[${i}]`
    if (!isPlain(item)) throw new Error(`${where}: an order item must be a plain object`)
    const keys = Object.keys(item).filter((k) => item[k] !== undefined)
    if (keys.length !== 1) throw new Error(`${where}: exactly one column per item (Prisma 7 refuses more), got ${JSON.stringify(Object.keys(item))}`)
    const field = keys[0]!
    const f = Object.hasOwn(def.fields, field) ? def.fields[field] : undefined
    if (!f) throw new Error(`${where}: ${field} is not a column of ${model} (a relation or _count is not covered)`)
    if (f.many) throw new Error(`${where}: ${field} is a list column`)
    if (/json/i.test(f.type.codecId ?? '')) throw new Error(`${where}: ${field} is a JSON column`)
    // Prisma 8 RC gives boolean (and bytea) columns no .asc()/.desc() (measured 2026-12-20): sort those rows in JS or read
    // them through pg-raw. Three Prisma 7 call sites order by one (licence-checks.tsx; help-center-data.ts, twice).
    if (/\/(bool|bytea)@/.test(f.type.codecId ?? '')) throw new Error(`${where}: ${field} is a ${f.type.codecId} column — Prisma 8 cannot order by it; sort in JS or use pg-raw`)
    const spec = item[field]
    let dir: Dir
    let nulls: Nulls | undefined
    if (spec === 'asc' || spec === 'desc') dir = spec
    else if (isPlain(spec) && (spec.sort === 'asc' || spec.sort === 'desc') && Object.keys(spec).every((k) => k === 'sort' || k === 'nulls')) {
      // Prisma 7 takes `{ sort, nulls }` on a NULLABLE column only (a required one: "Expected SortOrder") — so do we.
      if (!f.nullable) throw new Error(`${where}: ${field} is required — Prisma 7 takes { sort, nulls } on a nullable column only`)
      dir = spec.sort
      if (spec.nulls !== undefined) {
        if (spec.nulls !== 'first' && spec.nulls !== 'last') throw new Error(`${where}: nulls must be 'first' or 'last'`)
        nulls = spec.nulls
      }
    } else throw new Error(`${where}: ${field} needs 'asc', 'desc' or { sort, nulls? }, got ${JSON.stringify(spec)}`)
    return (m: Model8<M>) => {
      const col = (m as unknown as Record<string, Orderable>)[field]!
      return nulls ? col[dir]({ nulls }) : col[dir]()
    }
  })
}
