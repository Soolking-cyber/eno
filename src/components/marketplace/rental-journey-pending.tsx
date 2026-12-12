'use client'

import * as React from 'react'
import { useTransition } from 'react'

/**
 * THE PICK THAT HAS NOT LANDED YET (task 18, commit gate round 3). The rent check's pickers update at once, but the journey panel below
 * them shows the server's props for the PREVIOUS pick until `router.replace` renders the new ones. The checker runs that navigation inside
 * `start(...)`: React marks the transition pending exactly while the navigation is in flight and clears it when the new server props
 * render, when the navigation fails, or when the component unmounts. So there is no timer, no module state and no query comparison here
 * (server normalization cannot matter); the panel reads `pending` and acts on nothing while it is true.
 * Without a provider (flag off, or a page that has no panel) `pending` is false and `start` just runs the callback.
 */
type Ctx = { pending: boolean; start: (fn: () => void | Promise<void>) => void }

const IDLE: Ctx = { pending: false, start: (fn) => { void fn() } }
const JourneyPendingContext = React.createContext<Ctx>(IDLE)

export function JourneyPendingProvider({ children }: { children: React.ReactNode }) {
  const [pending, start] = useTransition()
  const value = React.useMemo<Ctx>(() => ({ pending, start }), [pending, start])
  return <JourneyPendingContext.Provider value={value}>{children}</JourneyPendingContext.Provider>
}

export function useJourneyPending(): Ctx {
  return React.useContext(JourneyPendingContext)
}
