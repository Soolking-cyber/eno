// @vitest-environment jsdom
/**
 * ⛔ A STOREFRONT SEARCHED AND SORTED 60 OF ITS 9,726 LISTINGS WHILE ANNOUNCING 9,726.
 *
 * `SellerListings` filters and re-sorts the array it is handed. That is right when the array IS the
 * catalogue and wrong the moment the page holds a window of it: the CellphoneS storefront rendered
 * its 60 NEWEST listings under a heading with the true count, so "Price ↑" reordered those 60 and
 * could not reach the cheapest phone in the shop, and typing a model name searched 0.6% of it. The
 * district landing pages had the same shape over their own page of cards.
 *
 * ⚠️ SO EVERY TEST BELOW ASKS THE SAME QUESTION: DID THE ANSWER COME FROM THE SERVER, AND DID IT
 * CARRY THE SCOPE? An off-page record must be reachable, the scope params must ride on every
 * request including load-more, and a failed request must never quietly fall back to re-sorting the
 * page's own rows — that is a wrong answer wearing a right answer's clothes.
 *
 * ⚠️ NO NETWORK. `fetch` is stubbed per test.
 */
import React from 'react'
import { cleanup, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeAll, afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'
import { SellerListings } from './seller-listings'
import { HeadingCountProvider, useHeadingCount } from './heading-count'

vi.mock('next/navigation', () => ({ useRouter: () => ({ push: vi.fn(), prefetch: vi.fn() }) }))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', tr: (en: string) => en }),
  Tr: ({ text }: { text: string }) => <>{text}</>,
}))
// The card itself is not under test and drags in images, links and contexts.
vi.mock('./listing-card', () => ({
  ListingCard: ({ listing }: { listing: SerializedListingCard }) => (
    <article data-testid="card" data-id={listing.id}>{listing.title}</article>
  ),
}))

const card = (id: string, price: number, title = id): SerializedListingCard =>
  ({
    id, title, titleVi: null, price, location: 'Ho Chi Minh City', district: 'District 1',
    postedAt: '2026-09-01T00:00:00.000Z', contactCount: 0,
  } as unknown as SerializedListingCard)

/** The 60 newest, all expensive — the window the storefront used to hand the browser. */
const PAGE = Array.from({ length: 60 }, (_, i) => card(`new-${i}`, 20_000_000 + i))
/** The cheapest phone in the shop, ranked far outside that window. */
const CHEAPEST = card('cheap-1', 90_000, 'The cheapest phone')

type Reply = { listings: SerializedListingCard[]; total: number } | 'fail'
function stubFetch(reply: (url: URL, call: number) => Reply) {
  const urls: URL[] = []
  const mock = vi.fn(async (u: string) => {
    const url = new URL(u, 'https://eno.vn')
    const r = reply(url, urls.length)
    urls.push(url)
    if (r === 'fail') return { ok: false, status: 500, json: async () => ({}) } as any
    return { ok: true, json: async () => r } as any
  })
  vi.stubGlobal('fetch', mock)
  return urls
}

function renderShop(extra: Record<string, unknown> = {}) {
  return render(
    <SellerListings
      listings={PAGE}
      searchable
      sortable
      initialSort="recent"
      serverScope={{ params: { seller: 's1' }, total: 9726, pageSize: 60 }}
      {...extra}
    />,
  )
}

// The pickers' menu loads on the first press; loaded here, so a busy machine's import never outlasts a findBy's second.
beforeAll(async () => { await (await import('./custom-select')).loadPickerMenu() }, 60_000)

afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.useRealTimers() })
beforeEach(() => { vi.stubGlobal('fetch', vi.fn()) })

