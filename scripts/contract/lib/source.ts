// Reads from the syntax tree what no import can give: the edge pin's exemption list and every rate-limit call.
// ⛔ Anything it does not recognise throws: a list that silently comes back short would be a contract that says less than the code.
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import ts from 'typescript'
import { ROOT } from './env'

const files = new Map<string, ts.SourceFile>()
export function parse(file: string): ts.SourceFile {
  let sf = files.get(file)
  if (!sf) {
    sf = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true, file.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
    files.set(file, sf)
  }
  return sf
}

/** Source given as text, for tests. */
export function parseText(text: string): ts.SourceFile {
  return ts.createSourceFile(`${ROOT}/src/lib/inline.ts`, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS)
}

function unwrap(e: ts.Expression): ts.Expression {
  while (ts.isAsExpression(e) || ts.isSatisfiesExpression(e) || ts.isParenthesizedExpression(e) || ts.isNonNullExpression(e) || ts.isTypeAssertionExpression(e)) e = e.expression
  return e
}

/** The initialiser of a file-level `const name = …`. */
function constOf(sf: ts.SourceFile, name: string): ts.Expression | null {
  for (const s of sf.statements) {
    if (!ts.isVariableStatement(s) || !(s.declarationList.flags & ts.NodeFlags.Const)) continue
    for (const d of s.declarationList.declarations) if (ts.isIdentifier(d.name) && d.name.text === name && d.initializer) return unwrap(d.initializer)
  }
  return null
}

export function resolveModule(from: string, spec: string): string | null {
  const base = spec.startsWith('@/') ? join(ROOT, 'src', spec.slice(2)) : spec.startsWith('.') ? join(dirname(from), spec) : null
  if (!base) return null
  return [base, `${base}.ts`, `${base}.tsx`, `${base}/index.ts`].find((f) => existsSync(f) && statSync(f).isFile()) ?? null
}

/** Where an identifier of this file is defined: its own const, or the const of the module it is imported from. */
function lookup(sf: ts.SourceFile, name: string): { sf: ts.SourceFile; expr: ts.Expression } | null {
  const own = constOf(sf, name)
  if (own) return { sf, expr: own }
  for (const s of sf.statements) {
    if (!ts.isImportDeclaration(s) || !ts.isStringLiteral(s.moduleSpecifier)) continue
    const named = s.importClause?.namedBindings
    if (!named || !ts.isNamedImports(named)) continue
    const hit = named.elements.find((e) => e.name.text === name)
    const target = hit && resolveModule(sf.fileName, s.moduleSpecifier.text)
    if (hit && target) return lookup(parse(target), (hit.propertyName ?? hit.name).text)
  }
  return null
}

export type Value = string | number | boolean
/** The value of a constant expression, or undefined when it depends on something known only at run time. */
export function evaluate(sf: ts.SourceFile, node: ts.Expression, depth = 0): Value | undefined {
  const e = unwrap(node)
  if (depth > 20) return undefined
  if (ts.isStringLiteralLike(e)) return e.text
  if (ts.isNumericLiteral(e)) return Number(e.text)
  if (e.kind === ts.SyntaxKind.TrueKeyword) return true
  if (e.kind === ts.SyntaxKind.FalseKeyword) return false
  if (ts.isIdentifier(e)) {
    const d = lookup(sf, e.text)
    return d ? evaluate(d.sf, d.expr, depth + 1) : undefined
  }
  if (ts.isPropertyAccessExpression(e) && ts.isIdentifier(e.expression)) return member(sf, e.expression.text, [e.name.text], depth)
  if (ts.isPropertyAccessExpression(e) && ts.isPropertyAccessExpression(e.expression) && ts.isIdentifier(e.expression.expression)) {
    return member(sf, e.expression.expression.text, [e.expression.name.text, e.name.text], depth)
  }
  if (ts.isBinaryExpression(e)) {
    const a = evaluate(sf, e.left, depth + 1), b = evaluate(sf, e.right, depth + 1)
    if (typeof a !== 'number' || typeof b !== 'number') return undefined
    if (e.operatorToken.kind === ts.SyntaxKind.AsteriskToken) return a * b
    if (e.operatorToken.kind === ts.SyntaxKind.SlashToken) return a / b
    if (e.operatorToken.kind === ts.SyntaxKind.PlusToken) return a + b
    if (e.operatorToken.kind === ts.SyntaxKind.MinusToken) return a - b
  }
  return undefined
}

function property(o: ts.Expression, name: string): ts.Expression | null {
  if (!ts.isObjectLiteralExpression(o)) return null
  for (const p of o.properties) {
    if (ts.isPropertyAssignment(p) && (ts.isIdentifier(p.name) || ts.isStringLiteral(p.name)) && p.name.text === name) return unwrap(p.initializer)
    if (ts.isShorthandPropertyAssignment(p) && p.name.text === name) return p.name
  }
  return null
}

