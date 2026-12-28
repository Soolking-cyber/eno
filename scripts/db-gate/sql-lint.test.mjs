import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { asRust, CONSTANT_SQL, lint, isFixture, testFiles, tokens, updatedAtTables } from './sql-lint.mjs'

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

test('a push is free on what the file makes or types as a list, and nowhere else', () => {
  for (const src of ['fn f(out: &mut Vec<String>) { out.push(name); }', 'let mut out: Vec<u8> = read(); out.push(b);', 'row.names.push(name);', 'push(name);'])
    assert.deepEqual(rules(`use sqlx::QueryBuilder; ${src}`), [], src)
  for (const src of ['fn f(q: &mut QueryBuilder<Postgres>) { q.push(name); }', 'let q = start(); q.push(name);', 'struct S { q: QueryBuilder<Postgres> } self.q.push(name);', 'let mut q = Vec::new(); fn f(q: &mut QueryBuilder<Postgres>) { q.push(name); }', 'q.push_bind(a).push(name);'])
    assert.deepEqual(rules(`use sqlx::QueryBuilder; ${src}`), ['built-sql'], src)
})

test('a constant of the source is as good as a literal, a variable is not', () => {
  for (const arg of ['COLUMNS', 'feed::COLUMNS', 'format!("SELECT {COLUMNS} FROM t WHERE a = \'{{}}\'")', 'if up { " ASC" } else { " DESC" }'])
    assert.deepEqual(rules(`use sqlx::QueryBuilder; q.push(${arg});`), [], arg)
  for (const arg of ['columns', 'format!("SELECT {columns}")', 'format!("{COLUMNS} {}", x)', 'COLUMNS.to_owned() + x', 'if up { " ASC" } else { x }'])
    assert.deepEqual(rules(`use sqlx::QueryBuilder; q.push(${arg});`), ['built-sql'], arg)
  assert.deepEqual(rules('use sqlx::AssertSqlSafe; sqlx::query(AssertSqlSafe(format!("SELECT {COLUMNS} FROM t")))'), [])
})

test('what is built for tests only may do all of it, and nothing else may', () => {
  const bad = 'sqlx::raw_sql(AssertSqlSafe(x));'
  assert.deepEqual(rules(`#[cfg(test)]\n#[allow(clippy::unwrap_used)]\nmod tests { fn a() { ${bad} } }`), [])
  assert.deepEqual(rules(`#[cfg(test)]\npub(crate) async fn a(x: [u8; 2]) { ${bad} }`), [])
  assert.deepEqual(rules(`#[cfg(test)]\nmod tests { fn a() {} }\nfn b() { ${bad} }`), ['session', 'built-sql'])
  assert.deepEqual(rules(`#[cfg(test)]\nuse a::b;\nfn b() { ${bad} }`), ['session', 'built-sql'])
  for (const cfg of ['not(test)', 'any(test, feature = "x")', 'feature = "test"']) assert.deepEqual(rules(`#[cfg(${cfg})]\nfn b() { ${bad} }`), ['session', 'built-sql'], cfg)
  const src = (name) => `/r/crates/a/src/${name}`
  const files = testFiles({
    [src('lib.rs')]: 'mod x;\n#[cfg(test)]\nmod seed;\nmod y_tests;',
    [src('x.rs')]: '#[cfg(test)]\n#[path = "x_tests.rs"]\nmod tests;\n#[cfg(test)]\nmod inner;',
    [src('x_tests.rs')]: '#[path = "x_more.rs"]\nmod more;', [src('x_more.rs')]: '', [src('x/inner.rs')]: '', [src('seed.rs')]: '', [src('y_tests.rs')]: bad,
    '/r/crates/a/tests/all.rs': '', '/r/db-tests/tests/all.rs': '', '/r/db-tests/src/lib.rs': '',
  })
  assert.deepEqual([...files].map((f) => f.replace('/r/crates/a/', '')).sort(), ['src/seed.rs', 'src/x/inner.rs', 'src/x_more.rs', 'src/x_tests.rs', 'tests/all.rs'].concat('/r/db-tests/tests/all.rs').sort())
})

test('every exception says why', () => {
  for (const [file, { count, seal, why }] of Object.entries(CONSTANT_SQL)) assert.ok(/^rust\/crates\/.*\.rs$/.test(file) && count > 0 && /^[0-9a-f]{12}$/.test(seal) && why.length > 10, file)
})

test('a test-only field, variant or arm frees only itself', () => {
  const after = 'fn b() { sqlx::query(AssertSqlSafe(user)) }'
  for (const before of ['struct S { #[cfg(test)] seen: u32 }', 'struct S { #[cfg(test)] pub seen: u32, a: u8 }', 'enum E { A, #[cfg(test)] B }', 'fn m() { match x { #[cfg(test)] 1 => 2, _ => 3 } }'])
    assert.deepEqual(rules(`${before} ${after}`), ['built-sql'], before)
  assert.deepEqual(rules('#[cfg(test)] fn a<A, B>() { sqlx::query(AssertSqlSafe(user)) }'), [])
})

