// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'

vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ tr: (en: string) => en }),
}))
vi.mock('./area-filter', () => ({ WardPicker: () => null, findUnit: () => null }))
import { BusinessProfileEditor } from './business-profile-editor'

afterEach(() => { cleanup(); vi.unstubAllGlobals() })

function editor(hasIdNumber = true, ok = true) {
  const sent: Record<string, unknown>[] = []
  const saved = vi.fn()
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
    sent.push(JSON.parse(String(init.body)))
    return { ok, json: async () => ok ? { ok: true } : { error: 'bad_id_number' } }
  }))
  // An old response can still contain digits during a rolling upgrade.
  const seller = { id: 's1', name: 'A Shop', bio: 'Books', phone: null, avatarUrl: null, location: null,
    hasIdNumber, idNumber: '000000000001' }
  const page = (has: boolean) => <BusinessProfileEditor seller={{ ...seller, hasIdNumber: has }} repName={null} onSaved={saved} />
  const { container, rerender } = render(page(hasIdNumber))
  const refresh = (has: boolean) => rerender(page(has))
  const input = container.querySelector<HTMLInputElement>('#biz-id-number')!
  const bio = container.querySelector<HTMLTextAreaElement>('#biz-bio')!
  const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))
  const save = async () => {
    click('Save changes')
    await waitFor(() => expect(sent).toHaveLength(1))
    if (ok) await waitFor(() => expect(saved).toHaveBeenCalledOnce())
    return sent[0]
  }
  return { input, bio, saved, save, click, container, refresh }
}

describe('business number edits', () => {
  it('never pre-fills or re-posts the stored number on an unrelated edit', async () => {
    const { input, bio, save, container } = editor()
    expect(input.value).toBe('')
    expect(container.innerHTML).not.toContain('000000000001')
    fireEvent.change(bio, { target: { value: 'Records' } })
    expect(await save()).not.toHaveProperty('idNumber')
  })

  it.each([true, false])('submits a new number once, then forgets the digits (existing number %s)', async (prior) => {
    const { input, save } = editor(prior)
    fireEvent.change(input, { target: { value: '000000000002' } })
    expect(await save()).toMatchObject({ idNumber: '000000000002' })
    expect(input.value).toBe('')
    expect(screen.getByRole('button', { name: 'Remove saved number' })).toBeTruthy()
  })

  it('removal requires a deliberate save and can be undone', async () => {
    const { input, click, save, saved } = editor()
    click('Remove saved number')
    expect(input.disabled).toBe(true)
    expect(saved).not.toHaveBeenCalled()
    click('Undo removal')
    expect(input.disabled).toBe(false)
    expect((screen.getByRole('button', { name: 'Save changes' }) as HTMLButtonElement).disabled).toBe(true)
    click('Remove saved number')
    expect(await save()).toHaveProperty('idNumber', null)
    expect(screen.queryByRole('button', { name: 'Remove saved number' })).toBeNull()
  })

  it('fresh data keeps a number being typed and a removal waiting for Save', async () => {
    const { input, click, save, refresh } = editor(false)
    fireEvent.change(input, { target: { value: '000000000002' } })
    refresh(true)
    expect(input.value).toBe('000000000002')
    fireEvent.change(input, { target: { value: '' } })
    click('Remove saved number')
    refresh(false)
    expect(input.disabled).toBe(false)
    refresh(true)
    click('Remove saved number')
    expect(await save()).toHaveProperty('idNumber', null)
  })

  it('keeps a rejected edit available for correction without marking it saved', async () => {
    const { input, save, saved } = editor(true, false)
    fireEvent.change(input, { target: { value: '123' } })
    await save()
    await screen.findByText(/ID\/ERC number should be/)
    expect(saved).not.toHaveBeenCalled()
    expect(input.value).toBe('123')
  })
})
