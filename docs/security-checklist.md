# Security checklist — config gaps that cannot be closed in code

Each item is either a setting outside the repo, or a risk deliberately accepted.
Tick one only when it has been **verified by measurement**, not by intent.

The map of what runs where, and which runbook answers which question: [operations.md](./operations.md).

## Closed (2026-12-27)

- Cloud Scheduler's failing jobs (found 2026-08-22) and the backup blockers before the move belong to the old hosting. The jobs are timers on
  our own server now, read their secret from the running app, and report their failures by email.
- The second copy of the database is the hosting provider's (owner, 2026-12-22).
- `EDGE_SECRET` is set on the server; password self-registration is closed at the web server (`/auth/v1/signup`).
- Emailed sign-in codes are checked through `src/app/api/auth/verify/route.ts`, which counts attempts per account.

## Scheduled removals

- [ ] **Drop the legacy unsubscribe path and the `Profile.unsubscribeToken` column.**
      Unsubscribe tokens are now derived (HMAC over the profile id,
      `src/lib/unsubscribe-token.ts`), so nothing usable is stored. The plaintext
      lookup in `src/app/api/unsubscribe/route.ts` is kept only because emails already
      in inboxes carry the old cuid, and an unsubscribe link that stops working is a
      compliance failure rather than a hardening win. Remove the fallback and the
      column once those digests have aged out — until then the database still holds
      working tokens, so the hardening is partial by design.
      New profiles get no stored value once `scripts/unsubscribe-token-ddl.mjs --apply` has run (after the release that carries it).
      The rest waits for a date from the owner.

## Dependency advisories (audit item 1)

Checked every Monday and on every change of the lockfile by `.github/workflows/audit.yml`; the owner gets its email. An accepted
advisory needs a line here: why, and until when. None today.

`bun audit` = 0 on 2026-12-27 (932 packages). The last ones went with:
- `@capacitor/assets` removed: a splash and icon generator no build uses. `scripts/brand-icons.sh` fetches it by
  its full name and version when somebody runs it by hand; that copy still has its old parts, and the audit
  does not see it. Give it only our own pictures.
- `overrides` in package.json for `tar`, `xcode` (both only inside `@capacitor/cli`) and `effect` (only inside
  `@prisma/config`). Checked with `cap sync` and `cap add` for both platforms, `prisma generate` and `prisma validate`.
  Drop each one when its parent asks for a fixed version itself.

⚠️ `require('sharp/package.json')` throws: sharp's `exports` map forbids it. That is a property of the package,
not a broken install.

## Accepted risks

- **Brand logo SVGs are filtered, not rebuilt**
  (`src/app/api/brands/[slug]/logo/route.ts`). Admin-supplied `logoPath` is handed to
  sharp/librsvg with doctypes, entities, scripts, event handlers, external
  `href`/`src`, `<style>`, `@import` and non-fragment `url()` refused. Enumerating
  badness over markup handed to a parser cannot be proven complete. Since 2026-12-27 only
  drawing elements pass at all, checked against all 44 live logos; attributes are still
  a list of refusals — every naive rule tried on them broke real logos
  (all 44 contain `http://` in xmlns declarations; 22 use `style=`; 5 use `url(#…)`).
- **`<image>` and `<use href="#…">` are refused on that route** even though both are
  legitimate in real logo SVGs. Zero rows use them today, so this fails closed for a
  future upload rather than breaking a current one.
- **The page policy keeps `'unsafe-eval'`.** The document camera's image library (OpenCV, one lazy chunk) builds functions at run time, and a
  page keeps the policy it was loaded with while the visitor moves around, so it cannot be allowed on the verification page alone. It
  goes when that library is rebuilt without run-time code (Emscripten `DYNAMIC_EXECUTION=0`) and a week of `/api/csp-report` is quiet.
