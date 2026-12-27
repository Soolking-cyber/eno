# Operations index

Read from the code and the server on **2026-12-27**. Start here when something is wrong; each line names the file that decides.

<!-- docs-lint-allow: names retired platforms only to call them history -->
Anything older that says Vercel, Cloud Run, Cloud Scheduler, hosted Supabase or "two editions" is history.

## What runs, and where

| Part | Where | Decided by |
|---|---|---|
| eno.vn (Next on Bun) | our server in Vietnam, container `eno-vn-app`, loopback :3001 | `infra/vn-node/eno-deploy.sh`, `apps.compose.yml` |
| Some read addresses in Rust | same server, loopback :3003 | `rust/routes.toml`, `infra/vn-node/rs/README.md` |
| Database, sign-in, files, realtime (self-hosted Supabase) | same server, behind `sb.eno.vn` | `infra/vn-node/nginx/eno.conf` |
| Edge: DNS, cache, bot checks | Cloudflare | `infra/cloudflare/` |
| Mail for eno.vn | same server | `infra/vn-node/job-mailbox/` |
| eno.forum | Reach, a separate app in its own tree. Not built from this repository since 2026-11-26 | |

## When something is wrong

| Question | Look at |
|---|---|
| Did a deploy break it? | `infra/vn-node/deploy-gate/README.md`: the watch after a deploy, and going back |
| Did a scheduled job fail, or stop being scheduled? | `infra/vn-node/job-watch/README.md`; what should run: `infra/vn-node/cron/install-cron-timers.sh` |
| Is the whole server or its mail down? | the red run of `.github/workflows/outside-check.yml` (GitHub emails the owner) |
| Restore the database | `infra/vn-node/eno-backup.README.md`. A weekly drill (`eno-restore-drill`) restores the newest dump into a scratch database |
| Personal data may have leaked | [privacy-incident.md](./privacy-incident.md) |
| A package has an advisory | `.github/workflows/audit.yml`, then "Dependency advisories" in [security-checklist.md](./security-checklist.md) |
| Sign-in settings of the running server | `bash infra/vn-node/check-auth-hardening.sh` (reads only) |

⛔ **Going back to a release before 2026-12-27:** first take the three sign-in locations out of the live `eno.conf` (its comment at
`/auth/v1/verify` says which). An older app cannot check codes that arrive there.

## Copies of the data

- Every night a full dump, kept 14 days on the server, checked to be readable; every week a restore drill.
- The second copy is the hosting provider's own backup of the whole server (owner's decision, 2026-12-22). The script's upload to a
  store of our own stays switched off, so its nightly "no off-box copy" line is expected.

## What is deleted, and when

| What | After | Job |
|---|---|---|
| Business registration scans | 30 days after the decision | `business-verification-retention` |
| Passport documents of old visa cases | their own deadline | `visa-retention` |
| School proofs, teacher drafts | their own deadline, 90 days | `school-proof-retention`, `teacher-draft-retention` |
| Files of deleted rows | next night | `storage-tombstones` |
| Web server logs | 400 days; the access logs without what a query carries | `infra/vn-node/nginx/logrotate-nginx.conf`, `log_format eno` in `eno.conf` |

Job watch reports it when one of the first five is switched off or fails.

## Who may do what in the database

| Login | Used by | Reach |
|---|---|---|
| the app's | the Next app and its scheduled jobs | every table; the app's own checks decide |
| `eno_rust` | the Rust service | only the columns and commands in `scripts/db-gate/grants.toml`, held by row security as well |
| `anon`, `authenticated` | browsers, through the gateway | row security (`scripts/rls-guard.sql`) |
| the owner's | schema changes and support, by hand | `prisma/CLAUDE.md` |

Each address that moves to Rust leaves the first line for the second. That is the plan for narrowing it: no blanket change of the
app's login.

## Not confirmed here

- The list of companies that receive personal data, and the agreements with each: `docs/compliance/pdpl-dossier-draft.md` still describes
  the hosting before August 2026. The privacy owner has to redo it.
