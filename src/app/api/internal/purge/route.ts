import { route } from '@/lib/api/handler'
import { neverStored } from '@/lib/api/internal-caller'
import { purgeRequest, runPurge } from '@/lib/purge-request'

export const dynamic = 'force-dynamic'

/** 3,000 paths (REVALIDATE_CAP) of about 40 bytes, times two. */
const BODY_CAP = 256 * 1024

/** The Rust service wrote something: refresh the pages that show it. Called after its commit; repeating a call is harmless. */
export const POST = neverStored(route(
  { auth: 'internal', body: purgeRequest, maxBodyBytes: BODY_CAP },
  async ({ body }) => ({ purged: runPurge(body) }),
))
