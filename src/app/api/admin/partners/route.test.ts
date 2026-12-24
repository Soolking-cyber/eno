import { NextRequest } from 'next/server'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// ── /api/admin/partners — Admin › Partners' badge count and status moves ─────────────────────────────────────────────

const h = vi.hoisted(() => ({ admin: 'admin@eno.vn' as string | null, counter: 'admin@eno.vn' as string | null, count: vi.fn(), updateMany: vi.fn() }))
vi.mock('@/lib/admin', () => ({ getAdmin: async () => h.admin, getAdminForCount: async () => h.counter }))
vi.mock('@/lib/db', () => ({ db: { feedback: { count: h.count, updateMany: h.updateMany } } }))

import { GET, PATCH } from './route'

const patch = (body: unknown) => PATCH(new NextRequest('https://eno.vn/api/admin/partners', {
  method: 'PATCH', headers: { 'content-type': 'application/json' }, body: typeof body === 'string' ? body : JSON.stringify(body),
}))

beforeEach(() => {
  h.admin = h.counter = 'admin@eno.vn'
  h.count.mockReset().mockResolvedValue(3)
  h.updateMany.mockReset().mockResolvedValue({ count: 1 })
})

describe('GET /api/admin/partners', () => {
  it('counts New business leads only, never cached', async () => {
    const res = await GET()
    expect(await res.json()).toEqual({ newLeads: 3 })
    expect(h.count).toHaveBeenCalledWith({ where: { kind: 'business', status: 'open' } })
    expect(res.headers.get('cache-control')).toContain('no-store')
  })

  it('refuses anyone who is not an admin', async () => {
    h.counter = null
    expect((await GET()).status).toBe(403)
    expect(h.count).not.toHaveBeenCalled()
  })
})

describe('PATCH /api/admin/partners', () => {
  it('⛔ the counter’s token gate opens no change: a move still asks getAdmin()', async () => {
    h.admin = null
    expect((await patch({ id: 'c1', status: 'contacted' })).status).toBe(403)
    expect(h.updateMany).not.toHaveBeenCalled()
  })
  it('moves a business row, and only a business row', async () => {
    const res = await patch({ id: 'c1', status: 'contacted' })
    expect(res.status).toBe(200)
    expect(h.updateMany).toHaveBeenCalledWith({ where: { id: 'c1', kind: 'business' }, data: { status: 'contacted' } })
  })

  it('404 when no business row has that id (a Feedback row is not touched)', async () => {
    h.updateMany.mockResolvedValue({ count: 0 })
    expect((await patch({ id: 'feedback-row', status: 'imported' })).status).toBe(404)
  })

  it('refuses an unknown status, a missing id and a broken body', async () => {
    expect((await patch({ id: 'c1', status: 'resolved' })).status).toBe(400)
    expect((await patch({ status: 'open' })).status).toBe(400)
    expect((await patch('{')).status).toBe(400)
    expect(h.updateMany).not.toHaveBeenCalled()
  })

  it('refuses anyone who is not an admin before reading the body', async () => {
    h.admin = null
    expect((await patch({ id: 'c1', status: 'open' })).status).toBe(403)
    expect(h.updateMany).not.toHaveBeenCalled()
  })
})
