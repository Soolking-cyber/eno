import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({
  jobs: { findMany: vi.fn(), findUnique: vi.fn(), create: vi.fn(), updateMany: vi.fn(), update: vi.fn(), deleteMany: vi.fn() },
  items: { count: vi.fn(), createMany: vi.fn(), updateMany: vi.fn(), findMany: vi.fn() },
  imported: vi.fn(),
  queryRaw: vi.fn(),
}))
vi.mock('server-only', () => ({}))
vi.mock('@/generated/prisma/client', () => ({ Prisma: { sql: (s: TemplateStringsArray, ...v: unknown[]) => ({ s, v }) } }))
vi.mock('@/lib/db', () => ({ db: { facebookImportJob: h.jobs, facebookImportItem: h.items, $queryRaw: h.queryRaw } }))

vi.mock('./known', () => ({ listingsFromFacebook: h.imported }))
vi.mock('@/lib/log', () => ({ logError: vi.fn() }))

const { addReportedItems, claimImportJob, createImportJob, endImportJob, sweepImportJobs } = await import('./jobs')

const item = { fbItemId: '12345678', title: 'A', description: null, priceAmount: '5000.00', currency: 'VND', location: null, condition: null, photos: [] }
beforeEach(() => { vi.clearAllMocks(); h.jobs.updateMany.mockResolvedValue({ count: 1 }); h.items.updateMany.mockResolvedValue({ count: 0 }); h.jobs.deleteMany.mockResolvedValue({ count: 0 }); h.jobs.findUnique.mockResolvedValue({ profileId: 'p', items: [] }); h.items.findMany.mockResolvedValue([]); h.imported.mockResolvedValue([]) })

describe('createImportJob', () => {
  it('queues a first import', async () => {
    h.jobs.findMany.mockResolvedValue([]); h.jobs.create.mockResolvedValue({ id: 'j1' })
    expect(await createImportJob('p', 'An', ['sha'])).toEqual({ ok: true, id: 'j1' })
  })
  it('one at a time', async () => {
    h.jobs.findMany.mockResolvedValue([{ status: 'reading' }])
    expect(await createImportJob('p', 'An', ['sha'])).toEqual({ ok: false, reason: 'active' })
    expect(h.jobs.create).not.toHaveBeenCalled()
  })
  it('no daily cap for now (owner, 2026-11-06): finished and failed tries never stop the next one', async () => {
    h.jobs.findMany.mockResolvedValue([{ status: 'ready' }, { status: 'not_found' }, { status: 'failed' }, { status: 'unavailable' }])
    expect(await createImportJob('p', 'An', ['sha'])).toEqual({ ok: true, id: 'j1' })
  })
})

describe('the lease', () => {
  it('a claim fails jobs out of attempts and re-queues expired ones BEFORE taking one', async () => {
    h.queryRaw.mockResolvedValue([{ id: 'j1', profileId: 'p', fbName: 'An', pictureShas: ['sha'] }])
    const c = await claimImportJob(new Date('2026-11-04T10:00:00Z'))
    expect(c).toMatchObject({ jobId: 'j1', name: 'An', pictureShas: ['sha'], maxItems: 100 })
    expect(c!.leaseId).toMatch(/^[0-9a-f-]{36}$/)
    // Listings already read go on to sorting; a job with none has failed.
    expect(h.jobs.updateMany.mock.calls[0][0]).toMatchObject({ where: { items: { some: {} } }, data: { status: 'sorting' } })
    expect(h.jobs.updateMany.mock.calls[1][0].data.status).toBe('failed')
    expect(h.jobs.updateMany.mock.calls[2][0].data.status).toBe('queued')
  })
  it('no work: null', async () => { h.queryRaw.mockResolvedValue([]); expect(await claimImportJob()).toBeNull() })
  it('a lost lease writes nothing: a computer waking from sleep can’t report into a job it lost', async () => {
    h.jobs.updateMany.mockResolvedValue({ count: 0 })
    expect(await addReportedItems('j1', 'old', [item])).toBe(false)
    expect(h.items.createMany).not.toHaveBeenCalled()
    expect(await endImportJob('j1', 'old', 'finished')).toBe(false)
    expect(h.jobs.update).not.toHaveBeenCalled()
  })
  it.each(['error', 'unavailable'] as const)('stopped part way (%s): what was already read still gets sorted for the seller', async (end) => {
    h.jobs.updateMany.mockResolvedValue({ count: 1 })
    h.items.count.mockResolvedValue(3)
    await endImportJob('j1', 'l', end)
    expect(h.jobs.update).toHaveBeenLastCalledWith(expect.objectContaining({ data: expect.objectContaining({ status: 'sorting' }) }))
    h.items.count.mockResolvedValue(0)
    await endImportJob('j1', 'l', end)
    expect(h.jobs.update).toHaveBeenLastCalledWith(expect.objectContaining({ data: expect.objectContaining({ status: end === 'error' ? 'failed' : 'unavailable' }) }))
  })
  it('a held lease stores items, replay-safe, with the VND price', async () => {
    expect(await addReportedItems('j1', 'l', [item])).toBe(true)
    const arg = h.items.createMany.mock.calls[0][0]
    expect(arg.skipDuplicates).toBe(true)
    expect(arg.data[0]).toMatchObject({ jobId: 'j1', fbItemId: '12345678', price: 5000, district: null, city: null })
  })
  it('stops at 100 items across batches', async () => {
    h.jobs.findUnique.mockResolvedValue({ profileId: 'p', items: Array.from({ length: 100 }, (_, n) => ({ fbItemId: `x${n}` })) })
    expect(await addReportedItems('j1', 'l', [item])).toBe(true)
    expect(h.items.createMany).not.toHaveBeenCalled()
  })
  it.each([['finished', 'sorting'], ['not_found', 'not_found'], ['unavailable', 'unavailable'], ['error', 'failed']] as const)('%s → %s, and clears the lease', async (end, status) => {
    h.items.count.mockResolvedValue(0)
    expect(await endImportJob('j1', 'l', end)).toBe(true)
    expect(h.jobs.update).toHaveBeenCalledWith({ where: { id: 'j1' }, data: { status, leaseId: null, leaseUntil: null } })
  })
})

