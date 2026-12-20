/**
 * Prisma 7 filter objects → Prisma 8 predicates (docs/prisma8-move.md, step 1).
 *
 * WHY A COMPILER AND NOT A HAND-WRITTEN TWIN PER BUILDER. Most of eno.vn's shared filters are BUILT from data — ward
 * spellings, province aliases, the licence whitelist — as OR / AND / NOT trees of `contains` / `in` leaves
 * (province-match.ts `wardWhere` is the extreme). A twin written by hand would duplicate that logic, and the two copies
 * would have to stay equal for as long as both clients run. Compiling the one tree keeps a single source, and its meaning
 * is Prisma 7's own: `from7.test.ts` runs random trees through BOTH clients on the same rows and demands the same rows.
 *
 * Covered (everything else THROWS, never guesses): field equality and `null`; `equals`, `in`, `notIn`, `lt`, `lte`, `gt`,
 * `gte`, `contains`, `startsWith`, `endsWith`, `not` (a value, `null` or a nested filter); `mode: 'insensitive'` on the
 * three LIKE operators and a nested `not` of them only. Not covered: list fields, JSON fields, class-instance values
 * (DbNull / JsonNull / Decimal), `search`;
 * `AND` / `OR` / `NOT` (objects or lists, empty lists included); relations: to-one `is` / `isNot` / a direct filter /
 * `null`, to-many `some` / `none` / `every`. Undefined values are skipped, as Prisma 7 skips them.
 * ⛔ `contains` & co. are NOT escaped, as Prisma 7 does not escape them (`%` and `_` stay wildcards: parity, measured).
 */
import { and, not, or } from '@prisma/orm-postgres/orm-client'
import type { Db8 } from '@/lib/db8-client'
import type { Where8 } from '@/lib/db8-where'
import contractJson from '@/prisma/contract.json'

/** A model of the contract (the names `db8.orm.public` has). */
export type ModelName = keyof Db8['orm']['public'] & string

type Json = Record<string, unknown>
type FieldDef = { nullable?: boolean; many?: unknown; type: { codecId?: string; kind?: string } }
type RelationDef = { cardinality: string; nullable?: boolean; to: { model: string } }
type ModelDef = { fields: Record<string, FieldDef>; relations?: Record<string, RelationDef> }

const MODELS = (contractJson as unknown as { domain: { namespaces: { public: { models: Record<string, ModelDef> } } } })
  .domain.namespaces.public.models

/** Accessors are Prisma 8's; inside the compiler they are reached by name, so they are untyped here. */
type Acc = Record<string, any>
/** A Prisma 8 condition; built by name, so typed loosely here (the differential test is the check). */
type Expr = any

const SCALAR_OPS = new Set(['equals', 'in', 'notIn', 'lt', 'lte', 'gt', 'gte', 'contains', 'startsWith', 'endsWith', 'mode', 'not'])
const TO_ONE_OPS = new Set(['is', 'isNot'])
const TO_MANY_OPS = new Set(['some', 'none', 'every'])

/**
 * ⛔ PRISMA 7's EMPTY FILTERS, MEASURED (2026-12-20, from7.test.ts replays them). An empty piece — `{}`, `{ city: {} }`,
 * `{ seller: {} }`, `AND: []`, `NOT: []` / `NOT: {}` — is NO CONDITION: it drops out of whatever holds it. An `OR` whose
 * members all drop out (`OR: []`, `OR: [{}]`) is FALSE where it stands at the TOP of a filter — the `where` itself, or a
 * relation's own filter (`is`, `isNot`, `some`, `none`, `every`, or a direct to-one filter) — and drops out anywhere
 * deeper (inside AND / OR / NOT). So `{ sellerId, OR: [] }` returns nothing, while `{ AND: [{ OR: [] }] }` returns every
 * row. Real conditions despite looking empty: `in: []` (false), `notIn: []` (true), `is: {}` and `some: {}` (a related row
 * exists), `isNot: {}` (none exists).
 */

