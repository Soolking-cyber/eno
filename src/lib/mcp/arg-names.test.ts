import { describe, expect, it } from 'vitest'
import { allToolDescriptors, mainToolDescriptors } from '@/lib/mcp/all-tools'
import { currentArgNames, OLD_ARG_NAMES } from '@/lib/mcp/arg-names'

/** Every property name in a JSON Schema, nested objects and array items included. */
function names(schema: unknown, at = ''): string[] {
  if (!schema || typeof schema !== 'object') return []
  const s = schema as { properties?: Record<string, unknown>; items?: unknown }
  const own = Object.entries(s.properties ?? {}).flatMap(([k, v]) => [`${at}${k}`, ...names(v, `${at}${k}.`)])
  return [...own, ...names(s.items, at.replace(/\.$/, '[].'))]
}

describe('tool input names (Anthropic directory check "tool-input-names-snake-case", 2026-12-04)', () => {
  // The tools at /api/mcp (and /api/mcp/chatgpt), which the check reads. The three ad-buying tools, served only at /api/mcp/ads and
  // paid in USDC, keep their names (listingId, creative.advertiserName …): their payment path is not touched for a warning.
  it('every published input name of the tools at /api/mcp is snake_case', () => {
    const bad = mainToolDescriptors().flatMap((t) => names(t.inputSchema).filter((n) => /[A-Z]/.test(n)).map((n) => `${t.name}: ${n}`))
    expect(bad).toEqual([])
  })

  it('no tool description at /api/mcp tells an agent to send an old name', () => {
    // applyBy too (2026-12-09): no tool answers it, so its name in any tool's text could only be an instruction to send it.
    const inputOnly = ['salaryM', 'avatarUrl', 'adId', 'applyBy']
    const bad = mainToolDescriptors().flatMap((t) => inputOnly.filter((n) => JSON.stringify(t).includes(n)).map((n) => `${t.name}: ${n}`))
    expect(bad).toEqual([])
  })

  it('the old camelCase names still arrive as the new ones, at the top and in each row of `listings`', () => {
    expect(currentArgNames({ categorySlug: 'jobs', listingType: 'job', salaryM: 25, title: 't' })).toEqual({ args: { category_slug: 'jobs', listing_type: 'job', salary_m: 25, title: 't' } })
    expect(currentArgNames({ avatarUrl: '' })).toEqual({ args: { avatar_url: '' } })
    expect(currentArgNames({ adId: 'a1' })).toEqual({ args: { ad_id: 'a1' } })
    // A job's apply-by day, in the name /api/v1 gives it (attributes.applyBy) — never an MCP name, taken all the same.
    expect(currentArgNames({ id: 'L1', applyBy: '2026-12-31' })).toEqual({ args: { id: 'L1', apply_by: '2026-12-31' } })
    expect(currentArgNames({ mode: 'full', listings: [{ externalId: 'SKU-1', categorySlug: 'electronics' }, { external_id: 'SKU-2' }, 'x'] })).toEqual({
      args: { mode: 'full', listings: [{ external_id: 'SKU-1', category_slug: 'electronics' }, { external_id: 'SKU-2' }, 'x'] },
    })
    // Every old name maps to a name some tool publishes.
    const published = new Set(allToolDescriptors().flatMap((t) => names(t.inputSchema).map((n) => n.split(/[.[\]]+/).pop()!)))
    for (const now of Object.values(OLD_ARG_NAMES)) expect(published, now).toContain(now)
  })

  it('no tool, on any address, publishes one of the old names, so the rename never takes a name a tool still reads', () => {
    const old = new Set(Object.keys(OLD_ARG_NAMES))
    const clash = allToolDescriptors().flatMap((t) => names(t.inputSchema).filter((n) => old.has(n.split(/[.[\]]+/).pop()!)).map((n) => `${t.name}: ${n}`))
    expect(clash).toEqual([])
  })

  it('both spellings: the same value is fine, two different ones are refused, naming the row', () => {
    expect(currentArgNames({ category_slug: 'jobs', categorySlug: 'jobs' })).toEqual({ args: { category_slug: 'jobs' } })
    expect(currentArgNames({ category_slug: 'jobs', categorySlug: 'rentals' })).toEqual({ conflict: 'Send category_slug once: it came as both category_slug and categorySlug, with different values.' })
    expect(currentArgNames({ apply_by: '2026-12-31', applyBy: '2027-01-15' })).toEqual({ conflict: 'Send apply_by once: it came as both apply_by and applyBy, with different values.' })
    expect(currentArgNames({ listings: [{}, { external_id: 'a', externalId: 'b' }] })).toEqual({ conflict: 'Row 2: Send external_id once: it came as both external_id and externalId, with different values.' })
  })

  it('anything that is not an object passes through unchanged, for the schema check to answer', () => {
    for (const v of [null, 'x', 3, [1]]) expect(currentArgNames(v)).toEqual({ args: v })
  })
})
