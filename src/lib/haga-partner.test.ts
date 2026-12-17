import { describe, expect, it } from 'vitest'
import {
  HAGA, HAGA_EXTERNAL_PREFIX, SERVICE_GROUPS, groupHagaServices, hagaReadOn, hagaSellerRefusal, hagaServiceReadLine, hagaText, hagaUnitState,
  hagaUsedPriceBlock, iphoneRank, itemTerms, mapHagaServiceGroup, mapHagaServiceParts, mapHagaUsed, serviceDevice, serviceKind, serviceModel,
  type HagaPage, type HagaRecord,
} from './haga-partner'
import { ONE_PHOTO_IMPORT_PREFIXES, isOnePhotoImport } from './publish-guard'

const page = (over: Partial<HagaPage> = {}): HagaPage => ({
  title: 'iPhone 13 128GB Pre-Owned Likenew', sku: 'IP13', price: 11_700_000, stock: 1,
  intro: 'iPhone 13 in 99% condition. 6-month warranty at HAGA An Khanh.', image: '/UserFile/Products/a.jpg', gallery: [],
  crumbs: ['Products', 'Pre-owned Products', 'Pre-owned iPhone'],
  description: '# Key Specifications\n- A15 Bionic\n- 6.1-inch display\nCall 092.5435.688 or Zalo us\n# Why Choose HAGA?\nWe are the best.',
  ...over,
})
const used = (over: { vi?: Partial<HagaPage>; en?: Partial<HagaPage> } = {}): HagaRecord => ({
  slug: 'iphone-13-128gb-cu-dep.html', url: 'https://hagasmartech.com/iphone-13-128gb-cu-dep.html', kind: 'used', listName: 'x', listPrices: [11_700_000],
  vi: page({ title: 'iPhone 13 128GB Cũ Đẹp', intro: 'iPhone 13 đẹp 99%.', description: '# Cấu hình\n- A15\nTại sao chọn HAGA\nGọi 0925435688', ...over.vi }),
  en: page(over.en),
})
const svc = (slug: string, en: string, vi: string, price: number, crumb = 'Sửa chữa iPhone', image = `/UserFile/Products/${slug}.jpg`): HagaRecord => ({
  slug, url: `https://hagasmartech.com/${slug}`, kind: 'service', listName: vi, listPrices: [price],
  vi: page({ title: vi, price, crumbs: ['Sản phẩm', 'Dịch vụ sửa chữa', crumb], image, intro: 'Bảo hành 3 tháng\nThời gian hoàn thành: 2-3 ngày' }),
  en: page({ title: en, price, image, intro: 'Warranty: 3months\nEstimate time: 2-3 days' }),
})

