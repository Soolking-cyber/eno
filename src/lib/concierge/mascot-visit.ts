import { useSyncExternalStore } from 'react'
import type { MascotLine } from '@/lib/concierge/mascot-lines'

/**
 * WHAT THE MASCOT REMEMBERS FOR THIS VISIT: closed by its ✕, and the lines already said. sessionStorage, so a new visit starts
 * fresh; module memory where storage is refused. `room` is this page's own: how far the bird and its ✕ reach above their corner,
 * for back-to-top.tsx to stand above it (0: no bird).
 * Tiny on purpose — it ships with every page.
 */
export const MASCOT_VISIT_KEY = 'eno:mascot'
/** `spoke`: "Say it" was pressed, so the line about who hears it has been read. */
type Visit = { closed: boolean; said: readonly MascotLine[]; spoke?: boolean }

let visit: Visit | null = null
let room = 0
let called = false
const subs = new Set<() => void>()
const subscribe = (f: () => void) => { subs.add(f); return () => { subs.delete(f) } }

function read(): Visit {
  if (visit) return visit
  visit = { closed: false, said: [] }
  try {
    const stored = JSON.parse(sessionStorage.getItem(MASCOT_VISIT_KEY) ?? 'null') as Partial<Visit> | null
    if (stored) visit = { closed: stored.closed === true, said: Array.isArray(stored.said) ? stored.said : [], ...(stored.spoke === true ? { spoke: true } : {}) }
  } catch { /* refused or not ours: this page's memory */ }
  return visit
}
function write(next: Visit): void {
  visit = next
  try { sessionStorage.setItem(MASCOT_VISIT_KEY, JSON.stringify(next)) } catch { /* memory only */ }
  subs.forEach((f) => f())
}

export const closeMascot = (): void => write({ ...read(), closed: true })
/** Asked for help by any other button (client.ts askForHelp): the bird is welcome again. */
export function reviveMascot(): void {
  if (read().closed) write({ ...read(), closed: false })
}
/**
 * A signed-out visitor asked for help by another button (client.ts askForHelp): the bird comes, back from its ✕ if need be, and
 * answers as if it had been tapped itself. Where it does not stand, mascot-helper.tsx opens the sign-in.
 */
export function callMascot(): void {
  reviveMascot()
  called = true
  subs.forEach((f) => f())
}
export function answerMascotCall(): void {
  called = false
  subs.forEach((f) => f())
}
export const useMascotCalled = (): boolean => useSyncExternalStore(subscribe, () => called, () => false)

/** ⚠️ `false` while hydrating: a `true` there read as closed-and-asked-back, and the bird came at once instead of at 3 s. */
export const useMascotClosed = (): boolean => useSyncExternalStore(subscribe, () => read().closed, () => false)

export const mascotSpokenTo = (): boolean => read().spoke === true
export const noteSpokenTo = (): void => { if (!read().spoke) write({ ...read(), spoke: true }) }

export const mascotSaid = (): readonly MascotLine[] => read().said
export function noteMascotSaid(line: MascotLine): void {
  if (!read().said.includes(line)) write({ ...read(), said: [...read().said, line] })
}

export function setMascotRoom(px: number): void {
  if (px === room) return
  room = px
  subs.forEach((f) => f())
}
export const useMascotRoom = (): number => useSyncExternalStore(subscribe, () => room, () => 0)

/** For the tests: as a new page load finds it. */
export function forgetMascotVisit(): void { visit = null; room = 0; called = false }
