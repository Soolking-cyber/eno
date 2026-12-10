import { beforeEach, describe, expect, it, vi } from 'vitest'
import { IMPORT_SELLERS } from '@/lib/import-sellers'
import { SITE_ROBOTS } from '@/lib/site-robots'

const h = vi.hoisted(() => ({ teacher: undefined as { index: false; follow: true } | undefined, asked: [] as unknown[][] }))
vi.mock('@/lib/teachers/search-index', () => ({
  storefrontTeacherRobots: async (...a: unknown[]) => { h.asked.push(a); return h.teacher },
}))

const { storefrontRobots, IMPORTER_STOREFRONT_ROBOTS } = await import('./storefront-robots')

beforeEach(() => {
  h.teacher = undefined
  h.asked = []
})

describe('storefrontRobots — the robots tag of every storefront route', () => {
  it('an importer\'s storefront (another site\'s catalogue) is noindex, follow, whatever it holds', async () => {
    expect(IMPORTER_STOREFRONT_ROBOTS).toEqual({ index: false, follow: true })
    for (const id of ['nhatot-import-seller-0001', 'bds-vn-import-seller-0001', 'vietnamteachingjobs-com-import-seller-0001']) {
      expect(await storefrontRobots(id, 44)).toEqual({ index: false, follow: true })
    }
    // Every id in the one list, the job boards included.
    for (const id of IMPORT_SELLERS) expect(await storefrontRobots(id, 0)).toEqual({ index: false, follow: true })
    expect(h.asked).toEqual([])
  })

  it('a partner\'s or a member\'s shop keeps SITE_ROBOTS, imported rows or not', async () => {
    for (const id of ['cmwgyb5sl0001rjq4yuj9b2sq', 'goplus-partner-seller', 'vehicle-import-seller-theextramile']) {
      expect(await storefrontRobots(id, 3)).toEqual(SITE_ROBOTS)
    }
  })

  it('a teacher-only storefront still carries its profile\'s verdict', async () => {
    h.teacher = { index: false, follow: true }
    expect(await storefrontRobots('s1', 0)).toEqual({ index: false, follow: true })
    expect(h.asked).toEqual([['s1', 0]])
  })
})
