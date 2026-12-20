import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// viewTripRequest — the itinerary behind a booking request: where a traveller will be, and when. Visible to the
// traveller and to the operator of the desk that answers the request, and to nobody else (security review
// 2026-10-22, item 31: the desk check used to be "runs A desk", not "runs THIS request's desk"). Missing and
// forbidden stay one answer.
// The two reads run on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md); who is signed in and which desk answers
// which request stay stand-ins.

const h = vi.hoisted(() => ({
  profile: { id: 'traveller' } as { id: string } | null,
  /** What the per-request desk gate answers for each request id (absent = null: not this desk's). */
  operatorFor: {} as Record<string, string>,
}))

vi.mock('@/lib/admin', () => ({ getCurrentProfile: async () => h.profile }))
vi.mock('@/lib/desk-operator', () => ({ tripDeskOperatorFor: async (id: string) => h.operatorFor[id] ?? null }))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())

const { viewTripRequest } = await import('./request-view')

const TRAVELLER = '00000000-0000-4000-8000-0000000000a1'
const SOMEONE = '00000000-0000-4000-8000-0000000000b2'
const DESK = '00000000-0000-4000-8000-0000000000c3'

const day = (itineraryId: string, dayNumber: number, area: string, vi: string | null = null) => ({
  itineraryId, dayNumber, area, areaVi: vi, title: `Day ${dayNumber} ${area}`, titleVi: vi && `Ngày ${dayNumber}`,
  morning: `m${dayNumber}`, morningVi: vi && `s${dayNumber}`, afternoon: `a${dayNumber}`, afternoonVi: null,
  evening: `e${dayNumber}`, eveningVi: vi && `t${dayNumber}`,
})

beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  await db7.profile.createMany({ data: [{ id: TRAVELLER }, { id: SOMEONE }, { id: DESK }] })
  await db7.itinerary.createMany({
    data: [
      { id: 'itin-1', profileId: TRAVELLER, title: 'Đà Nẵng, 5 days', destinationId: 'danang', days: 5, budgetId: 'mid', estimatedBudget: 12_000_000, currency: 'VND' },
      // Another trip of the same traveller and one of someone else: their days must never leak into case-1's plan.
      { id: 'itin-2', profileId: SOMEONE, title: 'Hà Nội, 3 days', destinationId: 'hanoi', days: 3, budgetId: 'low' },
      { id: 'itin-3', profileId: TRAVELLER, title: 'Nowhere', destinationId: 'atlantis', days: 2, budgetId: 'low', estimatedBudget: null },
    ],
  })
  // Written out of order: the plan is read by day number, never by insertion order or id.
  await db7.itineraryDay.createMany({
    data: [
      { id: 'd-c', ...day('itin-1', 3, 'Hội An', 'Hội An') },
      { id: 'd-a', ...day('itin-1', 1, 'My Khe') },
      { id: 'd-e', ...day('itin-1', 5, 'Sơn Trà', 'Sơn Trà') },
      { id: 'd-b', ...day('itin-1', 2, 'Bà Nà') },
      { id: 'd-d', ...day('itin-1', 4, 'Ngũ Hành Sơn') },
      { id: 'x-1', ...day('itin-2', 1, 'Hoàn Kiếm') },
      { id: 'x-2', ...day('itin-3', 1, 'Lost') },
    ],
  })
  await db7.tripAssistanceRequest.createMany({
    data: [
      { id: 'case-1', itineraryId: 'itin-1', profileId: TRAVELLER, status: 'requested' },
      { id: 'case-2', itineraryId: 'itin-2', profileId: SOMEONE, status: 'quoted' },
      { id: 'case-3', itineraryId: 'itin-3', profileId: TRAVELLER, status: 'requested' },
    ],
  })
}, 60_000)
afterAll(async () => (await pg8()).close())

beforeEach(() => {
  h.profile = { id: TRAVELLER }
  h.operatorFor = {}
})