/**
 * ⛔ THREE-VALUED, LIKE PRISMA 7's SQL (measured 2026-12-20: the SQL Prisma 7 sends). A to-one relation filter is a LEFT
 * JOIN: `{ seller: W }` / `is: W` is `W(seller) AND seller exists`, `isNot: W` is `NOT W(seller) OR seller missing` — so a
 * NULL column of the related row makes the condition NULL, and a NOT around it stays NULL (the row is dropped). Prisma 8's
 * relation filters are EXISTS, which is never NULL. So every node is compiled for a POLARITY: `pos` builds "this is
 * TRUE", `!pos` builds "this is FALSE"; NOT swaps them, AND/OR swap with De Morgan, and only the root's TRUE form is
 * used. A plain column condition `c` is TRUE as `c` and FALSE as `NOT c` (SQL's NOT keeps NULL out of both). To-many
 * filters are EXISTS in Prisma 7 too (two-valued): `some`, `none`, and `every W` = no related row where W is FALSE.
 */
const NOTHING = Symbol('no condition')
type Cond = Expr | typeof NOTHING

/**
 * A Prisma 8 predicate for `.where(...)` with the meaning of Prisma 7's `where` object `w` on model `model`. Typed by the
 * model: `db8.orm.public.Seller.where(where8From7('Listing', w))` does not compile (gate 2026-12-20). Relations are
 * 1:1, 1:N or N:1 in eno.vn's schema (there is no many-to-many); any other cardinality throws.
 */
export function where8From7<M extends ModelName>(model: M, w: Json | undefined): Where8<M> {
  if (!MODELS[model]) throw new Error(`where8From7: no model ${model} in the contract`)
  return ((m: unknown) => {
    const acc = m as Acc
    const c = compile(model, acc, w === undefined ? {} : w, true, true) // null is not a filter: compile refuses it
    return c === NOTHING ? truth(model, acc, true) : c
  }) as unknown as Where8<M>
}

/** Always-true / always-false over this model: its first non-nullable field is never NULL. */
function truth(model: string, acc: Acc, value: boolean): Expr {
  const pk = Object.entries(MODELS[model]!.fields).find(([, f]) => !f.nullable && !f.many)?.[0]
  if (!pk) throw new Error(`where8From7: ${model} has no non-nullable field to express ${value}`)
  return value ? acc[pk].isNotNull() : acc[pk].isNull()
}

const real = (cs: Cond[]): Expr[] => cs.filter((c) => c !== NOTHING)
/** AND (conjunctive) or OR of the conditions; none at all is NO CONDITION. */
const join = (conjunctive: boolean, cs: Expr[]): Cond => (cs.length === 0 ? NOTHING : cs.length === 1 ? cs[0] : conjunctive ? and(...cs) : or(...cs))
const list = (v: unknown): Json[] => (Array.isArray(v) ? v : [v]) as Json[]

function compile(model: string, acc: Acc, w: Json, top: boolean, pos: boolean): Cond {
  // ⛔ A filter is an object literal. `false`, `true`, `0`, a Date… have no keys and would read as NO CONDITION — so
  // `{ AND: [flag && exclusion] }` with flag false would silently drop the exclusion. Prisma 7 refuses them; so does this.
  if (!isPlain(w)) throw new Error(`where8From7: ${model}: ${w === null ? 'null' : typeof w === 'object' ? (Object.getPrototypeOf(w)?.constructor?.name ?? 'non-literal') : String(w)} is not a filter`)
  const def = MODELS[model]!
  const parts: Cond[] = []
  for (const [key, value] of Object.entries(w)) {
    if (value === undefined) continue
    if (key === 'AND') parts.push(join(pos, real(list(value).map((x) => compile(model, acc, x, false, pos)))))
    else if (key === 'OR') {
      const members = real(list(value).map((x) => compile(model, acc, x, false, pos)))
      // An OR with nothing left is FALSE at the top of a filter (so its FALSE form is TRUE), else no condition.
      parts.push(members.length === 0 ? (top ? truth(model, acc, !pos) : NOTHING) : join(!pos, members))
    } else if (key === 'NOT') for (const c of real(list(value).map((x) => compile(model, acc, x, false, !pos)))) parts.push(c)
    else if (def.relations?.[key]) parts.push(relation(model, acc, key, def.relations[key]!, value, pos))
    else if (def.fields[key]) {
      const c = scalar(model, key, def.fields[key]!, acc[key], value)
      parts.push(c === NOTHING ? NOTHING : pos ? c : not(c))
    } else throw new Error(`where8From7: ${model}.${key} is neither a field nor a relation`)
  }
  return join(pos, real(parts))
}

