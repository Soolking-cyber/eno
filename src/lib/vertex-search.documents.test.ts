import { afterEach, beforeEach, expect, it, vi } from 'vitest'

/** A document of the index that was not written or removed must be heard of; one that is not there is removed already. */
vi.mock('server-only', () => ({}))
vi.mock('google-auth-library', () => ({ GoogleAuth: class { getAccessToken = async () => 'token' } }))

const answers = (status: number) => vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status })))
let v: typeof import('./vertex-search')
beforeEach(async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {})
  for (const [name, value] of ENV) vi.stubEnv(name, value)
  vi.resetModules()
  v = await import('./vertex-search')
})
afterEach(() => { vi.unstubAllEnvs(); vi.unstubAllGlobals(); vi.restoreAllMocks() })

const ENV: Array<[string, string]> = [['GOOGLE_VERTEX_PROJECT', 'p'], ['GOOGLE_VERTEX_CREDENTIALS', '{}'], ['VERTEX_SEARCH_DATASTORE_ID', 'd']]
const doc = { id: 'l1' } as Parameters<typeof import('./vertex-search').upsertListingDocument>[0]

it('is set up in this test', () => expect(v.vertexConfigured()).toBe(true))

it('goes well', async () => {
  answers(200)
  await v.upsertListingDocument(doc)
  await v.deleteListingDocument('l1')
  expect(fetch).toHaveBeenCalledTimes(2)
})

it('says when it did not, and takes a document that is not there for a removed one', async () => {
  answers(503)
  await expect(v.upsertListingDocument(doc)).rejects.toThrow()
  await expect(v.deleteListingDocument('l1')).rejects.toThrow()
  answers(404)
  await expect(v.deleteListingDocument('l1')).resolves.toBeUndefined()
  await expect(v.upsertListingDocument(doc)).rejects.toThrow()
  vi.stubGlobal('fetch', async () => { throw new Error('away') })
  await expect(v.deleteListingDocument('l1')).rejects.toThrow('away')
})

it('the search itself still falls back in silence', async () => {
  answers(503)
  expect(await v.importListingDocuments([doc])).toBe(0)
})
