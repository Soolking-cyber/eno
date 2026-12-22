import { beforeEach, describe, expect, it, vi } from 'vitest'

const findUnique = vi.fn()
vi.mock('@/lib/db', () => ({ db: { category: { findUnique: (...a: unknown[]) => findUnique(...a) } } }))
const { categoryWhere, resetCategoryIdsForTests } = await import('./category-id')

beforeEach(() => { findUnique.mockReset(); resetCategoryIdsForTests() })

describe('categoryWhere', () => {
  it('filters by the id, and looks a found slug up once', async () => {
    findUnique.mockResolvedValueOnce({ id: 'c1' })
    expect(await categoryWhere('rentals')).toEqual({ categoryId: 'c1' })
    expect(await categoryWhere('rentals')).toEqual({ categoryId: 'c1' })
    expect(findUnique).toHaveBeenCalledTimes(1)
    expect(findUnique).toHaveBeenCalledWith({ where: { slug: 'rentals' }, select: { id: true } })
  })

  it('⛔ an unknown slug still matches nothing, and is asked again', async () => {
    findUnique.mockResolvedValueOnce(null).mockResolvedValueOnce({ id: 'c2' })
    expect(await categoryWhere('new-one')).toEqual({ category: { slug: 'new-one' } })
    expect(await categoryWhere('new-one')).toEqual({ categoryId: 'c2' })
  })

  it('a database error is thrown, never read as "no filter"', async () => {
    findUnique.mockRejectedValueOnce(new Error('down'))
    await expect(categoryWhere('rentals')).rejects.toThrow('down')
  })
})
