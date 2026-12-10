// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render, waitFor } from '@testing-library/react'

/**
 * The post form's "exact spot" map (2026-12-10) with a stand-in Leaflet, so where the VIEW goes can be read: with a place and
 * no pin it opens on the place; a pin placed while that search is out is never pulled away from (Opus gate).
 */
const leaf = vi.hoisted(() => ({ views: [] as unknown[][] }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
vi.mock('./area-filter', async (orig) => ({ ...(await orig<typeof import('./area-filter')>()), AreaFilter: () => null }))
vi.mock('@/lib/leaflet-loader', () => ({
  loadLeaflet: (cb: () => void) => {
    const mk = { addTo: () => mk, on: () => {}, getLatLng: () => ({ lat: 0, lng: 0 }), setLatLng: () => {}, remove: () => {} }
    const m = { setView: (...a: unknown[]) => { leaf.views.push(a); return m }, on: () => {}, remove: () => {}, getZoom: () => 11 }
    ;(window as unknown as { L: unknown }).L = { map: () => m, tileLayer: () => ({ addTo: () => {} }), marker: () => mk, Browser: { retina: false } }
    cb()
  },
}))
const { ImportLocationPicker } = await import('./import-location-picker')
afterEach(() => { cleanup(); vi.unstubAllGlobals(); leaf.views = []; delete (window as unknown as { L?: unknown }).L })

const DN = { code: '48', name: 'Đà Nẵng', nameEn: 'Da Nang' }
const PLACE = { province: DN, ward: { code: '20410', name: 'Hội An', nameEn: 'Hoi An' } }
const HOI_AN: [number, number] = [15.87, 108.33]

describe('the exact-spot map\'s view', () => {
  it('a place and no pin: the map goes to the place, at ward zoom, and no pin is set', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ results: [{ label: 'Hội An', lat: HOI_AN[0], lng: HOI_AN[1] }] }))))
    const onChange = vi.fn()
    render(<ImportLocationPicker value={{ ...PLACE, lat: null, lng: null }} onChange={onChange} pinFromWard={false} />)
    await waitFor(() => expect(leaf.views).toContainEqual([HOI_AN, 14]))
    expect(onChange).not.toHaveBeenCalled()
  })

  it('⛔ a pin placed while that search is out: the late answer never moves the map off the pin', async () => {
    let release: () => void = () => {}
    const gate = new Promise<void>((r) => { release = r })
    vi.stubGlobal('fetch', vi.fn(async () => { await gate; return new Response(JSON.stringify({ results: [{ label: 'Hội An', lat: HOI_AN[0], lng: HOI_AN[1] }] })) }))
    const { rerender } = render(<ImportLocationPicker value={{ ...PLACE, lat: null, lng: null }} onChange={vi.fn()} pinFromWard={false} />)
    rerender(<ImportLocationPicker value={{ ...PLACE, lat: 15.88, lng: 108.32 }} onChange={vi.fn()} pinFromWard={false} />)
    await act(async () => { release(); await new Promise((r) => setTimeout(r, 30)) })
    expect(leaf.views).not.toContainEqual([HOI_AN, 14])
    expect(leaf.views.at(-1)?.[0]).toEqual([15.88, 108.32])
  })
})