describe('SellerListings in server-scoped mode', () => {
  it('renders the server-rendered page without asking the network for anything', async () => {
    const urls = stubFetch(() => ({ listings: [], total: 0 }))
    renderShop()
    expect(screen.getAllByTestId('card')).toHaveLength(60)
    expect(screen.getByText('Showing 60 of 9,726 listings.')).toBeTruthy()
    await new Promise((r) => setTimeout(r, 500))
    expect(urls).toHaveLength(0)
  })

  it('reaches the cheapest listing in the shop, which is nowhere on the page', async () => {
    // ⛔ THE DEFECT, EXACTLY: with an in-memory sort this card cannot appear at any price order.
    const urls = stubFetch(() => ({ listings: [CHEAPEST, ...PAGE.slice(0, 47)], total: 9726 }))
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getByText('The cheapest phone')).toBeTruthy())
    expect(urls[0].searchParams.get('sort')).toBe('price-low')
    // ⚠️ THE SCOPE RIDES ON THE REQUEST. A sort that dropped `seller` would answer with the
    // cheapest listing on the whole site under this seller's heading.
    expect(urls[0].searchParams.get('seller')).toBe('s1')
    expect(urls[0].searchParams.get('offset')).toBe('0')
  })

  it('searches the whole shop, not the page', async () => {
    const match = card('deep-1', 5_000_000, 'iPhone 12 mini')
    const urls = stubFetch(() => ({ listings: [match], total: 1 }))
    renderShop()
    await userEvent.type(screen.getByLabelText('Search this seller'), 'iphone 12')
    await waitFor(() => expect(screen.getByText('iPhone 12 mini')).toBeTruthy(), { timeout: 3000 })
    expect(urls[urls.length - 1].searchParams.get('q')).toBe('iphone 12')
    expect(urls[urls.length - 1].searchParams.get('seller')).toBe('s1')
    expect(screen.getByText('1 listing.')).toBeTruthy()
  })

  it('loads the next page from the right offset and keeps the scope', async () => {
    const second = Array.from({ length: 60 }, (_, i) => card(`p2-${i}`, 1_000 + i))
    const urls = stubFetch((u, call) => ({
      listings: call === 0 ? PAGE.map((l) => card(`s-${l.id}`, l.price)) : second,
      total: 9726,
    }))
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(60))
    await userEvent.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(120))
    expect(urls[1].searchParams.get('offset')).toBe('60')
    expect(urls[1].searchParams.get('seller')).toBe('s1')
    expect(urls[1].searchParams.get('sort')).toBe('price-low')
  })

  it('does not render the same listing twice when a page overlaps', async () => {
    // A listing posted between two requests shifts the offset window, so page 2 can repeat a row.
    const urls = stubFetch((u) => ({
      listings: u.searchParams.get('offset') === '0' ? [card('a', 1), card('b', 2)] : [card('b', 2), card('c', 3)],
      total: 4,
    }))
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(2))
    await userEvent.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(3))
    expect(urls).toHaveLength(2)
  })

  it('a failed sort says so instead of re-sorting the page and calling it the answer', async () => {
    stubFetch(() => 'fail')
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getByText("Couldn't load listings.")).toBeTruthy())
    // ⛔ THE 60 EXPENSIVE ROWS MUST NOT BE ON SCREEN AS "cheapest first".
    expect(screen.queryAllByTestId('card')).toHaveLength(0)
  })

  /**
   * ⛔ AN EMPTY GRID IS THE RIGHT STATE AND "Showing 0 of 9,726" IS THE WRONG CAPTION FOR IT.
   * Between asking for a sort and receiving it there is nothing honest to show, so the surface
   * says it is searching and stands skeletons in for the cards — it does not announce a zero
   * through aria-live over a shop that has 9,726 listings (external review).
   */
  it('⛔ a failed "Show more" keeps the rows and retries THAT page — even in the untouched view', async () => {
    const second = Array.from({ length: 60 }, (_, i) => card(`p2-${i}`, 1_000 + i))
    const urls = stubFetch((_u, call) => (call === 0 ? 'fail' : { listings: second, total: 9726 }))
    renderShop()
    await userEvent.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(screen.getByText("Couldn't load more listings.")).toBeTruthy())
    expect(screen.getAllByTestId('card')).toHaveLength(60) // the page stays
    expect(screen.queryByText("Couldn't load listings.")).toBeNull() // not the whole-grid fault
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(120))
    expect(urls[1].searchParams.get('offset')).toBe('60') // the same page, asked again
    expect(screen.queryByText("Couldn't load more listings.")).toBeNull()
  })

  it('⛔ after a sort too: a failed "Show more" keeps the sorted rows and asks for the same offset again', async () => {
    const sorted = PAGE.map((l) => card(`s-${l.id}`, l.price))
    const second = Array.from({ length: 60 }, (_, i) => card(`p2-${i}`, 1_000 + i))
    const urls = stubFetch((_u, call) => (call === 0 ? { listings: sorted, total: 9726 } : call === 1 ? 'fail' : { listings: second, total: 9726 }))
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(60))
    await userEvent.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(screen.getByText("Couldn't load more listings.")).toBeTruthy())
    expect(screen.getAllByTestId('card')[0].getAttribute('data-id')).toBe('s-new-0')
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(120))
    expect(urls[2].searchParams.get('offset')).toBe('60')
    expect(urls[2].searchParams.get('sort')).toBe('price-low')
  })

  it('⛔ sorting A → B → A: the FIRST, slower answer for A cannot land over the second', async () => {
    const pending: ((rows: SerializedListingCard[]) => void)[] = []
    vi.stubGlobal('fetch', vi.fn(() => new Promise((res) => {
      pending.push((rows) => res({ ok: true, json: async () => ({ listings: rows, total: 9726 }) }))
    })))
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i })) // A
    await userEvent.click(screen.getByRole('tab', { name: 'Most contacted' })) // B
    await userEvent.click(screen.getByRole('tab', { name: /price/i })) // A again
    expect(pending).toHaveLength(3)
    pending[2](PAGE.map((l) => card(`fresh-${l.id}`, l.price)))
    await waitFor(() => expect(screen.getAllByTestId('card')[0].getAttribute('data-id')).toBe('fresh-new-0'))
    pending[0](PAGE.map((l) => card(`stale-${l.id}`, l.price)))
    pending[1](PAGE.map((l) => card(`b-${l.id}`, l.price)))
    await new Promise((r) => setTimeout(r, 20))
    expect(screen.getAllByTestId('card')[0].getAttribute('data-id')).toBe('fresh-new-0')
  })

  it('says it is searching while the query is in flight, never "0 of 9,726"', async () => {
    let release: (v: unknown) => void = () => {}
    vi.stubGlobal('fetch', vi.fn(() => new Promise((r) => { release = r })))
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getByText('Searching all listings…')).toBeTruthy())
    expect(screen.queryByText(/Showing 0 of/)).toBeNull()
    release({ ok: true, json: async () => ({ listings: [{ id: 'x', title: 'Cheapest', price: 1 }], total: 1 }) })
  })

  it('the Price tab names the order a tap gives, and the re-tap flip renames it (the explorer strip, UX3 NAV-13)', async () => {
    const urls = stubFetch(() => ({ listings: [CHEAPEST], total: 9726 }))
    renderShop()
    const tab = () => screen.getByRole('tab', { name: /^Price: / })
    expect(tab().textContent).toBe('Price low → high')
    expect(tab().getAttribute('aria-label')).toBe('Price: low to high')
    await userEvent.click(tab())
    await waitFor(() => expect(urls.length).toBe(1))
    await userEvent.click(tab())
    await waitFor(() => expect(urls.length).toBe(2))
    expect(urls[1].searchParams.get('sort')).toBe('price-high')
    expect(tab().textContent).toBe('Price high → low')
    expect(tab().getAttribute('aria-label')).toBe('Price: high to low')
  })

  it('pluralises the count — "1 listing", not "1 listings"', async () => {
    stubFetch(() => ({ listings: [card('only', 1)], total: 1 }))
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getByText('1 listing.')).toBeTruthy())
  })

  it('offers no "Show more" once everything in scope is on screen', async () => {
    stubFetch(() => ({ listings: [card('only', 1)], total: 1 }))
    renderShop()
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getByText('1 listing.')).toBeTruthy())
    expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull()
  })

  it('without serverScope it still sorts in place — the seller who owns every row', async () => {
    const urls = stubFetch(() => ({ listings: [], total: 0 }))
    render(<SellerListings listings={[card('a', 300), card('b', 100)]} sortable />)
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getAllByTestId('card')[0].getAttribute('data-id')).toBe('b'))
    expect(urls).toHaveLength(0)
  })
})