// Owner, 2026-12-03: "if i have 1 imported added more on fb and import again why it doesnt show already imported ones and just focus on new listings".
describe('importing again', () => {
  const old = { id: 'd1', fbItemId: '12345678', raw: item, price: 5000, reason: null }
  it('the job carries what is already on eno.vn, so its pages are not opened again', async () => {
    h.queryRaw.mockResolvedValue([{ id: 'j1', profileId: 'p', fbName: 'An', pictureShas: [] }])
    h.imported.mockResolvedValue([{ fbItemId: '111' }, { fbItemId: '222' }])
    expect((await claimImportJob())!.known).toEqual(['111', '222'])
    expect(h.imported).toHaveBeenCalledWith('p')
  })
  it('a failed lookup still gives the job out: the report drops them anyway', async () => {
    h.queryRaw.mockResolvedValue([{ id: 'j1', profileId: 'p', fbName: 'An', pictureShas: [] }])
    h.imported.mockRejectedValue(new Error('db'))
    expect(await claimImportJob()).toMatchObject({ jobId: 'j1', known: [] })
  })
  it('⛔ a listing already on eno.vn is not offered again, whatever the worker read', async () => {
    h.imported.mockResolvedValue([{ fbItemId: '12345678' }])
    expect(await addReportedItems('j1', 'l', [item, { ...item, fbItemId: '99999999' }])).toBe(true)
    expect(h.items.createMany.mock.calls[0][0].data.map((d: { fbItemId: string }) => d.fbItemId)).toEqual(['99999999'])
  })
  it('⛔ a draft still waiting is kept: moved into this import with fresh photos, none of its words written, no second copy', async () => {
    h.items.findMany.mockResolvedValue([old, { ...old, id: 'd0' }])
    h.items.updateMany.mockResolvedValue({ count: 1 })
    const again = { ...item, photos: ['https://scontent.fbcdn.net/new.jpg'] }
    expect(await addReportedItems('j2', 'l', [again])).toBe(true)
    expect(h.items.findMany.mock.calls[0][0].where).toMatchObject({ status: { in: ['draft', 'publishing'] }, jobId: { not: 'j2' }, job: { profileId: 'p' } })
    expect(h.items.updateMany).toHaveBeenCalledTimes(1)
    expect(h.items.updateMany).toHaveBeenCalledWith({ where: { id: 'd1', status: 'draft' }, data: { jobId: 'j2', raw: again } })
    expect(h.items.createMany).not.toHaveBeenCalled()
  })
  it('a draft whose photos had expired is publishable again', async () => {
    h.items.findMany.mockResolvedValue([{ ...old, reason: 'photos_expired' }])
    h.items.updateMany.mockResolvedValue({ count: 1 })
    await addReportedItems('j2', 'l', [item])
    expect(h.items.updateMany.mock.calls[0][0].data.reason).toBeNull()
  })
  it('a price cut on Facebook reaches the kept draft, only over the price that was read', async () => {
    h.items.findMany.mockResolvedValue([old])
    h.items.updateMany.mockResolvedValue({ count: 1 })
    await addReportedItems('j2', 'l', [{ ...item, priceAmount: '4000.00' }])
    expect(h.items.updateMany).toHaveBeenCalledTimes(1)
    expect(h.items.updateMany.mock.calls[0][0]).toMatchObject({ where: { id: 'd1', status: 'draft', price: 5000 }, data: { jobId: 'j2', price: 4000 } })
  })
  it('⛔ typed by the seller while the import ran: the draft is kept, with their price', async () => {
    h.items.findMany.mockResolvedValue([old])
    h.items.updateMany.mockResolvedValueOnce({ count: 0 }).mockResolvedValueOnce({ count: 1 })
    await addReportedItems('j2', 'l', [{ ...item, priceAmount: '4000.00' }])
    expect(h.items.updateMany.mock.calls[1][0].where).toEqual({ id: 'd1', status: 'draft' })
    expect(h.items.updateMany.mock.calls[1][0].data).not.toHaveProperty('price')
  })
  it('an older copy already moved here: skipped, the rest still go in', async () => {
    h.items.findMany.mockResolvedValue([old])
    h.items.updateMany.mockRejectedValueOnce(Object.assign(new Error('unique'), { code: 'P2002' }))
    expect(await addReportedItems('j2', 'l', [item, { ...item, fbItemId: '99999999' }])).toBe(true)
    expect(h.items.createMany.mock.calls[0][0].data).toHaveLength(1)
  })
  it('⛔ a price the seller typed stays theirs', async () => {
    h.items.findMany.mockResolvedValue([{ ...old, price: 7000 }])
    h.items.updateMany.mockResolvedValue({ count: 1 })
    await addReportedItems('j2', 'l', [{ ...item, priceAmount: '4000.00' }])
    expect(h.items.updateMany).toHaveBeenCalledTimes(1)
    expect(h.items.updateMany.mock.calls[0][0].data).not.toHaveProperty('price')
  })
  it('published or removed by the seller meanwhile: left alone, and no copy made', async () => {
    h.items.findMany.mockResolvedValue([old])
    h.items.updateMany.mockResolvedValue({ count: 0 })
    expect(await addReportedItems('j2', 'l', [{ ...item, priceAmount: '4000.00' }])).toBe(true)
    for (const [c] of h.items.updateMany.mock.calls) expect(c.where).toMatchObject({ id: 'd1', status: 'draft' })
    expect(h.items.createMany).not.toHaveBeenCalled()
  })
  it('the same report twice: what this import already holds is neither moved nor added again', async () => {
    h.jobs.findUnique.mockResolvedValue({ profileId: 'p', items: [{ fbItemId: '12345678' }] })
    expect(await addReportedItems('j1', 'l', [item])).toBe(true)
    expect(h.items.findMany).not.toHaveBeenCalled()
    expect(h.items.createMany).not.toHaveBeenCalled()
  })
})

