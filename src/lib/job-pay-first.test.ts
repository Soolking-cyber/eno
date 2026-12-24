import { beforeEach, describe, expect, it, vi } from 'vitest'

const { findMany, head } = vi.hoisted(() => ({ findMany: vi.fn(), head: vi.fn() }))
vi.mock('./db', () => ({ db: { listing: { findMany } } }))
vi.mock('./edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))
vi.mock('./feed-window', () => ({ diverseFeedHead: head }))
import { __resetPaidJobs, paidJobIds, paidJobsFirstHead, statesPay } from './job-pay-first'

const job = (o: Record<string, unknown> = {}) => ({ id: 'j', title: 'English teacher', price: 0, priceUnit: 'VND/month', attributes: null, affiliateUrl: 'https://x', ...o }) as Parameters<typeof statesPay>[0] & { id: string }
const said = (salaryText: string) => JSON.stringify({ salaryText })

beforeEach(() => { __resetPaidJobs(); findMany.mockReset(); head.mockReset() })

describe('statesPay: exactly the jobs whose card prints a pay', () => {
  it('a price, or a pay line the card can read', () => {
    expect(statesPay(job({ price: 40_000_000 }))).toBe(true)
    expect(statesPay(job({ attributes: said('1800 - 2000USD/month') }))).toBe(true)
  })
  it('never "Competitive", a line it cannot read, or an employer\'s own job at 0', () => {
    for (const t of ['Competitive', 'Thương lượng', 'Negotiation (from 2000$)']) expect(statesPay(job({ attributes: said(t) })), t).toBe(false)
    expect(statesPay(job({ affiliateUrl: null, attributes: said('1800 - 2000USD/month') }))).toBe(false)
    expect(statesPay(job({ attributes: '{' }))).toBe(false)
  })
})

describe('the order', () => {
  it('paid jobs are dealt first, the rest after them, and no job is in both', async () => {
    findMany.mockResolvedValue([job({ id: 'a', price: 1 }), job({ id: 'b' })])
    head.mockImplementation(async (w: { AND: [unknown, { id: { in?: string[] } }] }) => (w.AND[1].id.in ? [{ id: 'a' }] : [{ id: 'b' }]))
    expect(await paidJobsFirstHead({ status: 'active' }, [], { id: true }, {})).toEqual([{ id: 'a' }, { id: 'b' }])
    expect(head.mock.calls.map((c) => c[0].AND[1])).toEqual([{ id: { in: ['a'] } }, { id: { notIn: ['a'] } }])
  })
  it('no paid job: the plain head', async () => {
    findMany.mockResolvedValue([job()])
    head.mockResolvedValue([{ id: 'j' }])
    await paidJobsFirstHead({ status: 'active' }, [], { id: true }, {})
    expect(head).toHaveBeenCalledTimes(1)
    expect(head.mock.calls[0][0]).toEqual({ status: 'active' })
  })
  it('the ids are read once a minute, and a failed read is not remembered', async () => {
    findMany.mockRejectedValueOnce(new Error('db down')).mockResolvedValue([])
    await expect(paidJobIds()).rejects.toThrow('db down')
    await paidJobIds(); await paidJobIds()
    expect(findMany).toHaveBeenCalledTimes(2)
  })
})
