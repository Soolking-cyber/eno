import { readdirSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { PARTNER_STRIP } from '@/lib/partner-strip'
import { facetsFor } from '@/lib/taxonomy'
import { rentalSizePageForSlug } from '@/lib/rental-size-pages'
import { guidePromo, titleKind, varied } from './promo'
import { guideEntry } from './registry'

const slugs = readdirSync('src/content/guides').filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5))

describe('guidePromo — what a guide sells, under its intro (owner 2026-12-09)', () => {
  it('a partner guide, in both languages, promotes its own shop', () => {
    expect(guidePromo('saigon-cribs-apartments-for-rent')).toEqual({ shop: 'saigoncribs' })
    expect(guidePromo('saigon-cribs-thue-can-ho-tphcm-gia-dieu-khoan')).toEqual({ shop: 'saigoncribs' })
    expect(guidePromo('thue-can-ho-da-nang-cvr-gia-thue-dieu-kien')).toEqual({ shop: 'cvr' })
    expect(guidePromo('evisa-saigon-work-permit-and-trc-ho-chi-minh-city')).toEqual({ shop: 'evisasaigon' })
    expect(guidePromo('giay-phep-lao-dong-the-trc-tphcm-evisa-saigon')).toEqual({ shop: 'evisasaigon' })
    expect(guidePromo('moving-house-in-district-2-district-7-and-binh-thanh')).toEqual({ shop: 'saigonmoving' })
  })

  it('every shop it names is a partner on the strip, so the lane has a name and a storefront', () => {
    const handles = new Set(PARTNER_STRIP.map((p) => p.handle))
    for (const s of slugs) {
      const p = guidePromo(s)
      if (p?.shop) expect(handles.has(p.shop), `${s} → ${p.shop}`).toBe(true)
    }
  })

  it('⛔ Evisa Saigon only on its own guide pair: the edition rule bans the name everywhere else', () => {
    const named = slugs.filter((s) => guidePromo(s)?.shop === 'evisasaigon').sort()
    expect(named).toEqual(['evisa-saigon-work-permit-and-trc-ho-chi-minh-city', 'giay-phep-lao-dong-the-trc-tphcm-evisa-saigon'])
  })

  it('teaching: a teacher gets jobs and a profile, a school gets teachers and a job post', () => {
    expect(guidePromo('english-teaching-jobs-in-vietnam')).toEqual({ topic: 'teaching-jobs', action: 'join' })
    expect(guidePromo('tim-viec-day-tieng-anh-o-viet-nam')).toEqual({ topic: 'teaching-jobs', action: 'join' })
    expect(guidePromo('hire-a-foreign-english-teacher-in-vietnam')).toEqual({ topic: 'teachers', action: 'post-job' })
  })

  it('a slug that says "for sale" or names a city still lands on its own kind of thing', () => {
    expect(guidePromo('iphones-for-sale-near-me')).toEqual({ topic: 'phones', picks: [{ brand: 'apple', line: 'iPhone' }] })
    expect(guidePromo('meat-grinder-for-sale-vietnam')).toEqual({ topic: 'kitchen' })
    expect(guidePromo('2008-toyota-camry-for-sale')).toEqual({ topic: 'cars', picks: [{ brand: 'toyota' }, {}] })
    expect(guidePromo('used-furniture-hanoi')).toEqual({ topic: 'furniture' })
    expect(guidePromo('vietnam-used-car-market')).toEqual(guidePromo('thi-truong-o-to-cu-viet-nam-quy-mo-xu-huong-gia-ban'))
    expect(guidePromo('vietnam-used-car-market')).toEqual({ topic: 'cars' })
    expect(guidePromo('temple-of-literature-hanoi')).toEqual({ topic: 'tours' })
    expect(guidePromo('used-dell-24-inch-monitor')).toEqual({ topic: 'monitors', picks: [{ brand: 'dell' }, {}] })
    expect(guidePromo('second-hand-markets-in-district-1-and-binh-thanh')).toEqual({ topic: 'goods', action: 'post' })
    expect(guidePromo('renting-an-apartment-in-hanoi')).toEqual({ topic: 'homes-hanoi' })
    expect(guidePromo('how-to-find-an-apartment-in-ho-chi-minh-city')).toEqual({ topic: 'homes' })
  })

  /** 78 housing guides opened on the same 24 to 54 million đ flats (2026-12-31): a studio guide must show studios, District 3's its own. */
  it('a housing guide shows the homes it is about: its kind, its budget, its district, in both languages', () => {
    const picks = (s: string) => guidePromo(s)?.picks
    const flat = 'apartment-rental'
    const studios = [{ sub: flat, attrs: { aptType: 'studio' }, priceMin: 2_000_000, priceMax: 10_000_000 }, {}]
    for (const s of ['studio-apartment', 'can-ho-studio-la-gi-dien-tich-gia-thue', 'short-term-apartment-rental-ho-chi-minh-city', 'thue-can-ho-ngan-han-sai-gon-1-3-thang']) expect(picks(s), s).toEqual(studios)
    expect(picks('district-3-apartment-rents-ho-chi-minh-city')).toEqual([{ sub: flat, district: 'd3' }, {}])
    expect(picks('gia-thue-can-ho-quan-3-tphcm')).toEqual(picks('district-3-apartment-rents-ho-chi-minh-city'))
    expect(picks('apartments-for-rent-in-thao-dien-and-district-7')).toEqual(picks('thue-can-ho-thao-dien-quan-7-gia-thue'))
    expect(picks('cheap-apartments-in-vietnam')).toEqual(picks('can-ho-gia-re-o-viet-nam'))
    // A whole number: District 12's guide is not District 1's.
    expect(picks('district-12-apartment-rents-ho-chi-minh-city')![0].district).toBe('d12')
    expect(picks('district-1-ho-chi-minh-city')![0].district).toBe('d1')
  })

  it('the renting guides link pages by district and bedrooms that exist, the same in both languages', () => {
    const own = slugs.filter((s) => guidePromo(s)?.sizes)
    expect(own).toHaveLength(8)
    for (const s of own) {
      const sizes = guidePromo(s)!.sizes!
      for (const x of sizes) expect(rentalSizePageForSlug(x), `${s} → ${x}`).not.toBeNull()
      expect(guidePromo(guideEntry(s)!.pair!)?.sizes, s).toEqual(sizes)
    }
  })

  it('every district and facet a pick names is one the explorer has, and every housing pick falls back to the whole topic', () => {
    const keys = new Set(DISTRICTS.map((d) => d.slug))
    for (const s of slugs) {
      const p = guidePromo(s)
      if (p?.topic !== 'homes' || !p.picks) continue
      expect(p.picks.at(-1), s).toEqual({})
      for (const pick of p.picks) {
        if (pick.district) expect(keys.has(pick.district), `${s} → ${pick.district}`).toBe(true)
        for (const [k, v] of Object.entries(pick.attrs ?? {})) {
          expect(facetsFor('rentals', pick.sub).find((f) => f.key === k)?.options.some((o) => o.value === v), `${s} → ${k}=${v}`).toBe(true)
        }
      }
    }
  })

  it('a guide about hiring a car shows cars, though its address says "renting"', () => {
    for (const s of ['renting-a-car-in-vietnam-mistakes-to-avoid', 'what-to-check-before-renting-a-car-in-vietnam', 'rental-car-classes-vietnam-seats-luggage-licence', 'thue-xe-co-tai-xe-quan-2-quan-7']) {
      expect(guidePromo(s)?.topic, s).toBe('car-rental')
    }
  })

  /** The offers are the guide's own (2026-12-14): every phone guide showed the same three iPhones, at 11 to 33 million đ. */
  it('a guide narrows its topic to its own brand, model and price — in both languages alike', () => {
    const picks = (s: string) => guidePromo(s)?.picks
    const s26 = [{ brand: 'samsung', line: 'Galaxy S26' }, { brand: 'samsung' }]
    expect(picks('samsung-galaxy-s26-ultra-colors')).toEqual(s26)
    expect(picks('mau-sac-samsung-s26-ultra')).toEqual(s26)
    expect(picks('samsung-galaxy-s8-imei-on-box')).toEqual([{ brand: 'samsung' }])
    expect(picks('dien-thoai-gia-re-nhat-viet-nam')).toEqual(picks('cheapest-phones-in-vietnam-after-2g'))
    expect(picks('dien-thoai-gia-re-nhat-viet-nam')![0].priceMax).toBe(1_500_000)
    expect(picks('where-to-buy-a-cheap-phone-in-vietnam')).toEqual(picks('mua-dien-thoai-gia-re-o-dau'))
    expect(picks('hp-pavilion-3168ngw-specs')).toEqual([{ brand: 'hp', line: 'Pavilion' }, { brand: 'hp' }])
    expect(picks('thue-xe-dien-vinfast-tphcm')).toEqual([{ word: 'VinFast', sub: 'ebike-rental' }, { sub: 'ebike-rental' }, {}])
    expect(picks('hp-vs-lenovo-used-laptop')).toEqual([{}])
    expect(picks('buy-phone-in-vietnam')).toBeUndefined()
    expect(picks('rent-car-motorbike-hanoi')).toEqual([{ city: 'hanoi' }])
    // A phone guide never falls back to the whole shelf: an iPhone is not an offer on a Samsung guide.
    for (const s of slugs) if (guidePromo(s)?.topic === 'phones') expect(picks(s)?.some((p) => !Object.keys(p).length) ?? false, s).toBe(false)
  })

  it('a TV guide offers TVs, a monitor guide monitors; a used-goods guide goods, never jobs; a partner its shop', () => {
    expect(guidePromo('sony-tv-remote-replacement')).toEqual({ topic: 'tvs' })
    expect(guidePromo('remote-tivi-sony')).toEqual({ topic: 'tvs' })
    expect(guidePromo('nvision-ns24x-monitor')).toEqual({ topic: 'monitors' })
    expect(guidePromo('where-to-sell-used-items-vietnam')).toEqual({ topic: 'goods', action: 'post' })
    expect(guidePromo('karplus-car-rental-ho-chi-minh-city')).toEqual({ shop: 'karplus' })
    expect(guidePromo('thue-xe-tu-lai-tphcm-karplus-gia-tien-coc-giay-to')).toEqual({ shop: 'karplus' })
    expect(guidePromo('que-huong-car-rental-ho-chi-minh-city')).toEqual({ shop: 'quehuong' })
    expect(guidePromo('thue-xe-tu-lai-tphcm-gia-thue-dieu-kien')).toEqual({ topic: 'car-rental' })
  })

  it('one of each kind before the second of any, the ranking kept otherwise', () => {
    const titles = ['Điện thoại Viettel T2 - 4G Cũ', 'Viettel T2 - 4G phone', 'Mobile phone Itel it9211, black', 'Phone Viettel T2 - 4G', 'iPhone 17 Pro 256GB', 'iPhone 17 256GB']
    expect(varied(titles, titleKind)).toEqual([titles[0], titles[2], titles[4], titles[5], titles[1], titles[3]])
  })

  it('a phone or MacBook repair guide shows HAGA Smartech, the repair partner (owner 2026-12-18)', () => {
    for (const slug of ['phone-warranty-repair-vietnam', 'bao-hanh-sua-chua-dien-thoai', 'iphone-battery-replacement-vietnam', 'thay-pin-iphone-o-dau', 'iphone-screen-repair-saigon', 'macbook-repair-hcmc'])
      expect(guidePromo(slug), slug).toEqual({ shop: 'hagasmartech' })
    expect(guidePromo('macbook-screen-replacement-thu-duc')).toEqual({ shop: 'dienthoaivui' }) // its own partner, first
    // Not HAGA's, each one word away from the rule: a used iPhone's battery health, a phone's screen size, a TV's or a laptop's screen, a
    // motorbike battery, a home repair.
    for (const slug of ['iphone-battery-health-used-iphone', 'phone-screen-size-guide', 'tv-screen-repair-hcmc', 'dell-laptop-screen-repair', 'motorbike-battery-replacement-saigon'])
      expect(guidePromo(slug)?.shop, slug).not.toBe('hagasmartech')
    expect(guidePromo('app-giup-viec-don-dep-sua-chua-tai-nha')).toEqual({ topic: 'cleaning' })
    // No rule for internet or a lawyer (see the rule's comment): a moving guide that mentions internet stays the mover's.
    expect(guidePromo('moving-house-and-home-internet')).toEqual({ shop: 'saigonmoving' })
  })

  it('whole words only: a word inside another word is not a match (Opus gate 2026-12-09)', () => {
    expect(guidePromo('parenting-in-vietnam')).toBeNull()
    expect(guidePromo('remote-work-in-vietnam')).toBeNull()
    expect(guidePromo('german-schools-hanoi')?.topic).not.toBe('fashion')
    expect(guidePromo('moving-to-hanoi')).toEqual({ topic: 'homes-hanoi' })
    expect(guidePromo('used-motorbike-for-sale-saigon')).toEqual({ topic: 'motorbikes' })
    expect(guidePromo('motorbikes-for-sale-saigon')).toEqual({ topic: 'motorbikes' })
    expect(guidePromo('bestseller-books-vietnam')).toBeNull()
    expect(guidePromo('germ-free-kitchen-tips')?.topic).not.toBe('fashion')
    expect(guidePromo('vinfast-vf3-price-vietnam')?.topic).not.toBe('motorbike-rental')
    expect(guidePromo('thue-xe-dien-vinfast-tphcm')).toMatchObject({ topic: 'motorbike-rental' })
  })

  // ⚠️ NOT "EVERY OTHER GUIDE HAS A LANE": Reach carries new guides every night, and one the rules do not know must open as an
  // article did before the lane, not turn CI red. The holiday guides sell nothing, and that stays so.
  it('a guide that sells nothing opens without a lane', () => {
    expect(guidePromo('vietnam-public-holidays-2027')).toBeNull()
    expect(guidePromo('ngay-nghi-le-viet-nam-2027-tet')).toBeNull()
  })
})
