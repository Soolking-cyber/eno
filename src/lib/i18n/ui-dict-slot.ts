/**
 * ⛔ THE HANDOFF OF A LANGUAGE FOLDER'S UI DICTIONARY FROM THE SERVER-COMPONENT LAYER TO THE SSR PASS (src/lib/lang-pinned.ts
 * LIVE_FOLDERS). A folder page (`/ko/c/rentals`) renders its interface strings on the server, so the tr() calls in client
 * components need the language's `Translation` rows while they render. Those components cannot import the database, and
 * the RSC layer and the SSR layer are separate module graphs in the same Node process, so a module-level cache in one is
 * not the other's. `globalThis` is shared: the root layout primes the slot (ui-dict.server.ts primeUiDict, awaited
 * before it renders <Providers>, so a failure fails the render instead of caching English), and the provider's gate reads
 * it with use() (language-context.tsx MtDictGate).
 * ⚠️ ONE SLOT PER LANGUAGE, NEVER ONE FOR "THE CURRENT PAGE": the process renders Korean and Japanese pages at the same
 * time, and the data is the same for every reader of a language, so a language-keyed map is both safe and shared.
 * ⚠️ CLIENT-SAFE ON PURPOSE (no database, no 'server-only'): the provider imports it. In a browser the map is empty and
 * nothing reads it.
 */
export type UiDict = Readonly<Record<string, string>>

/** A promise React's use() can read without suspending once it has settled (React reads `status` / `value`). */
export type UiDictThenable = Promise<UiDict> & { status?: 'pending' | 'fulfilled' | 'rejected'; value?: UiDict }

export type UiDictSlot = { at: number; dict: UiDictThenable; settled?: UiDict }

const KEY = Symbol.for('eno.uiDict')

export function uiDictSlots(): Map<string, UiDictSlot> {
  const g = globalThis as unknown as Record<symbol, Map<string, UiDictSlot> | undefined>
  return (g[KEY] ??= new Map())
}

/** The language's dictionary promise, or undefined when no layout primed it in this process. */
export function readUiDictSlot(lang: string): UiDictThenable | undefined {
  return uiDictSlots().get(lang)?.dict
}
