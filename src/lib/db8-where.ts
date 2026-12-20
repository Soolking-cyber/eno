/**
 * Prisma 8 filter types (docs/prisma8-move.md): `Where8<'M'>` is a predicate over model M for `.where(...)` — the type of
 * a hand-written filter. Shared Prisma 7 builders are not twinned: they are compiled (`src/lib/where8/from7.ts`).
 * Type-only: importing this opens nothing.
 */
import type { ModelAccessor, ModelCallbackTools, WhereCallbackResult } from '@prisma/orm-postgres/orm-client'
import type { Contract } from '@/prisma/contract'

/** The model as a `.where` callback sees it: one accessor per field and relation. */
export type Model8<M extends string> = ModelAccessor<Contract, M, 'public'>

/** A Prisma 8 filter over model `M` — the twin of a Prisma 7 `Prisma.<M>WhereInput`. */
export type Where8<M extends string> = (m: Model8<M>, tools: ModelCallbackTools<Contract, M, 'public'>) => WhereCallbackResult<Contract>
