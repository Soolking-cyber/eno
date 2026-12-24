// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('next/navigation', () => ({ useRouter: () => ({ refresh: () => {} }) }))
vi.mock('next/link', () => ({
  default: ({ children, scroll: _s, prefetch, ...p }: { children: React.ReactNode; scroll?: boolean; prefetch?: boolean; href: string }) => <a data-prefetch={String(prefetch)} {...p}>{children}</a>,
}))

import { SupportInbox, type SupportThreadRow } from './support-inbox'

const row = (id: string, over: Partial<SupportThreadRow> = {}): SupportThreadRow => ({
  id, who: `Person ${id}`, waId: null, lastInboundAt: null, preview: `hello ${id}`, answered: false, lastAt: '2026-12-01T03:00:00.000Z', unread: 0, ...over,
})
const msg = { id: 'm1', fromCustomer: true, body: 'hi', deleted: false, createdAt: '2026-12-01T03:00:00.000Z' }
const a = row('a'), b = row('b', { answered: true })

afterEach(cleanup)

describe('the support inbox', () => {
  it('keeps the list in place when another conversation is opened, and drops the draft', () => {
    const scrollIntoView = vi.fn()
    Element.prototype.scrollIntoView = scrollIntoView
    const { rerender, container } = render(<SupportInbox tab="inbox" rows={[a, b]} open={a} messages={[msg]} />)
    const list = container.querySelector('ul')
    fireEvent.change(screen.getByPlaceholderText('Reply…'), { target: { value: 'for A only' } })
    rerender(<SupportInbox tab="inbox" rows={[a, b]} open={b} messages={[msg]} />)
    expect(container.querySelector('ul')).toBe(list)
    expect((screen.getByPlaceholderText('Reply…') as HTMLTextAreaElement).value).toBe('')
    expect(scrollIntoView).not.toHaveBeenCalled()
  })

  it('never prefetches a conversation (rendering one marks it read) and says who wrote last', () => {
    render(<SupportInbox tab="sent" rows={[a, b]} open={null} messages={[]} />)
    const links = screen.getAllByRole('link')
    expect(links.map((l) => l.getAttribute('href'))).toEqual(['/admin/support?tab=sent&t=a', '/admin/support?tab=sent&t=b'])
    expect(links.every((l) => l.getAttribute('data-prefetch') === 'false')).toBe(true)
    expect(screen.getByText('You: hello b')).toBeTruthy()
  })
})
