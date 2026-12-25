// @vitest-environment jsdom
/** The saved trip page (owner, 2026-12-25): no paid arranging is offered; a request already made stays visible and can be withdrawn. */
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'

const refresh = vi.fn()
const router = { push: vi.fn(), replace: vi.fn(), refresh }
const user = { id: 'u1' }
vi.mock('next/navigation', () => ({ useRouter: () => router }))
vi.mock('next/link', () => ({ default: ({ children, ...p }: React.ComponentProps<'a'>) => <a {...p}>{children}</a> }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => ({ user, loading: false }) }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en, t: (k: string) => k }), useTr: (s: string) => s, Tr: ({ text }: { text?: string }) => <>{text}</> }))
vi.mock('@/context/currency-context', () => ({ useDualMoney: () => (n: number) => String(n) }))
vi.mock('@/components/itinerary/trip-map', () => ({ TripMap: () => null, TripMapDrawer: () => null }))
vi.mock('@/components/itinerary/trip-day-list', () => ({ TripDayList: () => null }))
vi.mock('./stop-refine-dialog', () => ({ StopRefineDialog: () => null }))
vi.mock('./stay-refine-dialog', () => ({ StayRefineDialog: () => null }))

const { TripDetailClient } = await import('./trip-detail-client')
const day = { id: 'd1', dayNumber: 1, area: 'Old Quarter', areaVi: null, title: 'Arrive', titleVi: null, morning: 'm', morningVi: null, afternoon: 'a', afternoonVi: null, evening: 'e', eveningVi: null, stops: [] }
const trip = { id: 't1', title: 'Hanoi weekend', destination: 'hanoi', days: 2, budget: 'mid', estimatedBudget: 100, interests: [], dayPlans: [day], stays: [], createdAt: '2026-12-01', updatedAt: '2026-12-01' }
const stop = { id: 's1', position: 0, place: 'Old Quarter', name: 'Lake', time: null, details: null, lat: 21.03, lng: 105.85, travelMinutes: null, estimatedCostVnd: null, bookingAdvice: null }
const stay = { id: 'h1', name: 'Hotel', nameVi: null, area: 'Old Quarter', areaVi: null, note: 'n', noteVi: null, estimatedNightly: 1 }
const mapped = { ...trip, dayPlans: [{ ...day, stops: [stop] }], stays: [stay] }
let served: unknown = trip
const calls: [string, RequestInit | undefined][] = []

beforeEach(() => {
  served = trip; calls.length = 0; refresh.mockClear()
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => { calls.push([String(url), init]); return new Response(JSON.stringify({ itineraries: [served] }), { status: 200 }) }))
})
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('the saved trip page', () => {
  it('⛔ no request: the trip, and no offer, fee or request button', async () => {
    render(<TripDetailClient id="t1" openCase={null} />)
    await screen.findByText('Hanoi weekend')
    expect(document.body.textContent).not.toMatch(/10%|arrange|trip desk/i)
    expect(screen.queryByRole('button', { name: /assistance/i })).toBeNull()
  })

  it('the page with a map: the same, and the hotel note names the chat only beside an open request', async () => {
    served = mapped
    const { unmount } = render(<TripDetailClient id="t1" openCase={null} />)
    await screen.findByText('Swapping a hotel updates your plan. It does not book a room.')
    expect(document.body.textContent).not.toMatch(/10%|arrange|trip desk/i)
    unmount()
    render(<TripDetailClient id="t1" openCase={{ requestId: 'r1', status: 'requested' }} />)
    await screen.findByText(/Ask in the chat when you want it booked/)
    expect(screen.getByText(/Your request is with our trip desk/)).toBeTruthy()
  })

  it('an open request is still shown, without the fee, and can be withdrawn', async () => {
    const { rerender } = render(<TripDetailClient id="t1" openCase={{ requestId: 'r1', status: 'requested' }} />)
    await screen.findByText(/Your request is with our trip desk/)
    expect(document.body.textContent).not.toMatch(/10%/)
    fireEvent.click(screen.getByRole('button', { name: 'Withdraw request' }))
    await screen.findByText('Request withdrawn.')
    expect(calls.at(-1)).toEqual(['/api/trips/assistance/r1', expect.objectContaining({ method: 'POST', body: '{"action":"cancel"}' })])
    expect(refresh).toHaveBeenCalled()
    rerender(<TripDetailClient id="t1" openCase={null} />) // what the refresh brings
    expect(screen.getByText('Request withdrawn.')).toBeTruthy()
  })
})