describe('viewTripRequest', () => {
  it('shows the traveller their own trip', async () => {
    const r = await viewTripRequest({ requestId: 'case-1' })
    expect(r.ok && r.data.mine).toBe(true)
  })

  it('shows the operator of the desk that answers the request, with mine=false', async () => {
    h.profile = { id: DESK }
    h.operatorFor['case-2'] = 'info@giacmobayre.com'
    const r = await viewTripRequest({ requestId: 'case-2' })
    expect(r.ok).toBe(true)
    if (r.ok) {
      expect(r.data.mine).toBe(false)
      expect(r.data).toMatchObject({ requestId: 'case-2', status: 'quoted', itinerary: { title: 'Hà Nội, 3 days', days: 3 } })
    }
  })

  it('⛔ refuses a desk operator on another desk\'s request — and answers exactly as for a missing one', async () => {
    h.profile = { id: DESK }
    h.operatorFor['case-1'] = 'info@giacmobayre.com' // their desk answers case-1 only
    expect(await viewTripRequest({ requestId: 'case-2' })).toEqual({ ok: false, error: 'forbidden' })
    expect(await viewTripRequest({ requestId: 'no-such-case' })).toEqual({ ok: false, error: 'forbidden' })
  })

  it('refuses an ordinary signed-in stranger, and a signed-out reader before any lookup', async () => {
    h.profile = { id: SOMEONE }
    expect(await viewTripRequest({ requestId: 'case-1' })).toEqual({ ok: false, error: 'forbidden' })
    h.profile = null
    expect(await viewTripRequest({ requestId: 'case-1' })).toEqual({ ok: false, error: 'not_signed_in' })
  })

  it('returns THIS request\'s itinerary: its days in day order, the city\'s name and airports, nothing from another trip', async () => {
    const r = await viewTripRequest({ requestId: 'case-1' })
    if (!r.ok) throw new Error('expected ok')
    expect(r.data).toMatchObject({ requestId: 'case-1', status: 'requested', mine: true })
    const it = r.data.itinerary!
    expect(it).toMatchObject({ title: 'Đà Nẵng, 5 days', days: 5, estimatedBudget: 12_000_000, currency: 'VND' })
    expect(it.destination).not.toBe('danang') // the NAME, not the id
    expect(it.airports.length).toBeGreaterThan(0)
    expect(it.dayPlans.map((d) => d.dayNumber)).toEqual([1, 2, 3, 4, 5])
    expect(it.dayPlans.map((d) => d.area)).toEqual(['My Khe', 'Bà Nà', 'Hội An', 'Ngũ Hành Sơn', 'Sơn Trà'])
    expect(it.dayPlans[2]).toEqual({
      dayNumber: 3, area: 'Hội An', areaVi: 'Hội An', title: 'Day 3 Hội An', titleVi: 'Ngày 3',
      morning: 'm3', morningVi: 's3', afternoon: 'a3', afternoonVi: null, evening: 'e3', eveningVi: 't3',
    })
  })

  it('an unknown destination falls back to the raw id, no Vietnamese name and no airports; a null budget stays null', async () => {
    const r = await viewTripRequest({ requestId: 'case-3' })
    if (!r.ok) throw new Error('expected ok')
    expect(r.data.itinerary).toMatchObject({ destination: 'atlantis', destinationVi: null, airports: [], estimatedBudget: null })
    expect(r.data.itinerary!.dayPlans.map((d) => d.area)).toEqual(['Lost'])
  })

  it('Prisma 7 parity: the original two reads give the same request and the same itinerary', async () => {
    const { db7 } = await pg8()
    for (const requestId of ['case-1', 'case-3']) {
      const request = await db7.tripAssistanceRequest.findUnique({ where: { id: requestId }, select: { id: true, profileId: true, status: true, itineraryId: true } })
      const itinerary = await db7.itinerary.findUnique({
        where: { id: request!.itineraryId },
        select: {
          title: true, days: true, destinationId: true, estimatedBudget: true, currency: true,
          dayPlans: {
            orderBy: { dayNumber: 'asc' },
            select: {
              dayNumber: true, area: true, areaVi: true, title: true, titleVi: true,
              morning: true, morningVi: true, afternoon: true, afternoonVi: true, evening: true, eveningVi: true,
            },
          },
        },
      })
      const r = await viewTripRequest({ requestId })
      if (!r.ok) throw new Error('expected ok')
      expect(r.data.requestId).toBe(request!.id)
      expect(r.data.status).toBe(request!.status)
      const { destinationId, ...rest } = itinerary!
      expect(r.data.itinerary).toMatchObject(rest)
      expect(r.data.itinerary!.dayPlans).toEqual(itinerary!.dayPlans)
      if (destinationId === 'atlantis') expect(r.data.itinerary!.destination).toBe(destinationId)
    }
  })
})