const isPlain = (v: unknown): v is Json => {
  if (typeof v !== 'object' || v === null) return false
  const proto = Object.getPrototypeOf(v)
  return proto === Object.prototype || proto === null
}
/** Prisma 7 skips a key whose value is undefined; so does every count of keys here (gate 2026-12-20). */
const defined = (w: Json): Json => Object.fromEntries(Object.entries(w).filter(([, x]) => x !== undefined))
const JSON_CODECS = /^pg\/jsonb?@/

const LIKE_OPS = new Set(['contains', 'startsWith', 'endsWith'])

function scalar(model: string, name: string, def: FieldDef, f: Acc, raw: unknown, inheritedMode?: unknown): Cond {
  if (def.many) throw new Error(`where8From7: ${model}.${name} is a list field — write that filter by hand`)
  if (JSON_CODECS.test(def.type.codecId ?? '')) throw new Error(`where8From7: ${model}.${name} is a JSON field — write that filter by hand`)
  if (raw === null) return f.isNull()
  if (typeof raw === 'object' && !isPlain(raw) && !(raw instanceof Date)) throw new Error(`where8From7: ${model}.${name}: a ${Object.getPrototypeOf(raw)?.constructor?.name ?? 'non-literal'} value is not covered`)
  if (!isPlain(raw)) {
    if (!fits(def, raw)) throw new Error(`where8From7: ${model}.${name} (${def.type.codecId}): a ${raw instanceof Date ? 'Date' : typeof raw} value does not fit the column`)
    return f.eq(cast(def, raw))
  }
  const value = defined(raw)
  for (const op of Object.keys(value)) if (!SCALAR_OPS.has(op)) throw new Error(`where8From7: ${model}.${name}: "${op}" is not covered — write that filter by hand`)
  // ⛔ `mode: 'insensitive'` is covered ONLY on contains / startsWith / endsWith, and on a nested `not` of those, which
  // inherits it (Prisma 7 applies the outer mode inside; measured in from7.test.ts). Beside anything else it THROWS:
  // silently matching case-sensitively would change which rows an exclusion keeps (gate 2026-12-20).
  const mode = value.mode ?? inheritedMode
  if (mode !== undefined && mode !== 'default' && mode !== 'insensitive') throw new Error(`where8From7: ${model}.${name}: mode ${JSON.stringify(mode)} is not a mode`)
  const insensitive = mode === 'insensitive'
  if (insensitive) {
    for (const op of Object.keys(value)) {
      if (op === 'mode' || LIKE_OPS.has(op)) continue
      if (op === 'not' && isPlain(value.not) && Object.keys(defined(value.not)).every((o) => LIKE_OPS.has(o) || o === 'mode')) continue
      throw new Error(`where8From7: ${model}.${name}: "${op}" with mode 'insensitive' is not covered — write that filter by hand`)
    }
  }
  const parts: Cond[] = []
  // ⛔ EVERY OPERAND IS CHECKED (gate 2026-12-20): a field reference, a Prisma.DbNull or any other object inside an
  // operator would otherwise compile to a wrong value (`contains: ref` → '%[object Object]%') — and under NOT that keeps
  // nearly every row. Comparisons take a literal or a Date; LIKE takes a string; in / notIn take lists of those.
  const v = (x: unknown, op: string) => {
    const literal = typeof x === 'string' || typeof x === 'number' || typeof x === 'boolean' || typeof x === 'bigint' || x instanceof Date
    if (!literal) throw new Error(`where8From7: ${model}.${name}: a ${x === null ? 'null' : typeof x === 'object' ? (Object.getPrototypeOf(x)?.constructor?.name ?? 'non-literal') : typeof x} operand for "${op}" is not covered`)
    if (!fits(def, x)) throw new Error(`where8From7: ${model}.${name} (${def.type.codecId}): a ${x instanceof Date ? 'Date' : typeof x} operand for "${op}" does not fit the column`)
    return cast(def, x)
  }
  const text = (x: unknown, op: string) => {
    if (typeof x !== 'string') throw new Error(`where8From7: ${model}.${name}: "${op}" takes a string, not ${x === null ? 'null' : typeof x}`)
    return x
  }
  const items = (x: unknown, op: string) => {
    if (!Array.isArray(x)) throw new Error(`where8From7: ${model}.${name}: "${op}" takes a list`)
    return x.map((i) => v(i, op))
  }
  if (value.equals !== undefined) {
    if (insensitive) throw new Error(`where8From7: ${model}.${name}: equals with mode 'insensitive' is not covered`)
    parts.push(value.equals === null ? f.isNull() : f.eq(v(value.equals, 'equals')))
  }
  if (value.in !== undefined) {
    const xs = items(value.in, 'in')
    parts.push(xs.length ? f.in(xs) : falseOf(f, def))
  }
  if (value.notIn !== undefined) {
    const xs = items(value.notIn, 'notIn')
    parts.push(xs.length ? f.notIn(xs) : trueOf(f, def))
  }
  for (const op of ['lt', 'lte', 'gt', 'gte'] as const) if (value[op] !== undefined) parts.push(f[op](v(value[op], op)))
  const like = (pattern: string) => (insensitive ? f.ilike(pattern) : f.like(pattern))
  if (value.contains !== undefined) parts.push(like(`%${text(value.contains, 'contains')}%`))
  if (value.startsWith !== undefined) parts.push(like(`${text(value.startsWith, 'startsWith')}%`))
  if (value.endsWith !== undefined) parts.push(like(`%${text(value.endsWith, 'endsWith')}`))
  if (value.not !== undefined) {
    const n = value.not
    if (n === null) parts.push(f.isNotNull())
    else if (isPlain(n)) {
      // ⛔ EACH OPERATOR NEGATED ON ITS OWN, THEN AND-ed — Prisma 7's reading, measured: `not: { gte: 100, lte: 300 }` is
      // `price < 100 AND price > 300` (nothing), NOT `NOT (100 <= price <= 300)` (gate 2026-12-20).
      const ops = defined(n)
      // Prisma 7's nested filter has no `mode` (it refuses one): only the outer mode applies — never ignore one silently.
      if ('mode' in ops) throw new Error(`where8From7: ${model}.${name}: a mode inside "not" is not covered — put it beside "not"`)
      for (const [op, operand] of Object.entries(ops)) {
        const inner = scalar(model, name, def, f, { [op]: operand }, mode)
        if (inner !== NOTHING) parts.push(not(inner))
      }
    } else parts.push(f.neq(v(n, 'not')))
  }
  return join(true, real(parts))
}

