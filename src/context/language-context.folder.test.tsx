// @vitest-environment jsdom
import * as React from 'react'
import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { LanguageProvider, useLanguage } from '@/context/language-context'

/**
 * ⛔ A LANGUAGE FOLDER'S PAGE IS ITS URL'S LANGUAGE (language-context.tsx `folderPage`; gate review 2026-12-02): the mount
 * never swaps it, reloads it or writes a language cookie for it — a Googlebot with an en-US navigator, or a reader who stored
 * English, still reads the Korean page `/ko/…` names. (`serverVariant` alone reads a Korean render as English.)
 */
function Show() {
  return <span data-testid="lang">{useLanguage().lang}</span>
}

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  try { localStorage.removeItem('lang') } catch { /* storage-less env */ }
  document.cookie = 'lang=; max-age=0; path=/'
})

describe('a language folder page in the browser', () => {
  it('a stored English choice and an English device leave the Korean page Korean, with no cookie written', async () => {
    try { localStorage.setItem('lang', 'en') } catch { /* storage-less env */ }
    vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['en-US', 'en'])
    await act(async () => { render(<LanguageProvider initialLang="ko"><Show /></LanguageProvider>) })
    expect(screen.getByTestId('lang').textContent).toBe('ko')
    expect(document.cookie).not.toMatch(/(?:^|;\s*)lang=/)
  })

  it('an English page still adopts a Korean device (the plain URL\'s client swap, unchanged)', async () => {
    vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['ko-KR', 'ko'])
    await act(async () => { render(<LanguageProvider initialLang="en"><Show /></LanguageProvider>) })
    expect(screen.getByTestId('lang').textContent).toBe('ko')
  })
})
