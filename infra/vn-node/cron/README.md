# The timers, and which server does their job

`install-cron-timers.sh` writes one systemd timer and one service for each job, and `/opt/eno/bin/eno-cron.sh`, which every service starts. It calls
`/api/cron/<job>` on this machine, past nginx, so the groups of `rust/routes.toml` move none of them. Times are UTC.

    bash infra/vn-node/cron/eno-cron-target.sh status
    bash infra/vn-node/cron/eno-cron-target.sh compare price-stats
    bash infra/vn-node/cron/eno-cron-target.sh on price-stats
    bash infra/vn-node/cron/eno-cron-target.sh off price-stats

## Before the first job

1. The rights of `scripts/db-gate/grants.toml`: `scripts/rust-login-timers.sql`, `scripts/rust-login-timers-2.sql` and `scripts/rust-login-timers-3.sql`, then `role.mjs --apply`.
2. In the settings of the Rust service: `ENO_RS_TIMERS` with the names of the jobs, commas between them, and `CRON_SECRET` as Next has it. A name it does
   not know, or a job that lacks a setting of its own, is left out alone; without a setting all jobs share (`CRON_SECRET`, the edition, the two for Next) none is mounted.
   The log of the start says which and why ("a job is not mounted", "no job is mounted"). `eno-rs-deploy.sh --again` reads them.
3. `ENO_CRON_ONLY=<job> bash install-cron-timers.sh` once, for the new `eno-cron.sh`, which all jobs share. It takes one name. Without one it does nothing: a run for
   every job switches the mail timers off and wants `ENO_CRON_ALL=1`.

Until `on`, every timer calls Next as before. The installer writes `eno-cron.sh` as a new file and renames it: a run of the old one goes on to its end.

## The comparison

`compare` asks Rust for a rehearsal, starts the job in Next, and asks for a second rehearsal. A rehearsal is the job's own statements in one transaction that is
always rolled back (a Zalo number is counted and not erased). The
numbers of the first must be those of Next, and the second must find nothing left to do; for `price-stats` it compares a checksum of every band and badge.
Only numbers are shown. `new-apple` must fit more closely: Rust says before the run what the rows will look like after it, as one checksum (status, price and links of
every new listing of its three shops), Next must leave exactly that, and Rust then finds nothing to change. `on` wants a comparison that fitted, with the release that is live and at most three days old.

`new-apple` reads the shops three times for one comparison, as slowly as every night: about ten minutes. A price that changes in between does not fit; compare again.
Nor does a night in which a shop hangs: Rust calls it a failed one, where Next divides the unreadable pages by all rows and may say it was good.

`secondhand-showcase` is compared by two dry runs, so nothing is written: which listing each side would hide, and what each shop's rows say. ⛔ Rust may only
hide what is too much on a shelf, and never below its size. With every shelf within its size `compare` says "nothing to hide on either side": both
read the same, and no choice was compared. The journal of a run, for the undo (`scripts/secondhand-showcase.ts --rollback`), is its kept answer in
`/var/lib/eno/cron-journals`, whichever server ran; the same lines are in the log of the container: `eno-vn-app` for Next, for Rust `eno-rs-a` or
`eno-rs-b`, whichever was live at that time, so look in both. A deploy replaces a container, log and all. When a second-hand shop comes back (`retired` in `src/lib/partner-stores.ts`), the job needs
functions for its goods first: `off` before that change goes out, or its writes fail and the unit is red.

`price-stats` holds the listings whose badge it sets for as long as the job itself does, about once more a night. Do not compare while a deploy runs.

## One server at a time

- A job has one target. If Rust cannot do it the run fails and is reported like every failed run; nobody asks the other server instead.
- `eno-cron.sh` holds a lock for each such job while it waits for the answer, so a call by hand and the timer do not meet. `job?query` is the same job.
- "Such a job" is one that was compared once, from the start of that comparison on. All others stay with Next as they were: no lock and no mark, and two calls at once both run
  (a deploy calls `indexnow` itself, and its timer may do so at that moment).
- A call that ends without a whole answer leaves a mark, because that server may still be at work. For an hour no *other* server is asked; the two containers of the Rust service count as two.
- ⛔ This is enough for jobs that may run twice. A job that sends something also needs a claim in the database before each message, which both servers respect:
  a lock on this machine does not know what a run that was cut off had sent already.

## A job that deletes what nobody uses

⛔ The login of the Rust service gets **no rows and no error** from a table whose policy is missing. A job that deletes, hides or blanks a thing because *no row
speaks for it* would then do so to all of them. The rule for every such job, before it may move:

1. It refuses when nothing at all speaks for anything and there is something to delete.
2. It has a highest number, and a highest share, for one run.
3. A refusal deletes nothing, fails the run (not 200) and says why in one line; the rehearsal refuses the same way.
4. A test takes the policy away and sees the refusal.