/**
 * ⛔ /c/<category> USED TO SORT BY LEAVING. Its strip was a row of links into the explorer (a URL
 * canonicalised to /) under "Showing the top 48 of …", because its grid was a window a sort could not
 * see past. It is a server-scoped grid now (C1-DEADEND, 2026-09-29): the sort stays on the page, and
 * the one way out — the explorer's filters — rides the end of the strip, outside the tablist.
 */
describe('SellerListings on a category page', () => {
  function renderCategory() {
    return render(
      <SellerListings
        listings={PAGE}
        sortable
        serverScope={{ params: { category: 'electronics' }, total: 63730, pageSize: 48 }}
        stripEnd={<a href="/?category=electronics" rel="nofollow" aria-label="Filters" />}
      />,
    )
  }

  it('renders stripEnd in the strip, beside the tablist and not inside it', () => {
    renderCategory()
    const filters = screen.getByRole('link', { name: 'Filters' })
    const list = screen.getByRole('tablist')
    expect(list.contains(filters)).toBe(false)
    // One row: the tablist and the link share the strip's parent (the Tabs root).
    expect(filters.closest('[data-slot="tabs"]')).toBe(list.closest('[data-slot="tabs"]'))
  })

  it('sorts in place: no sort link, no "Showing the top", one Price tab', async () => {
    const urls = stubFetch(() => ({ listings: [CHEAPEST], total: 63730 }))
    renderCategory()
    expect(screen.queryByText(/Showing the top/)).toBeNull()
    // The only link on the strip is the Filters link; every sort is a tab.
    expect(screen.getAllByRole('link').map((a) => a.getAttribute('href'))).toEqual(['/?category=electronics'])
    expect(screen.getAllByRole('tab', { name: /price/i })).toHaveLength(1)
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getByText('The cheapest phone')).toBeTruthy())
    expect(urls[0].searchParams.get('category')).toBe('electronics')
    expect(urls[0].searchParams.get('sort')).toBe('price-low')
  })

  it('calls the price sort "Salary" over jobs, and names the order a tap gives, as the explorer strip does', () => {
    render(<SellerListings listings={PAGE} sortable priceLabel="salary" serverScope={{ params: { category: 'jobs' }, total: 900 }} />)
    expect(screen.getByRole('tab', { name: 'Salary: low to high' }).textContent).toBe('Salary low → high')
  })

  it('a search that matches nothing says so and offers the way back', async () => {
    render(<SellerListings listings={[card('a', 1, 'Lamp')]} searchable />)
    await userEvent.type(screen.getByLabelText('Search this seller'), 'zzz')
    expect(screen.getByText('No listings match')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Clear search' }))
    expect(screen.getAllByTestId('card')).toHaveLength(1)
  })
})

