#!/usr/bin/env bun
/**
 * Refuses SQL that is assembled from strings in the Rust code, and three habits that break the TypeScript app.
 *
 *   bun scripts/db-gate/sql-lint.mjs [file…]        default: every tracked and new .rs and .sql file under rust/
 *
 * sqlx 0.9 accepts only `&'static str` as SQL. What is left are the ways around that, and they are refused:
 *   built-sql     `AssertSqlSafe`, `SqlStr`, a leaked string, and `QueryBuilder` fed anything but a literal
 *   star          `SELECT *` / `RETURNING *`: a column added by hand on the server would change the result
 *   updated-at    an UPDATE of a table with `@updatedAt` that leaves the column alone. Prisma sets it in the client,
 *                 so a forgotten one freezes the sitemap's lastmod. A counter says why: `// updatedAt: <reason>`
 *                 in the ten lines above the statement.
 *   session       a setting or an advisory lock that outlives its transaction would meet the next request on that
 *                 connection: `SET` without LOCAL, `set_config(…, false)`, `pg_advisory_lock`, and `raw_sql` outside eno-db
 */
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = fileURLToPath(new URL('../..', import.meta.url))

/** Tries statements on every table the catalog lists, so its SQL cannot be literal. */
const EXEMPT = 'rust/db-tests/tests/role.rs'

