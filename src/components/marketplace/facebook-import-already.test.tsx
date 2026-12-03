// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'

vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => ({ user: { id: 'u1' } }) }))
vi.mock('next/navigation', () => ({ useRouter: () => ({ replace: vi.fn() }), useSearchParams: () => new URLSearchParams() }))
vi.mock('@/lib/facebook-signin', () => ({ facebookAvailableHere: () => true, facebookIosApp: () => false, FACEBOOK_DIALOG: 'https://www.facebook.com/dialog/oauth' }))
const { FacebookImportPanel } = await import('./facebook-import-panel')
afterEach(() => { cleanup(); vi.unstubAllGlobals() })
vi.setConfig({ testTimeout: 30_000 })

const server = (over: object, items: object[] = []) => vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ on: true, connected: true, phone: '0901234567', ...over, job: { id: 'j1', status: 'ready', createdAt: new Date().toISOString(), items } }))))
const NOTHING_NEW = /^No new listings to import/
const NOTHING = /no listings for sale on it/

// Owner, 2026-12-03: "why it doesnt show already imported ones and just focus on new listings to import".
describe('Import review: what is already imported', () => {
  it('a folded list that links to each listing, and "no new listings" when there is nothing to review', async () => {
    server({ already: [{ id: 'L1', title: 'Yamaha Exciter', titleVi: null }], alreadyCount: 1, known: 1 })
    render(<FacebookImportPanel />)
    const open = await screen.findByRole('button', { name: 'Already imported: 1' })
    expect(screen.queryByRole('link', { name: 'Yamaha Exciter' })).toBeNull()
    fireEvent.click(open)
    expect((await screen.findByRole('link', { name: 'Yamaha Exciter' })).getAttribute('href')).toBe('/listings/L1')
    expect(screen.getByText(NOTHING_NEW)).toBeTruthy()
    expect(screen.queryByText(NOTHING)).toBeNull()
  })
  it('⛔ right after publishing them all, it never says there was nothing new', async () => {
    server({ already: [{ id: 'L1', title: 'Yamaha Exciter', titleVi: null }], alreadyCount: 1, known: 1 }, [{ id: 'a', status: 'published', fbTitle: 'x', fresh: true }])
    render(<FacebookImportPanel />)
    expect(await screen.findByRole('button', { name: 'Already imported: 1' })).toBeTruthy()
    expect(screen.queryByText(NOTHING_NEW)).toBeNull()
  })
  it('a first import that found nothing says that, with no list', async () => {
    server({ already: [], alreadyCount: 0, known: 0 })
    render(<FacebookImportPanel />)
    expect(await screen.findByText(NOTHING)).toBeTruthy()
    expect(screen.queryByText(NOTHING_NEW)).toBeNull()
    expect(screen.queryByRole('button', { name: /^Already imported/ })).toBeNull()
  })
  it('what is already imported could not be read: no claim either way', async () => {
    server({ already: [], alreadyCount: 0, known: null })
    render(<FacebookImportPanel />)
    await screen.findByRole('button', { name: 'Import from Facebook' })
    expect(screen.queryByText(NOTHING)).toBeNull()
    expect(screen.queryByText(NOTHING_NEW)).toBeNull()
  })
  it('a server from before this change: the page still opens', async () => {
    server({})
    render(<FacebookImportPanel />)
    expect(await screen.findByText(NOTHING)).toBeTruthy()
  })
})
