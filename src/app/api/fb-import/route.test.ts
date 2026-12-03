import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ job: vi.fn(), drafts: vi.fn(), imported: vi.fn() }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/api/handler', () => ({ route: (_o: unknown, fn: (c: { userId: string }) => Promise<Response>) => () => fn({ userId: 'p1' }) }))
vi.mock('@/lib/db', () => ({ db: { facebookImportJob: { findFirst: h.job }, facebookImportItem: { findMany: h.drafts }, seller: { findUnique: async () => null } } }))
vi.mock('@/lib/auth/facebook-connect', () => ({ facebookConnectionState: async () => ({ connected: true }) }))
vi.mock('@/lib/admin', () => ({ getVerifiedPhone: async () => null }))
vi.mock('@/lib/log', () => ({ logError: vi.fn() }))
vi.mock('@/lib/fb-import/available', () => ({ fbImportOn: async () => true }))
vi.mock('@/lib/fb-import/known', () => ({ listingsFromFacebook: h.imported }))
const { GET } = await import('./route')
const read = async () => (await (GET as unknown as () => Promise<Response>)()).json()

const at = (m: number) => new Date(Date.UTC(2026, 11, 3, 8, m))
const row = (id: string, fbItemId: string, over: object = {}) => ({ id, jobId: 'j2', fbItemId, status: 'draft', raw: { title: fbItemId, photos: [] }, title: fbItemId, description: '', titleVi: null, descriptionVi: null, price: 1, createdAt: at(11), ...over })
const job = (items: object[]) => ({ id: 'j2', status: 'ready', createdAt: at(10), items })
const on = (fbItemId: string, status = 'active') => ({ fbItemId, id: `L${fbItemId}`, title: `T${fbItemId}`, titleVi: null, status })
beforeEach(() => { vi.clearAllMocks(); h.drafts.mockResolvedValue([]); h.imported.mockResolvedValue([]) })

describe('GET /api/fb-import', () => {
  it('⛔ what is already on eno.vn is never a draft, from this import or an older one; it is listed apart', async () => {
    h.job.mockResolvedValue(job([row('a', '1'), row('b', '2')]))
    h.drafts.mockResolvedValue([row('a', '1'), row('b', '2'), row('c', '3', { jobId: 'j1' })])
    h.imported.mockResolvedValue([on('1'), on('3', 'hidden')])
    const d = await read()
    expect(d.job.items.map((i: { id: string }) => i.id)).toEqual(['b'])
    expect(d.already).toEqual([{ id: 'L1', title: 'T1', titleVi: null }, { id: 'L3', title: 'T3', titleVi: null }])
    expect(d).toMatchObject({ alreadyCount: 2, known: 2 })
  })
  it('one eno took down is left out of both', async () => {
    h.job.mockResolvedValue(job([row('a', '1')]))
    h.imported.mockResolvedValue([on('1', 'removed')])
    expect(await read()).toMatchObject({ already: [], alreadyCount: 0, known: 1, job: { items: [] } })
  })
  it('new listings first, then drafts kept from before', async () => {
    h.job.mockResolvedValue(job([row('kept', '1', { createdAt: at(1) }), row('new', '2')]))
    h.drafts.mockResolvedValue([row('older', '3', { jobId: 'j1', createdAt: at(2) })])
    expect((await read()).job.items.map((i: { id: string }) => i.id)).toEqual(['new', 'kept', 'older'])
  })
  it('copies left by imports before this rule: one per Facebook listing, the newest', async () => {
    h.job.mockResolvedValue(job([]))
    h.drafts.mockResolvedValue([row('newer', '1', { jobId: 'j1' }), row('oldest', '1', { jobId: 'j0' })])
    expect((await read()).job.items.map((i: { id: string }) => i.id)).toEqual(['newer'])
  })
  it('a published one keeps its row, so the import still had something', async () => {
    h.job.mockResolvedValue(job([row('a', '1', { status: 'published' })]))
    h.imported.mockResolvedValue([on('1')])
    expect((await read()).job.items).toHaveLength(1)
  })
  it('a failed lookup costs the list, never the drafts', async () => {
    h.job.mockResolvedValue(job([row('a', '1')]))
    h.imported.mockRejectedValue(new Error('db'))
    expect(await read()).toMatchObject({ already: [], known: null, job: { items: [{ id: 'a' }] } })
  })
  it('no import yet', async () => { h.job.mockResolvedValue(null); expect(await read()).toMatchObject({ job: null, already: [], known: 0 }) })
})
