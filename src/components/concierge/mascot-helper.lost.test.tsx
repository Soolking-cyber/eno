// @vitest-environment jsdom
import { act, render } from '@testing-library/react'
import { expect, it, vi } from 'vitest'

const at = vi.hoisted(() => ({ user: null as null | { id: string }, openSignIn: vi.fn(), toast: vi.fn() }))
vi.mock('next/navigation', () => ({ usePathname: () => '/en/post' }))
vi.mock('sonner', () => ({ toast: at.toast }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => ({ user: at.user, loading: false, openSignIn: at.openSignIn }) }))
const tr = (en: string) => en
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr }) }))
vi.mock('./mascot-helper-body', () => { throw new Error('the chunk did not arrive') })
vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const { MascotHelper } = await import('./mascot-helper')
const { callMascot, forgetMascotVisit } = await import('@/lib/concierge/mascot-visit')

it('⛔ the bird\'s part did not load: the button still answers, a member with the line, a visitor with the sign-in', async () => {
  const wait = () => act(async () => { await new Promise((r) => setTimeout(r, 60)) })
  at.user = { id: 'me' }
  const one = render(<MascotHelper />)
  act(() => callMascot())
  await wait()
  expect(at.toast).toHaveBeenCalledExactlyOnceWith("I can help once you're done here.")
  expect(at.openSignIn).not.toHaveBeenCalled()
  one.unmount(); forgetMascotVisit()
  at.user = null
  render(<MascotHelper />)
  act(() => callMascot())
  await wait()
  expect(at.openSignIn).toHaveBeenCalledTimes(1)
})