Or its keep-rule is asked inside a function of the database that runs as the owner, where no policy can be missing.

| Job | Today |
|---|---|
| `video-gc` | stays with Next (below). It keeps the rule: refuses without a single clip in a listing, above 200 files, and above 20 when they are more than the clips that listings show. It also fails when the storage names fewer deleted files than it was asked for |
| `school-proof-retention`, `teacher-draft-retention` | the keep-rules are in functions; `outcome_session` goes by age alone, so a missing policy deletes nothing |
| `price-stats` | everything it removes is made again by the next good run; it refuses when it sees no listing at all and there are bands |
| `new-apple` | it deletes nothing. A listing goes off sale because its page says so, under a cap, or because no page confirmed it for a week; links come from a function, and the shop itself must be seen first: without the policy of `Seller` or `Listing` the night fails or finds nothing to do |
| `secondhand-showcase` | it deletes nothing. The function counts the shelf itself, so rows the login does not see hide none too many |
| `storage-tombstones`, `dead-stock` | **not yet**: they ask about eight tables whether anything still needs a file or a listing |
| `listing-tombstone-retention` | **not yet**: an open report keeps the texts |

What a run that is cut off leaves: every statement is whole or not there. The next run finds the rest.

| Job | Cut off half way |
|---|---|
| `price-stats` | bands may be new and badges of the night before; the badges change as one |
| `school-proof-retention` | the later steps wait for the next night |
| `teacher-draft-retention` | four sweeps on their own; a number and its line in the audit log are one transaction |
| `new-apple` | the shops already done stay; the next night reads all of them again |
| `secondhand-showcase` | what is hidden stays hidden and is in the log, for the undo; the next week hides the rest |
| `video-gc` | the files of the calls that were answered are gone, all of them files nobody shows |
| `warm-translations` | the languages already done stay. A translator is paid again only for what was not written |

## Every job, from harmless to important

Port: **ready** = may be named in `ENO_RS_TIMERS`, off; **written, stays with Next** = naming it there mounts nothing; **joined** = written, not mounted, no rights yet; **missing** = a skeleton or nothing. "Dry" = Next has `?dryRun=1`.