function member(sf: ts.SourceFile, root: string, path: string[], depth: number): Value | undefined {
  const d = lookup(sf, root)
  let at: ts.Expression | null = d?.expr ?? null
  for (const p of path) at = at && property(at, p)
  return d && at ? evaluate(d.sf, at, depth + 1) : undefined
}

export type PathRule = { match: 'exact' | 'prefix'; path: string }
/** The `if (pathname.startsWith(…) || pathname === …)` that lets server-to-server callers past the edge pin. */
export function edgeExemptions(sf: ts.SourceFile): PathRule[] {
  const found: PathRule[][] = []
  const visit = (n: ts.Node): void => {
    if (ts.isIfStatement(n) && n.expression.getText().includes("'/api/cron/'")) found.push(orList(n.expression))
    ts.forEachChild(n, visit)
  }
  visit(sf)
  if (found.length !== 1) throw new Error(`src/proxy.ts: expected one edge-pin exemption list, found ${found.length}`)
  return found[0]
}

function orList(node: ts.Expression): PathRule[] {
  const e = unwrap(node)
  if (ts.isBinaryExpression(e) && e.operatorToken.kind === ts.SyntaxKind.BarBarToken) return [...orList(e.left), ...orList(e.right)]
  if (ts.isBinaryExpression(e) && e.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken && e.left.getText() === 'pathname' && ts.isStringLiteral(e.right)) return [{ match: 'exact', path: e.right.text }]
  if (ts.isCallExpression(e) && e.expression.getText() === 'pathname.startsWith' && e.arguments.length === 1 && ts.isStringLiteral(e.arguments[0])) return [{ match: 'prefix', path: e.arguments[0].text }]
  throw new Error(`src/proxy.ts: the edge-pin exemption list has a condition this export cannot read: ${e.getText()}`)
}

/** A value known at build time, or the source text of one that is not. */
export type Known = Value | { expr: string }
export type LimitSite = { file: string; kind: 'window' | 'cooldown'; bucket: Known; key: string; limit: Known; window: Known; strict: Known; servicesOnly?: true }

const known = (sf: ts.SourceFile, e: ts.Expression | null | undefined, fallback: Known): Known => {
  if (!e) return fallback
  return evaluate(sf, e) ?? { expr: e.getText().replace(/\s+/g, ' ') }
}

const LIMITERS = new Set(['rateLimit', 'escalatingCooldown', 'route'])
const limiterModule = (sf: ts.SourceFile, n: ts.Expression | undefined) =>
  !!n && ts.isStringLiteral(n) && /^src\/lib\/(?:ratelimit|api\/handler)\.ts$/.test(relative(ROOT, resolveModule(sf.fileName, n.text) ?? ''))
const imports = (sf: ts.SourceFile) => sf.statements.filter(ts.isImportDeclaration).filter((s) => limiterModule(sf, s.moduleSpecifier))
const importsRoute = (sf: ts.SourceFile) => imports(sf).some((s) => s.importClause?.namedBindings && ts.isNamedImports(s.importClause.namedBindings) && s.importClause.namedBindings.elements.some((e) => e.name.text === 'route'))

/** The calls are found by name, so any other name for the limiter or route() must stop the export. */
function refuseOtherNames(sf: ts.SourceFile, file: string): void {
  const stop = (n: ts.Node) => { throw new Error(`${file}: the limiter or route() under another name, which this export would miss: ${n.getText().slice(0, 100)}`) }
  for (const s of imports(sf)) {
    const b = s.importClause?.namedBindings
    if (b && (ts.isNamespaceImport(b) || b.elements.some((e) => e.propertyName && LIMITERS.has(e.propertyName.text)))) stop(s)
  }
  const visit = (n: ts.Node): void => {
    if (ts.isExportDeclaration(n) && limiterModule(sf, n.moduleSpecifier)) stop(n)
    if (ts.isCallExpression(n) && n.expression.kind === ts.SyntaxKind.ImportKeyword && limiterModule(sf, n.arguments[0]) && !/^\{[^:]*\}$/.test(boundTo(n))) stop(n.parent)
    if (ts.isVariableDeclaration(n) && n.initializer && ts.isIdentifier(n.initializer) && LIMITERS.has(n.initializer.text) && n.initializer.text !== 'route') stop(n)
    ts.forEachChild(n, visit)
  }
  visit(sf)
}

