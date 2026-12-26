# Deploy gate and the watch after a deploy

Both are called by `../eno-deploy.sh` from the checkout. Nothing to install, no secret.

## Before the build: step 2c

| Gate | Refuses when | What to do |
|---|---|---|
| CI | the `CI` run of the push of exactly this commit to main is red, missing, still running after 15 minutes, or GitHub cannot be read | the message says it |
| Rust, only while `rs/eno-route.sh` has a group on | `rust/routes.toml` of the commit does not say `on = true` for it; rust.yml is red, still running after 15 minutes, or missing for the newest commit up to this one that ran it; or the running Rust release lacks the last change to `rust/contract` | deploy Rust first, or `eno-route.sh off <group>`; the message has the commands |
| Nightly crawl | 21:15–22:00 UTC (04:15–05:00 in Vietnam): `affiliate-crawl` starts 21:31 and a swap cuts it; asked again after the build, from 21:25 | deploy after 05:00 |

The wait for CI does not hold the deploy lock: a `--rollback` starts at once, and the waiting deploy then stops. It also stops when the
checkout moved or another version went live meanwhile; of two waiting deploys one goes on.

Emergency: `eno-deploy.sh --override-gates="why"`. It needs a reason, does not wait for CI, and is written to
`/opt/eno/deploy-overrides.log` (time, commit, gate, reason). It skips these two gates and no other check. `--rollback` never meets them.

## After the deploy: `eno-deploy-watch.service`, 15 minutes

Compares 5xx answers, health, restarts and the app's error lines with the hour before the deploy (limits: the constants in
`eno-deploy-watch.py`). A problem is emailed to support@eno.vn with eno-job-watch's mail code. A newer deploy or a rollback ends it.
What the Rust service answered is counted apart (the last word of its log lines, `../rs/README.md`). A fault of it is emailed as one of
Rust, once, and never rolls Next back.

**The one setting: automatic rollback. OFF unless the owner turns it on.**

```bash
echo on > /opt/eno/deploy-auto-rollback     # on: a clear regression runs eno-deploy.sh --rollback, then emails
rm /opt/eno/deploy-auto-rollback            # off: email only
```

Even when on, it only emails if the deploy changed the database (`prisma/`, `supabase/`, any `-ddl`, `.sql` or migration file) or legal
rules, dates or pages, or payments (the list is in step 2c), if another deploy is running, if a later deploy began and stopped (`eno-vn:prev` is then
the bad version itself), or if the baseline is missing, already had the same fault, or (5xx and error lines) covers less than ten minutes.
The legal list goes by file name: a legal fix in a file with an ordinary name is not recognised.
It cannot tell a bad release from an outage somewhere else that starts in the same 15 minutes.

- What it saw: `journalctl -u eno-deploy-watch`. Stop it: `systemctl stop eno-deploy-watch`.
- It cannot report the whole server, or the mail server on it, being down.

Tests: `python3 -B test_deploy_gate.py` (stubs only, no network). `--compare <git ref>` prints what the deploy runs now and did not
run at that ref, for a normal deploy, one whose check fails, and `--rollback`.
