# The Rust service on the server

| File | Does |
|---|---|
| `eno-rs-deploy.sh` | puts the image CI built into the idle container (slot a = 3003, b = 3013), checks it, tells nginx, keeps the old one for `--rollback` |
| `eno-rs-image.py` | what the deploy reads from GitHub without a login: CI's result, the image's manifest and its attestation |
| `eno-route.sh` | sends a group of addresses to Rust, or back to Next |
| `../../../rust/routes.toml` | the groups, and which of them may be on |
| `eno-route-map.py` | `routes.toml` → the nginx map (needs Python 3.11 or newer) |
| `eno-rs-map.off.conf` | the map with nothing on; `all-off` installs it as it is |
| `eno-rs-route.conf` | what one line inside `location /` of eno.vn includes: requests of a group that is on go to the location below |
| `eno-rs-location.conf` | what one line beside it includes: that location, with its short limits and its mark in the log |
| `eno-rs-watchdog.py`, `.service`, `.timer` | every minute: the live container is not well → `all-off`, an email, then the purge of its addresses. Never switches on |

    bash infra/vn-node/rs/eno-route.sh status
    bash infra/vn-node/rs/eno-route.sh on health
    bash infra/vn-node/rs/eno-route.sh off health
    bash infra/vn-node/rs/eno-route.sh all-off        # at any time, also during a deploy; works without Python, routes.toml, the secret or a running Rust server

Only the host `eno.vn` is mapped, only the plain spelling of an address, and only the methods a group names. Outside `/api/`,
`/.well-known/` and `/feeds/` a group may name only the single files that `eno-route-map.py` lists (`FILES`).

**When Rust is in trouble.** Down, or silent for 15 seconds: a GET or HEAD goes to Next. A write is never sent twice: when Rust is down no
connection is made, so nothing was sent, and Next gets it; it ends as an error when the connection breaks, and after 240 seconds of silence, as at Next, because its work may go on and be paid for. Whatever Rust does answer reaches the visitor. With 502, 503 or 504 a route says that an outside service fails or limits us, and
Next would only ask that service again. Next's own addresses keep their 240 seconds. ⚠️ A GET that may work for longer than 15 seconds
without sending anything must not move before `eno-rs-location.conf` allows for it, and the limit counts for Next too while it stands in.
`/api/geo/boundaries` and `/api/geo/ward-areas` can wait about 30 seconds for a database that hangs. nginx goes to Next before that, which is
fine: they ask no outside service.

**When nginx cannot be told.** On a full disk the map cannot be written, and a mistake in any file of nginx's configuration keeps it from
loading a new one. Then `off <group>` ends with "IS NOT OFF". `all-off` stops the containers `eno-rs-a` and `eno-rs-b` instead: nginx finds
nobody there and asks Next, for writes too. Exit code 4 says that this is so and that Next was seen to answer. Mend
what nginx says, then `all-off` again, and only then deploy Rust again. Until an `off` is proved, the map that nginx may still run is in
`/run/eno-route/map-still-loaded`; the watchdog and `eno-deploy.sh` take it as "on", and `on` and `eno-rs-deploy.sh` refuse.

**Who may switch when.** `on` refuses while a deploy (of Next, Rust or Reach) holds `/var/lock/eno-deploy.lock`. `off` and `all-off` do
not ask for that lock. All of them take `/var/lock/eno-route.lock` for the seconds in which the map changes. An `off` that finds an `on`
or a slot switch at work makes it put the old map back and goes first, which takes a few seconds; that Rust deploy then ends with "nginx
was not switched" and is started again by hand. `all-off` waits 10 seconds at most and then goes on without the lock. Neither ever goes
back to Rust by itself. With exit code 1 the last line says what is true; the same command may be given again at any time.

After a reload the script waits up to 120 seconds for the nginx workers from before it, then purges the addresses of the old and the
new map (at once too, if one is still busy after 5 seconds). No lock is held during that. Exit code 3 (also from `eno-rs-deploy.sh`) means: switched, but a purge is still owed, because it failed or an old worker was
still answering. Run `eno-route.sh purge` a few minutes later; `status` shows whether one is owed.

**Before the first `on` of a group** `rust/routes.toml` must say `on = true` for it, committed, and Next deployed from that commit. The flag
turns a difference between the TypeScript and Rust from a warning into an error in CI, which the deploy gate reads. `on` refuses without it,
and `eno-deploy.sh` refuses a commit without it while the group is on here. On the way back it is the other way round: `off` first, which never
asks for the flag, then `on = false`. `health` needs no flag: it is Rust's own address under `/api/rs/`, and Next has nothing it could differ from.