describe('sweepImportJobs', () => {
  it('a worker gone for a day: the seller stops reading "Reading…", and a live lease is left alone', async () => {
    h.jobs.updateMany.mockResolvedValue({ count: 0 })
    h.jobs.deleteMany.mockResolvedValue({ count: 0 })
    h.items.updateMany.mockResolvedValue({ count: 0 })
    const now = new Date('2026-11-05T12:00:00Z')
    await sweepImportJobs(now)
    const lost = h.jobs.updateMany.mock.calls.map((c) => c[0]).find((c) => c.where.status === 'reading')
    expect(lost.data.status).toBe('unavailable')
    expect(lost.where.leaseUntil.lt).toEqual(new Date('2026-11-04T12:00:00Z'))
  })
  it('a queued job that already holds listings is not closed as unread: only one with none is', async () => {
    await sweepImportJobs(new Date('2026-11-10T00:00:00Z'))
    const closed = h.jobs.updateMany.mock.calls.map((c) => c[0]).filter((c) => c.where.status === 'queued' && c.data.status === 'unavailable')
    expect(closed).toHaveLength(1)
    expect(closed[0].where.items).toEqual({ none: {} })
  })
  it('closes a queue nobody read after a day, deletes after 7, frees a stuck publish', async () => {
    const now = new Date('2026-11-10T00:00:00Z')
    await sweepImportJobs(now)
    expect(h.jobs.updateMany.mock.calls[0][0]).toMatchObject({ where: { status: 'queued', createdAt: { lt: new Date('2026-11-09T00:00:00Z') } }, data: { status: 'unavailable' } })
    expect(h.jobs.deleteMany.mock.calls[0][0].where.createdAt.lt).toEqual(new Date('2026-11-03T00:00:00Z'))
    expect(h.items.updateMany.mock.calls[0][0].data).toEqual({ status: 'draft', publishingSince: null })
  })
})
