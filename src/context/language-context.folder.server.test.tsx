// @vitest-environment node
import * as React from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ServerInsertedHTMLContext } from 'next/dist/shared/lib/server-inserted-html.shared-runtime'

/**
 * ⛔ A LANGUAGE FOLDER'S PAGE RENDERS ITS INTERFACE IN ITS LANGUAGE ON THE SERVER, AND THE BROWSER HYDRATES THE SAME TEXT
 * (src/lib/lang-pinned.ts LIVE_FOLDERS; language-context.tsx MtDictGate). Node environment, so `window` is undefined
 * exactly as in SSR. The root layout's priming is stood in for by filling the slot (src/lib/i18n/ui-dict-slot.ts).
 */
const DICT = { 'Post a listing': '매물 등록', 'Homes picked for you': '추천 매물', 'Close </script><b>': '닫기 </script><b>' }

async function primed(dict: Record<string, string> | null) {
  const { uiDictSlots } = await import('@/lib/i18n/ui-dict-slot')
  uiDictSlots().clear()
  if (!dict) return
  const p = Promise.resolve(dict) as import('@/lib/i18n/ui-dict-slot').UiDictThenable
  p.status = 'fulfilled'
  p.value = dict
  uiDictSlots().set('ko', { at: Date.now(), dict: p, settled: dict })
}

/** Render like Next does: collect the inserted-HTML callbacks, then call them as a flush would. */
async function render(node: React.ReactElement): Promise<{ html: string; inserted: string }> {
  const { renderToReadableStream, renderToStaticMarkup } = await import('react-dom/server')
  const callbacks: (() => React.ReactNode)[] = []
  const stream = await renderToReadableStream(
    <ServerInsertedHTMLContext.Provider value={(cb: () => React.ReactNode) => { callbacks.push(cb) }}>{node}</ServerInsertedHTMLContext.Provider>,
  )
  await stream.allReady
  const html = await new Response(stream).text()
  const inserted = callbacks.map((cb) => renderToStaticMarkup(<>{cb()}</>)).join('')
  // A second flush has nothing new to send: every entry is shipped once.
  const again = callbacks.map((cb) => renderToStaticMarkup(<>{cb()}</>)).join('')
  expect(again).toBe('')
  return { html, inserted }
}

afterEach(async () => {
  const { uiDictSlots } = await import('@/lib/i18n/ui-dict-slot')
  uiDictSlots().clear()
  delete (globalThis as { __enoMt?: unknown }).__enoMt
})

describe('a language folder page on the server', () => {
  it('renders tr() and <Tr> in the folder language and ships exactly the strings it used', async () => {
    await primed(DICT)
    const { LanguageProvider, Tr, useLanguage } = await import('@/context/language-context')
    function Probe() {
      const { tr } = useLanguage()
      // Through variables, so scripts/gen-ui-strings.mjs does not harvest test-only copy into the real catalogue.
      const [picked, missing, hostile] = ['Homes picked for you', 'Not in the dictionary', 'Close </script><b>']
      return <p>{tr('Post a listing', 'Đăng tin')} · <Tr text={picked} /> · {tr(missing)} · {tr(hostile)}</p>
    }
    const { html, inserted } = await render(<LanguageProvider initialLang="ko"><Probe /></LanguageProvider>)
    expect(html).toContain('매물 등록')
    expect(html).toContain('추천 매물')
    expect(html).toContain('Not in the dictionary')
    // The inline script cannot be closed early by a string in it.
    const scripts = [...inserted.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1])
    expect(scripts).toHaveLength(1)
    expect(scripts[0]).not.toContain('</script')
    // Run it as the browser would, then drain it the way the browser's first tr() does.
    new Function('self', scripts[0])(globalThis)
    const { drainMtSeed, trCache } = await import('@/lib/i18n/mt-client')
    expect(drainMtSeed()).toBe(true)
    expect(trCache.get('ko Post a listing')).toBe('매물 등록')
    expect(trCache.get('ko Homes picked for you')).toBe('추천 매물')
    expect(trCache.get('ko Close </script><b>')).toBe('닫기 </script><b>')
    expect(trCache.has('ko Not in the dictionary')).toBe(false)
    expect(drainMtSeed()).toBe(false)
  })

  it('an English or Vietnamese page ships nothing and never reads a dictionary', async () => {
    await primed(null)
    const { LanguageProvider, Tr } = await import('@/context/language-context')
    const { html, inserted } = await render(<LanguageProvider initialLang="en"><p><Tr text="Rentals" /></p></LanguageProvider>)
    expect(html).toContain('Rentals')
    expect(inserted).toBe('')
  })

  it('⛔ no primed dictionary FAILS the render — never an English page cached under `/ko/`', async () => {
    await primed(null)
    const { LanguageProvider, Tr } = await import('@/context/language-context')
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {})
    const err: unknown = await render(<LanguageProvider initialLang="ko"><p><Tr text="Rentals" /></p></LanguageProvider>).then(() => null, (e: unknown) => e)
    quiet.mockRestore()
    expect(String((err as Error | null)?.message)).toMatch(/no UI dictionary was primed for ko/)
  })

  it('the provider is the only place the hook is read, from Next\'s own module (a next/navigation mock cannot break it)', async () => {
    const { readFileSync } = await import('node:fs')
    const src = readFileSync(new URL('./language-context.tsx', import.meta.url), 'utf8')
    expect(src).toContain("import { useServerInsertedHTML } from 'next/dist/shared/lib/server-inserted-html.shared-runtime'")
    expect(src).not.toMatch(/useServerInsertedHTML[^\n]*from 'next\/navigation'/)
  })
})