`on` refuses while the active Rust release is older than the last change to `rust/contract` in the Next that is live: deploy Rust first.
`on` and `slot` then ask the container itself, with the method `PROBE`, for every path the map sends it. So the 405 for a
method nobody uses must have an `Allow` with the methods the route really has (`exports()` in eno-guard writes it); a method that is missing
there cannot be switched on.
A group's `probe_has` in `routes.toml` is an expression for `grep -E` that a line of the probe's answer must match (header lines with
lower-case names, then the body). A route that refuses a guest has `probe_status = 401` beside it, one that only takes a POST `405`: a probe has no session. `on` asks the container for it before the switch and nginx after it. Everything else looks only
at who answers: a release and its rollback (is the new slot asked first?), `off` and `all-off`. A fault of an outside service or of the
database stops none of them, and none of them needs python3 or `routes.toml`. A slot whose release is older than the live rules is moved to all
the same, with a warning.
A rollback to a release that lacks a route of a group that is on is refused for the same reason: switch the group off first.

What a group needs in `/opt/eno/secrets/eno-rs.env` besides the two lines below; without it `on` refuses:

| Groups | Line |
|---|---|
| `canary`, `geo`, `fx`, `robots`, `ads`, `openapi`, `schemamap`, `app-link`, `auth-md`, `pricing-md`, `promo-slides` | none |
| `geo-boundaries`, `geo-ward-areas`, `geo-boundary`, `geocode-search`, `reverse-geocode` | `ENO_RS_DATABASE_URL=postgres://eno_rust:…@<the database container>:5432/<database>` (`scripts/db-gate/role.mjs`) |
| `geocode-suggest` | the same, and `PHOTON_URL=…` if Next has one (else `http://eno-photon:2322`, as Next) |
| `translate` | `ENO_RS_DATABASE_URL`, and every line of the list below that the Next container has |
| `upload`, `upload-video` | `ENO_RS_DATABASE_URL`, and the lines of the next paragraph |

`upload` and `upload-video` are in the container only with `ENO_RS_FILES_KEY`, `ENO_NEXT_URL`, `ENO_INTERNAL_SECRET`, `ADMIN_EMAILS`,
`NEXT_PUBLIC_APP_URL`, `NEXT_PUBLIC_ENO_EDITION`, `NEXT_PUBLIC_SUPABASE_URL` and `NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`; `upload` also needs the
photo process of the image, `mem_limit: 2g` and one of `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `GEMINI_PROJECT`, `GOOGLE_VERTEX_PROJECT`. As Next has them, absent there, absent here (the log of the start names those that are absent):
`HIDDEN_DESK_OWNER_EMAILS`, `MARKETPLACE_ALLOWED_OWNER_EMAILS`, `TRIP_DESK_OWNER_EMAIL`, `VISA_SHOP_OWNER_EMAIL`, `SUPABASE_INTERNAL_FETCH`,
`PHOTO_RULES_WRITE`, `NEXT_PUBLIC_AI_ASSIST`, `GEMINI_API_KEY`, and the `ANTHROPIC_`, `GEMINI_` and `GOOGLE_VERTEX_` lines of `translate`.
Before the first `on`, by the owner: `scripts/rust-login-uploads.sql` as `postgres`, `scripts/rust-files-role.sql` as a superuser (`supabase_admin`), then a token with the role `eno_rust_files` as `ENO_RS_FILES_KEY` (never the
service key, which the service refuses; the SQL file says how to make one, and how to renew it before it ends after 180 days), and `role.mjs --apply`. `on` tries neither the key nor the rights: ask the container itself for one upload
of the own test account first. What each of them may do:

| Login | On | May |
|---|---|---|
| `eno_rust` | `note_untold_photos()`, `keep_told_photos()` | put a new photo of the bucket `listings` on the list of files to delete, and take that note off again. The list itself stays closed |
| `eno_rust` | `desk_seller_ids()`, `people_with_address()`, `trust_basis_of()` | ask, as other groups do already |
| `eno_rust_files` | bucket `listings` | add a file, see it. Never replace or remove one |
| `eno_rust_files` | bucket `listing-videos` | add a file, see it, remove one that is less than two hours old. Never replace one |
| `eno_rust_files` | every other bucket | nothing |
| `eno_rust_files` | the database API | nothing: only the login of the storage server, `supabase_storage_admin`, may become this role |

At most: 3 photos a request from a guest and 8 from a person, 12 MB each and 64 MB together (`client_max_body_size`); 1 request of a person and 2 of an address in work, the next one waits; 136 MB of
forms in memory, those with a photo that a model reads (`ai-classify`, `ai-visual-search`) among them, 38 of them of guests, and one form of more than 17 MB at a time, beside 34 MB of smaller ones; and 2 photo processes for all, of which guests, timers and logos hold one at most, and photos of more than about 25 megapixels one; 20 s for a step, 8 s for one of a guest. An address is
counted by its /64 if it is IPv6. After 95 s the answer is an error. A photo that takes too long or breaks its process is
left out (`unavailable`) and the others are stored; when none could be made the answer is an error. Each photo is on the list of the nightly clean-up before it is stored and comes off it just
before the visitor is told its address, so one that nobody was told of goes, whatever ended the request; only an
answer that is lost in the moment after that leaves its photos behind. A clip goes from the browser straight to the storage, at most 50 MB.

Proposed to the owner, not done: `allowed_mime_types = {image/webp}` for the bucket `listings`, as `listing-videos` has its list. All that the site and the scripts
of this repository put there is WebP (photos, avatars, logos, banners, imports, pictures of guides), and a list is asked for new files only.

`translate` pays for model calls, so its settings are those of Next, line by line (absent there, absent here; nothing refuses if they differ):
`ANTHROPIC_API_KEY`, `ANTHROPIC_BASE_URL`, `ANTHROPIC_CUSTOM_HEADERS`, `GEMINI_PROJECT`, `GOOGLE_VERTEX_PROJECT`, `GEMINI_LOCATION`,
`GEMINI_CREDENTIALS`, `GOOGLE_VERTEX_CREDENTIALS`, `AZURE_TRANSLATOR_KEY`, `AZURE_TRANSLATOR_REGION`, `AZURE_TRANSLATOR_ENDPOINT`,
`MT_LOCAL_URL`, `MT_CHAT_URL`. The two `MT_` addresses must answer from the Rust container's network too.
The route writes the table `"Translation"`: the login needs the rights of `grants.toml` (`role.mjs --apply`) before the group is on;
`on` does not check them.
The AI helpers (`ai-rephrase`, `ai-concierge`, `ai-classify`, `ai-visual-search`; `ai_helpers.rs`) pay for model calls too:
- without one of these none is mounted, the log says which is missing, and `on` refuses: `ENO_NEXT_URL`, `ENO_INTERNAL_SECRET`, `NEXT_PUBLIC_ENO_EDITION`,
  `NEXT_PUBLIC_SUPABASE_URL`, `NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`, and one of `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `GEMINI_PROJECT`, `GOOGLE_VERTEX_PROJECT`;