/**
 * ⛔ A PHONE SORTS WITH THE HOME'S PILL, NOT THE TAB REEL (owner, 2026-10-18: the home's sort/filter pattern on /c pages
 * and storefronts). Below sm the underline tabs scrolled under the Filters link and cut "Most contacted"; the row is now
 * a sort pill (a Base UI select, ui/chip-style's 36px pill), `stripEnd`, and the count in short form. From sm the tabs
 * and the sentence under the strip are unchanged. jsdom has no media queries — both halves are in the DOM, and the
 * classes that pick one per width are the contract.
 */
describe('SellerListings on a phone: a sort pill, the Filters chip and the count on one row', () => {
  function renderCategory() {
    return render(
      <SellerListings
        listings={PAGE}
        sortable
        serverScope={{ params: { category: 'electronics' }, total: 63730, pageSize: 48 }}
        stripEnd={<a href="/?category=electronics" rel="nofollow" aria-label="Filters" />}
      />,
    )
  }
  const tokens = (el: Element) => (el.getAttribute('class') ?? '').split(/\s+/)
  const pill = () => screen.getByRole('combobox', { name: /Sort by/ })

  it('one strip: the pill (phone only), the tablist (sm up), then stripEnd and the short count', () => {
    renderCategory()
    const strip = pill().closest('[data-slot="tabs"]')!
    expect(pill().parentElement!.className).toContain('sm:hidden')
    expect(tokens(screen.getByRole('tablist'))).toContain('max-sm:hidden')
    expect(strip.contains(screen.getByRole('link', { name: 'Filters' }))).toBe(true)
    expect(tokens(strip)).toContain('max-sm:py-1') // the pills' air above the hairline, and their hit area's room
    const short = screen.getByText('60 of 63,730')
    expect(strip.contains(short)).toBe(true)
    expect(tokens(short)).toContain('sm:hidden')
    // The sentence keeps its place from sm, and stands down on a phone where the short twin speaks.
    expect(tokens(screen.getByText('Showing 60 of 63,730 listings.'))).toContain('max-sm:hidden')
  })

  it('the pill rests white on the page\'s own order (the selected grey otherwise — owner 2026-11-17, "Grey everywhere"), and is the same scoped query as the tabs for any other', async () => {
    const user = userEvent.setup()
    const urls = stubFetch(() => ({ listings: [CHEAPEST], total: 63730 }))
    renderCategory()
    expect(tokens(pill())).toEqual(expect.arrayContaining(['min-h-9', 'rounded-full', 'relative', 'tap-44', 'bg-background', 'border-line-strong']))
    expect(pill().textContent).toContain('Relevance')
    await user.click(pill())
    const options = (await screen.findAllByRole('option')).map((o) => o.textContent)
    expect(options).toEqual(['Relevance', 'Newest', 'Most contacted', 'Price: low to high', 'Price: high to low'])
    await user.click(screen.getByRole('option', { name: 'Most contacted' }))
    await waitFor(() => expect(urls.length).toBe(1))
    expect(urls[0].searchParams.get('category')).toBe('electronics')
    expect(urls[0].searchParams.get('sort')).toBe('popular')
    await waitFor(() => expect(tokens(pill())).toEqual(expect.arrayContaining(['pill-on', 'bg-line-strong', 'text-foreground'])))
    expect(tokens(pill())).not.toContain('bg-foreground')
    expect(tokens(pill())).not.toContain('text-background')
    expect(pill().textContent).toContain('Most contacted')
  })

  it('a grid with no strip keeps its one sentence at every width', () => {
    render(<SellerListings listings={PAGE} initialSort="relevance" serverScope={{ params: { excludeSeller: 's1' }, total: 76000, pageSize: 60 }} />)
    expect(screen.queryByRole('combobox')).toBeNull()
    expect(tokens(screen.getByText('Showing 60 of 76,000 listings.'))).not.toContain('max-sm:hidden')
    expect(tokens(screen.getByText('Showing 60 of 76,000 listings.'))).not.toContain('max-sm:sr-only')
  })

  it('⛔ `quietCount` (a storefront\'s "More from other sellers", UI climb r12 S7): the same live sentence, sr-only below sm', async () => {
    const user = userEvent.setup()
    const more = card('more-1', 1_000)
    stubFetch(() => ({ listings: [more], total: 76000 }))
    render(<SellerListings listings={PAGE} initialSort="relevance" quietCount serverScope={{ params: { excludeSeller: 's1' }, total: 76000, pageSize: 60 }} />)
    const note = screen.getByText('Showing 60 of 76,000 listings.')
    expect(note.getAttribute('aria-live')).toBe('polite')
    expect(tokens(note)).toContain('max-sm:sr-only')
    expect(tokens(note)).not.toContain('max-sm:hidden')
    // Still announced as Show more grows the grid: the same node, a new sentence.
    await user.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(note.textContent).toBe('Showing 61 of 76,000 listings.'))
    expect(note.isConnected).toBe(true)
  })

  it('`quietCount="always"` (a model price page, whose line prints the count): the live sentence is sr-only at every width', () => {
    render(<SellerListings listings={PAGE} initialSort="price-low" quietCount="always" serverScope={{ params: { brand: 'apple' }, total: 76000, pageSize: 60 }} />)
    const note = screen.getByText('Showing 60 of 76,000 listings.')
    expect(note.getAttribute('aria-live')).toBe('polite')
    expect(tokens(note)).toContain('sr-only')
    expect(tokens(note).filter((t) => t.startsWith('max-sm:'))).toEqual([])
  })
})