/** Tokens of a Rust file, enough to tell code from strings and comments. */
export function tokens(src) {
  const re = /\/\/[^\n]*|\/\*|\b(?:br|cr|r)(#*)"|\b[bc]?"|'(?:\\(?:u\{[^}]*\}|x..|.)|[^\\'\n])'|[A-Za-z_]\w*|\s+|./gsu
  const out = []
  let line = 1
  for (let m; (m = re.exec(src)); ) {
    const start = m.index
    let text = m[0]
    let type = 'code'
    if (text.startsWith('//')) type = 'comment'
    else if (text === '/*') {
      let depth = 1
      let i = re.lastIndex
      while (depth && i < src.length) {
        if (src.startsWith('/*', i)) { depth++; i += 2 } else if (src.startsWith('*/', i)) { depth--; i += 2 } else i++
      }
      text = src.slice(start, i); re.lastIndex = i; type = 'comment'
    } else if (m[1] !== undefined) {
      const end = src.indexOf(`"${m[1]}`, re.lastIndex)
      const stop = end < 0 ? src.length : end + 1 + m[1].length
      out.push({ type: 'string', text: src.slice(re.lastIndex, end < 0 ? undefined : end), line })
      text = src.slice(start, stop); re.lastIndex = stop; type = null
    } else if (/^[bc]?"$/.test(text)) {
      let i = re.lastIndex
      while (i < src.length && src[i] !== '"') i += src[i] === '\\' ? 2 : 1
      out.push({ type: 'string', text: src.slice(re.lastIndex, i).replace(/\\\n\s*/g, ' ').replace(/\\(.)/g, '$1'), line })
      text = src.slice(start, i + 1); re.lastIndex = i + 1; type = null
    } else if (/^\s/.test(text)) type = null
    if (type) out.push({ type, text, line })
    line += text.split('\n').length - 1
  }
  return out
}

/** Assigned in the SET list; a mention in WHERE or RETURNING sets nothing. */
const setsUpdatedAt = (update) => /"updatedAt"\s*=/.test(update.split(/\b(?:where|returning)\b/i)[0])

const BANNED = new Set(['AssertSqlSafe', 'SqlStr', 'SqlSafeStr', 'leak'])
const BUILDER_CALLS = new Set(['push', 'push_unseparated', 'separated', 'new', 'with_arguments'])

/** Where a word has its one good use: the transaction helper, and `sqlx`'s own trait on our pool. */
const HOME = { raw_sql: /eno-db\/src\/tx\.rs$/, SqlStr: /eno-db\/src\/read\.rs$/ }
/** Tests may spoil the sessions they open. */
const SESSION_FREE = /db-tests\/tests\/|eno-db\/src\/read\.rs$/

/** `asSql`: the string is certainly a statement, and not a sentence that starts with "set". */
function outlives(sql, asSql) {
  if (asSql && /(?:^|;)\s*(?:reset\s|set\s+(?!local\b|transaction\b|constraints\b))/i.test(sql)) return true
  if (/\bpg_(try_)?advisory_lock/i.test(sql)) return true
  for (const m of sql.matchAll(/\bset_config\s*\(/gi)) {
    let depth = 1
    let end = m.index + m[0].length
    while (depth && end < sql.length) { if (sql[end] === '(') depth++; else if (sql[end] === ')') depth--; end++ }
    if (!/,\s*true\s*\)$/i.test(sql.slice(m.index, end))) return true
  }
  return false
}

export function lint(src, updatedAtTables, file = '') {
  const all = tokens(src)
  const code = all.filter((t) => t.type !== 'comment')
  const comments = all.filter((t) => t.type === 'comment')
  const found = []
  const say = (line, rule, text) => found.push({ line, rule, text })
  const builder = code.some((t) => t.type === 'code' && t.text === 'QueryBuilder')

  code.forEach((t, i) => {
    if (t.type === 'code') {
      if (BANNED.has(t.text) && !HOME[t.text]?.test(file)) say(t.line, 'built-sql', `${t.text} turns any text into SQL`)
      if (t.text === 'raw_sql' && !HOME.raw_sql.test(file) && !SESSION_FREE.test(file)) say(t.line, 'session', 'raw_sql can hold any statement: use query()')
      // In a file that builds queries, every push is checked: which variable holds the builder is not visible here.
      const call = builder && BUILDER_CALLS.has(t.text) && code[i + 1]?.text === '('
      const onBuilder = t.text !== 'new' || (code[i - 1]?.text === ':' && code.slice(Math.max(0, i - 8), i).some((p) => p.text === 'QueryBuilder'))
      if (call && onBuilder && !(code[i + 2]?.type === 'string' && [')', ','].includes(code[i + 3]?.text)))
        say(t.line, 'built-sql', `${t.text}() takes a literal here; bind values with push_bind()`)
      return
    }
    const sql = t.text.replace(/--[^\n]*/g, ' ')
    if (/(\bselect\b|\breturning\b|,)\s*(distinct\s+)?("?\w+"?\.)?\*\s*(,|\bfrom\b|$)/i.test(sql)) say(t.line, 'star', 'name the columns')
    if (!SESSION_FREE.test(file) && outlives(sql, file.endsWith('.sql') || code.slice(Math.max(0, i - 12), i).some((p) => p.type === 'code' && /^query/.test(p.text)))) say(t.line, 'session', 'this outlives the transaction')
    for (const m of sql.matchAll(/\bupdate\s+(?:only\s+)?(?:public\.)?"(\w+)"/gi)) {
      if (!updatedAtTables.has(m[1]) || setsUpdatedAt(sql.slice(m.index))) continue
      if (comments.some((c) => c.line <= t.line && c.line >= t.line - 10 && /updatedAt:\s*\S+/.test(c.text))) continue
      say(t.line, 'updated-at', `UPDATE "${m[1]}" does not set "updatedAt"`)
    }
    for (const m of sql.matchAll(/\bon\s+conflict\b[\s\S]*?\bdo\s+update\b/gi)) {
      const target = /\binsert\s+into\s+(?:public\.)?"(\w+)"/i.exec(sql.slice(0, m.index))?.[1]
      if (target && updatedAtTables.has(target) && !setsUpdatedAt(sql.slice(m.index))) say(t.line, 'updated-at', `the upsert of "${target}" does not set "updatedAt"`)
    }
  })
  return found
}

/** A file for `query_file!`, as the one string it becomes. */
export const asRust = (sql) => `r####"${sql}"####`

/** Models with `@updatedAt`, read from the Prisma schema. */
export function updatedAtTables(schema) {
  return new Set([...schema.matchAll(/^model (\w+) \{([\s\S]*?)^\}/gm)].filter((m) => /@updatedAt\b/.test(m[2].replace(/\/\/.*/g, ''))).map((m) => m[1]))
}

if (import.meta.main) {
  const listed = process.argv.slice(2)
  const files = listed.length ? listed : execFileSync('git', ['ls-files', '-co', '--exclude-standard', '--', 'rust/*.rs', 'rust/*.sql'], { cwd: ROOT, encoding: 'utf8' }).split('\n').filter((f) => f && f !== EXEMPT).map((f) => join(ROOT, f))
  const tables = updatedAtTables(readFileSync(join(ROOT, 'prisma/schema.prisma'), 'utf8'))
  let bad = 0
  for (const file of files) for (const f of lint(file.endsWith('.sql') ? asRust(readFileSync(file, 'utf8')) : readFileSync(file, 'utf8'), tables, file)) { bad++; console.error(`${file}:${f.line}  ${f.rule}  ${f.text}`) }
  if (!files.length || !tables.size) { console.error('sql-lint found nothing to check'); process.exit(1) }
  if (bad) process.exit(1)
  console.log(`sql-lint: ${files.length} files, ${tables.size} tables with updatedAt`)
}
