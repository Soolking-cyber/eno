import { readdirSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { PARTNER_STRIP } from '@/lib/partner-strip'
import { guidePromo } from './promo'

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
    expect(guidePromo('iphones-for-sale-near-me')).toEqual({ topic: 'phones' })
    expect(guidePromo('meat-grinder-for-sale-vietnam')).toEqual({ topic: 'kitchen' })
    expect(guidePromo('2008-toyota-camry-for-sale')).toEqual({ topic: 'cars' })
    expect(guidePromo('used-furniture-hanoi')).toEqual({ topic: 'furniture' })
    expect(guidePromo('temple-of-literature-hanoi')).toEqual({ topic: 'tours' })
    expect(guidePromo('used-dell-24-inch-monitor')).toEqual({ topic: 'screens' })
    expect(guidePromo('second-hand-markets-in-district-1-and-binh-thanh')).toEqual({ topic: 'latest', action: 'post' })
    expect(guidePromo('renting-an-apartment-in-hanoi')).toEqual({ topic: 'homes-hanoi' })
    expect(guidePromo('district-4-apartment-rents-ho-chi-minh-city')).toEqual({ topic: 'homes' })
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
    expect(guidePromo('thue-xe-dien-vinfast-tphcm')).toEqual({ topic: 'motorbike-rental' })
  })

  // ⚠️ NOT "EVERY OTHER GUIDE HAS A LANE": Reach carries new guides every night, and one the rules do not know must open as an
  // article did before the lane, not turn CI red. The holiday guides sell nothing, and that stays so.
  it('a guide that sells nothing opens without a lane', () => {
    expect(guidePromo('vietnam-public-holidays-2027')).toBeNull()
    expect(guidePromo('ngay-nghi-le-viet-nam-2027-tet')).toBeNull()
  })
})