/** `in: []` is false and `notIn: []` true in Prisma 7, whatever the column holds — NULL included. */
function falseOf(f: Acc, def: FieldDef): Expr {
  return def.nullable ? and(f.isNull(), f.isNotNull()) : f.isNull()
}
function trueOf(f: Acc, def: FieldDef): Expr {
  return def.nullable ? or(f.isNull(), f.isNotNull()) : f.isNotNull()
}

/**
 * A date string is taken only as Prisma 7 takes it: full ISO-8601 WITH an offset. `new Date('2026-12-01T00:00:00')` would
 * read the PROCESS time zone (7 hours apart between the Mac and the box), and '12/1/2026' is no date (gate 2026-12-20).
 */
const ISO_WITH_OFFSET = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:\d{2})$/
const isDateLike = (x: unknown) => (x instanceof Date && !Number.isNaN(x.getTime())) || (typeof x === 'string' && ISO_WITH_OFFSET.test(x) && !Number.isNaN(Date.parse(x)))

/** The operand fits the column's type, as Prisma 7's validation requires (`{ price: '100' }` is refused there too). */
function fits(def: FieldDef, x: unknown): boolean {
  const codec = def.type.codecId ?? ''
  if (codec === 'pg/timestamp-date@1' || codec === 'pg/date-string@1') return isDateLike(x)
  if (codec === 'pg/int8@1') return typeof x === 'bigint' || (typeof x === 'number' && Number.isInteger(x))
  if (codec === 'pg/int4@1') return typeof x === 'number' && Number.isInteger(x)
  if (codec === 'pg/float8@1') return typeof x === 'number'
  if (codec === 'pg/bool@1') return typeof x === 'boolean'
  if (codec === 'pg/text@1' || codec === 'pg/uuid@1') return typeof x === 'string'
  return false // any other codec: not covered, refused
}