/**
 * ⛔ /c/rentals ON A PHONE: ONE CONTROL ROW (UI climb batch 93, owner decision 5, 2026-11-14 — owner-approved reversal of the
 * 2026-10-18 "count rides the sort row" there only). `phoneOneRow` makes the strip ONE swipe row — the pill, Filters, then
 * the page's Map and district chips — and the count leaves it for the heading line: published to the page's
 * HeadingCountProvider, announced from an `sr-only` live region that is the component's first child. The tests above stay
 * the regression guard for every other surface (the wrapping row with the short count at its end).
 */
describe('phoneOneRow (/c/rentals, decision 5)', () => {
  const tokens = (el: Element) => (el.getAttribute('class') ?? '').split(/\s+/)
  /** Reads the provider's value, as the heading line does. */
  function Probe() {
    const v = useHeadingCount()
    return <output data-probe={v === undefined ? 'undefined' : v === null ? 'null' : v} />
  }
  const probe = () => document.querySelector('[data-probe]')!.getAttribute('data-probe')
  const CHIPS = (
    <>
      <a href="/?category=rentals&homes=1&view=map" rel="nofollow" aria-label="Map" />
      <a href="/c/rentals/go-vap" aria-label="Go Vap District" />
    </>
  )
  function rentals(extra: Record<string, unknown> = {}, show = true) {
    return (
      <HeadingCountProvider>
        <Probe />
        {show && (
          <SellerListings
            listings={PAGE}
            sortable
            serverScope={{ params: { category: 'rentals' }, total: 63730, pageSize: 60 }}
            stripEnd={<a href="/?category=rentals" rel="nofollow" aria-label="Filters" />}
            phoneOneRow={{ chips: CHIPS }}
            {...extra}
          />
        )}
      </HeadingCountProvider>
    )
  }
  const strip = () => document.querySelector('[data-slot="tabs"]')!

  it('the strip is one horizontal scroller below sm: one axis, its hit-area room kept, never wrapping, never touch-pan', () => {
    render(rentals())
    const t = tokens(strip())
    expect(t).toEqual(expect.arrayContaining(['max-sm:overflow-x-auto', 'max-sm:overflow-y-hidden', 'max-sm:overscroll-x-contain', 'max-sm:py-1', 'scrollbar-none', 'border-b']))
    expect(t).not.toContain('max-sm:flex-wrap')
    expect(t).not.toContain('max-sm:gap-y-1')
    expect(t.filter((c) => /touch-/.test(c))).toEqual([])
  })

  it('DOM order = visual order: pill → tablist → Filters → the page\'s chips, these phones only', () => {
    render(rentals())
    const pill = screen.getByRole('combobox', { name: /Sort by/ }).parentElement!
    const list = screen.getByRole('tablist')
    const filters = screen.getByRole('link', { name: 'Filters' })
    const map = screen.getByRole('link', { name: 'Map' })
    const box = map.parentElement!
    const before = (a: Node, b: Node) => !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING)
    expect(before(pill, list)).toBe(true)
    expect(before(list, filters)).toBe(true)
    expect(before(filters, box)).toBe(true)
    expect(box.parentElement).toBe(strip())
    expect(tokens(box)).toEqual(expect.arrayContaining(['flex', 'shrink-0', 'items-center', 'gap-2', 'sm:hidden']))
    expect(Array.from(box.querySelectorAll('a')).map((a) => a.getAttribute('href'))).toEqual(['/?category=rentals&homes=1&view=map', '/c/rentals/go-vap'])
  })

  it('the count is in no strip: the announced copy is the first child, sr-only below sm; the sentence still stands from sm', () => {
    render(rentals())
    expect(strip().querySelector('[aria-live]')).toBeNull()
    const root = document.querySelector('[data-listings-ready], .space-y-4')!
    const first = root.firstElementChild!
    expect(first.tagName).toBe('P')
    expect(tokens(first)).toEqual(['sr-only', 'sm:hidden'])
    expect(first.getAttribute('aria-live')).toBe('polite')
    expect(first.textContent).toBe('60 of 63,730')
    expect(before(first, strip())).toBe(true)
    expect(tokens(screen.getByText('Showing 60 of 63,730 listings.'))).toContain('max-sm:hidden')
    function before(a: Node, b: Node) { return !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) }
  })

  // ⛔ The TOTAL since build 7 (owner-approved 2026-11-15, cook r07 rentals — heading-count.tsx `headingCountText`): the heading line
  // says "63,730 listings" through a sort and Show more; the announced copy keeps the short count of what is on screen.
  it('publishes the scope\'s total to the heading line — before, during and after a sort, and after Show more; the live copy counts the screen', async () => {
    let release: (v: unknown) => void = () => {}
    const second = Array.from({ length: 60 }, (_, i) => card(`p2-${i}`, 1_000 + i))
    let call = 0
    vi.stubGlobal('fetch', vi.fn(() => {
      call++
      if (call === 1) return new Promise((r) => { release = r })
      return Promise.resolve({ ok: true, json: async () => ({ listings: second, total: 63730 }) })
    }))
    render(rentals())
    const live = () => document.querySelector('p.sr-only[aria-live]')!.textContent
    expect(probe()).toBe('63,730 listings')
    expect(live()).toBe('60 of 63,730')
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(live()).toBe('Searching…'))
    expect(probe()).toBe('63,730 listings')
    release({ ok: true, json: async () => ({ listings: PAGE.map((l) => card(`s-${l.id}`, l.price)), total: 63730 }) })
    await waitFor(() => expect(live()).toBe('60 of 63,730'))
    expect(probe()).toBe('63,730 listings')
    await userEvent.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(live()).toBe('120 of 63,730'))
    expect(probe()).toBe('63,730 listings')
  })

  it('a failed query hides it (null, never the seed), as the in-strip count did', async () => {
    stubFetch(() => 'fail')
    render(rentals())
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    await waitFor(() => expect(screen.getByText("Couldn't load listings.")).toBeTruthy())
    expect(probe()).toBe('null')
  })

  it('on unmount it hides', () => {
    const { rerender } = render(rentals())
    expect(probe()).toBe('63,730 listings')
    rerender(rentals({}, false))
    expect(probe()).toBe('null')
  })

  it('sortable=false: no announced copy and no count published; the sentence shows at every width', () => {
    render(rentals({ sortable: false }))
    expect(document.querySelector('p.sr-only[aria-live]')).toBeNull()
    expect(probe()).not.toMatch(/\d/)
    expect(tokens(screen.getByText('Showing 60 of 63,730 listings.'))).not.toContain('max-sm:hidden')
  })

  // The list-head MARKER on the wide one-row page: it held /c/rentals' free-check line (build 7) until the renters' availability
  // check was removed (2026-11-25); empty now, it stays as the box the floating Map watches (map-float.test).
  it('the list-head marker: wide one-row page only, empty, right after the strip and before the grid, phones only', () => {
    // (Unpinned here: PinnedStrip's scroll hook needs the app router. The page pins it; the order is the same either way.)
    render(rentals({ phoneWide: true }))
    const head = document.querySelector('[data-list-head]')!
    expect(head.childNodes).toHaveLength(0)
    expect(tokens(head)).toEqual(['sm:hidden'])
    expect(head.getAttribute('aria-hidden')).toBe('true')
    expect(head.previousElementSibling).toBe(strip())
    const grid = screen.getAllByTestId('card')[0]
    expect(!!(head.compareDocumentPosition(grid) & Node.DOCUMENT_POSITION_FOLLOWING)).toBe(true)
  })

  it('no marker on the two-up grid: nothing is drawn between the strip and the grid', () => {
    render(rentals())
    expect(document.querySelector('[data-list-head]')).toBeNull()
  })

  it('without a provider: no throw, the strip is still one row, the announced copy is still there', () => {
    render(
      <SellerListings
        listings={PAGE}
        sortable
        serverScope={{ params: { category: 'rentals' }, total: 63730, pageSize: 60 }}
        phoneOneRow={{ chips: CHIPS }}
      />,
    )
    expect(tokens(strip())).toContain('max-sm:overflow-x-auto')
    expect(document.querySelector('p.sr-only[aria-live]')!.textContent).toBe('60 of 63,730')
  })

  it('without phoneOneRow inside a provider: nothing published, the count stays on the row', () => {
    render(
      <HeadingCountProvider>
        <Probe />
        <SellerListings listings={PAGE} sortable serverScope={{ params: { category: 'electronics' }, total: 63730, pageSize: 60 }} />
      </HeadingCountProvider>,
    )
    expect(probe()).toBe('undefined')
    expect(strip().contains(screen.getByText('60 of 63,730'))).toBe(true)
    expect(document.querySelector('p.sr-only[aria-live]')).toBeNull()
  })
})

