# src/lib/visa/

Loads when working under `src/lib/visa/`.

⚠️ `visaPayloadSchema` is `z.object()`, not `.strict()`: zod silently STRIPS a key it does not know, and every save
re-encrypts the row, so dropping or renaming a payload field deletes it from stored applications with no error and no log.
`crypto.ts`'s envelope format and its `eno-forum:visa-payload:v1` AAD never change: stored rows were written with them.

The pairing with the old forum app's copies (`sync:visa`, sync-pairs.test.ts) ended with that app on 2026-12-22
(git tag `forum-archive`): these files are edited directly.
