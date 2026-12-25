// @vitest-environment jsdom
/** The appeal page: what a refused appeal says (api/report/appeal). */
import * as React from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'

vi.mock('next/navigation', () => ({ useParams: () => ({ id: 'old' }), useRouter: () => ({ push: () => {} }) }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => ({ user: { id: 'u1' }, loading: false }) }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', t: (en: string) => en, tr: (en: string) => en }), useTr: (s: string) => s, Tr: ({ text }: { text?: string }) => <>{text}</> }))
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
vi.mock('@/components/marketplace/localized-link', () => ({ LocalizedLink: ({ children }: { children?: React.ReactNode }) => <a>{children}</a> }))

const { default: Page } = await import('./page')
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('sending an appeal', () => {
  it.each([
    [409, { error: 'newer_report_open' }, 'There is a newer open report about the same item. Once it is decided, you can appeal this one.'],
    [500, { error: 'internal_error' }, 'Could not submit — please try again.'],
  ])('%i %o: says why, and keeps the text to send again', async (status, body, text) => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify(body), { status })))
    render(<Page />)
    fireEvent.change(screen.getByLabelText('Your explanation'), { target: { value: 'I did deliver it' } })
    fireEvent.click(screen.getByRole('button', { name: 'Submit appeal' }))
    expect((await screen.findByRole('alert')).textContent).toBe(text)
    expect((screen.getByLabelText('Your explanation') as HTMLTextAreaElement).value).toBe('I did deliver it')
  })
})