describe('SellerListings as a paged continuation with no controls', () => {
  // The "More on eno.vn" grid under a storefront opts out of search and sort. Before the fix the
  // no-controls shortcut returned a bare grid and silently dropped Show-more, capping it at page one.
  it('still offers Show more, and asks for the next page in the SAME scope and sort', async () => {
    const urls = stubFetch(() => ({ listings: [card('next-0', 1)], total: 76000 }))
    render(
      <SellerListings
        listings={PAGE}
        initialSort="relevance"
        serverScope={{ params: { excludeSeller: 's1' }, total: 76000, pageSize: 60 }}
      />,
    )
    expect(screen.queryByLabelText('Search this seller')).toBeNull()
    expect(screen.queryByRole('tab', { name: /price/i })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(urls.length).toBe(1))
    const u = new URL(urls[0], 'http://x')
    expect(u.searchParams.get('excludeSeller')).toBe('s1')
    expect(u.searchParams.get('offset')).toBe('60')
    // 'relevance' travels as the balanced blend the API interleaves sellers under — not literal recency.
    expect(u.searchParams.get('sort')).toBe('newest')
  })

  it('stays a bare grid when there is nothing further to load (district pages with one listing)', () => {
    render(<SellerListings listings={[card('only', 1)]} serverScope={{ params: { category: 'c' }, total: 1, pageSize: 24 }} />)
    expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull()
    expect(screen.queryByText(/listing\./)).toBeNull()
  })
})

