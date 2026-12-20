/**
 * How every Prisma 8 client in eno.vn is built: the app's (`@/lib/db8`) and the test harness's (src/test/pg8.ts) come
 * from this one factory, so the harness tests the options production runs with — the 5 s transaction timeout above all
 * (gate 2026-12-20). No side effects: importing this opens nothing.
 */
import postgres from '@prisma/orm-postgres/runtime'
import { contractFromJson } from '@prisma/orm-postgres/static'
import type { Pool } from 'pg'
import type { Contract } from '@/prisma/contract'
import contractJson from '@/prisma/contract.json'

const g = globalThis as unknown as { prisma8Contract?: ReturnType<typeof contractFromJson<Contract>> }

/** The contract, parsed on first use and once per process (~130 ms; Next evaluates this module in several bundles). */
export function getContract() {
  return (g.prisma8Contract ??= contractFromJson<Contract>(contractJson as never))
}

/**
 * Prisma 7's default interactive-transaction timeout, kept for every Prisma 8 transaction (Prisma 8's own default is
 * none). Prisma 7's `maxWait` (the wait for a connection) has no Prisma 8 counterpart.
 */
export const TRANSACTION_TIMEOUT_MS = 5_000

const log = {
  info() {},
  // CONTRACT.SIGNATURE_MISSING until the database is signed (`prisma db sign`, the owner's call); the rest is worth seeing.
  warn(e: unknown) { if ((e as { code?: string })?.code !== 'CONTRACT.SIGNATURE_MISSING') console.warn('[db8]', e) },
  error(e: unknown) { console.error('[db8]', e) },
}

export function createDb8(pool: Pool) {
  return postgres({ contract: getContract(), pg: pool, log, transactionOptions: { timeout: TRANSACTION_TIMEOUT_MS } })
}

export type Db8 = ReturnType<typeof createDb8>
