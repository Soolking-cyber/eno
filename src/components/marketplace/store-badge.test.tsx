// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'

const copyText = vi.hoisted(() => vi.fn())
vi.mock('@/lib/copy-text', () => ({ copyText }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
const { HandleEditor } = await import('./handle-editor')
afterEach(() => { cleanup(); copyText.mockReset(); vi.unstubAllGlobals() })

const badge = () => screen.queryByRole('button', { name: 'Copy code' })

describe('Settings › Handle: the badge for a shop’s own website', () => {
  it('one button copies the code, with the link the server gave the shop', async () => {
    copyText.mockResolvedValue(true)
    render(<HandleEditor target="seller" initial="goplus" shareUrl="https://eno.vn/goplus" />)
    fireEvent.click(badge()!)
    expect(await screen.findByRole('button', { name: 'Copied' })).toBeTruthy()
    expect(copyText.mock.calls[0][0]).toContain('<a href="https://eno.vn/goplus">')
    expect(screen.queryByText(/<a href=/)).toBeNull()
  })

  it('shows the code to select by hand when the clipboard refuses', async () => {
    copyText.mockResolvedValue(false)
    render(<HandleEditor target="seller" initial="goplus" shareUrl="https://goplus.eno.vn" />)
    fireEvent.click(badge()!)
    expect(await screen.findByText(/<a href="https:\/\/goplus\.eno\.vn">/)).toBeTruthy()
  })

  it('after a rename the code carries the new address, and no badge shows while the name is being typed', async () => {
    copyText.mockResolvedValue(true)
    vi.stubGlobal('fetch', vi.fn(async (u: string) => new Response(JSON.stringify(
      String(u).startsWith('/api/handle/check') ? { available: true } : { handle: 'newname', url: 'https://newname.eno.vn' },
    ))))
    render(<HandleEditor target="seller" initial="goplus" shareUrl="https://goplus.eno.vn" />)
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'newname' } })
    expect(badge()).toBeNull()
    const save = screen.getByRole('button', { name: 'Save' })
    await waitFor(() => expect(save.hasAttribute('disabled')).toBe(false))
    fireEvent.click(save)
    await waitFor(() => expect(badge()).toBeTruthy())
    fireEvent.click(badge()!)
    await waitFor(() => expect(copyText.mock.calls[0]?.[0]).toContain('<a href="https://newname.eno.vn">'))
  })

  it('a person without a shop, and a shop without a handle, see none', () => {
    render(<HandleEditor target="profile" initial="someone" />)
    expect(badge()).toBeNull()
    cleanup()
    render(<HandleEditor target="seller" initial={null} />)
    expect(badge()).toBeNull()
  })
})
