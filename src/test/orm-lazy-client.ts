// See src/test/orm-lazy.ts. Vitest alias for '@prisma/orm-postgres/orm-client'. Every VALUE export the app uses must
// be listed here (a missing one is undefined in tests and fails loudly); type imports need nothing.
import { lazyFn } from './orm-lazy'
type Client = typeof import('@prisma/orm-postgres/orm-client')
export const and = lazyFn<Client['and']>('@prisma/orm-postgres/orm-client', 'and')
export const or = lazyFn<Client['or']>('@prisma/orm-postgres/orm-client', 'or')
export const not = lazyFn<Client['not']>('@prisma/orm-postgres/orm-client', 'not')
