// @vitest-environment jsdom
/** A link's own brand and model survive the rail's answer; only a pick carried into another scope is healed (A01, 2026-12-15). */
import { cleanup, render, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en, t: (en: string) => en }) }))
vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })

import { BrandRail } from './brand-rail'

const brand = (slug: string) => ({ slug, name: slug, count: 3, iconPath: null })
const answers = (brands: string[], models: string[] = []) => vi.stubGlobal('fetch', vi.fn(async (u: string) => ({
  ok: true, json: async () => (/\/models\?/.test(u) ? { models: models.map((model) => ({ model, count: 1 })) } : { brands: brands.map(brand) }),
})))
const pickBrand = vi.fn(); const pickModel = vi.fn()
const rail = (p: Partial<React.ComponentProps<typeof BrandRail>>) => (
  <BrandRail category="electronics" subcategory="phones-tablets" activeBrand="all" activeModel="all" activeLine="" onPickBrand={pickBrand} onPickModel={pickModel} onPickLine={() => {}} {...p} />
)
const settled = async () => { await waitFor(() => expect(document.querySelector('[data-brand]')).not.toBeNull()); await new Promise((r) => setTimeout(r, 30)) }
afterEach(() => { cleanup(); pickBrand.mockClear(); pickModel.mockClear() })

describe('the brand and model a link names', () => {
  it('⛔ stay when the rail does not list them', async () => {
    answers(['samsung', 'apple'])
    render(rail({ activeBrand: 'nokia', activeModel: '9210' }))
    await settled()
    expect(pickBrand).not.toHaveBeenCalled()
    expect(pickModel).not.toHaveBeenCalled()
  })
  it('⛔ stay when Back brings them in with their own scope', async () => {
    answers(['samsung', 'apple'])
    const v = render(rail({ category: 'vehicles', subcategory: 'all' }))
    await settled()
    v.rerender(rail({ activeBrand: 'nokia', activeModel: '9210' }))
    await settled()
    expect(pickBrand).not.toHaveBeenCalled()
    expect(pickModel).not.toHaveBeenCalled()
  })
})

describe('a pick carried into a scope that lacks it', () => {
  it('is cleared, as before', async () => {
    answers(['samsung', 'apple'])
    const v = render(rail({ activeBrand: 'samsung' }))
    await settled()
    answers(['honda', 'yamaha'])
    v.rerender(rail({ category: 'vehicles', subcategory: 'all', activeBrand: 'samsung' }))
    await waitFor(() => expect(pickBrand).toHaveBeenCalledWith('all'))
  })
  it('stays when the list was cut at its limit and so proves nothing', async () => {
    answers(['samsung'])
    const v = render(rail({ activeBrand: 'samsung' }))
    await settled()
    answers(Array.from({ length: 40 }, (_, i) => `brand-${i}`))
    v.rerender(rail({ category: 'vehicles', subcategory: 'all', activeBrand: 'samsung' }))
    await settled()
    expect(pickBrand).not.toHaveBeenCalled()
  })
})
