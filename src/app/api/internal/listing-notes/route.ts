import { route } from '@/lib/api/handler'
import { neverStored } from '@/lib/api/internal-caller'
import { takeListingNotes } from '@/lib/core/listing-effects'

export const dynamic = 'force-dynamic'

/** The Rust service took listings down: do what follows. The notes say which, so a repeated call finds nothing and is harmless. */
export const POST = neverStored(route({ auth: 'internal' }, async () => ({ taken: await takeListingNotes() })))
