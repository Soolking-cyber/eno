import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { faqPageJsonLd } from '@/components/marketplace/rent-tool-page'
import Page from './page'

/**
 * THE CALCULATOR'S "Is anything I type stored?" ANSWER stays true with the price hand-off on: that panel keeps what the seller confirms on the
 * device, so the page adds the exception, in the text and in the FAQPage node alike. Off, the approved answer stands alone.
 */
vi.mock('server-only', () => ({}))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<typeof import('@/lib/edition')>()), IS_SERVICES: false, IS_MARKETPLACE: true }))
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
vi.mock('@/components/marketplace/adsense-slot', () => ({ AdSenseSlot: () => null }))
vi.mock('@/components/marketplace/vi-twin-link', () => ({ ViTwinLink: () => null }))
vi.mock('@/components/marketplace/bilingual', () => ({ Bilingual: ({ en }: { en: string }) => <>{en}</> }))
vi.mock('./calculator', () => ({ GeneratedToolCalculator: () => null }))
vi.mock('./checklist', () => ({ GeneratedToolChecklist: () => null }))

const NOTE = 'One exception: if you press “Continue to post with this price”'
const NO = 'nothing you type is stored or sent anywhere.'
const html = async (slug: string) => renderToStaticMarkup(await Page({ params: Promise.resolve({ lang: 'en', slug }) }))
afterEach(() => { vi.unstubAllEnvs() })

describe('the stored-data answer on the asking-price calculator', () => {
  it('hand-off on: the exception follows the answer once on the page and once in the FAQPage node', async () => {
    vi.stubEnv('NEXT_PUBLIC_SELLER_PRICE_HANDOFF', '1')
    const out = await html('used-item-asking-price-calculator')
    expect(out.split(`${NO} ${NOTE}`)).toHaveLength(3)
  })
  it('hand-off off: the approved answer stands alone', async () => {
    vi.stubEnv('NEXT_PUBLIC_SELLER_PRICE_HANDOFF', '')
    const out = await html('used-item-asking-price-calculator')
    expect(out).toContain(NO)
    expect(out).not.toContain('One exception')
  })
  it('no other calculator says it: only this one has the panel', async () => {
    vi.stubEnv('NEXT_PUBLIC_SELLER_PRICE_HANDOFF', '1')
    const out = await html('rental-yield-calculator')
    expect(out).toContain(NO)
    expect(out).not.toContain('One exception')
  })
  it('an entry without the extra sentence keeps its node as it was', () => {
    const node = faqPageJsonLd([{ q: { en: 'Q', vi: 'H' }, a: { en: 'A', vi: 'Đ' } }], 'vi') as { mainEntity: { acceptedAnswer: { text: string } }[] }
    expect(node.mainEntity[0].acceptedAnswer.text).toBe('Đ')
  })
})
