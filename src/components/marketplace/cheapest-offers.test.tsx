import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'

vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'vi', tr: (_e: string, v: string) => v }), Tr: ({ text }: { text: string }) => <>{text}</> }))
vi.mock('./bilingual', () => ({ Bilingual: ({ vi: v }: { vi: string }) => <>{v}</> }))
vi.mock('./price', () => ({ Price: ({ price }: { price: number }) => <b>{price}</b> }))
import { ENO_RUN_SELLER_IDS } from '@/lib/eno-run-sellers'
import { CheapestOffers } from './cheapest-offers'

const row = (id: string, price: number, sellerId: string, isSponsored = false) =>
  ({ id, price, sellerId, isSponsored, title: id, titleVi: null, currency: '₫', condition: 'used', seller: {} }) as unknown as SerializedListingCard
const html = (rows: SerializedListingCard[]) => renderToStaticMarkup(<CheapestOffers listings={rows} lang="vi" />)

describe('CheapestOffers', () => {
  it('keeps the page’s price order whoever sells; only a shop’s row gets Buy at', () => {
    const h = html([row('person1', 10, 'someone'), row('shop1', 20, ENO_RUN_SELLER_IDS[0], true), row('person2', 30, 'other')])
    expect(h.indexOf('person1')).toBeLessThan(h.indexOf('shop1'))
    expect(h.indexOf('shop1')).toBeLessThan(h.indexOf('person2'))
    expect(h.match(/\/api\/buy\//g)).toHaveLength(1)
    expect(h).toContain('Mua tại CellphoneS')
    expect(h).toContain('rel="sponsored nofollow noopener"')
  })
  it('any row that can earn is marked, and the note is there; without one there is no note', () => {
    const h = html([row('a', 10, 'x', true), row('b', 20, 'y')])
    expect(h.match(/ · Quảng cáo/g)).toHaveLength(1)
    expect(h).toContain('data-commission-disclosure')
    expect(html([row('a', 10, 'x'), row('b', 20, 'y')])).not.toContain('Quảng cáo')
  })
  it('a price far under the typical range is not called cheapest', () => {
    const h = renderToStaticMarkup(<CheapestOffers listings={[row('typo', 1_000, 'x'), row('b', 900_000, 'y'), row('c', 950_000, 'z')]} lang="vi" low={1_000_000} />)
    expect(h).not.toContain('typo')
    expect(h).toContain('900000')
  })
  it('one offer is no comparison', () => expect(html([row('a', 10, 'x')])).toBe(''))
})
