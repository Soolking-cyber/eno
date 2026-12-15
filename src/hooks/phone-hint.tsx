'use client'

import { createContext, type ReactNode } from 'react'

/**
 * The server's guess that this reader holds a phone (browse-document.ts isPhoneRequest), for a page rendered PER REQUEST.
 * ⛔ A CACHED PAGE NEVER SETS IT: one copy goes to every screen, so its first render is the desktop's, as `useIsPhone`, `useMdUp` and
 * `useSmUp` have always answered on the server. With the hint those three start at the phone's answer in the server and
 * hydration renders, so the HTML is the phone's own layout and nothing moves when the real width is read a moment later.
 * A wrong guess (a phone turned sideways, a tablet) costs one re-render, never a mismatch.
 */
export const PhoneHint = createContext(false)

/** For a server page: a context cannot cross from one by itself. */
export function PhoneHintProvider({ phone, children }: { phone: boolean; children: ReactNode }) {
  return <PhoneHint value={phone}>{children}</PhoneHint>
}
