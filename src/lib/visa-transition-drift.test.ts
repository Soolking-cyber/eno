import { readFileSync } from 'node:fs'
import ts from 'typescript'
import { describe, expect, it } from 'vitest'

// Visa ADMIN TRANSITION-MAP guard: src/lib/visa-admin.ts VISA_ADMIN_TRANSITIONS is a real workflow with no typo'd or
// repeated target. (Until 2026-12-22 it also compared the map with the old forum app's copy; that app is deleted, git tag
// `forum-archive`.)
//
// ⚠️ PARSED WITH THE TYPESCRIPT AST, not regex. A hand-rolled text parser was the first cut and
// both external reviewers refuted it for the same reason: a regex silently SKIPS syntax it does
// not understand (a spread, a quoted or computed key, a template literal, a `]` inside a string
// or comment, a nested array), and the guard would report green on what it never read. The AST
// cannot skip anything: every property is visited, and anything that is not a plain
// `identifier: ['literal', …]` throws instead of being ignored.

const ROOT_FILE = 'src/lib/visa-admin.ts'
type TransitionMap = Record<string, string[]>

/**
 * Read `<name> = { … }` out of a file via the TypeScript AST.
 *
 * Every failure mode throws with the file and the offending construct, because for this guard a
 * parse that cannot be trusted must be indistinguishable from drift — silence is the one
 * outcome that would make the whole test worthless.
 */
function extractMap(file: string, constName: string): TransitionMap {
  const source = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true)

  let literal: ts.ObjectLiteralExpression | undefined
  const visit = (node: ts.Node): void => {
    if (
      ts.isVariableDeclaration(node) &&
      ts.isIdentifier(node.name) &&
      node.name.text === constName
    ) {
      if (!node.initializer || !ts.isObjectLiteralExpression(node.initializer)) {
        throw new Error(`${file}: ${constName} is no longer a plain object literal — this guard cannot verify it.`)
      }
      literal = node.initializer
    }
    if (!literal) ts.forEachChild(node, visit)
  }
  visit(source)
  if (!literal) throw new Error(`${file}: could not find "${constName}" — was the constant renamed or moved?`)

  const out: TransitionMap = {}
  for (const prop of literal.properties) {
    const where = `${file}: ${constName}`
    // Anything other than `key: value` — a spread, a shorthand, a getter, a method — is a
    // construct this guard cannot compare. Fail rather than ignore.
    if (!ts.isPropertyAssignment(prop)) {
      throw new Error(`${where}: unsupported entry "${prop.getText()}" (spread/shorthand/method). Compare it by hand or extend this guard.`)
    }
    const nameNode = prop.name
    const key = ts.isIdentifier(nameNode) ? nameNode.text
      : ts.isStringLiteral(nameNode) ? nameNode.text
      : undefined
    if (key === undefined) {
      throw new Error(`${where}: computed or non-literal key "${nameNode.getText()}" cannot be compared.`)
    }
    if (key in out) throw new Error(`${where}: duplicate key "${key}" — the later one silently wins at runtime.`)
    if (!ts.isArrayLiteralExpression(prop.initializer)) {
      throw new Error(`${where}: "${key}" is not an array literal (${prop.initializer.getText()}). A variable or call cannot be compared statically.`)
    }
    out[key] = prop.initializer.elements.map((el) => {
      if (!ts.isStringLiteral(el) && !ts.isNoSubstitutionTemplateLiteral(el)) {
        throw new Error(`${where}: "${key}" contains a non-literal target (${el.getText()}).`)
      }
      return el.text
    })
  }
  return out
}

const root = extractMap(ROOT_FILE, 'VISA_ADMIN_TRANSITIONS')

describe('visa admin transition map — a real workflow', () => {
  // An EMPTY map passes every loop below. The AST parser above throws rather than returning a
  // partial map, so this floor is a second belt: it proves the extraction found a real workflow.
  it('extracted a real map (a broken parser must fail, not pass silently)', () => {
    for (const [label, map] of [['root', root]] as const) {
      expect({ label, keys: Object.keys(map).length >= 10 }).toEqual({ label, keys: true })
      for (const key of ['draft', 'ready_for_review', 'payment_required', 'processing', 'approved', 'cancelled']) {
        expect({ label, key, present: key in map }).toEqual({ label, key, present: true })
      }
      // A real workflow has states that can still move, and states that are terminal.
      expect({ label, movable: Object.values(map).some((v) => v.length > 0) }).toEqual({ label, movable: true })
      expect({ label, terminal: Object.values(map).some((v) => v.length === 0) }).toEqual({ label, terminal: true })
    }
  })

  it('lists no duplicate target', () => {
    // Harmless at runtime, but the fingerprint of a hand-merge.
    for (const [label, map] of [['root', root]] as const) {
      for (const [status, targets] of Object.entries(map)) {
        expect({ label, status, unique: [...new Set(targets)].length }).toEqual({ label, status, unique: targets.length })
      }
    }
  })

  it('every transition target is itself a declared status', () => {
    // Referential integrity — catches a typo'd destination ('cancelled' → 'canceled') that would
    // otherwise just make a transition quietly unreachable.
    for (const [label, map] of [['root', root]] as const) {
      const declared = new Set(Object.keys(map))
      for (const [status, targets] of Object.entries(map)) {
        for (const target of targets) {
          expect({ label, status, target, declared: declared.has(target) }).toEqual({ label, status, target, declared: true })
        }
      }
    }
  })
})

// ── What this guard does NOT cover (both reviewers raised these; they are inherent to a static
// check, and are written down rather than papered over):
//   · a map MUTATED after declaration, or a caller that hardcodes its own transitions instead of
//     reading the constant;
//   · production running a different revision than the checkout this test ran against.
// Neither is reachable by reading a source file. If either becomes a real risk, the answer is a
// runtime assertion at the admin PATCH boundary, not a bigger parser here.
