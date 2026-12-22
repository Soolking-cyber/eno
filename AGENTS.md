# Agent orientation — what is deployed, from where (verified 2026-09-05)

- **One codebase, deployed twice.** The repository ROOT is the whole product. It is built into two
  images on the VN box — `eno-vn` (eno.vn, the licensed marketplace, :3001) and `eno-forum`
  (eno.forum, marketplace + visa/itinerary/PayPal, :3002) — by `infra/vn-node/eno-deploy.sh`, the
  only path to users. An edition flag inlined at BUILD time decides which surfaces exist in each
  image; see the "Shipping" section of CLAUDE.md for the legal boundary and its leak modes.
- **A push is not a deploy.** Nothing deploys automatically from `main`. The owner runs the deploy
  script on the box; it purges Cloudflare's HTML itself (by tag — never purge_everything). Vercel and Cloud Run are retired (July/August
  2026) — a doc that says a push deploys, or names a Vercel project, is describing history.
- **`apps/forum/` was deleted on 2026-12-22** (owner): the old separate eno.forum app, unused since the 2026-07-31 reversal.
  All of it, the Browserbase hosted-prefill flow included, is kept under the git tag `forum-archive`
  (`git checkout forum-archive -- apps/forum`). Its three real SQL migrations (the `visa_*` tables, the `visa-documents`
  bucket, `forum_translations`) moved to `supabase/migrations/`. Lint and tsconfig still ignore the folder: `git rm` leaves
  ignored files (`.next`, `node_modules`) behind in older checkouts.
- **Reviewer seats (codex, agy, fable)** review the STAGED diff via `scripts/second-opinion.mjs`
  at plan and at diff time. They do not commit, push or deploy; the commit hook checks the receipt.
- The former `/Users/mk1e3/eno-forum` checkout and the `Soolking-cyber/eno-forum` repository are
  retired migration history. Never edit, commit, push or deploy from them.

<!-- BEGIN:nextjs-agent-rules -->

# This is NOT the Next.js you know

This version has breaking changes — APIs, conventions, and file structure may all differ from your training data. Read the relevant guide in `node_modules/next/dist/docs/` (resolved from this file's directory; in monorepos the `next` package may not be visible from the repo root) before writing any code. Heed deprecation notices.

This block is written and re-added by `next dev` — verify at `node_modules/next/dist/server/lib/generate-agent-files.js`. Removing it from a diff only re-creates the uncommitted change; committing it with your work keeps the tree clean.

<!-- END:nextjs-agent-rules -->
