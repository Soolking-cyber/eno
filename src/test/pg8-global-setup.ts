// vitest globalSetup: build src/test/pg8.ts's schema snapshot once, before any test file (cached per schema version).
// ⛔ Never fails the run: a broken schema, a missing Prisma 7 CLI or a PGlite that will not load must not stop the pure
// unit tests. It warns, and only the files that use the real database fail — when they try to build the snapshot
// themselves (written to a temp file and renamed, so a failed or racing build never leaves a broken one). The import is
// inside the try for the same reason: loading PGlite can fail too (gate 2026-12-20).
export default async function setup() {
  try {
    const { ensureSnapshot } = await import('./pg8-snapshot')
    await ensureSnapshot()
  } catch (e) {
    console.warn('[pg8] could not build the test database snapshot; only tests that use src/test/pg8.ts will fail:', e instanceof Error ? e.message : e)
  }
}