/**
 * /c/teachers (owner, 2026-11-12, "build 2"): every teacher card reserves a proof line, 18px the plain skeleton does not
 * have — so while a sort is on its way the grid's placeholders carry the skeleton's proof bar there, and only there.
 */
describe('SellerListings sort placeholders on the teachers category', () => {
  async function sortInFlight(category: string) {
    vi.stubGlobal('fetch', vi.fn(() => new Promise(() => {})))
    render(<SellerListings listings={PAGE.slice(0, 6)} sortable initialSort="recent" serverScope={{ params: { category }, total: 900, pageSize: 6 }} />)
    await userEvent.click(screen.getByRole('tab', { name: /price/i }))
    const held = Array.from(document.querySelectorAll('div[aria-hidden="true"]')).find((e) => e.querySelector('.skeleton-photo'))!
    expect(held).toBeTruthy()
    expect(held.children.length).toBe(6)
    return held
  }

  it('teachers: every grid placeholder carries the proof bar', async () => {
    const held = await sortInFlight('teachers')
    for (const sk of Array.from(held.children)) expect(sk.querySelectorAll('[data-skeleton-proof]')).toHaveLength(1)
  })

  it('any other category: none does', async () => {
    const held = await sortInFlight('electronics')
    expect(held.querySelectorAll('[data-skeleton-proof]')).toHaveLength(0)
  })
})