- as Next has them, absent there, absent here: the settings of `translate`, `GEMINI_API_KEY`, `SUPABASE_INTERNAL_FETCH`, `HIDDEN_DESK_OWNER_EMAILS`,
  `MARKETPLACE_ALLOWED_OWNER_EMAILS`, `TRIP_DESK_OWNER_EMAIL`, `VISA_SHOP_OWNER_EMAIL`, and for the search index of the chat `VERTEX_SEARCH_DATASTORE_ID`,
  `VERTEX_SEARCH_ENGINE_ID`, `VERTEX_SEARCH_LOCATION`: without them the chat searches the database alone, and only the log of the start says so;
- `ai-classify` and `ai-visual-search` also need the photo process and 2 GB of memory, as `upload` does. A photo has at most 12 MB. Their forms share the memory and the
  turns of `upload`: one of a person at a time, whichever address it is for, and only until the photo is made small, not while the model works.
Their limits are rows that Next counts in too, so each group can go back at any time.
The reads of a signed-in person (`notifications`, `conversations`, `conversations-unread`, `me`, `dashboard`, `saved-listings`) need the
rights of `grants.toml`, and before them `scripts/rust-login-own-rows.sql`, run as `postgres`. Their settings (`own_reads.rs`):
- without one of these the routes are not mounted, the log says which is missing, and `on` refuses: `ENO_NEXT_URL` (the address of the Next
  container), `ENO_INTERNAL_SECRET`, `ADMIN_EMAILS`, `HIDDEN_DESK_OWNER_EMAILS`, `NEXT_PUBLIC_APP_URL`, `NEXT_PUBLIC_ENO_EDITION`,
  `NEXT_PUBLIC_SUPABASE_URL`, `NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`;
- as Next has them, absent there, absent here: `SUPABASE_INTERNAL_FETCH`, `NEXT_PUBLIC_APP_REVIEW_GATES`, `MARKETPLACE_ALLOWED_OWNER_EMAILS`,
  `TRIP_DESK_OWNER_EMAIL`, `VISA_SHOP_OWNER_EMAIL`, `ITINERARY_THREADS_ENABLED`, `VISA_THREADS_ENABLED`, `NODE_ENV`.

`calls-config` is mounted with those reads when the settings file also has `ENO_RS_CALLS_RELAY`: `cloudflare` when the Next container has both
`CF_TURN_KEY_ID` and `CF_TURN_KEY_API_TOKEN`, else `none`. ⛔ The key itself does not belong in the file. When Next gets or loses the key, change the line and restart.

