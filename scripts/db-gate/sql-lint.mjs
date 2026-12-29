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
 *
 * Tests fill throwaway databases with rows of their own making, so none of this holds for code the compiler leaves out of the
 * service: what stands under `#[cfg(test)]`, and the files such a `mod` names. A file's name alone frees nothing.
 * Statements put together from constants of the source are named one by one in CONSTANT_SQL, with their number and a seal of what they are given.
 */
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { basename, dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = fileURLToPath(new URL('../..', import.meta.url))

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

/**
 * Marks what the compiler builds for tests only: the item after `#[cfg(test)]`. Returns the tokens without it, and the files that a
 * `mod name;` in it stands for. `#[cfg(not(test))]` and `#[cfg(any(test, …))]` are part of the service.
 */
export function withoutTests(code, file = '') {
  const kept = []
  const files = []
  const text = (i) => (code[i]?.type === 'code' ? code[i].text : undefined)
  const is = (i, words) => words.every((w, k) => text(i + k) === w)
  const close = (i, open, shut) => { let depth = 0; for (; i < code.length; i++) { if (text(i) === open) depth++; else if (text(i) === shut && --depth === 0) return i } return code.length }
  for (let i = 0; i < code.length; i++) {
    if (!is(i, ['#', '[', 'cfg', '(', 'test', ')', ']'])) { kept.push(code[i]); continue }
    i += 7
    let path
    while (text(i) === '#') { if (is(i, ['#', '[', 'path', '='])) path = code[i + 4]?.text; i = close(i, '[', ']') + 1 }
    let at = i
    if (text(at) === 'pub') at = text(at + 1) === '(' ? close(at, '(', ')') + 1 : at + 1
    if (text(at) === 'mod' && text(at + 2) === ';') files.push(...modFiles(file, text(at + 1), path))
    // To the end of the item: its `;`, or the `}` of its body. A field, a variant or an arm of a match ends at its `,`, and none goes
    // on past the `}` around it.
    const item = /^(?:async|const|enum|extern|fn|impl|let|macro_rules|mod|static|struct|trait|type|unsafe|use)$/.test(text(at) ?? '')
    for (; i < code.length && text(i) !== ';' && (item || text(i) !== ','); i++) {
      if (text(i) === '}' || text(i) === ')') { i--; break }
      if (text(i) === '(') i = close(i, '(', ')')
      else if (text(i) === '[') i = close(i, '[', ']')
      else if (text(i) === '{') { i = close(i, '{', '}'); break }
    }
    if (text(i) === '}' && text(i + 1) === ';') i++
  }
  return { kept, files }
}

/** Where rustc looks for `mod name;` of a file. */
function modFiles(file, name, path) {
  const dir = dirname(file)
  if (path) return [join(dir, path)]
  const own = ['lib.rs', 'main.rs', 'mod.rs'].includes(basename(file)) ? dir : file.replace(/\.rs$/, '')
  return [join(own, `${name}.rs`), join(own, name, 'mod.rs')]
}

/** Rows that a test puts into its throwaway database. SQL elsewhere under `tests/`, such as a function a test creates, is still read. */
export const isFixture = (file) => /\/crates\/[^/]+\/tests\/fixtures\/.*\.sql$/.test(file)

/** The files built for tests only: named under `#[cfg(test)]`, those they name in turn, and a crate's `tests/`, that of rust/db-tests too. */
export function testFiles(sources) {
  const found = new Set(Object.keys(sources).filter((file) => /\/(?:crates\/[^/]+|db-tests)\/tests\//.test(file)))
  const mods = {}
  for (const [file, src] of Object.entries(sources)) {
    const code = tokens(src).filter((t) => t.type !== 'comment')
    mods[file] = { code, tests: withoutTests(code, file).files }
    for (const f of mods[file].tests) found.add(f)
  }
  for (const file of found) {
    const code = mods[file]?.code ?? []
    code.forEach((t, i) => {
      if (t.type !== 'code' || t.text !== 'mod' || code[i + 2]?.text !== ';') return
      const path = code.slice(Math.max(0, i - 6), i).map((p) => p.text).join(' ').match(/# \[ path = (\S+) \]/)?.[1]
      for (const f of modFiles(file, code[i + 1].text, path)) found.add(f)
    })
  }
  // What the service names as well is no test, whoever else names it, nor what that names in turn.
  const served = new Set(Object.keys(sources).filter((file) => !found.has(file)))
  for (const file of served) {
    if (!mods[file]) continue
    const { kept } = withoutTests(mods[file].code, file)
    kept.forEach((t, i) => {
      if (t.type !== 'code' || t.text !== 'mod' || kept[i + 2]?.text !== ';') return
      const path = kept.slice(Math.max(0, i - 6), i).map((p) => p.text).join(' ').match(/# \[ path = (\S+) \]/)?.[1]
      for (const f of modFiles(file, kept[i + 1].text, path)) served.add(f)
    })
  }
  return new Set([...found].filter((file) => file in sources && !served.has(file)))
}

/**
 * Statements of the service that are built, once or for each call, from constants of the source and from nothing else: every value goes
 * in by bind. `count` is how many places say so, `seal` stands for the words they are given: one more or another one fails until somebody
 * has read it. A name that is given is not followed: whoever changes how such a file makes its texts reads them again.
 */
const seal = (built) => createHash('sha256').update(built.map((f) => f.arg).join('\n')).digest('hex').slice(0, 12)

export const CONSTANT_SQL = {
  'rust/crates/eno-account/src/routes/profile_account_type.rs': { count: 1, seal: '3b02abd17883', why: 'four literal columns of the list right above' },
  'rust/crates/eno-admin/src/routes/listings.rs': { count: 3, seal: 'a7fc6cd488b6', why: 'the SET lists of that file, of constants; the rest are pushes on lists' },
  'rust/crates/eno-admin/src/routes/moderate.rs': { count: 3, seal: 'd9af240e53c1', why: 'the columns of a case, a macro of literals; two conditions of eno-base and eno-trust behind a literal alias; a push on a list' },
  'rust/crates/eno-agents/src/mcp_search_tools.rs': { count: 1, seal: '84ef3edc68d8', why: 'a push on a text' },
  'rust/crates/eno-agents/src/mcp_tools.rs': { count: 7, seal: '046594c639e3', why: 'columns and tables: constants of eno-listings; the rest is no SQL: texts of rust/contract kept for the life of the process' },
  'rust/crates/eno-agents/src/ucp_catalog.rs': { count: 6, seal: 'be1131fbe3c8', why: 'the column lists of that file, constants; the rest are pushes on a text and on lists' },
  'rust/crates/eno-ai/src/mt_job_words.rs': { count: 3, seal: '3929a792c7ec', why: 'no SQL: patterns of rust/contract kept for the life of the process' },
  'rust/crates/eno-base/src/journaled_hide.rs': { count: 4, seal: '907143548e3d', why: 'four statements, each put together once from constants of that file' },
  'rust/crates/eno-base/src/listing_condition.rs': { count: 2, seal: '5cafbc207943', why: "the column `condition` behind the caller's own alias" },
  'rust/crates/eno-base/src/listing_where.rs': { count: 9, seal: '93fd99b49480', why: "names of the enums Column and OrderColumn, operators, and an alias that is `&'static str`; the rest are pushes of bound values" },
  'rust/crates/eno-base/src/teach_guides_registry.rs': { count: 3, seal: '118c2a2a6da3', why: 'no SQL: texts of rust/contract kept for the life of the process' },
  'rust/crates/eno-browse/src/routes/sellers_id.rs': { count: 1, seal: '830071d8fb67', why: 'a push on a list' },
  'rust/crates/eno-browse/src/routes/sellers_id_reviews.rs': { count: 3, seal: '3774c2ae7978', why: 'the constants SALE_FACTS_COLUMNS and STAR_REVIEWS_SQL beside literals' },
  'rust/crates/eno-chat/src/routes/conversations_id.rs': { count: 1, seal: '2cfa80e27b10', why: 'the constant SALE_FACTS_COLUMNS beside literals' },
  'rust/crates/eno-concierge/src/routes/ai_concierge.rs': { count: 2, seal: '8136e25d40b2', why: 'two column names, literals of the callers in that file, and three literal orders' },
  'rust/crates/eno-imports/src/affiliate_night.rs': { count: 3, seal: '3774c2ae7978', why: 'the column is `id` or `name`; the conditions are constants' },
  'rust/crates/eno-imports/src/affiliate_price_refresh.rs': { count: 1, seal: 'dee86a3b1e41', why: 'a literal statement and the licence rule without parameters of eno-trust' },
  'rust/crates/eno-imports/src/haga_sync.rs': { count: 7, seal: '0d931a9c48ed', why: 'one column out of three literals; the rest are pushes on lists' },
  'rust/crates/eno-imports/src/secondhand_showcase_run.rs': { count: 5, seal: '770914782f63', why: 'statuses and conditions of that file, and the licence rule without parameters of eno-trust' },
  'rust/crates/eno-listings/src/category_place.rs': { count: 2, seal: 'f2af7e72ae97', why: "a column name that is `&'static str`" },
  'rust/crates/eno-listings/src/dead_stock.rs': { count: 1, seal: '2cfa80e27b10', why: 'conditions put together once from constants of that file, and the literal statements around them' },
  'rust/crates/eno-listings/src/facet_counts.rs': { count: 15, seal: '9f0bd3456527', why: "column names that are `&'static str`; the rest are pushes on lists" },
  'rust/crates/eno-listings/src/feed_query/listing_db.rs': { count: 3, seal: '241cac9054b1', why: 'columns and tables: constants of the callers in that file' },
  'rust/crates/eno-listings/src/id_get_listing.rs': { count: 1, seal: 'd2ac61e88e07', why: 'the SELECT of the two callers in that file, of constants' },
  'rust/crates/eno-listings/src/in_app_listing.rs': { count: 3, seal: 'f3786e2b130b', why: "an alias that is `&'static str`" },
  'rust/crates/eno-listings/src/iphone_18_vietnam_lowest_prices.rs': { count: 1, seal: '9ec8272097e7', why: 'the condition of the shops eno runs, for a fixed alias' },
  'rust/crates/eno-listings/src/listing_analytics.rs': { count: 1, seal: '96bff6c3c888', why: 'a push on a list' },
  'rust/crates/eno-listings/src/listing_tombstone_retention.rs': { count: 4, seal: '83502b118c1e', why: 'three conditions and a SET list, constants, beside literals' },
  'rust/crates/eno-listings/src/listings.rs': { count: 3, seal: '3f4fea9e0d03', why: "columns of a macro that takes literals, and of the taxonomy's ranges; the rest is a push of that file's own SET list" },
  'rust/crates/eno-listings/src/rental_district_floor.rs': { count: 3, seal: '36cedd86676d', why: "two column names and joints that are `&'static str`" },
  'rust/crates/eno-listings/src/routes/buildings.rs': { count: 1, seal: '9b93f056a946', why: 'a push on a list' },
  'rust/crates/eno-listings/src/routes/cron_listing_photos.rs': { count: 5, seal: '77f77d69da35', why: 'the column is `updatedAt` or `createdAt`, two literals right above; the rest are pushes on lists' },
  'rust/crates/eno-listings/src/routes/search_suggest.rs': { count: 4, seal: '943ec41aca2d', why: 'column names of the constants WALKED and LOWERED and of the enum Column; the rest are pushes on lists' },
  'rust/crates/eno-listings/src/search_suggest_suggest_entities.rs': { count: 1, seal: 'f735d9f49216', why: 'a push on a list' },
  'rust/crates/eno-listings/src/seller.rs': { count: 1, seal: '3b02abd17883', why: "column names that are `&'static str`" },
  'rust/crates/eno-listings/src/trending.rs': { count: 3, seal: 'd1194f78a87b', why: 'two columns by an enum, and literal joints' },
  'rust/crates/eno-listings/src/vehicle_hubs.rs': { count: 1, seal: '5fc2418d6bb2', why: 'columns and tables: constants of the callers in that file' },
  'rust/crates/eno-messages/src/partner_inbox.rs': { count: 2, seal: '8b5bef8c08a9', why: 'the condition of the shops eno runs, and a constant condition' },
  'rust/crates/eno-pages/src/page_reads.rs': { count: 4, seal: 'dd2aa4574886', why: 'pushes on lists' },
  'rust/crates/eno-pages/src/sitemaps_pages_xml_build.rs': { count: 12, seal: '34d984799c5a', why: 'an alias, columns by an enum and literal joints; the rest are pushes on lists' },
  'rust/crates/eno-partner/src/routes/v1_listings.rs': { count: 1, seal: '05c78d07d758', why: "columns and tables of eno-listings, and the beginning of a condition that is `&'static str`" },
  'rust/crates/eno-schools/src/queries.rs': { count: 11, seal: 'd548c2d17b5a', why: 'conditions chosen by three switches of the settings, and CARD_COLUMNS' },
  'rust/crates/eno-teachers/src/job_dms_run.rs': { count: 2, seal: '6a1a7cbd9b71', why: 'the constant TEACHING_JOB_SQL and the condition without the store reviewers for a fixed alias; the rest is a push on a list' },
  'rust/crates/eno-teachers/src/match_emails.rs': { count: 2, seal: '31739519d224', why: 'the condition without parameters for a fixed alias, and a push on a list' },
  'rust/crates/eno-trust/src/business_verification_service.rs': { count: 1, seal: '2cfa80e27b10', why: 'the constant IDENTITY beside literal columns' },
  'rust/crates/eno-trust/src/compliance_identity_holds.rs': { count: 2, seal: '0181a30de56f', why: 'two conditions without parameters for a fixed alias' },
  'rust/crates/eno-trust/src/compliance_seller_publish_gate.rs': { count: 1, seal: '3b02abd17883', why: 'four column names, literals of that function' },
  'rust/crates/eno-trust/src/licence_stamp.rs': { count: 5, seal: 'cd30de2a7adf', why: "the caller's own alias, and LICENCE_STAMP_PREFIX" },
  'rust/crates/eno-trust/src/listing_tombstone.rs': { count: 3, seal: '1e053c4f828e', why: "the condition of an enum, `&'static str`, and a push on a list" },
  'rust/crates/eno-trust/src/native_push.rs': { count: 1, seal: 'a32f0b49fd8f', why: 'a push on a list' },
  'rust/crates/eno-trust/src/publish_listings.rs': { count: 1, seal: '07ab8660748e', why: 'the condition without parameters for a fixed alias' },
}

/** Assigned in the SET list; a mention in WHERE or RETURNING sets nothing. */
const setsUpdatedAt = (update) => /"updatedAt"\s*=/.test(update.split(/\b(?:where|returning)\b/i)[0])

/** A star that brings the columns of a table: one in FROM, or one joined beside a subquery at the same depth. */
function starOfTable(sql) {
  for (const m of sql.matchAll(/(?:\bselect\b|\breturning\b|,)\s*(?:distinct\s+)?(?:"?\w+"?\.)?\*\s*(,|\bfrom\b\s*(\(|unnest\()?|$)/gi)) {
    if (!m[2]) return true
    let rest = ''
    for (let k = m.index + m[0].length, depth = 1; k < sql.length && depth >= 0; k++) { if (sql[k] === '(') depth++; if (depth === 0) rest += sql[k]; if (sql[k] === ')') depth-- }
    if (/^[^;]*(?:\bjoin\s+(?:lateral\s+|only\s+)?|,\s*)(?:\w+\.)?(?!unnest\b|lateral\b|select\b)["a-z_]/i.test(rest.split(/\b(?:where|order|group|limit|union)\b/i)[0])) return true
  }
  return false
}

const BANNED = new Set(['AssertSqlSafe', 'SqlStr', 'SqlSafeStr', 'leak'])
const BUILDER_CALLS = new Set(['push', 'push_unseparated', 'separated', 'new', 'with_arguments'])

/** The word in a `use` line, which builds nothing, unless it gives the word another name. */
const inUse = (code, i) => { if (code[i + 1]?.text === 'as') return false; for (let k = i; k >= 0 && code[k].text !== ';'; k--) if (code[k].text === 'use') return true; return false }

/** Where a word has its one good use: the transaction helper, and `sqlx`'s own trait on our pool. */
const HOME = { raw_sql: /eno-db\/src\/tx\.rs$/, SqlStr: /eno-db\/src\/read\.rs$/ }
/** Tests may spoil the sessions they open. */
const SESSION_FREE = /db-tests\/tests\/|eno-db\/src\/read\.rs$/

/** Names that are a new list or text, or typed as one, wherever the file binds or declares them. */
function plainNames(code) {
  // `&mut Vec<…>` and `Vec<…>` say as much as a new list does.
  const listAt = (at) => { while (['&', 'mut', "'"].includes(text(at)) || text(at - 1) === "'") at++; return ['Vec', 'String'].includes(text(at)) }
  const made = new Map()
  const text = (i) => (code[i]?.type === 'code' ? code[i].text : '"')
  code.forEach((t, i) => {
    if (t.type !== 'code' || !/^[a-z_]\w*$/.test(t.text) || t.text === 'mut') return
    const bound = text(i - 1) === 'let' || (text(i - 1) === 'mut' && text(i - 2) === 'let')
    // Bound by a pattern: nothing says what it is.
    if (!bound && (text(i - 1) === 'mut' && text(i + 1) !== ':' || (text(i - 1) === '(' && ['Some', 'Ok'].includes(text(i - 2)) && text(i + 1) === ')'))) made.set(t.text, false)
    if (!bound) { if (text(i + 1) === ':' && text(i + 2) !== ':' && text(i - 1) !== ':') { // A type begins with a capital; anything else after the colon is the value of a field.
      const list = listAt(i + 2)
      let k = i + 2
      while (/^(?:&|mut|'|[a-z_]\w*|:)$/.test(text(k)) && text(k) !== 'vec') k++
      if (list || /^[A-Z]/.test(text(k))) made.set(t.text, list && made.get(t.text) !== false)
    } return }
    let at = i + 1
    if (text(at) === ':') {
      made.set(t.text, listAt(at + 1) && made.get(t.text) !== false)
      return
    }
    const list = text(at) === '=' && ((['Vec', 'String'].includes(text(at + 1)) && text(at + 2) === ':') || (['vec', 'format'].includes(text(at + 1)) && text(at + 2) === '!'))
    made.set(t.text, list && made.get(t.text) !== false)
  })
  return new Set([...made].filter(([, list]) => list).map(([name]) => name))
}

/**
 * The names whose type has a `QueryBuilder` in it, under that name or an alias, anywhere in these sources: which file a struct stands in
 * does not matter. The fields of a tuple with one are numbers, so then every number is one.
 */
export function builderFields(sources) {
  const all = sources.join('\n')
  const type = `\\b(?:${['QueryBuilder', 'Separated', ...[...all.matchAll(/\btype\s+(\w+)[^=;]*=[^;]*\bQueryBuilder\b/g)].map((m) => m[1])].join('|')})\\b`
  const names = [...all.matchAll(new RegExp(`\\b(\\w+)\\s*:(?!:)[^,;={}()]*?${type}`, 'g'))].map((m) => m[1])
  const tuple = new RegExp(`\\bstruct\\s+\\w+[^;{(]*\\([^;{]*?${type}`).test(all)
  return new Set([...names, ...(tuple ? ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9'] : [])])
}

/**
 * Whether the argument that begins at `i` can only be text of the source: a literal, a constant (`NAME`, `module::NAME`), `format!` of
 * a literal whose every place takes a constant, or an `if` between such texts. A constant holds nothing a visitor sent.
 */
function fromSource(code, i) {
  const text = (k) => (code[k]?.type === 'code' ? code[k].text : undefined)
  const upper = /^[A-Z][A-Z0-9_]*$/
  const one = (at) => {
    if (code[at]?.type === 'string') return at + 1
    if (text(at) === '&') at++
    if (text(at) === "'" || /^'.*'$/s.test(text(at) ?? '')) return at + 1
    if (text(at) === 'format' && text(at + 1) === '!' && text(at + 2) === '(' && code[at + 3]?.type === 'string') {
      const places = code[at + 3].text.replace(/\{\{|\}\}/g, '').match(/\{[^}]*\}/g) ?? []
      if (!places.every((p) => upper.test(p.slice(1, -1)))) return -1
      const end = text(at + 4) === ',' ? at + 5 : at + 4
      return text(end) === ')' ? end + 1 : -1
    }
    while (/^[a-z_]\w*$/.test(text(at) ?? '') && text(at + 1) === ':' && text(at + 2) === ':') at += 3
    return upper.test(text(at) ?? '') ? at + 1 : -1
  }
  let at = one(i)
  if (at < 0 && text(i) === 'if') {
    let k = i + 1
    while (k < code.length && text(k) !== '{') k++
    const yes = one(k + 1)
    if (yes < 0 || text(yes) !== '}' || text(yes + 1) !== 'else' || text(yes + 2) !== '{') return false
    const no = one(yes + 3)
    at = no > 0 && text(no) === '}' ? no + 1 : -1
  }
  return at > 0 && [')', ','].includes(text(at))
}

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

export function lint(src, updatedAtTables, file = '', fields = builderFields([src])) {
  const all = tokens(src)
  const code = withoutTests(all.filter((t) => t.type !== 'comment'), file).kept
  const comments = all.filter((t) => t.type === 'comment')
  const found = []
  const say = (line, rule, text, arg) => found.push({ line, rule, text, arg })
  const argument = (i) => { let depth = 0; let k = i; do { if (code[k]?.type === 'code') { if (code[k].text === '(') depth++; else if (code[k].text === ')') depth-- } k++ } while (depth > 0 && k < code.length); return code.slice(i, k).map((t) => t.text).join(' ') }
  const builder = code.some((t) => t.type === 'code' && t.text === 'QueryBuilder')

  const plain = builder ? plainNames(code) : new Set()

  code.forEach((t, i) => {
    if (t.type === 'code') {
      const constant = t.text === 'AssertSqlSafe' && (code[i + 1]?.text === '(' ? fromSource(code, i + 2) : inUse(code, i))
      if (BANNED.has(t.text) && !constant && !HOME[t.text]?.test(file)) say(t.line, 'built-sql', `${t.text} turns any text into SQL`, argument(i + 1))
      if (t.text === 'QueryBuilder' && code[i + 1]?.text === 'as') say(t.line, 'built-sql', 'a QueryBuilder keeps its name')
      if (t.text === 'raw_sql' && !HOME.raw_sql.test(file) && !SESSION_FREE.test(file)) say(t.line, 'session', 'raw_sql can hold any statement: use query()')
      // In a file that builds queries every push is checked, but for one on a name that is a list or a text wherever the file makes it.
      // A field is a builder where some struct says so. A bare `push(…)` is a function of the file, whose own pushes are seen.
      const [dot, name, before] = [code[i - 1]?.text, code[i - 2]?.text, code[i - 3]?.text]
      const field = dot === '.' && before === '.' && /^\w+$/.test(name)
      const onPlain = dot === '.' ? (field ? !fields.has(name) : plain.has(name)) : dot !== ':' && t.text !== 'new'
      const call = builder && !onPlain && BUILDER_CALLS.has(t.text) && code[i + 1]?.text === '('
      const onBuilder = t.text !== 'new' || (code[i - 1]?.text === ':' && code.slice(Math.max(0, i - 8), i).some((p) => p.text === 'QueryBuilder'))
      if (call && onBuilder && !fromSource(code, i + 2))
        say(t.line, 'built-sql', `${t.text}() takes a literal here; bind values with push_bind()`, argument(i + 1))
      return
    }
    const sql = t.text.replace(/--[^\n]*/g, ' ')
    // A subquery and `unnest` have the columns this statement names itself: no table is behind them, unless one is joined.
    if (starOfTable(sql)) say(t.line, 'star', 'name the columns')
    if (!SESSION_FREE.test(file) && outlives(sql, file.endsWith('.sql') || code.slice(Math.max(0, i - 12), i).some((p) => p.type === 'code' && /^query/.test(p.text)))) say(t.line, 'session', 'this outlives the transaction')
    const explained = comments.some((c) => c.line <= t.line && c.line >= t.line - 10 && /updatedAt:\s*\S+/.test(c.text))
    for (const m of sql.matchAll(/\bupdate\s+(?:only\s+)?(?:public\.)?"(\w+)"/gi)) {
      if (!updatedAtTables.has(m[1]) || setsUpdatedAt(sql.slice(m.index))) continue
      if (explained) continue
      say(t.line, 'updated-at', `UPDATE "${m[1]}" does not set "updatedAt"`)
    }
    for (const m of sql.matchAll(/\bon\s+conflict\b[\s\S]*?\bdo\s+update\b/gi)) {
      const target = /\binsert\s+into\s+(?:public\.)?"(\w+)"/i.exec(sql.slice(0, m.index))?.[1]
      if (target && updatedAtTables.has(target) && !setsUpdatedAt(sql.slice(m.index)) && !explained) say(t.line, 'updated-at', `the upsert of "${target}" does not set "updatedAt"`)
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
  const files = listed.length ? listed : execFileSync('git', ['ls-files', '-co', '--exclude-standard', '--', 'rust/*.rs', 'rust/*.sql'], { cwd: ROOT, encoding: 'utf8' }).split('\n').filter(Boolean).map((f) => join(ROOT, f))
  const tables = updatedAtTables(readFileSync(join(ROOT, 'prisma/schema.prisma'), 'utf8'))
  const sources = Object.fromEntries(files.map((f) => [f, readFileSync(f, 'utf8')]))
  const tests = testFiles(Object.fromEntries(Object.entries(sources).filter(([f]) => f.endsWith('.rs') || isFixture(f))))
  const fields = builderFields(Object.values(sources))
  let bad = 0
  for (const file of files) {
    if (tests.has(file)) continue
    const name = relative(ROOT, file)
    let found = lint(file.endsWith('.sql') ? asRust(sources[file]) : sources[file], tables, file, fields)
    const allowed = CONSTANT_SQL[name]
    if (allowed) {
      const built = found.filter((f) => f.rule === 'built-sql')
      const seen = seal(built)
      if (built.length === allowed.count && seen === allowed.seal) found = found.filter((f) => f.rule !== 'built-sql')
      else { bad++; console.error(`${name}: ${built.length} places build SQL with the seal ${seen}, CONSTANT_SQL knows ${allowed.count} with ${allowed.seal}. Read them, then correct both`) }
    }
    for (const f of found) { bad++; console.error(`${file}:${f.line}  ${f.rule}  ${f.text}`) }
  }
  if (!listed.length) for (const name of Object.keys(CONSTANT_SQL)) if (!(join(ROOT, name) in sources)) { bad++; console.error(`${name}: in CONSTANT_SQL and not in rust/`) }
  if (!files.length || !tables.size) { console.error('sql-lint found nothing to check'); process.exit(1) }
  if (bad) process.exit(1)
  console.log(`sql-lint: ${files.length} files, ${tests.size} of them tests, ${tables.size} tables with updatedAt`)
}
