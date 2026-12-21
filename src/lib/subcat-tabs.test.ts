import { describe, expect, it } from 'vitest'
import { SUBCAT_TAB_MIN, SUBCAT_TABS_MAX, subcatTabs } from './subcat-tabs'
import { subcategoriesFor } from './taxonomy'

// The live Electronics counts of 2026-12-21 (GET /api/listings?category=electronics facets).
const ELECTRONICS = {
  'phones-tablets': 1485, 'laptops-pcs': 314, 'tv-monitors': 97, audio: 159, cameras: 45, gaming: 3, 'phone-cases': 27,
  'screen-protectors': 6, 'keyboards-mice': 17, 'cables-chargers': 67, 'power-banks': 14, accessories: 24, smartwatch: 513,
  storage: 3, networking: 1, printers: 1, 'security-cameras': 10,
}

describe('subcatTabs', () => {
  it('takes the fullest subcategories first, at most SUBCAT_TABS_MAX', () => {
    const tabs = subcatTabs('electronics', ELECTRONICS)
    expect(tabs.map((t) => t.slug)).toEqual(['phones-tablets', 'smartwatch', 'laptops-pcs', 'audio', 'tv-monitors', 'cables-chargers'])
    expect(tabs).toHaveLength(SUBCAT_TABS_MAX)
  })

  it('carries both names from the taxonomy', () => {
    const [first] = subcatTabs('electronics', ELECTRONICS)
    const def = subcategoriesFor('electronics').find((s) => s.slug === 'phones-tablets')!
    expect(first).toEqual({ slug: 'phones-tablets', name: def.name, nameVi: def.nameVi })
  })

  it('leaves out a subcategory under SUBCAT_TAB_MIN', () => {
    const tabs = subcatTabs('electronics', { 'phones-tablets': 40, 'laptops-pcs': SUBCAT_TAB_MIN, audio: SUBCAT_TAB_MIN - 1 })
    expect(tabs.map((t) => t.slug)).toEqual(['phones-tablets', 'laptops-pcs'])
  })

  it('breaks a tie in the taxonomy order', () => {
    const order = subcategoriesFor('electronics').map((s) => s.slug)
    const [a, b] = [order[3], order[1]]
    expect(subcatTabs('electronics', { [a]: 9, [b]: 9 }).map((t) => t.slug)).toEqual([order[1], order[3]])
  })

  it('draws no tabs when fewer than two qualify', () => {
    expect(subcatTabs('electronics', { 'phones-tablets': 900 })).toEqual([])
    expect(subcatTabs('electronics', {})).toEqual([])
  })

  it('ignores slugs the category does not list', () => {
    expect(subcatTabs('electronics', { 'phones-tablets': 50, 'no-such-shelf': 50 })).toEqual([])
  })

  it('never offers a subcategory withheld from posting', () => {
    const tabs = subcatTabs('tickets-travel', Object.fromEntries(subcategoriesFor('tickets-travel').map((s) => [s.slug, 100])))
    expect(tabs.map((t) => t.slug)).not.toContain('visa-runs')
  })
})