test('a file the service names too is no test', () => {
  const sources = { '/r/crates/a/src/lib.rs': 'mod queries; #[cfg(test)] mod only;', '/r/crates/a/src/queries.rs': '', '/r/crates/a/src/only.rs': '', '/r/crates/a/tests/a.rs': '#[path = "../src/queries.rs"] mod queries;' }
  assert.deepEqual([...testFiles(sources)].sort(), ['/r/crates/a/src/only.rs', '/r/crates/a/tests/a.rs'])
})

test('a list in one function says nothing about a pattern in another', () => {
  assert.deepEqual(rules('fn a() { let mut q = Vec::new(); } fn b() -> QueryBuilder<Postgres> { if let Some(mut q) = c() { q.push(user) } }'), ['built-sql'])
})

test('another name for a banned word or a builder is no way around', () => {
  assert.deepEqual(rules('use sqlx::AssertSqlSafe as Raw; fn a() { sqlx::query(Raw(user)) }'), ['built-sql'])
  assert.deepEqual(rules('use sqlx::QueryBuilder as Q;'), ['built-sql'])
  for (const type of ['struct Q(QueryBuilder<Postgres>); impl Q { fn a(&mut self) { self.0.push(user); } }', 'struct Q { q: Option<QueryBuilder<Postgres>> } impl Q { fn a(&mut self) { self.q.push(user); } }', 'type B = QueryBuilder<Postgres>; struct Q { q: B } impl Q { fn a(&mut self) { self.q.push(user); } }'])
    assert.deepEqual(rules(type), ['built-sql'], type)
})

test('refuses a star, also after RETURNING and an alias', () => {
  assert.deepEqual(rules('sqlx::query("SELECT * FROM t")'), ['star'])
  assert.deepEqual(rules('sqlx::query(r#"SELECT l.* FROM "Listing" l"#)'), ['star'])
  assert.deepEqual(rules('sqlx::query("DELETE FROM t RETURNING *")'), ['star'])
  assert.deepEqual(rules('sqlx::query(r#"SELECT l.id, s.* FROM "Listing" l JOIN "Seller" s ON true"#)'), ['star'])
  assert.deepEqual(rules('sqlx::query("SELECT * FROM (SELECT a FROM t) x JOIN unnest($1::text[]) u ON true")'), [])
  assert.deepEqual(rules('sqlx::query("SELECT * FROM unnest($1::text[])")'), [])
  assert.deepEqual(rules(`sqlx::query(r#"SELECT u.* FROM (SELECT 1) x JOIN "Listing" u ON true"#)`), ['star'])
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

test('refuses what would meet the next request on the same connection', () => {
  for (const sql of ['SET plan_cache_mode = auto', 'SET ROLE x', "SET app.user = '1'", 'SET SESSION statement_timeout = 0', "SET TIME ZONE 'UTC'", 'RESET ALL', "SELECT set_config('a', current_setting('b'), false)", "SELECT set_config('a', $1, false)", 'SELECT pg_advisory_lock(1)', 'SELECT pg_try_advisory_lock(hashtext($1))'])
    assert.deepEqual(rules(`sqlx::query("${sql}")`), ['session'], sql)
  for (const sql of ['SET LOCAL lock_timeout = 1', "SELECT set_config('a', $1, true)", 'SELECT pg_advisory_xact_lock(1)', 'SELECT offset_a FROM t', 'UPDATE t SET a = 1'])
    assert.deepEqual(rules(`sqlx::query("${sql}")`), [], sql)
  assert.deepEqual(rules('panic!("set the variable first")'), [])
  assert.deepEqual(rules('sqlx::raw_sql("BEGIN")'), ['session'])
  assert.deepEqual(lint('sqlx::raw_sql("BEGIN")', TABLES, 'rust/crates/eno-db/src/tx.rs'), [])
})

test('reads the tables from the Prisma schema', () => {
  const tables = updatedAtTables(readFileSync(new URL('../../prisma/schema.prisma', import.meta.url), 'utf8'))
  assert.ok(tables.has('Listing') && tables.has('Seller') === false && tables.size > 25)
})

test('the rows of a recording are a test, a function that a test creates is read', () => {
  const sources = { '/r/crates/a/tests/fixtures/rows.sql': '', '/r/crates/a/tests/sql/function.sql': '', '/r/crates/a/src/query.sql': '' }
  assert.deepEqual(Object.keys(sources).filter(isFixture), ['/r/crates/a/tests/fixtures/rows.sql'])
  assert.deepEqual([...testFiles({ '/r/crates/a/tests/fixtures/rows.sql': '' })], ['/r/crates/a/tests/fixtures/rows.sql'])
})
