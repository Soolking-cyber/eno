// See src/test/orm-lazy.ts. Vitest alias for '@prisma/orm-postgres/runtime'.
import { lazyFn } from './orm-lazy'
type Postgres = typeof import('@prisma/orm-postgres/runtime').default
export default lazyFn<Postgres>('@prisma/orm-postgres/runtime', 'default')
