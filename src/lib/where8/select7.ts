import contractJson from '@/prisma/contract.json'
import type { ModelName } from './from7'

/**
 * A PRISMA 7 `select` ON A PRISMA 8 QUERY (docs/prisma8-move.md, feed engine plan v2, review 2 amendment 3): the scalars
 * become one `.select(…)`, each to-one relation one `.include(rel, (r) => …)` with its own select, recursively. Shared card
 * selects (`LISTING_CARD_SELECT`) therefore stay ONE source for both clients — a field added to the card reaches the
 * Prisma 8 feeds too, instead of silently missing from them while the 73 Prisma 7 surfaces show it.
 *
 * Covered: scalar columns (`true`) and TO-ONE relations given as `{ select: {…} }`. Anything else THROWS — a to-many
 * relation, `_count`, `true` on a relation, `false`, an unknown key — rather than reading some other shape.
 * The rows come back as Prisma 7's: a to-one include is the related object or `null` (select7.test.ts compares them).
 */
type RelationDef = { cardinality: string; to: { model: string } }
type ModelDef = { fields: Record<string, unknown>; relations?: Record<string, RelationDef> }
const MODELS = (contractJson as unknown as { domain: { namespaces: { public: { models: Record<string, ModelDef> } } } })
  .domain.namespaces.public.models

const isPlain = (v: unknown): v is Record<string, unknown> =>
  v !== null && typeof v === 'object' && !Array.isArray(v) && [Object.prototype, null].includes(Object.getPrototypeOf(v))

/** Prisma 8's query, reached by name here (the comparison test is the type check). */
type Selectable = { select: (...cols: string[]) => { include: (rel: string, cb: (r: Selectable) => unknown) => unknown } }

export function select8From7<Q>(model: ModelName, query: Q, select: Record<string, unknown>): Q {
  const def = Object.hasOwn(MODELS, model) ? MODELS[model] : undefined
  if (!def) throw new Error(`select8From7: no model ${model} in the contract`)
  const scalars: string[] = []
  const rels: Array<[string, ModelName, Record<string, unknown>]> = []
  for (const [key, value] of Object.entries(select)) {
    const where = `select8From7(${model}).${key}`
    if (Object.hasOwn(def.fields, key)) {
      if (value !== true) throw new Error(`${where}: a column takes \`true\` only, got ${JSON.stringify(value)}`)
      scalars.push(key)
      continue
    }
    const rel = def.relations && Object.hasOwn(def.relations, key) ? def.relations[key] : undefined
    if (!rel) throw new Error(`${where}: neither a column nor a relation of ${model} (_count is not covered)`)
    if (!/:1$/.test(rel.cardinality)) throw new Error(`${where}: a ${rel.cardinality} relation — only to-one relations are covered`)
    if (!isPlain(value) || Object.keys(value).length !== 1 || !isPlain(value.select)) {
      throw new Error(`${where}: a relation needs exactly { select: {…} }, got ${JSON.stringify(value)}`)
    }
    rels.push([key, rel.to.model as ModelName, value.select])
  }
  if (!scalars.length) throw new Error(`select8From7(${model}): select at least one column`)
  let q = (query as unknown as Selectable).select(...scalars) as unknown
  for (const [key, to, sub] of rels) {
    q = (q as ReturnType<Selectable['select']>).include(key, (r) => select8From7(to, r, sub))
  }
  return q as Q
}
