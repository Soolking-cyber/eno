/**
 * A SENTENCE TYPED AFTER THE MASCOT'S "TYPE INSTEAD" IS ITS TO UNDERSTAND (owner, 2026-12-31: mascot-search.tsx), as if it had been
 * said. The mascot asks for it when it opens the search; the header (header.tsx) hands over the one submitted there. A search the
 * person opens by hand is the plain search, as ever. Tiny on purpose: it ships with the header.
 */
let take: ((sentence: string) => void) | null = null
let leaving: ReturnType<typeof setTimeout> | undefined

export function expectTyped(f: ((sentence: string) => void) | null): void {
  clearTimeout(leaving)
  take = f
}
/** The header's submit: true when the mascot took it. */
export function giveTyped(sentence: string): boolean {
  if (!take || !sentence.trim()) return false
  const f = take
  expectTyped(null)
  f(sentence)
  return true
}
/** The search closed, or its header went: over, unless the next header (a loading screen giving way to the page) opens it at once. */
export function typedSearchClosed(): void {
  if (take) leaving = setTimeout(() => { take = null }, 1_000)
}
export const typedSearchOpen = (): void => clearTimeout(leaving)
