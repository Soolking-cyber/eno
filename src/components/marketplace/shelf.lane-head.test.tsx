// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, waitFor } from '@testing-library/react'
import { renderToString } from 'react-dom/server'
import { act } from 'react'

vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))

import { Shelf, LANE_HEAD } from './shelf'

;(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} }

/**
 * ⚡ A phone lane drawn in the server HTML sends its first cards only (shelf.tsx useLaneHead, owner 2026-11-29): the rest are
 * placeholders of the card's own size until the lane is touched (never at idle: the swipe is the moment).
 */
const cards = Array.from({ length: 8 }, (_, i) => <div key={i} data-card={i}>{String(i)}</div>)

/** A width in rem: what `(max-width: …)` answers here (after-load-idle.ts asks it whether this is a phone). */
const width = (rem: number) => vi.stubGlobal('matchMedia', (q: string) => ({ matches: rem <= Number(/max-width: ([\d.]+)rem/.exec(q)?.[1] ?? 0), media: q, addEventListener() {}, removeEventListener() {} }))

describe('Shelf headCards (phone lane)', () => {
  beforeEach(() => width(24))
  afterEach(() => { cleanup(); vi.unstubAllGlobals() })

  // ⛔ A computer's home opens on these lanes too (2026-12-24, hub question 69): its row shows four, so it fills without a touch.
  it('on a computer every card is drawn at an idle moment, untouched', async () => {
    width(80)
    const { container } = render(<Shelf title="Trending" look="lane" headCards={LANE_HEAD}>{cards}</Shelf>)
    expect(container.querySelectorAll('[data-card]')).toHaveLength(LANE_HEAD)
    // The lane is on the page (jsdom lays nothing out, and queueIdleOpen skips a place with no box).
    container.querySelector('[data-shelf-items]')!.getClientRects = () => [{}] as unknown as DOMRectList
    await waitFor(() => expect(container.querySelectorAll('[data-card]')).toHaveLength(cards.length), { timeout: 3000 })
  })

  it('the server HTML holds the first LANE_HEAD cards and a placeholder for each of the rest', () => {
    const html = renderToString(<Shelf title="Trending" look="lane" headCards={LANE_HEAD}>{cards}</Shelf>)
    expect(html.match(/data-card=/g)).toHaveLength(LANE_HEAD)
    expect(html).toContain('data-card="0"')
    expect(html).not.toContain(`data-card="${LANE_HEAD}"`)
    expect(html.match(/skeleton-still/g)).toHaveLength(cards.length - LANE_HEAD)
  })

  it('a touch on the lane mounts every card', async () => {
    const { container } = render(<Shelf title="Trending" look="lane" headCards={LANE_HEAD}>{cards}</Shelf>)
    expect(container.querySelectorAll('[data-card]')).toHaveLength(LANE_HEAD)
    await act(async () => { fireEvent.pointerDown(container.querySelector('[data-shelf-items]')!) })
    expect(container.querySelectorAll('[data-card]')).toHaveLength(cards.length)
  })

  it('the cards already drawn are the SAME nodes after the fill (a finger on card 1 keeps its target)', async () => {
    const { container } = render(<Shelf title="Trending" look="lane" headCards={LANE_HEAD}>{cards}</Shelf>)
    const first = container.querySelector('[data-card="0"]')
    await act(async () => { fireEvent.pointerDown(container.querySelector('[data-shelf-items]')!) })
    expect(container.querySelectorAll('[data-card]')).toHaveLength(cards.length)
    expect(container.querySelector('[data-card="0"]')).toBe(first)
  })

  it('a desktop rail (not a lane) and a lane without headCards draw every card at once', () => {
    expect(renderToString(<Shelf title="Trending">{cards}</Shelf>).match(/data-card=/g)).toHaveLength(cards.length)
    expect(renderToString(<Shelf title="Trending" look="lane">{cards}</Shelf>).match(/data-card=/g)).toHaveLength(cards.length)
  })
})
