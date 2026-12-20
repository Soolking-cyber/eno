// See src/test/orm-lazy.ts. Vitest alias for '@prisma/orm-postgres/static'.
import { lazyFn } from './orm-lazy'
type Static = typeof import('@prisma/orm-postgres/static')
export const contractFromJson = lazyFn<Static['contractFromJson']>('@prisma/orm-postgres/static', 'contractFromJson')
