import { describe, expect, it } from 'vitest'
import { adsToolDescriptors, allToolDescriptors, mainToolDescriptors } from '@/lib/mcp/all-tools'
import { SEARCH_TOOLS_BY_NAME } from '@/app/api/mcp/search/tools'
import { TAXONOMY, isPostableCategory } from '@/lib/taxonomy'

/**
 * ── THE TOOL LIST'S CONTEXT BUDGET (ora.ai "MCP tool listing", 2026-11-24) ─────────────────────────────────────────────
 * ora docks a server whose tools/list "costs" more than 10,000 tokens. Its figure is characters ÷ 4 of the tools as
 * name + title + description + inputSchema + annotations (outputSchema and _meta excluded) written as SPACED JSON — ", "
 * and ": " between items: on its 2026-11-24 scan that measure was 44,986 characters = 11,246 against ora's "about 11,219".
 * `oraTokens` reproduces it (compact JSON plus one space per structural separator; it ran 0.24% above ora's own figure).
 * The budget is 9,900 — 1% under the line (9,800 until three field texts the trim had cut went back for their Manufact
 * scores, 11-24). A tool added to the one server, or a description grown in a Manufact round, fails here before ora docks it; trim
 * repeated text first (the 2026-11-24 pass: rowItem, annotations.title, restated rules).
 */
const BUDGET_TOKENS = 9_900

/** Structural separators in a JSON value: one ", " per item after the first, one ": " per key. */
function separators(v: unknown): number {
  if (Array.isArray(v)) return Math.max(0, v.length - 1) + v.reduce((n: number, x) => n + separators(x), 0)
  if (v && typeof v === 'object') {
    const e = Object.entries(v as Record<string, unknown>)
    return Math.max(0, e.length - 1) + e.length + e.reduce((n, [, x]) => n + separators(x), 0)
  }
  return 0
}
function oraTokens(tools: Record<string, unknown>[]): number {
  const list = tools.map((t) => Object.fromEntries(['name', 'title', 'description', 'inputSchema', 'annotations'].filter((k) => k in t).map((k) => [k, t[k]])))
  return (JSON.stringify(list).length + separators(list)) / 4
}

describe('tools/list context budget', () => {
  // Both run under the test env's edition (SITE_NAME "eno.forum"); eno.vn's text is a few characters SHORTER per mention, and
  // both editions serve the same tools at each address.
  // ora scans https://<site>/api/mcp, which since 2026-12-01 serves every tool but the ad-buying three (src/lib/mcp/surfaces.ts).
  it(`costs under ${BUDGET_TOKENS.toLocaleString('en')} tokens as ora counts them`, () => {
    const tokens = oraTokens(mainToolDescriptors() as unknown as Record<string, unknown>[])
    expect(tokens, `tools/list costs ${Math.round(tokens)} ora tokens (budget ${BUDGET_TOKENS})`).toBeLessThanOrEqual(BUDGET_TOKENS)
  })

  // /api/mcp/ads too: in the MCP Registry since 2026-12-02, and ora scored it on 2026-12-04 (10,245 with the docs tools, which it no longer lists).
  it('so does the ads address\'s list', () => {
    const tokens = oraTokens(adsToolDescriptors() as unknown as Record<string, unknown>[])
    expect(tokens, `/api/mcp/ads tools/list costs ${Math.round(tokens)} ora tokens (budget ${BUDGET_TOKENS})`).toBeLessThanOrEqual(BUDGET_TOKENS)
  })

  it('says each title once: no tool repeats it in annotations', () => {
    for (const t of allToolDescriptors() as unknown as { name: string; title?: string; annotations?: Record<string, unknown> }[]) {
      expect(t.title, t.name).toBeTruthy()
      expect(t.annotations?.title, t.name).toBeUndefined()
    }
  })

  it('create_listing points at list_categories for its slugs: both are served together, and list_categories names exactly the postable set', async () => {
    const names = (allToolDescriptors() as unknown as { name: string }[]).map((t) => t.name)
    expect(names).toContain('list_categories')
    expect(names).toContain('create_listing')
    const out = await SEARCH_TOOLS_BY_NAME.get('list_categories')!.handler({}) as { categories: { slug: string }[] }
    expect(out.categories.map((c) => c.slug).sort()).toEqual(TAXONOMY.filter((c) => isPostableCategory(c.slug)).map((c) => c.slug).sort())
  })
})