describe('HAGA used devices', () => {
  it('one listing in both languages from HAGA\'s own pages: price, condition, aisle, the stock-photo line', () => {
    const m = mapHagaUsed(used())
    if (!m.ok) throw new Error(m.reason)
    const r = m.plan.row
    expect(r.externalId).toBe(`${HAGA_EXTERNAL_PREFIX}iphone-13-128gb-cu-dep`)
    expect([r.price, r.currency, r.condition, r.listingType, r.categorySlug, r.subcategorySlug]).toEqual([11_700_000, '₫', 'used', 'sell', 'electronics', 'phones-tablets'])
    expect(r.title).toBe('iPhone 13 128GB Pre-Owned Likenew')
    expect(r.titleVi).toBe('iPhone 13 128GB Cũ Đẹp')
    expect(r.description).toContain('11,700,000 đ')
    expect(r.description).toContain('manufacturer\'s image')
    expect(r.descriptionVi).toContain('11.700.000 đ')
    expect(m.plan.images).toEqual(['/UserFile/Products/a.jpg'])
  })
  it('drops every contact line and stops at HAGA\'s marketing block', () => {
    const m = mapHagaUsed(used())
    if (!m.ok) throw new Error(m.reason)
    for (const t of [m.plan.row.description, m.plan.row.descriptionVi]) {
      expect(t).not.toMatch(/092|zalo|0925435688|We are the best|Gọi/i)
    }
    expect(m.plan.row.description).toContain('# Key Specifications\n- A15 Bionic')
  })
  it('holds a device whose two pages disagree on the price, or that has no image', () => {
    expect(mapHagaUsed(used({ en: { price: 11_000_000 } }))).toMatchObject({ ok: false, reason: 'priceConflict' })
    expect(mapHagaUsed(used({ vi: { image: '/Images/NoImage.jpg' } }))).toMatchObject({ ok: false, reason: 'noPhoto' })
  })
  it('"Active Online" and refurbished units are used devices whose text says what HAGA calls them (owner, 2026-12-17)', () => {
    const active = { ...used({ en: { title: 'Mac mini M2 2023 8GB 512GB Active Online', crumbs: ['MacBook & iMac', 'Mac Mini'] }, vi: { title: 'Mac mini M2 2023 8GB 512GB Active Online', crumbs: ['MacBook & iMac', 'Mac Mini'] } }), slug: 'mac-mini-m2-2023-8gb-512gb-active-online.html' }
    expect(hagaUnitState(active)).toBe('activeOnline')
    const a = mapHagaUsed(active)
    if (!a.ok) throw new Error(a.reason)
    expect([a.plan.row.condition, a.plan.row.subcategorySlug]).toEqual(['used', 'laptops-pcs'])
    expect(a.plan.row.description).toContain('HAGA sells this unit as "Active Online": activated, never used.')
    expect(a.plan.row.descriptionVi).toContain('HAGA bán máy này dạng "Active Online": máy đã kích hoạt, chưa qua sử dụng.')
    expect(a.plan.row.searchText).toContain('active online')
    const refurb = { ...used({ en: { title: 'iMac M4 24-inch 2024 Refurbished' }, vi: { title: 'iMac M4 24 inch 2024 Refurbished' } }), slug: 'imac-m4-24-inch-2024-refurbished.html' }
    const r = mapHagaUsed(refurb)
    if (!r.ok) throw new Error(r.reason)
    expect(r.plan.row.description).toContain('HAGA sells this unit as refurbished.')
    expect(r.plan.row.descriptionVi).toContain('HAGA bán máy này dạng hàng tân trang (refurbished).')
    // Every other used device reads exactly as before.
    expect(hagaUnitState(used())).toBeNull()
    const plain = mapHagaUsed(used())
    expect(plain.ok && plain.plan.row.description).not.toMatch(/HAGA sells this unit as/)
  })
  it('files laptops and MacBooks under laptops-pcs', () => {
    const m = mapHagaUsed(used({ en: { title: 'Dell Latitude 7440 i7 Pre-Owned', crumbs: ['Products', 'Pre-owned Laptop'] }, vi: { title: 'Dell Latitude 7440 cũ' } }))
    expect(m.ok && m.plan.row.subcategorySlug).toBe('laptops-pcs')
  })
  it('hagaText keeps HAGA\'s lines in order, once each, and stops for good at the marketing block', () => {
    expect(hagaText('A\nB', 'B\nC\nhttps://x.com\nTại sao chọn HAGA\nD')).toEqual(['A', 'B', 'C'])
    expect(hagaText('A\n# Why Choose HAGA?\nB', 'C')).toEqual(['A'])
  })
  it('drops HAGA\'s pointer to its own warranty page (a link on its site, a dead end here)', () => {
    expect(hagaText('6-month warranty\nFor more information, please read WARRANTY RULES', 'Xin vui lòng xem thêm CHÍNH SÁCH BẢO HÀNH\nSpecs'))
      .toEqual(['6-month warranty', 'Specs'])
    // As a list item too, and the "see also" line under the FAQ (both measured on the December 2026 pages).
    expect(hagaText(null, '- 512GB SSD\n- For more information, please read WARRANTY RULES\nSee also: other pre-owned products · new MacBook, iMac and Mac mini'))
      .toEqual(['- 512GB SSD'])
    expect(hagaText(null, '- Xin vui lòng xem thêm CHÍNH SÁCH BẢO HÀNH\nXem thêm: sản phẩm cũ khác · MacBook, iMac, Mac mini mới\n- Bảo hành, đổi trả rõ ràng: xem chính sách bảo hành'))
      .toEqual(['- Bảo hành, đổi trả rõ ràng: xem chính sách bảo hành'])
  })
  it('prints the day its price was read: the import\'s by default, the night\'s own when the sync passes one', () => {
    const m = mapHagaUsed(used())
    if (!m.ok) throw new Error(m.reason)
    expect(m.plan.row.description).toContain(hagaUsedPriceBlock(11_700_000, HAGA.read, 'en'))
    expect(m.plan.row.description).toContain('(read 25 November 2026).')
    const later = mapHagaUsed(used(), { en: '17 December 2026', vi: '17/12/2026' })
    if (!later.ok) throw new Error(later.reason)
    expect(later.plan.row.description).toContain('- 11,700,000 đ, as HAGA publishes it (read 17 December 2026).')
    expect(later.plan.row.descriptionVi).toContain('- 11.700.000 đ, theo giá HAGA công bố (cập nhật 17/12/2026).')
    // Only that line moves: the rest of the text is the same.
    expect(later.plan.row.description.replace('17 December 2026', '25 November 2026')).toBe(m.plan.row.description)
  })
  it('hagaReadOn dates a moment in Ho Chi Minh City\'s calendar (UTC+7), each language as the import printed it', () => {
    expect(hagaReadOn(new Date('2026-11-25T03:00:00Z'))).toEqual(HAGA.read)
    // 19:40 UTC on the 16th is already the 17th in Saigon — the night the timer runs.
    expect(hagaReadOn(new Date('2026-12-16T19:40:00Z'))).toEqual({ en: '17 December 2026', vi: '17/12/2026' })
    expect(hagaReadOn(new Date('2027-01-05T00:00:00Z'))).toEqual({ en: '5 January 2027', vi: '05/01/2027' })
  })
  it('drops a phone, not a spec or a price range', () => {
    expect(hagaText('☎ 0925 435 688 (Call)\nCall 092.5435.688\nor message HAGA on 0925 435 688.\nmini-LED up to 1600 nits, 1.000.000:1 contrast\nChi phí 800.000–1.500.000 ₫\nmail a@b.com\ni7 @ 2.8GHz', null))
      .toEqual(['mini-LED up to 1600 nits, 1.000.000:1 contrast', 'Chi phí 800.000–1.500.000 ₫', 'i7 @ 2.8GHz'])
  })
})