What a signed-in person writes (`saved-listings-write`, `notifications-read`, `notifications-delete`, `feedback`, `price-alerts`, `consent`, `typing`,
`conversation-hide`, `message-unsend`, `report`, `report-appeal`, `offer-answer`) is mounted with those reads and under the same settings;
`consent` also needs `NODE_ENV=production`, or `on` refuses it. Before the first `on`, in this order: Next with `/api/internal/push`, then
`scripts/rust-login-own-writes.sql`, run as `postgres`, then `role.mjs --apply`. No key of a push service belongs in the settings file: Next sends every push, handed over once after the commit. `consent` answers 204 whatever became of the
choice: after its `on`, make one choice and look for its line (`consent.recorded`) in `compliance_audit`.

`message-send`, `reactions` and `report-supplement` are mounted with them too. Before the first `on` of any of the three, in this order: Next with
`/api/internal/chat`, then `scripts/rust-login-chat-writes.sql`, run as `postgres` after the one above, then `role.mjs --apply`. What follows a
message (the greeting of a partner, the bell of a teacher, the relay to WhatsApp) stays with Next, which hears of each message once, after the
commit. The words of a message and of an addition go through a function that asks for the person's own session.

`thread-read` and `chat-begin` are mounted with them too. Before the first `on` of either: Next with the `began` of `/api/internal/chat`, then
`scripts/rust-login-threads.sql`, run as `postgres` after the ones above, then `role.mjs --apply`. `eno-route.sh` refuses both while nginx has no
`@eno_rs_to_next`: chats with teachers, with a visa case or with the jobs desk, a support thread that staff open, and an offer at a fixed price
are answered by Next. `/api/conversations/unread` is not a chat: `except` in `rust/routes.toml` keeps it with its own group.

The everyday settings (`saved-searches`, `saved-searches-write`, `saved-searches-change`, `mail-switches`, `profile-language`, `push-browser`,
`push-app`) are mounted with them too, and need no setting of their own. Before the first `on` of any: `scripts/rust-login-everyday.sql`, run as `postgres` after
`scripts/rust-login-teachers.sql`, whose check of a session it uses, then `role.mjs --apply`. `eno-route.sh` refuses them while nginx has no
`@eno_rs_to_next`: a browser whose session is about to end is answered by Next. The service never reads the address or the key of a device: it
hands them to a function that saves them, and Next sends every notice.

Cases, blocks and the review of a school (`disputes`, `disputes-write`, `blocked-shops`, `school-review-write`) are mounted with them too;
`blocked-shops` is answered only where `NEXT_PUBLIC_APP_REVIEW_GATES` in `eno-rs.env` names `ugc-safety`, as in the build of Next. Before the first `on` of any: `scripts/rust-login-cases.sql`, run as `postgres` after `scripts/rust-login-teachers.sql`, then
`role.mjs --apply`. `eno-route.sh` refuses them while nginx has no `@eno_rs_to_next`: a session about to end, a room with a private picture and the
list of blocks in the settings are answered by Next. The one statement of a side, a case taken back and a review are one row or one change in the
database, whichever server writes, so each group can go back at any time. With Next stay the pictures of a case and every change of a block.

The person and the shop (`handle-check`, `handle-claim`, `profile-edit`, `shop-edit`) are mounted with them too, and need no setting of their own.
Before the first `on` of any: `scripts/rust-login-shop.sql`, run as `postgres` after `scripts/rust-login-teachers.sql`, then `role.mjs --apply`.
Its `is_our_picture` holds the address of the storage, which must be `NEXT_PUBLIC_SUPABASE_URL` of `eno-rs.env`: else each save of a picture is refused.
`eno-route.sh` refuses them while nginx has no `@eno_rs_to_next`: Next answers a save with a new phone number or a field of the legal identity, whole.
Each group can go back alone: both servers write the same rows, and a page that shows an old picture is refreshed by Next either way.
The trust credit of a confirmed phone, which Next writes when it first sees the person after it, is not written by these four: it comes with their next request to Next. Their probes do not see a missing SQL function: `role.mjs --check` does.