/** What `const … = await import(…)` binds. */
function boundTo(n: ts.Node): string {
  const p = ts.isAwaitExpression(n.parent) ? n.parent.parent : n.parent
  return ts.isVariableDeclaration(p) ? p.name.getText() : ''
}

/** An object whose every field is visible where it is written: no spread, no variable in its place. */
function plainObject(file: string, e: ts.Expression | undefined): ts.ObjectLiteralExpression {
  const o = e && unwrap(e)
  if (!o || !ts.isObjectLiteralExpression(o) || o.properties.some(ts.isSpreadAssignment)) throw new Error(`${file}: a route() option this export cannot read: ${e?.getText().slice(0, 100)}`)
  return o
}

/** Every call of the limiter and every route() that names a bucket, in one file. */
export function limitSites(sf: ts.SourceFile, file: string): LimitSite[] {
  refuseOtherNames(sf, file)
  const out: LimitSite[] = []
  const add = (s: Omit<LimitSite, 'file' | 'servicesOnly'>) => out.push({ file, ...s, ...(/\.svc\.tsx?$/.test(file) ? { servicesOnly: true as const } : {}) })
  const visit = (n: ts.Node): void => {
    if (ts.isCallExpression(n) && ts.isIdentifier(n.expression)) {
      const a = n.arguments
      if (n.expression.text === 'rateLimit') {
        if (a.length < 4) throw new Error(`${file}: rateLimit() with ${a.length} arguments`)
        const opts = a[4] && unwrap(a[4])
        const strict: Known = !opts ? false : ts.isObjectLiteralExpression(opts) ? known(sf, property(opts, 'strict'), false) : { expr: opts.getText().replace(/\s+/g, ' ') }
        add({ kind: 'window', bucket: known(sf, a[0], ''), key: a[1].getText().replace(/\s+/g, ' '), limit: known(sf, a[2], 0), window: known(sf, a[3], ''), strict })
      } else if (n.expression.text === 'escalatingCooldown') {
        const steps = unwrap(a[2])
        const list = ts.isIdentifier(steps) ? lookup(sf, steps.text)?.expr ?? steps : steps
        add({ kind: 'cooldown', bucket: known(sf, a[0], ''), key: a[1].getText().replace(/\s+/g, ' '), limit: { expr: list.getText().replace(/\s+/g, ' ') }, window: 'seconds between sends, last step repeats', strict: true })
      } else if (n.expression.text === 'route' && importsRoute(sf)) {
        const o = plainObject(file, a[0])
        const auth = property(o, 'auth')
        let rl = property(o, 'rateLimit')
        if (rl && ts.isIdentifier(rl)) rl = lookup(sf, rl.text)?.expr ?? rl
        if (rl) {
          plainObject(file, rl)
          const mode = auth ? evaluate(sf, auth) : 'public'
          if (typeof mode !== 'string') throw new Error(`${file}: a route() auth this export cannot read: ${auth?.getText()}`)
          const person = mode === 'userId' || mode === 'profile'
          const agent = property(o, 'agent') ? ' (an agent: "agent:" + profile id, always strict)' : ''
          add({ kind: 'window', bucket: known(sf, property(rl, 'bucket'), ''), key: (person ? 'route(): profile id' : 'route(): clientIp(req)') + agent, limit: known(sf, property(rl, 'limit'), 0), window: known(sf, property(rl, 'window'), ''), strict: known(sf, property(rl, 'strict'), false) })
        }
      }
    }
    ts.forEachChild(n, visit)
  }
  visit(sf)
  return out
}

function* sources(dir: string): Generator<string> {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name)
    if (e.isDirectory()) { if (e.name !== 'generated') yield* sources(p) } else if (/\.tsx?$/.test(e.name) && !/\.(test|d)\.tsx?$/.test(e.name)) yield p
  }
}

/** The limiter's own file and the wrapper that forwards to it are the mechanism, not a use of it. */
const MECHANISM = new Set(['src/lib/ratelimit.ts', 'src/lib/api/handler.ts'])

export function allLimitSites(): LimitSite[] {
  const out: LimitSite[] = []
  for (const f of sources(join(ROOT, 'src'))) {
    const rel = relative(ROOT, f)
    if (MECHANISM.has(rel) || rel.startsWith('src/test/')) continue
    if (!/\b(?:rateLimit|escalatingCooldown|route)\b/.test(readFileSync(f, 'utf8'))) continue
    out.push(...limitSites(parse(f), rel))
  }
  const text = (k: Known) => (typeof k === 'object' ? k.expr : String(k))
  return out.sort((a, b) => (text(a.bucket) < text(b.bucket) ? -1 : text(a.bucket) > text(b.bucket) ? 1 : a.file < b.file ? -1 : a.file > b.file ? 1 : 0))
}
