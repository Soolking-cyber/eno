#!/usr/bin/env bun
/**
 * The database login of the Rust service: created and kept equal to `grants.toml`.
 *
 *   bun scripts/db-gate/role.mjs --check           compare only, changes nothing
 *   bun scripts/db-gate/role.mjs --print           show the SQL of --apply
 *   bun scripts/db-gate/role.mjs --apply           create the login, or make it equal to the file
 *   bun scripts/db-gate/role.mjs --undo [--print]  take the login and everything it holds away again
 *
 * It asks for the owner's login, unseen, and with --apply for the password of a login that is not there yet. Instead of typing:
 *   --owner-file <file>      the address postgres://…, alone in a file with mode 600 (or DIRECT_URL, for tests: then nothing is asked)
 *   --password-file <file>   the login's password, the same way (or ENO_RUST_PASSWORD). Also changes the one of a login that exists
 *   --ask-password           asks for that change
 *   --grants <file>          another list than grants.toml
 *
 * ⛔ On the production server `--apply` and `--undo` are the owner's decision each time. No password belongs on a command line.
 *
 * How it fits row security, which is on for every table. The TypeScript app's login is not bound by it, so policies do not
 * apply to it. This role has no such right, and a table without a policy for it looks empty. So each command listed in
 * the file gets two things: a grant (which columns) and one policy for this role alone (`eno_rust_<command>`): all rows, or
 * those of a condition in the file: `insert_if`, `delete_if`, `select_if`, and `update_if` (the row before) with `update_to` (the row
 * after). It is written as the server gives it back, because `--check` compares the two texts; what --apply says shows that form. A table that is not listed is
 * shut twice: no grant, and no policy if somebody grants by mistake. Nothing changes for the other logins: a policy
 * `TO eno_rust` is not read for them. The planner removes `USING (true)`, so plans do not change (tested).
 */