A listing of the own shop off the site (`listing-status`, `listing-sold`, `listing-delete`) is mounted with them too, and needs no setting of its own.
Before the first `on` of any, in this order: a release of Next whose `src/lib/core/listing-effects.ts` reads the table `listing_note`;
`scripts/rust-login-own-listings.sql`, run as `postgres` after `scripts/rust-login-teachers.sql`; `role.mjs --apply`, whose `--check` is what sees a
missing function. `eno-route.sh on` refuses the three unless the image that serves and `eno-vn:prev` both have `/api/internal/listing-notes`, so they
go on after the second release of Next that has it. Each change leaves a row in `listing_note` in its own transaction, and Next takes the notes: it refreshes the pages, mends the
search index and tells the shop's webhooks, once. Rust asks it before it answers the seller, and again for four minutes if it does not take them
(`a listing that was taken down waits` in the log). After that the hourly `listing-photos` job of Next does; it fails while something is left over. A group can go back at any time: what is
noted is still taken. A webhook leaves at most once, as after a change by Next: one that fails is not sent again. Switch all three off before Next goes back to an older release.
Next answers what puts a listing back on sale, a sale to a buyer on eno, teachers' profiles, and what comes after 2,000 changes of a shop in an
hour, or 200 deletes. `listing_down` keeps what each listing was before.
To undo changes, ask as `postgres` what was hidden or marked as sold in a shop since a moment, and what it was. `later` is true where the listing was
changed once more after that, by anybody, or the same status was sent again: look at those one by one.

```sql
SELECT l.id, d.was, l."updatedAt" > d.at AT TIME ZONE 'UTC' AS later FROM (SELECT listing, (array_agg(was ORDER BY id))[1] AS was, max(at) AS at
    FROM listing_down WHERE shop = '…' AND at >= '…' GROUP BY listing) d
  JOIN "Listing" l ON l.id = d.listing WHERE l.status IN ('hidden', 'sold') ORDER BY later, l.id;
```

The seller puts them back, never SQL: Next checks what a listing needs before it is on sale, and tells everybody.

