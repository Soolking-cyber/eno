// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render } from '@testing-library/react'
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

describe('Shelf headCards (phone lane)', () => {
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
