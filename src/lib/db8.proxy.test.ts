import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { pg8 } from '@/test/pg8'

// The REAL `db8` export (a proxy over a client built on first use, db8.ts), not mockDb8(): its traps forward property
// chains, bind methods to the client, and keep a transaction's own client usable (gate 2026-12-20). The proxy finds the
// client on globalThis.prisma8 — here the harness's, so the queries run on the test database.
const g = globalThis as { prisma8?: unknown }

describe('db8 (the proxy the app imports)', () => {
  let db8: typeof import('@/lib/db8').db8
  beforeAll(async () => {
    const t = await pg8()
    await t.reset()
    g.prisma8 = t.db8
    await t.db7.category.create({ data: { id: 'c1', name: 'C', nameVi: 'C', slug: 'c', icon: 'i', color: 'c' } })
    db8 = (await import('@/lib/db8')).db8
  }, 60_000)
  afterAll(async () => {
    delete g.prisma8
    await (await pg8()).close()
  })

  it('forwards a model query chain', async () => {
    expect(await db8.orm.public.Category.where({ id: 'c1' }).select('slug').first()).toEqual({ slug: 'c' })
  })

  it('a transaction runs through the bound method, and its client reads and writes', async () => {
    const slug = await db8.transaction(async (tx) => {
      await tx.orm.public.Category.where({ id: 'c1' }).updateAll({ slug: 'c2' })
      return (await tx.orm.public.Category.where({ id: 'c1' }).select('slug').first())?.slug
    })
    expect(slug).toBe('c2')
    expect(await db8.orm.public.Category.where({ id: 'c1' }).select('slug').first()).toEqual({ slug: 'c2' })
  })

  it('every function member of the client is plain (bind would drop properties of a callable object)', () => {
    const client = g.prisma8 as Record<string, unknown>
    const keys = new Set<string>()
    for (let o: object | null = client; o && o !== Object.prototype; o = Object.getPrototypeOf(o)) {
      for (const k of Object.getOwnPropertyNames(o)) keys.add(k)
    }
    const callableWithProps = [...keys].filter((k) => {
      if (k === 'constructor') return false
      const v = client[k]
      return typeof v === 'function' && Object.getOwnPropertyNames(v).some((p) => !['length', 'name', 'prototype'].includes(p))
    })
    expect(callableWithProps).toEqual([])
    expect('orm' in db8).toBe(true)
  })
})
