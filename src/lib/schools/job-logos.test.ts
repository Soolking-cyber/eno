import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ aliases: {} as Record<string, string>, fail: false }))
vi.mock('@/lib/db', () => ({ db: { schoolAlias: { findMany: vi.fn(async (a: { where: { alias: { in: string[] } } }) => {
  if (h.fail) throw new Error('down')
  return a.where.alias.in.flatMap((alias) => (h.aliases[alias] ? [{ alias, school: { slug: h.aliases[alias] } }] : []))
}) } } }))

import { employerNames, jobLogos } from './job-logos'

const hcmc = 'Hồ Chí Minh'
beforeEach(() => { h.fail = false; h.aliases = { ila: 'ila-vietnam', sedbergh: 'sedbergh-vietnam', 'canadian international school': 'no-such-logo' } })

describe('employer logos', () => {
  it('reads the ways a board writes one school, each matched exactly', () => {
    expect(employerNames('Sedbergh Vietnam (SSV)')).toContain('Sedbergh Vietnam')
    expect(employerNames('CIS - The Canadian International School Vietnam')).toContain('The Canadian International School Vietnam')
    expect(employerNames('Vus - The English Center')).toEqual(['Vus - The English Center'])
  })
  it('gives a known HCMC employer its reviewed logo, and nobody else one', async () => {
    const out = await jobLogos([
      { employer: 'ILA Vietnam', city: hcmc }, { employer: 'ILA Vietnam', city: 'Hà Nội' }, { employer: 'VILA English', city: hcmc },
      { employer: 'International School', city: hcmc }, { employer: 'CIS - The Canadian International School Vietnam', city: hcmc },
    ])
    expect(Object.keys(out)).toEqual([`ILA Vietnam|${hcmc}`])
    expect(out[`ILA Vietnam|${hcmc}`]).toMatch(/^ila-vietnam\.webp\?v=[0-9a-f]+$/)
  })
  it('costs the logos only when the names cannot be read', async () => {
    h.fail = true
    expect(await jobLogos([{ employer: 'ILA Vietnam', city: hcmc }])).toEqual({})
  })
})
