import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { asRust, lint, tokens, updatedAtTables } from './sql-lint.mjs'

const TABLES = new Set(['Listing'])
const rules = (src) => lint(src, TABLES).map((f) => f.rule)

test('refuses every way to turn text into SQL', () => {
  assert.deepEqual(rules('sqlx::query(AssertSqlSafe(format!("SELECT {x}")))'), ['built-sql'])
  assert.deepEqual(rules('let s: &\'static str = Box::leak(name.into_boxed_str()); sqlx::query(s)'), ['built-sql'])
  assert.deepEqual(rules('let mut q = QueryBuilder::new("SELECT id FROM t WHERE a = "); q.push(name);'), ['built-sql'])
  assert.deepEqual(rules('let mut q = QueryBuilder::<Postgres>::new(start);'), ['built-sql'])
  assert.deepEqual(rules('use sqlx::QueryBuilder; q.push(format!(" AND {col} = "));'), ['built-sql'])
  assert.deepEqual(rules('use sqlx::QueryBuilder; q.push(" AND ".to_owned() + col);'), ['built-sql'])
})

test('accepts literals and bound values', () => {
  assert.deepEqual(rules('let mut q = QueryBuilder::new("SELECT id FROM t WHERE a = "); q.push_bind(name).push(" AND b = ").push_bind(b);'), [])
  assert.deepEqual(rules('let mut v = Vec::new(); v.push(name); sqlx::query("SELECT 1")'), [])
})

test('comments and strings are not code', () => {
  assert.deepEqual(rules('// AssertSqlSafe is refused\n/* leak /* nested */ leak */ let s = "leak";'), [])
  assert.deepEqual(tokens('r#"a "quoted" b"# x').map((t) => t.text), ['a "quoted" b', 'x'])
})

test('refuses a star, also after RETURNING and an alias', () => {
  assert.deepEqual(rules('sqlx::query("SELECT * FROM t")'), ['star'])
  assert.deepEqual(rules('sqlx::query(r#"SELECT l.* FROM "Listing" l"#)'), ['star'])
  assert.deepEqual(rules('sqlx::query("DELETE FROM t RETURNING *")'), ['star'])
  assert.deepEqual(rules('sqlx::query(r#"SELECT l.id, s.* FROM "Listing" l JOIN "Seller" s ON true"#)'), ['star'])
  assert.deepEqual(rules('sqlx::query("SELECT a, 2 * b FROM t")'), [])
  assert.deepEqual(rules('sqlx::query("SELECT count(*) FROM t")'), [])
  assert.deepEqual(rules(asRust('SELECT\n  l.*\nFROM "Listing" l')), ['star'])
})

test('an edit sets updatedAt, a counter says why not', () => {
  assert.deepEqual(rules('sqlx::query(r#"UPDATE "Listing" SET price = $1 WHERE id = $2"#)'), ['updated-at'])
  assert.deepEqual(rules('sqlx::query(r#"UPDATE "Listing" SET price = $1, "updatedAt" = $3 WHERE id = $2"#)'), [])
  assert.deepEqual(rules('sqlx::query(r#"UPDATE "Listing" SET price = $1 WHERE "updatedAt" = $2 RETURNING "updatedAt""#)'), ['updated-at'])
  assert.deepEqual(rules('// updatedAt: a view is not an edit\nsqlx::query(r#"UPDATE "Listing" SET views = views + 1 WHERE id = $1"#)'), [])
  assert.deepEqual(rules('sqlx::query(r#"INSERT INTO "Listing" (id) VALUES ($1) ON CONFLICT (id) DO UPDATE SET price = 1"#)'), ['updated-at'])
  assert.deepEqual(rules('sqlx::query(r#"UPDATE "Category" SET name = $1"#)'), [])
})

test('reads the tables from the Prisma schema', () => {
  const tables = updatedAtTables(readFileSync(new URL('../../prisma/schema.prisma', import.meta.url), 'utf8'))
  assert.ok(tables.has('Listing') && tables.has('Seller') === false && tables.size > 25)
})