import { createHash, createHmac, pbkdf2Sync, randomBytes } from 'node:crypto'
import { readFileSync, statSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import pg from 'pg'

/** A mistake of the caller's or a refusal: said in one line, without a stack. */
const stop = (text, code = 1) => { console.error(text); process.exit(code) }

const usage = 'usage: bun scripts/db-gate/role.mjs --check | --print | --apply | --undo [--print] [--owner-file f] [--password-file f | --ask-password] [--grants f]'
const flag = { type: 'boolean', default: false }
const options = (() => {
  try {
    const word = { type: 'string' }
    return parseArgs({ options: { check: flag, print: flag, apply: flag, undo: flag, 'ask-password': flag, 'owner-file': word, 'password-file': word, grants: word } }).values
  } catch { return stop(usage, 2) }
})()
const modes = ['check', 'apply', 'undo'].filter((m) => options[m])
const mode = modes[0] ?? 'apply'
if (modes.length > 1 || (!modes.length && !options.print) || (options.print && mode === 'check') || (options['ask-password'] && (mode !== 'apply' || options['password-file']))) stop(usage, 2)
const file = options.grants ?? join(dirname(fileURLToPath(import.meta.url)), 'grants.toml')

function secretFile(path) {
  const stat = statSync(path, { throwIfNoEntry: false })
  if (!stat?.isFile()) stop(`${path}: not a file`)
  if (stat.mode & 0o077) stop(`${path}: others can read it. First: chmod 600 ${path}`)
  return readFileSync(path, 'utf8').trim()
}

/** Asks on the terminal and shows nothing of what is typed or pasted. */
function askUnseen(question) {
  const { stdin, stderr } = process
  return new Promise((resolve) => {
    let typed = ''
    const done = () => { stdin.off('data', read); stdin.setRawMode(false); stdin.pause(); stderr.write('\n') }
    const read = (chunk) => {
      for (const c of chunk) {
        if (c === '\r' || c === '\n') { done(); return resolve(typed.trim()) }
        if (c === '\u0003' || c === '\u0004') { done(); stop('stopped; nothing was changed', 130) }
        typed = c === '\u007f' || c === '\b' ? typed.slice(0, -1) : typed + c
      }
    }
    stdin.setEncoding('utf8')
    stdin.setRawMode(true)
    stdin.on('data', read)
    stdin.resume()
    stderr.write(question)   // last: until then the terminal would show what is typed
  })
}

const url = options['owner-file'] ? secretFile(options['owner-file']) : (process.env.DIRECT_URL ?? (process.stdin.isTTY ? await askUnseen("The owner's login, postgres://… (not shown): ") : stop(usage, 2)))
// Checked here, because an error of the driver would print the address.
const address = URL.canParse(url) ? new URL(url) : undefined
if (!/^postgres(ql)?:\/\//.test(url) || !address?.username || !address.hostname) stop("the owner's login is not an address postgres://user:password@host:port/database")

// The scripts of the tests set DIRECT_URL, also when a person started them.
const unattended = !options['owner-file'] && process.env.DIRECT_URL !== undefined

/** Undefined: the login keeps the password it has. */
async function newPassword(exists) {
  let password = options['password-file'] ? secretFile(options['password-file']) : options['ask-password'] ? undefined : process.env.ENO_RUST_PASSWORD
  if (password === undefined && process.stdin.isTTY && (options['ask-password'] || (!exists && !unattended))) {
    password = await askUnseen(`A new password for ${role} (not shown): `)
    if (password !== (await askUnseen('The same again: '))) stop('the two are not the same; nothing was changed')
  }
  if (password === undefined && options['ask-password']) stop('--ask-password needs a terminal')
  if (password === undefined && !exists) console.error(`note: ${role} gets no password`)
  if (password !== undefined && password.length < 24) stop(`the password of ${role} needs at least 24 characters; nothing was changed`)
  return password
}

const spec = Bun.TOML.parse(readFileSync(file, 'utf8'))
const role = spec.role.name
if (!/^[a-z][a-z0-9_]*$/.test(role)) throw new Error('role name')
// A merge can keep both copies of an entry (the two for uploads once stood twice), and one that is then taken out would stay.
const twice = [...(spec.functions ?? []), ...(spec.public_functions ?? [])].filter((f, i, all) => all.indexOf(f) !== i)
if (twice.length) throw new Error(`stands twice in ${file}: ${twice}`)
const tables = Object.entries(spec.tables ?? {})
const id = (name) => pg.escapeIdentifier(name)
const cols = (list) => list.map(id).join(', ')
const COMMANDS = ['select', 'insert', 'update', 'delete']
const wants = (t, cmd) => (cmd === 'delete' ? t.delete === true : (t[cmd]?.length ?? 0) > 0)
const policyName = (cmd) => `${role}_${cmd}`
/** Which rows: USING, then WITH CHECK. */
const rowsOf = (t, cmd) => (cmd === 'insert' ? [null, t.insert_if ?? 'true'] : [t[`${cmd}_if`] ?? 'true', cmd === 'update' ? t.update_to ?? 'true' : null])
const CONDITIONS = { select_if: 'select', insert_if: 'insert', update_if: 'update', update_to: 'update', delete_if: 'delete' }
/** A policy as one line, so a changed one is as different as a missing one. */
const shape = (name, policy, cmd, using, check, permissive = 'PERMISSIVE', roles = role) => [name, policy, cmd, using, check, permissive, roles].join('/')
const wantedPolicies = () => new Set(tables.flatMap(([name, t]) => COMMANDS.filter((c) => wants(t, c)).map((c) => shape(name, policyName(c), c, ...rowsOf(t, c)))))
/** Every policy that names this role, or has a name of ours: open to everybody it reaches this login too. */
const POLICIES = `SELECT tablename, policyname, lower(cmd) AS cmd, qual, with_check, permissive, array_to_string(roles, ',') AS roles
  FROM pg_policies WHERE schemaname = 'public' AND ($1 = ANY (roles) OR policyname IN ($1 || '_select', $1 || '_insert', $1 || '_update', $1 || '_delete')
    OR (starts_with(policyname, $1 || '_') AND 'public' = ANY (roles)))`
const policies = async (client) => (await client.query(POLICIES, [role])).rows.map((p) => ({ ...p, shape: shape(p.tablename, p.policyname, p.cmd, p.qual, p.with_check, p.permissive, p.roles) }))
/** What the role holds now, by object. Not `ON ALL … IN SCHEMA`: that fails at the first object of another owner. */
const GRANTED = `WITH acl AS (
    SELECT CASE c.relkind WHEN 'S' THEN 'SEQUENCE ' ELSE 'TABLE ' END || c.oid::regclass AS object, a.grantee FROM pg_class c, aclexplode(c.relacl) a
    UNION SELECT 'TABLE ' || t.attrelid::regclass, a.grantee FROM pg_attribute t, aclexplode(t.attacl) a
    UNION SELECT 'FUNCTION ' || p.oid::regprocedure, a.grantee FROM pg_proc p, aclexplode(p.proacl) a
    UNION SELECT 'SCHEMA ' || n.oid::regnamespace, a.grantee FROM pg_namespace n, aclexplode(n.nspacl) a)
  SELECT object FROM acl WHERE grantee = to_regrole($1) ORDER BY 1`
/** The right attributes, as pg_roles has them. */
const ATTRIBUTES = { rolsuper: [false, 'NOSUPERUSER'], rolcreatedb: [false, 'NOCREATEDB'], rolcreaterole: [false, 'NOCREATEROLE'], rolreplication: [false, 'NOREPLICATION'], rolbypassrls: [false, 'NOBYPASSRLS'], rolinherit: [false, 'NOINHERIT'], rolcanlogin: [true, 'LOGIN'] }

for (const [name, t] of tables) {
  const unknown = Object.keys(t).filter((k) => !COMMANDS.includes(k) && !Object.hasOwn(CONDITIONS, k))
  if (unknown.length) throw new Error(`${name}: unknown key ${unknown}`)
  for (const [key, cmd] of Object.entries(CONDITIONS)) if (key in t && (typeof t[key] !== 'string' || !t[key].trim() || !wants(t, cmd))) throw new Error(`${name}: ${key} is a condition for ${cmd}, which must be there`)
  if (('update_if' in t) !== ('update_to' in t)) throw new Error(`${name}: update_if and update_to go together`)
  if ((wants(t, 'update') || wants(t, 'delete')) && !wants(t, 'select')) throw new Error(`${name}: update and delete need select, or no row is found`)
}

/** What the server stores instead of the password (RFC 5803), made here so the password reaches no server log. */
function scramVerifier(password) {
  const salt = randomBytes(16)
  const iterations = 4096
  const salted = pbkdf2Sync(password, salt, iterations, 32, 'sha256')
  const hmac = (key, text) => createHmac('sha256', key).update(text).digest()
  const stored = createHash('sha256').update(hmac(salted, 'Client Key')).digest()
  return `SCRAM-SHA-256$${iterations}:${salt.toString('base64')}$${stored.toString('base64')}:${hmac(salted, 'Server Key').toString('base64')}`
}

function applySql(existing, attributes, granted, verifier) {
  const r = id(role)
  const sql = [
    // CREATE POLICY waits for a table's running queries and blocks new ones meanwhile: give up instead.
    `SET LOCAL lock_timeout = '3s'`,
    ...(attributes ? [] : [`CREATE ROLE ${r} LOGIN NOINHERIT`]),
    // Only what differs: naming SUPERUSER at all, even to refuse it, takes a superuser, which this login need not be.
    ...Object.entries(ATTRIBUTES).filter(([key, [want]]) => attributes && attributes[key] !== want).map(([, [, word]]) => `ALTER ROLE ${r} ${word}`),
    `ALTER ROLE ${r} CONNECTION LIMIT ${Number(spec.role.connection_limit)}`,
    ...['statement_timeout', 'idle_in_transaction_session_timeout', 'lock_timeout', 'plan_cache_mode'].map(
      (key) => `ALTER ROLE ${r} SET ${key} = ${pg.escapeLiteral(spec.role[key])}`),
    `ALTER ROLE ${r} SET search_path = public`,
    ...(verifier ? [`ALTER ROLE ${r} PASSWORD ${pg.escapeLiteral(verifier)}`] : []),
    // From nothing, every time: what left the file leaves the server.
    ...granted.map((object) => `REVOKE ALL ON ${object} FROM ${r}`),
    `GRANT USAGE ON SCHEMA public TO ${r}`,
    ...(spec.functions ?? []).map((f) => `GRANT EXECUTE ON FUNCTION public.${f} TO ${r}`),
    ...(spec.sequences ?? []).map((s) => `GRANT USAGE ON SEQUENCE public.${id(s)} TO ${r}`),
  ]
  for (const [name, t] of tables)
    for (const cmd of COMMANDS.filter((c) => wants(t, c)))
      sql.push(`GRANT ${cmd.toUpperCase()}${cmd === 'delete' ? '' : ` (${cols(t[cmd])})`} ON public.${id(name)} TO ${r}`)
  const wanted = wantedPolicies()
  for (const p of existing) if (!wanted.has(p.shape)) sql.push(`DROP POLICY ${id(p.policyname)} ON public.${id(p.tablename)}`)
  const have = new Set(existing.map((p) => p.shape))
  for (const [name, t] of tables)
    for (const cmd of COMMANDS.filter((c) => wants(t, c) && !have.has(shape(name, policyName(c), c, ...rowsOf(t, c))))) {
      const [using, check] = rowsOf(t, cmd)
      sql.push(`CREATE POLICY ${id(policyName(cmd))} ON public.${id(name)} FOR ${cmd.toUpperCase()} TO ${r}${using ? ` USING (${using})` : ''}${check ? ` WITH CHECK (${check})` : ''}`)
    }
  return sql
}

/**
 * Object by object, not `DROP OWNED BY`: that takes a superuser or a member of the role, and the owner's login need be neither. It may
 * create and drop roles, and it owns the tables, which is enough for this.
 */
const undoSql = (existing, granted) => [
  `SET LOCAL lock_timeout = '3s'`,
  ...existing.map((p) => `DROP POLICY ${id(p.policyname)} ON public.${id(p.tablename)}`),
  ...granted.map((object) => `REVOKE ALL ON ${object} FROM ${id(role)}`),
  `DROP ROLE ${id(role)}`,
]

const attributesOf = async (client) => (await client.query(`SELECT ${Object.keys(ATTRIBUTES).join(', ')}, rolconnlimit, coalesce(rolconfig, '{}') AS config FROM pg_roles WHERE rolname = $1`, [role])).rows[0]

/** Every difference between the server and the file, including rights the role has through PUBLIC. */
async function differences(client) {
  const out = []
  const rows = async (text, values) => (await client.query(text, values)).rows
  const attrs = await attributesOf(client)
  if (!attrs) return [`role ${role} does not exist`]
  for (const [key, [want]] of Object.entries(ATTRIBUTES)) if (attrs[key] !== want) out.push(`role: ${key} is ${attrs[key]}`)
  if (attrs.rolconnlimit !== spec.role.connection_limit) out.push(`role: the connection limit is ${attrs.rolconnlimit}`)
  for (const key of ['statement_timeout', 'idle_in_transaction_session_timeout', 'lock_timeout', 'plan_cache_mode'])
    if (!attrs.config.includes(`${key}=${spec.role[key]}`)) out.push(`role: ${key} is not ${spec.role[key]}`)
  if (!attrs.config.includes('search_path=public')) out.push('role: search_path is not public')

  for (const { name } of await rows(`SELECT g.rolname AS name FROM pg_auth_members m JOIN pg_roles g ON g.oid = m.roleid
      WHERE m.member = to_regrole($1)`, [role])) out.push(`role: member of ${name}`)
  for (const { name } of await rows(`SELECT oid::regclass::text AS name FROM pg_class WHERE relowner = to_regrole($1)`, [role])) out.push(`owns ${name}`)
  for (const { name } of await rows(`SELECT nspname AS name FROM pg_namespace WHERE has_schema_privilege($1, oid, 'CREATE')`, [role])) out.push(`may create in schema ${name}`)

  const listed = new Map(tables)
  const seen = new Set()
  // pg_catalog and information_schema are readable by every login and hold no rows of ours.
  for (const c of await rows(`SELECT n.nspname AS schema, c.relname AS name, a.attname AS col,
        has_schema_privilege($1, n.oid, 'USAGE') AS reachable,
        has_column_privilege($1, c.oid, a.attnum, 'SELECT') AS "select",
        has_column_privilege($1, c.oid, a.attnum, 'INSERT') AS "insert",
        has_column_privilege($1, c.oid, a.attnum, 'UPDATE') AS "update",
        has_table_privilege($1, c.oid, 'DELETE') AS "delete",
        has_table_privilege($1, c.oid, 'TRUNCATE, REFERENCES, TRIGGER, MAINTAIN') AS more,
        c.relrowsecurity AS rls
      FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
      WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname !~ '^pg_(toast|temp)'
      ORDER BY 1, 2, a.attnum`, [role])) {
    if (!c.reachable) continue
    const t = c.schema === 'public' ? listed.get(c.name) : undefined
    const where = `${c.schema}.${c.name}`
    for (const cmd of ['select', 'insert', 'update']) {
      const want = t?.[cmd]?.includes(c.col) ?? false
      if (want !== c[cmd]) out.push(`${where}.${c.col}: ${cmd} is ${c[cmd] ? 'allowed' : 'missing'}`)
    }
    if (seen.has(where)) continue
    seen.add(where)
    if (c.delete !== (t?.delete === true)) out.push(`${where}: delete is ${c.delete ? 'allowed' : 'missing'}`)
    if (c.more) out.push(`${where}: truncate, references, trigger or maintain is allowed`)
    if (t && !c.rls) out.push(`${where}: row security is off`)
  }
  for (const name of spec.sequences ?? []) if (!(await rows(`SELECT 1 FROM pg_class WHERE relkind = 'S' AND oid = to_regclass($1)`, [`public.${id(name)}`])).length) out.push(`sequence ${name}: listed, not in the database`)
  for (const [name, t] of tables) {
    if (!seen.has(`public.${name}`)) { out.push(`public.${name}: listed, not in the database`); continue }
    const columns = new Set((await rows(`SELECT attname FROM pg_attribute WHERE attrelid = to_regclass($1) AND attnum > 0 AND NOT attisdropped`, [`public.${id(name)}`])).map((r) => r.attname))
    for (const cmd of ['select', 'insert', 'update']) for (const col of t[cmd] ?? []) if (!columns.has(col)) out.push(`public.${name}.${col}: listed, not in the database`)
  }

  const have = await policies(client)
  const want = wantedPolicies()
  for (const p of have) if (!want.has(p.shape)) out.push(`policy ${p.shape} is not the one in the file`)
  for (const w of want) if (!have.some((p) => p.shape === w)) out.push(`policy ${w} is missing`)

  // Somebody else's, so --apply leaves it alone; but it would hide rows from this login without an error.
  for (const { name, policy } of await rows(`SELECT tablename AS name, policyname AS policy FROM pg_policies
      WHERE schemaname = 'public' AND permissive = 'RESTRICTIVE' AND 'public' = ANY (roles) AND NOT starts_with(policyname, $1 || '_')`, [role]))
    if (listed.has(name)) out.push(`policy ${policy} on ${name} restricts every login`)

  const allowed = new Set([...(spec.functions ?? []), ...(spec.public_functions ?? [])])
  const callable = new Set((await rows(`SELECT n.nspname || '.' || p.proname || '(' || pg_get_function_identity_arguments(p.oid) || ')' AS full,
        CASE WHEN n.nspname = 'public' THEN p.proname || '(' || (SELECT coalesce(string_agg(format_type(t, NULL), ', ' ORDER BY o), '') FROM unnest(p.proargtypes) WITH ORDINALITY AS x(t, o)) || ')' END AS name
      FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
      WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') AND has_schema_privilege($1, n.oid, 'USAGE') AND has_function_privilege($1, p.oid, 'EXECUTE')
        AND p.prorettype NOT IN ('trigger'::regtype, 'event_trigger'::regtype)
        AND (p.prosecdef OR NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e'))`, [role])).map((r) => r.name ?? r.full))
  for (const f of callable) if (!allowed.has(f)) out.push(`function ${f} is callable`)
  for (const f of spec.functions ?? []) if (!callable.has(f)) out.push(`function ${f} is not callable`)

  // USAGE is nextval, all an INSERT needs. SELECT shows the counter and UPDATE resets it.
  for (const s of await rows(`SELECT s.relname AS name, has_sequence_privilege($1, s.oid, 'USAGE') AS usage, has_sequence_privilege($1, s.oid, 'SELECT, UPDATE') AS more
      FROM (SELECT oid, relname FROM pg_class WHERE relkind = 'S' AND relnamespace = 'public'::regnamespace OFFSET 0) s`, [role])) {
    const want = (spec.sequences ?? []).includes(s.name)
    if (s.usage !== want) out.push(`sequence ${s.name} is ${s.usage ? 'usable' : 'not usable'}`)
    if (s.more) out.push(`sequence ${s.name}: select or update is allowed`)
  }
  return out
}

const client = new pg.Client({ connectionString: url })
client.on('error', () => stop('the connection to the database was lost; look with --check'))   // while somebody types, for instance
await client.connect()
if (!options.print) console.error(`${address.hostname}:${address.port || 5432}${address.pathname}`)   // which server this is about
try {
  const existing = await policies(client)
  const attributes = await attributesOf(client)
  const granted = (await client.query(GRANTED, [role])).rows.map((r) => r.object)
  /** All of it or nothing; `wrong` looks at the result before it counts. */
  const run = async (statements, wrong, done) => {
    if (options.print) return console.log(statements.map((s) => `${s};`).join('\n'))
    let committing = false
    await client.query('BEGIN')
    try {
      for (const statement of statements) await client.query(statement)
      const diff = await wrong()
      if (diff.length) throw new Error(`the login would differ from the file\n  ${diff.join('\n  ')}`)
      committing = true
      await client.query('COMMIT')
      console.log(done)
    } catch (error) {
      await client.query('ROLLBACK').catch(() => {})   // the connection may be what broke
      console.error(`${committing ? 'not known whether it was changed, look with --check' : 'nothing was changed'}: ${error.message}${error.detail ? `\n  ${error.detail.replaceAll('\n', '\n  ')}` : ''}`)
      process.exitCode = 1
    }
  }
  if (mode === 'check') {
    const diff = await differences(client)
    if (diff.length) { console.error(`${role}: ${diff.length} difference(s)\n  ${diff.join('\n  ')}`); process.exitCode = 1 }
    else console.log(`${role}: equal to ${file}`)
  } else if (mode === 'undo') {
    // Only the obvious case: a service that is idle at this moment holds no connection. The order is in the message.
    const [{ open }] = (await client.query('SELECT count(*)::int AS open FROM pg_stat_activity WHERE usename = $1', [role])).rows
    if (!attributes) console.log(`${role} does not exist: nothing to undo`)
    else if (open && !options.print) { console.error(`nothing was changed: ${role} has ${open} open connection(s). First: eno-route.sh all-off, then stop the containers eno-rs-a and eno-rs-b`); process.exitCode = 1 }
    else await run(undoSql(existing, granted), async () => [], `${role}: gone, with its rights and policies`)
  } else {
    const password = options.print ? undefined : await newPassword(Boolean(attributes))
    await run(applySql(existing, attributes, granted, password ? scramVerifier(password) : null), () => differences(client), `${role}: applied ${file}`)
  }
} finally {
  await client.end()
}