| Job | When | What it does | Port | Dry | Before it can move |
|---|---|---|---|---|---|
| `price-stats` | 03:00 | price bands, badge of a card | ready | rehearsal | |
| `warm-translations` | 21:00 | missing translations of the interface and of new listings; paid translators | written, stays with Next | rehearsal | see "What a build carries" |
| `teacher-draft-retention` | 08:45 | old drafts, Zalo codes, browser sessions, sign-in records | ready | rehearsal | |
| `school-proof-retention` | 08:30 | links of decided proofs, superseded votes | ready | rehearsal | |
| `video-gc` | 03:30 | clips no listing shows | written, stays with Next | rehearsal | a storage login that may delete old clips |
| `weekly-digest` | none | answers and does nothing | missing | no | remove it instead |
| `partner-stock` | not installed | answers "skipped" | missing | no | remove it instead |
| `indexnow` | 01:30, 13:30 | tells Bing which addresses changed | joined | yes | reads the site's own sitemaps |
| `school-awards` | 17:10, not enabled | closes a year of awards, for good | joined | no | a rehearsal; once a year, so not around 1 January |
| `calls-sweep` | every minute | ends calls nobody is in; missed-call notices | joined | no | a claim for the notice |
| `classroom-sweep` | every 5 min | ends lessons, builds reports, erases seats | joined | no | a rehearsal |
| `apple-revocations` | 09:15 | gives back Apple tokens of deleted accounts | joined | no | has a lock of its own in the shared table |
| `identity-marks` | 17:05 | tick on a teacher's card | joined | yes | purges pages: the tag `listing-folders:<id>` |
| `listing-tombstone-retention` | 08:00 | texts of removed listings after their time | joined | no | the rule for deleting, a rehearsal; nothing is due before autumn 2027 |
| `storage-tombstones` | 09:00 | deletes files on the list, in every bucket | joined | no | the rule for deleting, a rehearsal, a storage login for more buckets, LIKE |
| `dead-stock` | :05, :20, :35, :50 | deletes dead partner listings and their files | joined | yes | the same |
| `business-verification-retention` | 07:30, by hand | scans of decided companies | joined | no | a rehearsal, private files |
| `visa-retention` | 07:00 | papers of old visa requests | missing | no | whether eno.vn still needs it |
| `coffee-prices` | 01:05, 08:05 | prices of 16 lots; a drop tells who saved it | joined | yes | the claim of price drops |
| `affiliate-prices` | 20:00 | prices from a partner's feed | joined | no | a rehearsal |
| `affiliate-crawl` | 21:31 | prices read from two shops, 27 min | joined | no | a rehearsal; longer than a deploy waits |
| `new-apple` | 22:31 | prices and stock of new Apple devices | ready | rehearsal | |
| `secondhand-showcase` | Mon 00:00 | hides what is too much on the shelves of eSIMs and rental cars; the second-hand shops are all retired | ready | yes | only while no second-hand shop is live |
| `haga-sync` | 19:40 | creates, prices and closes a partner's listings | joined | yes | photos, LIKE; has a lock of its own |
| `fb-import` | hourly | sorts imported drafts, deletes old ones | joined | no | a rehearsal, photos, a model reads |
| `job-posts` | no timer: other programs POST to it | stores job posts for `teacher-job-dms` | joined | no | moves with that job |
| `listing-photos` | :20 | reads photos, holds listings, tells sellers | joined | yes | photos, private columns, LIKE |
| `teacher-photo-recheck` | by hand | reads teachers' photos again | missing (its rules are written) | yes | photos |
| `video-reupload-ask` | by hand | asks sellers for a clip again | missing | yes | a claim before each message |
| `licence-holds` | 17:00 to the second | takes listings without a licence down | joined | yes | moderation, LIKE |
| `identity-reconcile` | 02:05 | trust after an identity check; notices | joined | yes | a claim for the notice |
| `ads-reconcile` | every 10 min | settles or closes paid ads | joined | no | money: a claim for each payment |
| `social-daily` | by hand | posts of the day | missing | no | a claim before each post |
| `trustpilot-invite` | 03:15 | one notice an account | joined | yes | a claim before each message |
| `job-dms-invite`, `cover-zalo-invite` | 03:00, by hand | one notice a teacher | joined | yes | the same |
| `teacher-job-dms` | every 30 min, 01:00–13:30 | messages teachers about jobs | joined | yes | the same |
| `teacher-schools-ask` | 01:20 | message and email | joined | yes | the same, and its share of the day's emails |
| `teacher-message-emails`, `reply-reminders` | :07 :37, :22 :52 | emails about unread messages | joined | yes | the same |
| `teacher-match-emails` | by hand, after a plan | emails with jobs | joined | no | the same |
| `saved-search-alerts` | 05:00 | notices, emails, pushes | joined | no | the same: two runs at once tell twice. LIKE |
| `daily-reminders`, `digest-daily` | 02:00, 01:45 | emails of the day | joined | no | the same |

Photos, so with the photo process and two gigabytes: `listing-photos`, `teacher-photo-recheck`, `haga-sync`, `fb-import`.
LIKE: under the login of the Rust service Postgres plans it without statistics. Measure each such statement as `eno_rust` first (`rust/crates/eno-listings/src/search_suggest.rs`).

What does not call `/api/cron`, and stays as it is: `eno-apple-siwa-check` 20:40, `eno-docker-prune` 04:30, `eno-edge-nightly-purge` 04:10, `eno-edge-warm` every 8 min,
`eno-image-cache-prune` hourly, `eno-storage-backup` 01:45, `eno-job-mailbox` every 30 min in the day (its posts go to `job-posts`), `eno-job-watch` every 10 min,
`photon-refresh` Sun 05:15, `eno-rs-watchdog` every minute.

## What a build carries

⛔ `video-gc` stays with Next: the storage login of Rust (`scripts/rust-files-role.sql`) deletes only clips of the last two hours, and this job wants those older than a day.

⛔ `warm-translations` stays with Next. For both, `on` refuses and `ENO_RS_TIMERS` with their name does not mount them. It works from the interface texts inside the image (`rust/contract/ui-strings.json`). A deploy of Next alone, with new texts or a new guide, leaves the Rust
image with the old list, and its run would answer 200 without having seen the new texts. Next always has the texts it shows. Comparing the two lists before each run would need a new
address in Next, and the job gains nothing from the move, so it is the last one to go: when the interface itself comes out of the Rust image.
The other jobs that are ready read these lists from their build: the allow-list of `price-stats` (`src/lib/price-fallback.ts`), and for `new-apple` the lines of goods
(`src/lib/new-apple.ts`) and the words that may not go back on sale (`src/lib/ad-banned.ts`, `src/lib/publish-guard.ts`). They change by hand and seldom, never with a guide, and the contract
check watches them. ⚠️ After such a change deploy the Rust service too, before the next night.

⚠️ Some rules are text inside the functions of the database as well: the three shops with new goods and their owners, and the shops that need no licence check. After a change of one of
them run `scripts/rust-login-timers-2.sql` again too; until then a new shop's goods are not written, without an error. Tests compare that file with the code, and nothing compares it
with the server.
