/**
 * Vitest only: Prisma 8's entry points, loaded when FIRST CALLED instead of when a module importing them is evaluated.
 * vitest.config.ts aliases `@prisma/orm-postgres/runtime`, `/static` and `/orm-client` to the three files below. Each
 * costs 0.5–1.3 s to load (they share chunks; arktype alone ~0.4 s), and vitest runs each test file in a fresh process:
 * without this, every test file whose imports merely reach `@/lib/db8` or a ported module paid that, and tests with a
 * 5 s limit around a dynamic import timed out (2026-12-20). The app imports them statically (bundled by Next); only
 * tests come through here. Node's own require loads the real ESM modules synchronously.
 */
import { createRequire } from 'node:module'

const load = createRequire(import.meta.url)
const cache = new Map<string, Record<string, unknown>>()

/** A function export of `spec`, resolved on its first call. */
export function lazyFn<F extends (...args: never[]) => unknown>(spec: string, name: string): F {
  return ((...args: never[]) => {
    let mod = cache.get(spec)
    if (!mod) cache.set(spec, (mod = load(spec) as Record<string, unknown>))
    const fn = mod[name]
    if (typeof fn !== 'function') throw new Error(`orm-lazy: ${spec} has no function export "${name}" — add it to src/test/orm-lazy*.ts`)
    return (fn as F)(...args)
  }) as F
}