/** `@db.Date` columns read and compare as 'YYYY-MM-DD' strings in Prisma 8; Prisma 7 callers pass a Date. */
function cast(def: FieldDef, x: unknown): unknown {
  const codec = def.type.codecId
  if (codec === 'pg/date-string@1') {
    if (x instanceof Date) return x.toISOString().slice(0, 10)
    if (typeof x === 'string') return new Date(x).toISOString().slice(0, 10)
  }
  // Prisma 7 takes an ISO string for a DateTime and a number for a BigInt; Prisma 8's codecs take a Date and a bigint.
  if (codec === 'pg/timestamp-date@1' && typeof x === 'string') return new Date(x)
  if (codec === 'pg/int8@1' && typeof x === 'number') return BigInt(x)
  return x
}

function relation(model: string, acc: Acc, name: string, rel: RelationDef, raw: unknown, pos: boolean): Cond {
  const r = acc[name]
  const target = rel.to.model
  // A relation's own filter is the TOP of a filter (see NOTHING above). T = "W is TRUE" for a related row, F = "W is FALSE";
  // no condition is TRUE, so its F form is FALSE.
  const sub = (w: Json, p: boolean) => {
    // Checked NOW, not when Prisma 8 calls back: a non-object here must fail where the filter is built.
    if (!isPlain(w)) throw new Error(`where8From7: ${model}.${name}: ${w === null ? 'null' : String(w)} is not a filter`)
    return (m: unknown) => {
      const c = compile(target, m as Acc, w, true, p)
      return c === NOTHING ? truth(target, m as Acc, p) : c
    }
  }
  const T = (w: Json) => sub(w, true)
  const F = (w: Json) => sub(w, false)
  // to-one, as Prisma 7's LEFT JOIN: is W = W AND exists; isNot W = NOT W OR missing.
  const is = (w: Json, p: boolean) => (p ? r.some(T(w)) : or(r.none(), r.some(F(w))))
  if (rel.cardinality !== '1:N' && !rel.cardinality.endsWith(':1')) throw new Error(`where8From7: ${model}.${name}: a ${rel.cardinality} relation is not covered`)
  if (rel.cardinality.endsWith(':1')) {
    if (raw === null) return pos ? r.none() : r.some()
    if (!isPlain(raw)) throw new Error(`where8From7: ${model}.${name}: not a filter`)
    const value = defined(raw)
    const ops = Object.keys(value)
    if (ops.length && ops.every((o) => TO_ONE_OPS.has(o))) {
      const parts: Cond[] = []
      if (value.is !== undefined) parts.push(value.is === null ? (pos ? r.none() : r.some()) : is(value.is as Json, pos))
      if (value.isNot !== undefined) parts.push(value.isNot === null ? (pos ? r.some() : r.none()) : is(value.isNot as Json, !pos))
      return join(pos, real(parts))
    }
    if (ops.some((o) => TO_ONE_OPS.has(o) || TO_MANY_OPS.has(o))) throw new Error(`where8From7: ${model}.${name}: mixed relation operators`)
    // A direct to-one filter: `{ seller: {} }` is no condition; anything else is `is`.
    return ops.length === 0 ? NOTHING : is(value, pos)
  }
  if (!isPlain(raw)) throw new Error(`where8From7: ${model}.${name}: not a filter`)
  const value = defined(raw)
  const ops = Object.keys(value)
  for (const o of ops) if (!TO_MANY_OPS.has(o)) throw new Error(`where8From7: ${model}.${name}: "${o}" on a to-many relation is not covered`)
  // to-many, as Prisma 7's EXISTS (two-valued): some W = EXISTS(W); none W = NOT EXISTS(W); every W = NOT EXISTS(NOT W).
  const parts: Cond[] = []
  if (value.some !== undefined) parts.push(pos ? r.some(T(value.some as Json)) : r.none(T(value.some as Json)))
  if (value.none !== undefined) parts.push(pos ? r.none(T(value.none as Json)) : r.some(T(value.none as Json)))
  if (value.every !== undefined) parts.push(pos ? r.none(F(value.every as Json)) : r.some(F(value.every as Json)))
  return join(pos, real(parts))
}
