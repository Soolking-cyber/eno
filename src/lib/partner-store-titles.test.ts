import { describe, expect, it } from 'vitest'
import { fitsTitle, shopTitle } from './meta-description'
import { LICENCE_WHITELIST } from './licence-whitelist'
import { PARTNER_STORE_TITLES, partnerStoreTitle, storeTitle } from './partner-store-titles'

const CARBI = 'e888bf62-cf41-4e8c-9930-728f560baf66'
const HIMOTO = 'd1ae4a46-88c5-481b-99bc-62b5c082eee5'
const VIETKITE = 'b6b7b817-6af9-4d37-a762-cf54f6ec74e6'

describe('partner store titles (owner, 2026-12-17)', () => {
  it('every hand-written title fits a search result, with the site name, in both languages', () => {
    for (const [id, t] of Object.entries(PARTNER_STORE_TITLES)) {
      for (const lang of ['en', 'vi'] as const) {
        const title = partnerStoreTitle({ id, name: t.store, subcategories: [t.subcategories[0]] }, 'eno.vn', lang)!
        expect(fitsTitle(title), `${t.store} ${lang}: ${title}`).toBe(true)
        expect(title, `${t.store} ${lang}`).toMatch(/ \| eno\.vn$/)
        expect(title.startsWith(`${t.store} — `), `${t.store} ${lang}: the store's own name first`).toBe(true)
        expect(title.length, `${t.store} ${lang}: over 30 characters, so it says what the store is`).toBeGreaterThan(30)
      }
    }
  })

  it('says what the store sells', () => {
    expect(storeTitle({ id: CARBI, name: 'Carbi', subcategories: ['car-rental'] }, 'eno.vn', 'en')).toBe('Carbi — self-drive car rental in Ho Chi Minh City | eno.vn')
    expect(storeTitle({ id: HIMOTO, name: 'HIMOTO', subcategories: ['ebike-rental', 'motorbike-rental'] }, 'eno.vn', 'vi')).toBe('HIMOTO — thuê xe máy tại Hà Nội | eno.vn')
    expect(storeTitle({ id: 'cmwgyb5sl0001rjq4yuj9b2sq', name: 'ShopDunk', subcategories: ['audio', 'phones-tablets'] }, 'eno.vn', 'en')).toMatch(/^ShopDunk — iPhones/)
  })

  it('the e-visa title is VietKite\'s by the same seller id the licence whitelist trusts, never by handle', () => {
    expect(LICENCE_WHITELIST.some((w) => w.sellerId === VIETKITE)).toBe(true)
    expect(partnerStoreTitle({ id: VIETKITE, name: 'VietKite', subcategories: ['visa-legal'] }, 'eno.vn', 'en')).toMatch(/^VietKite — Vietnam e-visa/)
    // Another seller holding a "vietkite" handle is just another store.
    expect(partnerStoreTitle({ id: 'some-other-seller', name: 'VietKite', subcategories: ['visa-legal'] }, 'eno.vn', 'en')).toBeNull()
  })

  it('a store that no longer sells what its title says gets the ordinary title, never a stale claim', () => {
    // Carbi listing one apartment (rentals, but not car-rental) does not keep "self-drive car rental".
    expect(partnerStoreTitle({ id: CARBI, name: 'Carbi', subcategories: ['apartments'] }, 'eno.vn', 'en')).toBeNull()
    expect(partnerStoreTitle({ id: CARBI, name: 'Carbi', subcategories: [] }, 'eno.vn', 'en')).toBeNull()
    expect(partnerStoreTitle({ id: VIETKITE, name: 'VietKite', subcategories: ['legal-permits'] }, 'eno.vn', 'en')).toBeNull()
    // A title that names a product needs that product: ShopDunk's AirPods alone do not keep "iPhones", HIMOTO's e-bikes alone not "motorbike".
    expect(partnerStoreTitle({ id: 'cmwgyb5sl0001rjq4yuj9b2sq', name: 'ShopDunk', subcategories: ['audio', 'keyboards-mice'] }, 'eno.vn', 'en')).toBeNull()
    expect(partnerStoreTitle({ id: HIMOTO, name: 'HIMOTO', subcategories: ['ebike-rental'] }, 'eno.vn', 'en')).toBeNull()
    expect(storeTitle({ id: CARBI, name: 'Carbi', subcategories: [null, undefined] }, 'eno.vn', 'en')).toBe(shopTitle('Carbi', 'eno.vn', 'en'))

  })

  it('a partner that renames its store is titled by its new name', () => {
    expect(storeTitle({ id: CARBI, name: 'Carbi Rent', subcategories: ['car-rental'] }, 'eno.vn', 'en')).toBe('Carbi Rent — self-drive car rental, HCMC | eno.vn') // the longer name takes the shorter phrase that still fits
  })

  it('every other store keeps shopTitle, and no object key is mistaken for a store', () => {
    for (const id of ['cmzzzzzzzzzzzzzzzzzzzzzzz', 'constructor', 'toString', '__proto__']) {
      expect(storeTitle({ id, name: 'CellphoneS', subcategories: ['phones-tablets'] }, 'eno.vn', 'en')).toBe(shopTitle('CellphoneS', 'eno.vn', 'en'))
    }
  })
})