describe('HAGA repair services, grouped', () => {
  it('reads the kind of repair in the right order', () => {
    expect(serviceKind('Repair touch screen chipset of iPhone XS MAX')).toBe('board')
    expect(serviceKind('Replace power cable of iphone X')).toBe('charging')
    expect(serviceKind('iPhone 14 Power IC Repair')).toBe('board')
    expect(serviceKind('Macbook Air M2 13inch OEM keyboard replacement')).toBe('parts')
    expect(serviceKind('Replace casing of iphone 11')).toBe('housing')
    expect(serviceKind('iPhone 15 Pro Rear Camera Replacement')).toBe('camera')
    expect(serviceKind('iPhone Water Damage Cleaning & Drying Service')).toBe('care')
  })
  it('orders iPhone models X → 15 Pro Max', () => {
    const order = ['iPhone 15 Pro Max glass', 'iPhone X glass', 'iPhone 11 Pro glass', 'iPhone 11 glass', 'iPhone XS Max glass'].sort((a, b) => iphoneRank(a)! - iphoneRank(b)!)
    expect(order).toEqual(['iPhone X glass', 'iPhone XS Max glass', 'iPhone 11 glass', 'iPhone 11 Pro glass', 'iPhone 15 Pro Max glass'])
    expect(iphoneRank('iPhone 15 ProMax glass')).toBe(iphoneRank('iPhone 15 Pro Max glass'))
    expect(iphoneRank('iPhone 12 earpiece')).toBe(12)
  })
  it('carries HAGA\'s warranty and time per line, in each language', () => {
    expect(itemTerms('Warranty: 3months\nEstimate time: 2-3 days', 'en')).toBe('warranty 3 months, 2-3 days')
    expect(itemTerms('Bảo hành 3 tháng\nThời gian hoàn thành: 2-3 ngày', 'vi')).toBe('bảo hành 3 tháng, 2-3 ngày')
    expect(itemTerms('Warranty: none', 'en')).toBe('no warranty')
  })
  it('a warranty range reads the same in both languages ("12–24-month warranty (SSD)" / "Bảo hành 12–24 tháng (ổ SSD)")', () => {
    expect(itemTerms('12–24-month warranty (SSD)', 'en')).toBe('warranty 12–24 months (SSD)')
    expect(itemTerms('Bảo hành 12–24 tháng (ổ SSD)', 'vi')).toBe('bảo hành 12–24 tháng (ổ SSD)')
  })
  it('reads the device from HAGA\'s breadcrumb, iPad, Apple Watch and laptops included; AirPods have no group', () => {
    const crumb = (c: string) => svc('x.html', 'x', 'x', 1, c)
    expect(['Sửa chữa iPad', 'Sửa chữa Apple Watch', 'Sửa chữa Laptop', 'Sửa chữa Macbook', 'Sửa chữa AirPods'].map((c) => serviceDevice(crumb(c)))).toEqual(['ipad', 'watch', 'laptop', 'macbook', null])
    for (const key of ['ipad-screen', 'ipad-other', 'watch', 'laptop-screen', 'laptop-battery', 'laptop-other']) {
      const g = SERVICE_GROUPS.find((x) => x.key === key)!
      expect(g.title.en).toMatch(/ – prices by model$/)
      expect(g.title.vi).toMatch(/ – giá theo từng đời máy$/)
    }
  })
  it('a repair\'s model is the words before the repair', () => {
    expect(serviceModel('Dell Latitude 3410 battery replacement')).toBe('Dell Latitude 3410')
    expect(serviceModel('iPhone 15 Pro Max OEM screen replacement')).toBe('iPhone 15 Pro Max')
    expect(serviceModel('MacBook Pro M4 Max 16inch original LCD panel replacement')).toBe('MacBook Pro M4 Max 16inch')
    expect(serviceModel('Screen replacement')).toBeNull()
  })
  it('a table over 5,000 characters splits into parts by model range, every line in exactly one; one that fits stays whole', () => {
    const recs = Array.from({ length: 70 }, (_, i) => svc(`r${i}.html`, `iPhone ${['X', '11', '12', '13', '14', '15', '16'][i % 7]} screen replacement option ${String(i).padStart(2, '0')} with True Tone`, `Thay màn hình iPhone ${['X', '11', '12', '13', '14', '15', '16'][i % 7]} phương án ${i}`, 1_000_000 + i * 1000))
    const { groups } = groupHagaServices(recs)
    const g = groups[0]
    expect(mapHagaServiceGroup(g.group, g.items)).toMatchObject({ ok: false, reason: 'descriptionTooLong' })
    const split = mapHagaServiceParts(g.group, g.items)
    if (!split.ok) throw new Error(split.reason)
    expect(split.parts.length).toBeGreaterThan(1)
    expect(split.parts.map((p) => p.plan.row.externalId)).toEqual(split.parts.map((_, i) => `${HAGA_EXTERNAL_PREFIX}service-iphone-screen${i ? `-${i + 1}` : ''}`))
    expect(split.parts.flatMap((p) => p.items).length).toBe(70)
    // Evened out: no part is more than one line longer than another.
    const sizes = split.parts.map((p) => p.items.length)
    expect(Math.max(...sizes) - Math.min(...sizes)).toBeLessThanOrEqual(1)
    for (const p of split.parts) {
      expect(p.plan.row.description.length).toBeLessThanOrEqual(5000)
      expect(p.plan.row.title).toMatch(/^iPhone screen and glass repair – prices by model \(iPhone .+\)$/)
      expect(p.plan.row.price).toBe(Math.min(...p.items.map((i) => i.price)))
    }
    const small = mapHagaServiceParts(g.group, g.items.slice(0, 5))
    expect(small.ok && small.parts.map((p) => [p.plan.row.externalId, p.plan.row.title])).toEqual([[`${HAGA_EXTERNAL_PREFIX}service-iphone-screen`, g.group.title.en]])
  })
  it('reads HAGA\'s December 2026 terms too, the same in both languages', () => {
    expect(itemTerms('OEM battery for iPhone 15 Pro Max.\n6-month warranty (OEM battery)\nFree diagnostic', 'en')).toBe('warranty 6 months (OEM battery)')
    expect(itemTerms('Pin OEM cho iPhone 15 Pro Max.\nBảo hành 6 tháng (pin OEM)\nKiểm tra máy miễn phí', 'vi')).toBe('bảo hành 6 tháng (pin OEM)')
    expect(itemTerms('1-month warranty (taptic engine)', 'en')).toBe('warranty 1 month (taptic engine)')
    expect(itemTerms('No warranty (screen bezel, per HAGA policy)', 'en')).toBe('no warranty')
    expect(itemTerms('Không bảo hành (viền màn hình, theo chính sách HAGA)', 'vi')).toBe('không bảo hành')
  })
  it('groups by HAGA\'s breadcrumb, drops a same-name same-price duplicate, and prices the card at the lowest line', () => {
    const recs = [
      svc('a', 'iPhone 12 touch screen replacement', 'Thay cảm ứng iPhone 12', 1_400_000),
      svc('b', 'iPhone X OEM front glass replacement', 'Thay mặt kính iPhone X', 750_000),
      svc('c', 'Replace touch screen of iPhone 12', 'Thay cảm ứng iPhone 12', 1_400_000),
      svc('d', 'S20 FE full display assembly replacement', 'Thay màn hình S20 FE', 2_000_000, 'Sửa chữa Samsung'),
    ]
    const { groups, refused } = groupHagaServices(recs)
    expect(groups.map((g) => `${g.group.key}:${g.items.length}`)).toEqual(['iphone-screen:2', 'samsung-screen:1'])
    expect(refused).toEqual([{ slug: 'c', reason: 'duplicate of a' }])
    const m = mapHagaServiceGroup(groups[0].group, groups[0].items)
    if (!m.ok) throw new Error(m.reason)
    expect(m.plan.row.price).toBe(750_000)
    expect(m.plan.row.title).toMatch(/prices by model$/)
    expect([m.plan.row.listingType, m.plan.row.categorySlug, m.plan.row.subcategorySlug, m.plan.row.condition]).toEqual(['service', 'services', 'repair', null])
    expect(m.plan.row.description).toMatch(/- iPhone X OEM front glass replacement: 750,000 đ \(warranty 3 months, 2-3 days\)\n- iPhone 12 touch screen replacement: 1,400,000 đ/)
    expect(m.plan.row.descriptionVi).toContain('- Thay mặt kính iPhone X: 750.000 đ (bảo hành 3 tháng, 2-3 ngày)')
    expect(m.plan.row.description).toContain(hagaServiceReadLine(HAGA.read, 'en'))
    const later = mapHagaServiceGroup(groups[0].group, groups[0].items, { en: '17 December 2026', vi: '17/12/2026' })
    expect(later.ok && later.plan.row.descriptionVi).toContain('(cập nhật 17/12/2026)')
  })
})

describe('the storefront and the edit path', () => {
  it('only HAGA\'s own eno-held, official storefront takes these rows', () => {
    const ok = { id: 's', ownerId: 'o', ownerEmail: 'support+hagasmartech@eno.vn', officialPartner: true, trustScore: 100 }
    expect(hagaSellerRefusal(ok)).toBeNull()
    expect(hagaSellerRefusal(null)).toMatch(/register it first/)
    expect(hagaSellerRefusal({ ...ok, officialPartner: false })).toMatch(/not an official partner/)
    expect(hagaSellerRefusal({ ...ok, ownerEmail: 'someone@else.com' })).toMatch(/owned by/)
  })
  it('the edit path keeps HAGA rows at one photo (owner 2026-11-25) — and only the imports the owner named', () => {
    expect(ONE_PHOTO_IMPORT_PREFIXES).toContain(HAGA_EXTERNAL_PREFIX)
    expect(isOnePhotoImport(`${HAGA_EXTERNAL_PREFIX}iphone-13`)).toBe(true)
    expect(isOnePhotoImport('fb:123')).toBe(true)
    expect(isOnePhotoImport('cvr:123')).toBe(false)
    expect(isOnePhotoImport(null)).toBe(false)
  })
})
