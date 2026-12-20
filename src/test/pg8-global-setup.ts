// vitest globalSetup: build src/test/pg8.ts's schema snapshot once, before any test file (cached per schema version).
import { ensureSnapshot } from './pg8-snapshot'

export default async function setup() {
  await ensureSnapshot()
}