What pages ask for a signed-in person (`concierge-config`, `staff-link`, `sale-question`) is mounted with them too; the button to a shop (`shop-buy`) with
the counters, for it counts a tap. None needs a setting of its own. Before the first `on` of the last two: `scripts/rust-login-buys.sql`, run as
`postgres` after `scripts/rust-login-teachers.sql`, then `role.mjs --apply`. `concierge-config` holds no key: Next has the voice of the guide, so one
request for each language goes on to it every ten minutes and has the opening line ready. `staff-link` never tells an address: the owner of a
partner's shop and the admins go on to Next. Where `shop-buy` or
`sale-question` cannot read what it needs (the file has not run, a right is missing, a partner's shop is new to one of the two), the request goes on to
Next, uncounted: no shopper loses the shop's link. A tap is counted in memory and written every 30 seconds, as `page-speed` is, by whichever server had it.

The views of a listing (`listing-view`) are mounted with the counters. `search-resolve`, `search-trending` and `search-log` are mounted with the
public reads, and the last one only where `ENO_RS_COUNT_BEACONS` is `true`. An answer hides that a search could not be counted. So before the first `on` of any:
`scripts/rust-login-view-counter.sql` as `postgres`,
then `role.mjs --apply`. Both servers write the same rows of the limiter and of the searches, so a visitor and a searcher count once whichever
server is asked, and each group can go back at any time.

What an API key reads (the groups `partner-*`) needs the line `ENO_RS_PARTNER_KEYS=on` beside `NEXT_PUBLIC_APP_URL`; without it the
routes are not mounted and `on` refuses. It is a switch of its own because such a call saves something: when the key was last used. Before it,
`scripts/rust-login-partner-keys.sql`, run as `postgres`, and then `role.mjs --apply`.

The steps of a sign-in that make no session (`native-config`, `sign-in-carry`, `handoff-url`, `handoff`, `apple-nonce`) have the switch
`ENO_RS_SIGN_IN_HELPERS=on`; without it their routes are not mounted. In this order:

1. `scripts/rust-login-sign-in-helpers.sql` as `postgres`, then `role.mjs --apply`.
2. A Next that has `handoffPairKey()` (src/lib/auth/handoff.ts) must be the one that answers. The pairs an older one showed do not fit any more: they
   live five minutes, and the visitor asks for a new one.
3. `eno-rs-keys.py` on the server. It derives `ENO_RS_HANDOFF_PAIR_KEY` from a secret of the running Next container and writes it to the settings file;
   it shows nothing of either. ⛔ The secret itself never goes into that file. When it changes in Next, run this again and restart Rust.
4. The switch also needs `NEXT_PUBLIC_APP_URL`, `NEXT_PUBLIC_SUPABASE_URL` and `NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`. As Next has them, absent there,
   absent here: `APPLE_SIWA_BUNDLE_ID`, `NEXT_PUBLIC_APPLE_SIGNIN`.

`on` tries neither the key nor the rights: ask the container itself for one hand-off first. Another address of the auth server than
`https://sb.eno.vn` must be changed in that SQL file too. Before Next goes back to a release without `handoffPairKey()`, switch `handoff` off.

Signing in itself (`otp-channel`, `signed-out`, `native-session`, `verify-code`, `email-link`, `password`) has the switch `ENO_RS_SIGN_IN=on`. Before
it, `scripts/rust-login-sign-in.sql`, run as `postgres`, and then `role.mjs --apply`. All of them need `ENO_NEXT_URL`, `ENO_INTERNAL_SECRET` and the three
public settings above; `verify-code` also `SUPABASE_INTERNAL_FETCH=true`, `otp-channel` also `ENO_RS_OTP_CHANNELS` (the apps Next has keys for, or `none`),
the mail and the password the secrets that `crates/eno-server/src/sign_in_sessions.rs` names. As Next has them, absent there, absent here: `SIGN_IN_RECORD`
and the `MAIL_` lines.

A call (`calls-reads` and `calls-writes`, always both) is mounted with the reads of a signed-in person and only with `CF_TURN_KEY_ID` and
`CF_TURN_KEY_API_TOKEN`. As Next has them: `CALLS_RELAY_EXTRA_RANGES`, `ENO_TURN_RELAY_IPS`. `role.mjs --apply` before it.

The sitemaps of the pages (`sitemap-root`, `sitemap-pages`) need `role.mjs --apply`: most of its rights, when missing, only leave lines or days out, and the
answer is still 200. `listing-images` needs `NEXT_PUBLIC_SUPABASE_URL`, and `LISTING_IMAGES_INTERNAL` as Next has it.

The figures of ads (`own-ads` with the reads of a signed-in person, `partner-ad-figures` with those of an API key) need
`scripts/rust-login-ads.sql`, run as `postgres`, and then `role.mjs --apply`. No probe reaches those functions, so look at one shop that has an
ad right after the `on`. Next counts the views and clicks and writes them down every ten seconds: a figure is up to so much older here.
⛔ `partner-ad-figures` also needs `ad_of_key(text, text)` and `ad_hours_of_key(text, text)` in `scripts/db-gate/grants.toml`, where they do not stand
yet: without them it answers every key with 500, and `on` does not see that.

The checkout of UCP (`ucp-checkout`, `ucp-checkout-session`) has the switch `ENO_RS_UCP_CHECKOUT=on`; without it its routes are not mounted. Before it,
`scripts/rust-login-checkout.sql`, run as `postgres`, and then `role.mjs --apply`. It needs `NEXT_PUBLIC_APP_URL`, `NEXT_PUBLIC_ENO_EDITION` and
`HIDDEN_DESK_OWNER_EMAILS`. As Next has them, absent there, absent here: `ADS_BANK_ACCOUNT`, `ADS_BANK_ACCOUNT_NAME`, `ADS_BANK_BIN`,
`MARKETPLACE_ALLOWED_OWNER_EMAILS`, `NEXT_PUBLIC_APP_REVIEW_GATES`, `TRIP_DESK_OWNER_EMAIL`, `VISA_SHOP_OWNER_EMAIL`. Without the account a checkout names no
way to pay. Paying is on a page of Next, for both apps.

`mcp` and `mcp-search` need what the listing reads need. Without `ENO_RS_PARTNER_KEYS=on` Rust answers only strangers at `/api/mcp` and hands
everybody with a credential on; with it, also what an API key reads of its shop there.
`mcp-chatgpt` and `mcp-ads` are the same server at two more addresses and need the same. `mcp-docs` answers the protocol and hands
`search_docs` and `get_doc` on; `mcp-cards` and `mcp-clients` are documents that read nothing.

The sandbox of the partner API (`v1-sandbox`) is in the container only with `ENO_RS_SANDBOX_KEY` beside `NEXT_PUBLIC_APP_URL`; without it `on`
refuses. `eno-rs-keys.py` derives that key from a secret of the running Next container (⛔ never the secret itself); run it again when the secret
changes, or one server refuses the test keys and jobs of the other. It needs no right beyond the limiter's.

**What Rust hands on.** Some of these addresses are Rust's for some callers and Next's for others: an access token, for example, is checked
with a key that Rust does not have. Rust then answers with nothing but `X-Accel-Redirect: @eno_rs_to_next`, before it has counted or read
anything, and nginx sends the request to Next as it came. ⛔ The server's `eno-rs-location.conf` must have that location before the first `on`
of such a group: nginx answers a handed request with 500 otherwise. `on` refuses without it.

Teachers, schools and `/ask` (`ask`, `schools-state`, `schools-own`, `schools-write`, `teachers-own`, `teachers-own-write`, `teacher-draft-write`,
`teacher-contact`, `teacher-files`): `ask` is mounted with the public reads, the others with those of a signed-in person and under the same settings.
Before the first `on`, by the owner: `scripts/rust-login-teachers.sql` as `postgres`, then `role.mjs --apply`, and `role.mjs --check` once more
right before `on`: a probe asks as a guest and does not reach the functions of a signed-in person. `teacher-files` stays off until the owner
has agreed to its key: it would need
`scripts/rust-private-files-role.sql` as a superuser and a token with the role `eno_rust_private_files` as `ENO_RS_PRIVATE_FILES_KEY` (made as that of
the uploads, never the same one); without it these routes are not in the container and `on` refuses them. What each may do:

| Login | On | May |
|---|---|---|
| `eno_rust` | the own rows of a teacher | read and change them through functions that want the person and a session of theirs |
| `eno_rust` | what a teacher shares in a chat | `teacher_contact()`: the school of that chat, while the share stands and the profile is live; the phone only if it was shared too. The same statement writes the lead |
| `eno_rust` | votes, reviews and reports of schools | counts without names, the own votes and texts, and new rows with fixed columns |
| `eno_rust` | the tables behind them | nothing |
| `eno_rust_private_files` | buckets `teacher-cvs`, `teacher-videos` | see a file, which is what a link of ten minutes needs. Never add, change or remove one |

`/ask` searches with the turns of the MCP servers: two at a time for one visitor (IPv6: the /64), four for all, on three places of the pool. A question
that gets no turn in 8 s goes on to Next, before anything is counted, so the server needs `@eno_rs_to_next` for this group too. With Next stay: every
other route that asks a model or a voice, `/api/agent-search`, `/api/teachers/dm-quota`, `/api/teachers/zalo`, `/api/schools/{id}/proof`, and what writes into a chat.

**A GET that spends a code** (`once = true` in `routes.toml`) goes to Rust alone, for up to 240 s: asked again, by Next or by the bridge, the
sign-in would fail although it worked. Next gets the GET only when no connection to Rust was made, and then the bridge does not ask again. ⛔ The server's
`eno-rs-location.conf` and `eno-rs-route.conf` must be the ones with `@eno_rs_once` before the first `on` of such a group; `on` refuses without.

⛔ **Before the first `on` of `translate`:** the server's `eno-rs-location.conf` and `eno-rs-route.conf` must be the ones with
`@eno_rs_write`, with `../nginx/eno-times.conf` in `conf.d` (writes have 240 s; a translation can take longer than the 15 s of a read). Then compare its answers with Next's, a few paid
texts: a provider setting that is missing answers the source text with 200 and no other sign.

The document groups answer for `https://eno.vn` and the default store address. If the build of Next was given another
`NEXT_PUBLIC_APP_URL` or a `NEXT_PUBLIC_ANDROID_APP_URL`, the settings file needs the same line. The `openapi` group has no setting:
its documents name the addresses they were exported with.

`PHOTON_URL` and `GOOGLE_MAPS_API_KEY` must be what the Next container has: absent there, absent here. Nothing refuses if they differ.

**While a group is on, `eno-deploy.sh` looks at Rust too** (`../deploy-gate/README.md`): it refuses when `rust/routes.toml` of the commit
does not say `on = true` for a group that is on, when rust.yml is red, or when the running Rust release is older than the last change to
`rust/contract`. Deploy Rust first, or switch the group off.

**The log.** What was sent to Rust is in `/var/log/nginx/eno-vn.access.log` like everything else, with one word more at the end:
`eno-rs=rust`, or `eno-rs=stand-in` when Next answered because Rust did not. A write that Rust did not take has `rust` and a 502. What Rust handed on has `eno-rs=next`. `grep -c 'eno-rs=stand-in$'` should stay near 0.

Tests: `bash eno-rs-deploy.test.sh`, and `python3 -B test_route.py` (a real nginx with `../nginx/eno.conf`, stub servers, no root; `ENO_TEST_NGINX=<path>` for another version).

## First installation, by a person, once

The server's `eno.conf` is not the same as `../nginx/eno.conf`. ⛔ Never copy the repo's file over it. Two lines are added to it by hand, both in the server `eno.vn www.eno.vn`. (Done on the live server. The repo's `eno.conf` has them too:
on a new server the map and the two snippets of step 2 must be there before it, or nginx refuses the whole configuration, and step 3 is not needed.)

Look first, and stop if an answer differs:

1. `diff /etc/nginx/sites-enabled/eno.conf <checkout>/infra/vn-node/nginx/eno.conf`: know every line. `location / {` of the server
   `eno.vn www.eno.vn` must have `proxy_pass http://127.0.0.1:3001;` and no `if`, `set` or `error_page 418` of its own. If a live
   line is not in the repo, bring it to the repo first, so that `test_route.py` runs with it.
2. `nginx -T 2>/dev/null | grep -nE 'conf.d/|sites-enabled/|eno_rs|X-Eno-Served'`: `conf.d/*.conf` is included at http level, and no `eno_rs` exists yet.
3. `nginx -T 2>/dev/null | grep -n 8181`: the plain listener `127.0.0.1:8181` is on the server for `eno.vn www.eno.vn`. The probes use it.
4. `curl -sI -H 'Host: eno.vn' http://127.0.0.1:8181/api/geo`: answers with Next's 403. If it redirects or goes elsewhere, the probes cannot work.
5. `grep -rn 'real_ip_header\|set_real_ip_from 127' /etc/nginx/`: a request from this machine without `CF-Connecting-IP` must keep the address 127.0.0.1.
6. `ss -ltnp | grep -E ':(3003|3013) '`: free, or our own containers.
7. `nginx -v` (tested with 1.24 and 1.31; CI runs Ubuntu's), `python3 --version` (3.11 or newer), `command -v flock curl gh pgrep lsof`, `gh attestation verify --help` names `--source-digest` (the current gh from github.com/cli/cli/releases, with its checksum; Ubuntu's is too old; ⛔ no login), and `/run/nginx.pid`
   names the nginx master. Without `lsof` an old worker counts as busy until it is gone, and Realtime's websockets keep it for hours.
8. `/opt/eno/secrets/eno-rs.env`, mode 600, holds these lines with exactly the values the Next container runs with, no quotes:
   `EDGE_SECRET=…` and `NEXT_PUBLIC_APP_REVIEW_GATES=…` (nothing after `=` when Next was built with none). ⚠️ The second one is a build value
   of Next: read it from the build's env, not from the running container. Without both lines the container does not start. After a change of either: deploy `--again`.
9. `/opt/eno/secrets/cf-token` may purge the zone eno.vn (the nightly purge uses it), by prefix too: step 5 below shows it.

Then:

1. Deploy a Rust release (`eno-rs-deploy.sh --expect=<commit>`). It says that nginx has no route map yet.
   Only a commit whose own CI is green can be deployed, and only a push that changes `rust/` or `infra/vn-node/{rs,nginx,cron}/` builds an image. If CI fails on
   such a commit, the mend must change one of these folders too: otherwise the mended commit has no image and the failed one is refused.
2. ⚠️ `sites-enabled/eno.conf` is a link: work on the file it names. `cp -p "$(readlink -f /etc/nginx/sites-enabled/eno.conf)" /root/eno.conf.before-rs`, then
   `install -m 644 ../nginx/eno-times.conf /etc/nginx/conf.d/`, `install -m 644 eno-rs-map.off.conf /etc/nginx/conf.d/eno-rs-map.conf` and `install -m 644 eno-rs-route.conf eno-rs-location.conf /etc/nginx/snippets/`.
3. In the server `eno.vn www.eno.vn`: before `location / {` the line `include /etc/nginx/snippets/eno-rs-location.conf;`, and as the last line
   inside `location / {` the line `include /etc/nginx/snippets/eno-rs-route.conf;`. Not in `*.eno.vn`: only the host eno.vn is mapped.
4. `nginx -t`, then `systemctl reload nginx`. Compare the headers of a page and of `/api/geo` with those from before.
   Undo: put `/root/eno.conf.before-rs` back in the place it came from, see that it has neither line, remove the file from `conf.d`, `nginx -t`, reload.
5. `eno-route.sh on health` (it needs no flag), `eno-route.sh off health`. Both must end with code 0 and `edge purged`.
6. `bash infra/vn-node/nginx/check-static-boundary.sh /etc/nginx/sites-enabled/eno.conf`.
7. The watchdog: `install -m 644 eno-rs-watchdog.service eno-rs-watchdog.timer /etc/systemd/system/`, `systemctl daemon-reload`,
   `systemctl enable --now eno-rs-watchdog.timer`, then `systemctl start eno-rs-watchdog.service; systemctl status eno-rs-watchdog.service`: ended with 0.
   It runs from the checkout, so a deploy updates it. While nothing is on it reads one file and ends. Off: `systemctl disable --now eno-rs-watchdog.timer`.
8. The first real group: set `on = true` for it in `rust/routes.toml`, merge, deploy Next, deploy Rust if `on` asks for it, then `eno-route.sh on <group>`.

**A run that was killed.** Between nginx's switch and its own record `eno-rs-deploy.sh` can be killed, and then they name different slots.
The next deploy or rollback refuses and prints the command that mends it. A lost SSH connection does not stop a run in between.

The database login the first time: `db-login/run.sh` on the server (`--look` only reads). It makes a random password, creates the login with
exactly the rights in `grants.toml`, writes the address into the settings file and prints no password. It refuses during a deploy, and when the
settings file has an address already. The service takes the login with its next start: `eno-rs-deploy.sh --expect=<active commit> --again`.

The database login: `bun scripts/db-gate/role.mjs --check`, `--apply` or `--undo`. It asks for the owner's login and the new password
without showing them, or reads them from files with mode 600 (`--owner-file`, `--password-file`). Before `--undo`: `all-off`, and stop both containers.
