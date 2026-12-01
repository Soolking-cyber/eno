import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

// ── scripts/product-order-ddl.mjs ↔ prisma/schema.prisma (ProductOrder, "Buy now", owner 2026-12-01) ─────────────────────────
// The script is Prisma's own DDL for the model made idempotent: every column in order and type, the indexes, RLS on and the
// API roles revoked — pinned here so a field added to the model without the script (or the reverse) fails before the deploy.

const script = readFileSync(join(process.cwd(), 'scripts/product-order-ddl.mjs'), 'utf8')
/** The script without its comments (they discuss foreign keys; the code must not make one). */
const code = script.split('\n').filter((l) => !l.trim().startsWith('//')).join('\n')
const schema = readFileSync(join(process.cwd(), 'prisma/schema.prisma'), 'utf8')
const model = /^model ProductOrder \{([\s\S]*?)^\}/m.exec(schema)![1]!

function prismaColumns(): string[] {
  return model.split('\n').map((l) => /^\s+(\w+)\s+(\w+)(\??)\s*(.*)$/.exec(l)).filter((m): m is RegExpExecArray => !!m && !m[1]!.startsWith('@@'))
    .map((m) => {
      const [, name, type, opt, rest] = m as unknown as [string, string, string, string, string]
      const sql = ({ String: 'TEXT', DateTime: 'TIMESTAMP(3)', Int: 'INTEGER' } as Record<string, string>)[type]
      if (!sql) throw new Error(`unmapped type ${type}`)
      const def = /@default\(now\(\)\)/.test(rest) ? ' DEFAULT CURRENT_TIMESTAMP' : /@default\("([^"]*)"\)/.exec(rest) ? ` DEFAULT '${/@default\("([^"]*)"\)/.exec(rest)![1]}'` : ''
      return `"${name}" ${sql}${opt ? '' : ' NOT NULL'}${def}`
    })
}
const create = /`CREATE TABLE IF NOT EXISTS public\."ProductOrder" \(([\s\S]*?)\n\s*\)`/.exec(script)![1]!
const scriptColumns = create.split('\n').map((l) => l.trim().replace(/,$/, '')).filter((l) => l.startsWith('"'))

describe('scripts/product-order-ddl.mjs ↔ prisma/schema.prisma', () => {
  it('the table has exactly the model\'s columns, in order, as Prisma types them', () => {
    expect(scriptColumns).toEqual(prismaColumns())
    expect(create).toContain('CONSTRAINT "ProductOrder_pkey" PRIMARY KEY ("id")')
  })

  it('the indexes are the model\'s: the unique reference and the three @@index', () => {
    expect(script).toContain('CREATE UNIQUE INDEX IF NOT EXISTS "ProductOrder_reference_key" ON public."ProductOrder"("reference")')
    for (const [name, cols] of [...model.matchAll(/@@index\(\[([^\]]+)\]\)/g)].map((m) => {
      const cols = m[1]!.split(',').map((c) => c.trim())
      return [`ProductOrder_${cols.join('_')}_idx`, cols.map((c) => `"${c}"`).join(', ')] as const
    })) expect(script).toContain(`CREATE INDEX IF NOT EXISTS "${name}" ON public."ProductOrder"(${cols})`)
    expect(/@unique/.test(model.split('\n').find((l) => /^\s+reference\s/.test(l)) ?? '')).toBe(true)
  })

  it('closes the table to the API roles: RLS on, no policy, anon / authenticated / PUBLIC revoked, and asserts it', () => {
    expect(script).toContain('ALTER TABLE public."ProductOrder" ENABLE ROW LEVEL SECURITY')
    expect(script).not.toMatch(/CREATE POLICY/i)
    for (const r of ['anon', 'authenticated', 'PUBLIC']) expect(script).toContain(`REVOKE ALL ON public."ProductOrder" FROM ${r}`)
    expect(script).toMatch(/has_table_privilege/)
  })

  it('no foreign key and no DROP: an order outlives its listing, shop and buyer, and the script removes nothing', () => {
    expect(code).not.toMatch(/REFERENCES\s+public|FOREIGN KEY|\bDROP\b/i)
    expect(model).not.toMatch(/@relation/)
  })

  it('the shape the script asserts is the columns it creates', () => {
    const shape = /const SHAPE = \[([\s\S]*?)\]\.join/.exec(script)![1]!
    const names = [...shape.matchAll(/'(\w+):/g)].map((m) => m[1])
    expect(names).toEqual(scriptColumns.map((c) => /^"(\w+)"/.exec(c)![1]))
  })
})
