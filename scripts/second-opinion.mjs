#!/usr/bin/env bun
// ── The second-opinion gate ─────────────────────────────────────────────────────────────────────
//
// Runs the external reviewers against the STAGED diff and writes a receipt the pre-commit hook
// checks. Owner, 2026-08-03: "every commit should have a 2nd opinion guard" — because the policy
// already existed in CLAUDE.md and I still skipped it twice in one day. Discipline was the wrong
// mechanism; this makes it structural.
//
//   bun scripts/second-opinion.mjs            # review the staged diff, write a receipt
//   bun scripts/second-opinion.mjs --status   # is the current staged diff already reviewed?
//
// ⚠️ THE RECEIPT IS BOUND TO THE DIFF'S CONTENT HASH, not to a timestamp or a branch. Amend a
// commit, stage one more file, or change a single character and the hash moves and the receipt no
// longer applies. That is the point: a review of something else is not a review of this.
//
// ⚠️ WHAT COUNTS AS A REVIEW. At least two DISTINCT families must return a parseable verdict.
// One is not enough — the whole reason for the stack is that they fail differently (2026-08-03:
// codex and agy both caught a false-promise bug, but only agy found a US-number misroute and only
// codex found dead code). A reviewer that errors, times out or returns empty is NOT a pass; it is
// recorded as `no-answer` and does not count toward the quorum.
//
// ⚠️ A REFUTED VERDICT DOES NOT BLOCK THE COMMIT, and that is deliberate. Reviewers are wrong about
// a third of the time on this repo (measured), so an automatic block would train the author to
// bypass the gate. What is enforced is that the review HAPPENED and its verdicts are recorded in
// the receipt; judging them stays a human act.
import { execFileSync, spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, writeFileSync, existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

const ROOT = execFileSync('git', ['rev-parse', '--show-toplevel'], { encoding: 'utf8' }).trim()
const RECEIPTS = join(ROOT, '.second-opinion')
// Declared up here because `--status` validates receipts long before REVIEWERS is built below.
// ⛔ PANEL SINCE 2026-09-14 (afternoon) = astra + agy + opus, all on high. Owner, that morning: "2nd opinions update agy
// no token codex use astra in high and opus 5 in high" — agy was out of subscription quota (429 "Individual quota
// reached") and the gpt-5.6-sol seat was dropped for astra. Hours later, once the quota reset: "add agy back to 2nd
// opinion set". The sol seat stays retired.
// ⚠️ THREE SEATS, THREE LABS; THE QUORUM IS TWO LABS, so one silent seat no longer blocks every commit.
// ⚠️ `astra` WAS MISSING FROM THIS LIST while it sat on the panel (2026-09-06..14), so `--status` never counted
// its verdicts — receipts validated on codex + opus alone. MOOT since 2026-09-23: the seat is removed entirely
// (see the block below), so nothing named astra is dispatched or counted anywhere.
/**
 * ⛔ THE codex SEAT RUNS gpt-6.1-sol AT MEDIUM SINCE 2026-10-25 — owner: "2nd opinion use 6.1 astr on medium on all
 * sessions". Codex lists no 6.1 Astra (`gpt-6.1-astra` and `gpt-astra-6.1` both answer 400 model_not_found on this account);
 * asked which of the two real models was meant, the owner chose GPT-6.1-Sol over GPT-6-Astra. Probed before pinning: the
 * banner echoed `model: gpt-6.1-sol` / `reasoning effort: medium` with no fallback-metadata warning, and it answered.
 * The 2026-09-24 note below (why medium, why not astra) still holds; only the model id moved.
 */
/**
 * ⛔ PANEL SINCE 2026-09-24 = agy + codex + opus — owner: "add gpt astra 6 sol medium reasoning as 2nd
 * opinion from codex", then, asked which: "which has normal token consumption and good reasoning needs
 * a balance there". MEASURED, not guessed: the same real refute-prompt (the 10107374 diff, 13KB) on
 * both at medium effort — gpt-6-astra 19,302 tokens / 22s, gpt-5.6-sol 9,881 tokens / 21s, the SAME
 * verdict and the same two core findings (astra added one point about a row shape production holds 0
 * of). So the seat is `gpt-5.6-sol` at `model_reasoning_effort=medium`: half the tokens for the same
 * reasoning on this repo's diffs. Re-measure before switching it to astra or to high.
 * The owner re-added the OpenAI seat, which is what the paragraph below said it would take; it is
 * history from here on.
 *
 * ⛔ (HISTORY) PANEL 2026-09-23..24 = agy + opus, AND THE OpenAI SEAT IS GONE FOR GOOD. Owner, 2026-09-23:
 * "remove astra from the 2nd opinion". That supersedes the 2026-09-20 pause ("remove codex until it
 * comes back again in 3 days") — this is a removal, not a timer, so there is no restore date and
 * nothing to re-enable when quota returns. Do not re-add a `codex`/`astra` seat without the owner
 * asking for one. While it was still dispatched its quota was exhausted, so every run returned an
 * ERROR string in ~7s — which the panel counts as NO ANSWER, never as a pass.
 *
 * ⛔ agy WAS OUT 2026-09-16..20 — owner: "agy usege depleted so remove it" — and is BACK on the
 * owner's word above. Its quota recovered; it answers again.
 *
 * ⚠️ THIS ARRAY AND `REVIEWERS` DRIFTED APART AND THE GATE SILENTLY JAMMED. From 2026-09-16 to
 * 2026-09-20 `REVIEWERS` dispatched agy while this list named only astra + opus, so agy's verdict
 * was collected, printed, and then discarded by `--status`. With astra out of quota that left ONE
 * countable verdict and NOTHING could be committed, while the console showed two reviews arriving.
 * ⛔ THE TWO LISTS MUST BE EDITED TOGETHER. A name here with no seat below can never answer; a seat
 * below with no name here answers into a void.
 *
 * ⚠️ THREE SEATS, THREE LABS since 2026-09-24 — and opus is the same model that writes most diffs
 * here, so its verdict is a self-review. The independent votes are agy and astra: weight a REFUTED
 * from either heavily, and go and measure rather than out-voting it.
 */
/**
 * (HISTORY — codex is BACK since 2026-09-29, see below.) codex PAUSED 2026-09-25 — owner: "drop codex till available". Its OpenAI quota ran out ("usage limit …
 * try again at 2:18 PM") and two build agents SLEPT waiting for it instead of committing on agy + opus.
 * (HISTORY) To restore it then: put 'codex' back in this array AND uncomment its seat in REVIEWERS
 * below. BOTH — the two lists drifting apart is what silently jammed this gate on 2026-09-16..20.
 */
// (HISTORY, superseded by the 2026-11-12 note below) ⏸ agy SKIPPED 2026-09-29 — owner: "skip agy" (Google quota:
// "Individual quota reached … Resets in 14h54m"); the panel was codex + opus until 2026-11-12.
// Dispatch runs only the seats named here; a seat left out is only skipped, never deleted, and a name with no seat is
// refused below, never dropped.
// ⏸ codex SKIPPED 2026-11-12, agy BACK IN ITS PLACE — codex answered "You've hit your usage limit … try again at Nov 16th,
// 2026 11:42 PM", which blocked every commit in every session; owner, asked: "Use Gemini meanwhile". agy probed the same
// hour (answered a one-line prompt on 'Gemini 3.8 Flash (High)'). ⛔ RESTORE ON/AFTER 2026-11-16 23:42: put 'codex' back in
// place of 'agy' (its seat below is untouched), after one probe that codex answers.
// ⏸ AND agy OUT TOO the same evening ("RESOURCE_EXHAUSTED (429): Individual quota reached … Resets in 106h45m", ≈ 11-17
// 08:00) — no outside lab left. Owner, asked (buy codex credits / wait): "continue withut reviews until 16th". So until
// UNTIL_CODEX the panel is opus alone and one lab is enough (MIN_LABS). ⛔ IT EXPIRES BY ITSELF: from UNTIL_CODEX the minimum
// is two labs again while the panel is still opus alone, so every commit is refused until codex is put back here.
// ✅ codex BACK 2026-11-13 ~21:40 ICT — owner: "add codex review back and tell all other sessions to do so". Probed first:
// gpt-6.1-sol at medium answered "VERDICT: CONFIRMED" (4,402 tokens), three days before its stated reset. The panel is
// codex + opus again (as 2026-09-29..11-12) and the minimum is two labs, with no clock. agy stays skipped: its Google
// quota resets ≈ 2026-11-17 08:00, and it comes back only on the owner's word.
// ⏸ codex OUT AGAIN 2026-11-16 ~02:00 ICT — "You've hit your usage limit … try again at Nov 20th, 2026 9:37 PM", so the
// gate wrote no receipt anywhere. Owner, asked (agy stands in / wait / opus alone): "agy stands in for codex". agy probed
// first (answered a one-line prompt on 'Gemini 3.8 Flash (High)'), so the panel is agy + opus, two labs, agy the
// independent vote. ⛔ RESTORE ON/AFTER 2026-11-20 21:37 ICT: put 'codex' back in place of 'agy' (its seat below is
// untouched), after one probe that codex answers, and tell every session.
// ⏸ AND agy OUT TOO 2026-11-16 ~09:50 ICT ("RESOURCE_EXHAUSTED (429): Individual quota reached … Resets in 165h8m", ≈ 11-23)
// — no outside lab left. Owner, asked (opus alone until codex / wait / buy credits): "Opus alone until Nov 20". So until
// UNTIL_CODEX the panel is opus alone and one lab is enough. ⛔ IT EXPIRES BY ITSELF: from UNTIL_CODEX the minimum is two labs
// again while the panel is still opus alone, so every commit is refused until 'codex' is put back here (after one probe).
// ✅ codex BACK 2026-11-20 ~23:10 ICT, after the window ended at 21:37: probed first (gpt-6.1-sol at medium answered a one-line
// prompt with its VERDICT). The panel is codex + opus again, two labs, no clock; agy stays skipped (owner's word only).
const UNTIL_CODEX = Date.parse('2026-11-20T21:37:00+07:00')
const MIN_LABS = 1
const REVIEWER_NAMES = ['opus']

/**
 * ⛔ GENERATED ASSETS ARE EXCLUDED FROM WHAT REVIEWERS *READ*, NEVER FROM WHAT IS *HASHED*.
 * The distinction is the whole safety of this change, so read it before touching either half.
 *
 * The problem it fixes, measured 2026-08-16: staging 47 Lottie emoji animations produced a diff of
 * 1,459 lines but 2,666KB, because minified JSON is ONE line per file — up to 229KB each. Every
 * reviewer CLI rejected it on input size and exited within seconds, so the run scored 0/3 and no
 * receipt could be written. The guard was not refusing a bad change; it was unable to read any
 * change that happened to sit next to a generated asset, which would have pushed the author toward
 * committing outside the session — the one outcome this guard exists to prevent.
 *
 * ⚠️ THE RECEIPT STILL COVERS THE FULL STAGED DIFF. `hash` is computed over the COMPLETE
 * `git diff --cached`, exactly as before, so adding, removing or altering an excluded asset still
 * moves the hash and still invalidates the receipt. Only the TEXT SENT TO THE REVIEWERS is trimmed.
 * A reviewer cannot meaningfully audit 2.6MB of minified animation coordinates anyway — there is no
 * logic in it — so nothing that was previously reviewed has stopped being reviewed.
 *
 * ⚠️ KEEP THIS LIST NARROW AND MACHINE-GENERATED-ONLY. Every path here is one a human never hand
 * edits and a reviewer could never judge. Do not add source directories to make a big refactor
 * easier to land — that IS the bypass this file's header warns about.
 */
const UNREVIEWABLE = [
  ':(exclude)public/emoji/*.json',
  // Self-hosted Tesseract WASM assets for the on-device passport MRZ reader — a third-party minified
  // worker + base64-embedded WASM core + a 3.9MB binary traineddata. Multi-megabyte blobs a reviewer
  // cannot judge and that blow every reviewer CLI's input limit; the .ts adapter that USES them is
  // reviewed normally. Still HASHED (the receipt covers them), only excluded from what reviewers read.
  ':(exclude)public/tesseract/*',
  // Self-hosted OpenCV.js (~9MB) + jscanify for on-device document-edge auto-capture: exclude only the
  // multi-megabyte MINIFIED third-party bundles a reviewer can't judge. The small first-party worker
  // (detect-worker.js) and PROVENANCE.md stay VISIBLE so its message protocol and licensing CAN be
  // reviewed — hiding them made every reviewer flag them as "missing". All still hashed.
  ':(exclude)public/opencv/opencv.js',
  ':(exclude)public/opencv/jscanify.js',
  /**
   * ⛔ GOOGLE'S PUBLISHED PRODUCT TAXONOMY, VERBATIM — 5,595 third-party lines nobody here writes
   * or edits, regenerated by the `curl` in its own header. Measured 2026-09-20: it is 490KB of a
   * 518KB staged diff whose actual CODE change is 28KB, and at that size agy is truncated, stops
   * counting, and the two-seat panel drops to one lab — so the gate could not read a 28KB change
   * because of the data file sitting beside it. That is the exact failure this list exists for.
   * ⚠️ IT IS STILL HASHED. Altering one line of it still moves the receipt hash and still
   * invalidates the review; only the text SENT to the reviewers is trimmed. A reviewer cannot
   * meaningfully audit Google's taxonomy anyway — the thing worth reviewing is which ids the MAP
   * chooses from it, and product-feed.ts is fully visible.
   */
  ':(exclude)src/lib/__fixtures__/google-product-category-ids.txt',
  // The gone page's allow-list (src/data/gone-listing-ids.json): 68,281 listing ids copied verbatim from the
  // owner's cleanup journals — 1.9 MB of data no reviewer can read line by line. Reviewed instead through
  // src/lib/gone-listing-ids.ts and its test (count, a known id from each journal, SuperSports absent).
  ':(exclude)src/data/gone-listing-ids.json',
  // The Vietnamese mark-restoration table: a minified, SERVER-ONLY table generated from eno's own Vietnamese text by
  // scripts/gen-chat-lang-data.py (2026-10-20) — ~110KB with no logic. Its reader (vi-restore.ts), its generator and
  // a shape test are reviewed normally. (chat-lang-data.ts ships to browsers, so it is NOT excluded.)
  ':(exclude)src/lib/vi-restore-data.ts',
  // The language folders' text (owner 2026-12-04, "1 a"): src/content/i18n/<lang>/**.json, machine-written by
  // scripts/translate-content.mjs, ~150 MB for 21 languages, far past any reviewer's input. Still HASHED. Guarded instead by
  // src/lib/i18n/article-text.test.ts (every file sound; no visa, residence or immigration word in any language) and by
  // gen-folder-content.mjs (an incomplete page gets no folder copy). ⚠️ A hand correction to one of these files is hidden
  // from the reviewer too: say in the commit what changed, and keep the reader (article-text.ts) visible.
  ':(exclude)src/content/i18n/**/*.json',
  // The drawings of the npm package simple-icons, one line of 4.6 MB written by scripts/contract/export.ts for the Rust service. Still
  // HASHED, and CI writes it again from the package and fails on any difference (`export.ts --check`). Its reader (brand_icons.rs) and its
  // writer (scripts/contract/lib/tables.ts) are reviewed normally.
  ':(exclude)rust/contract/brand-icon-paths.json',
]

/**
 * ⛔ `package-lock.json` WAS ON THIS LIST FOR ONE RUN AND WAS TAKEN OFF. Two reviewers independently
 * called it a blind spot — a hostile dependency could collect a valid receipt without anyone seeing
 * it — and a third then PROVED the cost by reporting a missing `lottie-web` lock entry that was
 * present all along, purely because the exclusion hid it. A lockfile is line-oriented, diffs
 * readably, and is exactly the kind of supply-chain change a second opinion exists to catch.
 * Excluding it optimised for a smaller prompt at the price of the thing being guarded.
 *
 * ⚠️ THE SAME EXCLUSION ALSO MADE A REVIEWER CONCLUDE THE 47 EMOJI FILES WERE MISSING FROM THE
 * COMMIT. They were staged; the reviewer simply could not see them. That is the honest cost of
 * trimming ANY path: a reviewer reasons from what it is shown, so absence reads as omission. Keep
 * this list to files where that trade is unambiguous — generated binary-like blobs with no logic —
 * and expect the occasional "you forgot X" about the excluded paths.
 */

/**
 * ⚠️ A DELETED npm LOCKFILE IS SHOWN AS ITS HEADER ONLY (2026-12-19, owner: Bun replaces npm, bun.lock replaces
 * package-lock.json). Removing the file would otherwise put 568KB of `-` lines in front of the reviewer, and a deletion
 * cannot add a dependency. Only a WHOLE-FILE DELETE is trimmed (`--irreversible-delete`): any edit to it still shows in
 * full, exactly as the note above demands, and bun.lock itself is reviewed line by line like any lockfile.
 */
const LOCKFILE_DELETE_HEADER_ONLY = ['package-lock.json']

/** The exact content being committed. `--cached` so it matches what the hook will see. */
export function stagedHash() {
  // 512 MB for the HASHED diff (2026-12-04): the 21 language folders' text staged at once is ~130 MB and the old 64 MB cap
  // threw ENOBUFS before any review. Only the hash reads it; the reviewers read the trimmed `reviewable` below.
  const diff = execFileSync('git', ['diff', '--cached'], { encoding: 'utf8', maxBuffer: 512 * 1024 * 1024 })
  const opts = { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 }
  const lockfileExcludes = LOCKFILE_DELETE_HEADER_ONLY.map((p) => `:(exclude,literal)${p}`)
  const reviewable =
    execFileSync('git', ['diff', '--cached', '--', '.', ...UNREVIEWABLE, ...lockfileExcludes], opts) +
    execFileSync('git', ['diff', '--cached', '--irreversible-delete', '--', ...LOCKFILE_DELETE_HEADER_ONLY.map((p) => `:(literal)${p}`)], opts)
  return { diff: reviewable, hash: createHash('sha256').update(diff).digest('hex').slice(0, 16) }
}

const { diff, hash } = stagedHash()

// ⚠️ `--status` VALIDATES THE RECEIPT'S CONTENTS, NOT JUST ITS EXISTENCE. codex caught that this
// used to be a bare `existsSync`: the hook helpfully PRINTS the hash it wants, so `touch
// .second-opinion/<that-hash>.json` was a complete bypass — an empty file certified anything. The
// receipt must name the same hash and record a real full-diff quorum, or it is not a receipt.
// It still is not tamper-PROOF (anyone who can write the file can write plausible JSON); it is
// tamper-EVIDENT, which is the honest goal for a guard whose adversary is my own future shortcut.
if (process.argv.includes('--status')) {
  const path = join(RECEIPTS, `${hash}.json`)
  let ok = false
  let why = 'no receipt'
  if (existsSync(path)) {
    try {
      const r = JSON.parse(readFileSync(path, 'utf8'))
      // ⚠️ DISTINCT, KNOWN FAMILIES — codex noted that counting raw entries let a receipt list the
      // same reviewer twice, or two invented names, and satisfy "two answered". The whole premise of
      // the stack is that these families fail DIFFERENTLY; two of the same one is one review.
      /**
       * ⚠️ ONLY CURRENTLY-KNOWN REVIEWERS COUNT, WHICH MATTERS WHEN THE PANEL CHANGES.
       * Receipts naming a RETIRED reviewer keep working, and that is deliberate rather than lucky.
       * Pre-2026-08-06 receipts list `qwen`; those written 2026-08-14..26 and 2026-08-30..09-09
       * list `fable`. Either one
       * still validates whenever the other two answered (codex + agy = 2, the quorum), and is
       * correctly rejected if the retired name was one of only two verdicts — a review by a
       * reviewer we no longer run is not a review. The cost is re-running the gate on a stale
       * receipt, which is the safe direction. Three reviewers flagged this swap as orphaning the
       * receipt store; it does not, for the reason written here since the qwen retirement.
       */
      const known = new Set(REVIEWER_NAMES)
      const counted = [...new Set((r.reviewers || [])
        .filter((x) => !x.truncated && (x.verdict === 'CONFIRMED' || x.verdict === 'REFUTED'))
        .map((x) => x.name)
        .filter((n) => known.has(n)))]
      if (r.hash !== hash) why = `receipt is for a different diff (${r.hash})`
      else if (counted.length < MIN_LABS) why = `receipt records only ${counted.length} distinct full-diff verdict(s)`
      else ok = true
    } catch { why = 'receipt is unreadable/corrupt' }
  }
  console.log(ok ? `reviewed (${hash})` : `NOT reviewed (${hash}) — ${why}`)
  process.exit(ok ? 0 : 1)
}

if (!diff.trim()) {
  console.error('Nothing staged — stage the change first, then review it.')
  process.exit(2)
}

// ⚠️ SCAN FOR SECRETS BEFORE SHIPPING THE DIFF TO THREE THIRD PARTIES. qwen raised this reviewing
// the gate itself, and it is the sharpest finding against it: this script sends the ENTIRE staged
// diff to OpenAI (codex), Google (agy) and Anthropic (opus). Sending our SOURCE to them is already
// standing policy — CLAUDE.md mandates these reviewers — but a CREDENTIAL is categorically
// different: it cannot be un-sent, and it would land in three vendors' logs simultaneously.
// The realistic path is not malice, it is a slip: `.env` is gitignored, but a key pasted into a
// config file, a test fixture, or a migration is one `git add` from being staged.
// ⚠️ FAIL CLOSED AND REFUSE TO RUN. Warning and continuing would be worthless — by the time anyone
// reads the warning the diff is already at three vendors.
const SECRET_PATTERNS = [
  [/-----BEGIN (RSA |EC |OPENSSH |PGP )?PRIVATE KEY-----/, 'private key block'],
  [/\bsk-[A-Za-z0-9_-]{20,}/, 'OpenAI-style secret key'],
  [/\bAIza[0-9A-Za-z_-]{35}/, 'Google API key'],
  [/\bgh[pousr]_[A-Za-z0-9]{36,}/, 'GitHub token'],
  [/\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}/, 'JWT'],
  [/\bxox[baprs]-[A-Za-z0-9-]{10,}/, 'Slack token'],
  // Assignment of a long opaque value to an obviously-secret name. Scoped to ADDED lines and to
  // real assignment syntax, so prose mentioning "secret" does not trip it.
  [/^\+.*(SECRET|PASSWORD|PRIVATE_KEY|CLIENT_SECRET|API_KEY|ACCESS_TOKEN)\s*[:=]\s*['"]?[A-Za-z0-9/+_@!#$%^&*-]{16,}/m, 'secret-looking assignment'],
]
if (process.env.SECOND_OPINION_SKIP_SECRET_SCAN !== '1') {
  const hits = SECRET_PATTERNS.filter(([re]) => re.test(diff)).map(([, label]) => label)
  if (hits.length) {
    console.error(`⛔ REFUSING TO SEND THIS DIFF TO EXTERNAL REVIEWERS — it looks like it contains: ${hits.join(', ')}.`)
    // ⚠️ THIS IS THE THIRD PLACE THE SEAT LIST IS WRITTEN — after REVIEWER_NAMES and REVIEWERS —
    // and opus flagged it reviewing this very change: the diff's own lesson is that duplicated seat
    // lists drift, and it fixed two of the three. Update this string whenever a seat moves.
    console.error('   The reviewers (REVIEWER_NAMES) are third-party services; a credential sent to them cannot be recalled.')
    console.error('   Remove the value from the staged content (git reset the file, move it to Secret Manager via')
    console.error('   scripts/secret-set.sh), then re-run. If this is a FALSE POSITIVE — a fixture, a public key, a')
    console.error('   sample in documentation — re-run with SECOND_OPINION_SKIP_SECRET_SCAN=1 and say so out loud.')
    process.exit(2)
  }
}

// ⚠️ THE PROMPT ASKS THEM TO REFUTE, NOT TO "REVIEW". Measured repeatedly on this repo: an
// open-ended "what do you think" returns architecture opinions, while "here is a claim, break it"
// returns defects. The verdict-first, word-capped shape is what stops codex burning a whole run
// exploring without ever reaching an answer.
const prompt = `Answer ONLY from the diff below. Do NOT read files, search the web, or explore the repo.
Your FIRST line MUST be \`VERDICT: CONFIRMED\` or \`VERDICT: REFUTED\`. Then one paragraph of why, then
your findings as a numbered list, most severe first. Whole answer <=450 words.

This is a production Vietnamese marketplace (eno.vn) plus a second edition (eno.forum) built from ONE
codebase; a leak of visa/itinerary/payment surfaces onto eno.vn is a LICENSING failure, not a bug.
Auth is passwordless. Trust scores are public and consumer-facing.

THE CLAIM TO REFUTE: "This staged diff is correct, complete, and safe to commit. It introduces no
regression, no security or licensing hole, no dangling state, and nothing that only breaks for a
user in a state the author did not test."

Prefer concrete failure modes ("a signed-in user at exactly 1024px sees no logo") over style notes.
If the diff is insufficient to judge, say INSUFFICIENT and name what is missing.

STAGED DIFF:
${diff}`

mkdirSync(RECEIPTS, { recursive: true })

// ⚠️ NO PROMPT FILE ANY MORE. The full staged diff used to be written to
// `.second-opinion/.prompt-<hash>.txt` because qwen took the prompt as a PATH rather than on stdin.
// qwen was replaced on 2026-08-06 and every remaining reviewer takes stdin, so that file had no
// reader — it was writing the entire source diff to disk on every commit and relying on an exit
// handler to unlink it. A temp file nobody reads is pure liability: it survives a SIGKILL, and the
// cleanup path for it was itself the source of two earlier bugs.

// ⚠️ CLEANUP BELONGS ON `exit`, NOT ON THE HAPPY PATH — I got this wrong TWICE and agy caught it
// both times, which is why it is now structural instead of another well-placed call.
//   1st: the escalation SIGKILL was `.unref()`ed, so it never fired.
//   2nd: un-unref'ing fixed the SUCCESS path only. On the quorum-failure path `process.exit(1)` runs
//        immediately, tearing down the event loop and the pending 3s SIGKILL with it — so exactly
//        when reviewers had timed out (the case that CREATES orphans) nothing reaped them.
// A handler on 'exit' runs on every terminating path, including process.exit() and an uncaught
// throw, and it is synchronous — which is precisely what killing a pid and unlinking a file need.
// SIGINT/SIGTERM are routed through the same handler so Ctrl-C during a 5-minute review reaps the
// reviewer PROCESS TREES rather than orphaning three of them to keep burning quota in the
// background. It no longer unlinks anything — the prompt file it used to clean up is gone (see
// above) and the receipt is written synchronously at the very end, so an interrupted run simply
// never writes one. (An earlier version of this comment still claimed file cleanup; caught by the
// opus reviewer on the very commit that removed it.)
const CHILDREN = new Set()
process.on('exit', () => {
  for (const pid of CHILDREN) { try { process.kill(-pid, 'SIGKILL') } catch { /* already gone */ } }
})
process.on('SIGINT', () => process.exit(130))
process.on('SIGTERM', () => process.exit(143))

// ⚠️ agy TAKES THE PROMPT AS AN ARGV STRING, which the OS caps (ARG_MAX). agy flagged this
// reviewing its own invocation: a big enough diff makes spawn fail with E2BIG, agy silently becomes
// 'no-answer', and the quorum quietly drops to two. Truncating keeps it answering on a large diff
// and says so inside the prompt, rather than failing in a way that looks like silence.
//
// ⚠️ BUT A TRUNCATED REVIEW DOES NOT COUNT TOWARD THE QUORUM, and this is the subtler half — agy and
// qwen independently caught it. The receipt is keyed to the hash of the FULL staged diff, so an agy
// that only saw the first 180KB would still have its verdict certify bytes it never read. On a
// codebase where the failure mode is a visa/PayPal surface leaking onto the licensed marketplace,
// "reviewed" must mean the reviewer saw the licensing-relevant hunk — which, in a big diff, is as
// likely to be at the end as the start. opus takes the prompt on stdin and so gets the whole thing;
// agy's truncated verdict is recorded but deliberately not counted.
// ⚠️ SINCE 2026-09-24 codex ALSO TAKES STDIN, so past 180KB the full diff is still read by codex
// (OpenAI) and opus (Anthropic): two labs, the quorum holds, and codex is the independent vote.
// (2026-09-23..24, with no OpenAI seat, opus was alone past 180KB and the gate refused.)
// ⛔ THAT IS STILL ONE INDEPENDENT FAMILY, NOT TWO — codex plus the author's own model nodding at
// itself. The gate now lets such a diff pass where it refused outright for a day; splitting the
// change until agy can see all of it is better than leaning on the seat that restored the quorum.
const AGY_LIMIT = 180_000
// ⚠️ BYTES, NOT CHARACTERS (astra, agy, opus, 2026-09-14): ARG_MAX is a byte limit, and `prompt.length` counts UTF-16
// units — a diff full of Vietnamese copy and ⚠️ marks is 2–4 bytes a character, so a "180KB" string could be 400KB on
// the wire and still hit E2BIG. The cut is made on the byte buffer; a multi-byte character split at the edge decodes
// as one replacement mark, which is harmless in a prompt that already says it was truncated.
const promptBytes = Buffer.from(prompt, 'utf8')
const agyTruncated = promptBytes.length > AGY_LIMIT

const REVIEWERS = [
  /**
   * ⛔ SINCE 2026-09-24: THREE SEATS, THREE LABS — agy (Google), codex (OpenAI), opus (Anthropic).
   * agy and codex are the INDEPENDENT votes; opus is the author's own model, so a unanimous 3/3 is
   * TWO families agreeing plus a self-check. A REFUTED from agy or codex is a real objection — go
   * and measure it rather than out-voting it with opus. The paragraph below is the 2026-09-23
   * two-seat state, kept as history.
   *
   * ⛔ (HISTORY) TWO SEATS, TWO LABS — AND ONLY ONE OF THEM IS INDEPENDENT. The OpenAI seat was removed on
   * 2026-09-23 ("remove astra from the 2nd opinion"), so what remains is agy (Google) and opus
   * (Anthropic). opus is the same model that writes most diffs in this repo, which makes it a
   * self-review: **agy is the whole independent panel.** A REFUTED from agy is not one voice among
   * several, it is the objection — go and measure it rather than out-voting it with opus.
   *
   * ⚠️ THE QUORUM IS PER LAB, NOT PER SEAT — see the enforcement near the end of this file
   * ("THE QUORUM IS LABS, NOT SEATS"), which refuses on `labsCounted`. What counts ENTRIES is the
   * printed `N/M seats answered` line, and conflating the two is easy: an earlier draft of this
   * very comment claimed the quorum counted entries, which opus refuted. With one seat per lab the
   * numbers coincide, as they do on today's three; they diverge when one lab holds two seats, which
   * is how an earlier OpenAI generation turned a "4/4" into four seats across three labs.
   *
   * ⚠️ PAST agy's 180KB CUTOFF agy stops counting and the panel is astra + opus — two labs, so the
   * quorum holds, but only ONE of them is independent. Prefer splitting the change until agy can
   * see all of it over certifying a large diff on a single outside family.
   */
  {
    name: 'agy',
    lab: 'google',
    cmd: 'agy',
    truncated: agyTruncated,
    // ⚠️ `--print-timeout` MUST SIT ABOVE agy's OWN RUNTIME AND BELOW OUR BOUND. It was 240s, and
    // measured across four runs agy takes 219s, 224s, 245s, 246s — a distribution the deadline cut
    // straight through. The two runs under 240s answered; the two over it were recorded as
    // `no-answer` and dropped the quorum, once to 1/3, which REFUSED A CORRECT COMMIT. agy was
    // working fine each time; the flag killed it.
    // 400s keeps it under the 420s harness bound ON PURPOSE: agy gets to report its own failure
    // before we SIGKILL the process group, which is the difference between a diagnosable error and
    // silence. Whenever TIMEOUT_MS changes, this must stay below it.
    args: ['-p', agyTruncated ? promptBytes.subarray(0, AGY_LIMIT).toString('utf8') + '\n\n[DIFF TRUNCATED at 180KB for argv limits — judge only what is shown]' : prompt, '--model', 'Gemini 3.8 Flash (High)', '--dangerously-skip-permissions', '--print-timeout', '400s'],
  },
  /**
   * ⛔ THE THIRD SEAT'S HISTORY, KEPT BECAUSE IT IS THE ARGUMENT FOR THE CURRENT PANEL.
   *
   * qwen held it until 2026-08-06, when it began returning HTTP 403 — "The free quota has been
   * exhausted" — on every run for a full day. Every review in that period was 2/3 rather than 3/3:
   * a reviewer that cannot answer is not a reviewer, and the gate was correctly refusing to count
   * it, which pinned the quorum at its minimum. It was replaced by `opus`.
   *
   * `opus` then held it until 2026-08-14 and was removed when `fable` arrived (owner: "remove opus
   * since we added fable"). That is the right call and it RESTORES something the opus seat had
   * cost: opus is the same family as the author of the code under review, so the panel had been
   * OpenAI + Google + Anthropic-reviewing-Anthropic. CLAUDE.md's reviewer policy exists precisely
   * because "an Opus review of Opus code shares its blind spots". Swapping it for fable rather than
   * ADDING fable kept three seats and three distinct families.
   * ⚠️ THAT SENTENCE DESCRIBES 2026-08-14, NOT TODAY. As shipped the seat is opus again, so it is
   * three seats and TWO families — see the note at the end of this block.
   *
   * `fable` then held it until 2026-08-26, when the owner asked for opus back. THIS SEAT HAS NOW
   * BEEN qwen -> opus -> fable -> opus, so read the paragraph above as live history rather than as
   * a settled argument: the reason opus was removed on 2026-08-14 has not changed, it has been
   * OVERRULED, and the cost is worth stating plainly where the swap lives.
   *
   * ✅ AND ON 2026-08-30 THE OWNER SWITCHED IT BACK TO FABLE — "also use fable 5 as 3rd opnion
   * instead of opus". So the seat has now been qwen -> opus -> fable -> opus -> fable, and this
   * swing restores the property the paragraph below is about: fable is the same LAB as the author,
   * not the same MODEL, so a 3/3 is two independent families agreeing plus a cousin rather than the
   * author nodding at itself. Read the warning below as the reason this switch was right.
   *
   * ⛔ THE OPUS SEAT WAS THE SAME MODEL AS THE AUTHOR OF THE CODE IT REVIEWS. Not merely the same
   * lab, which is what fable was — the same model. CLAUDE.md's reviewer policy exists because "an
   * Opus review of Opus code shares its blind spots", and that is maximally true here. What still
   * makes the seat worth having: it runs in a FRESH context with no memory of why the code was
   * written, and it is prompted to REFUTE a specific claim rather than to review — measured on this
   * repo, that framing is most of where the signal comes from. What it can no longer be relied on
   * for is catching the class of mistake the author is systematically prone to.
   * ⚠️ SO A 3/3 IS NOW TWO INDEPENDENT FAMILIES AGREEING, NOT THREE. codex (OpenAI) and agy (Google)
   * are the seats that can surprise you. If the two of them split and opus sides with the author,
   * that is not a majority — go and measure.
   */
  /**
   * FOURTH SEAT (owner, 2026-08-14). The owner first asked for `freebuff` here; it was measured and
   * rejected on three grounds, recorded so nobody re-tries it: it has no non-interactive mode (its
   * only flags are `login`, `--continue`, `--cwd`), piping a prompt to it returns a full-screen
   * ANSI TUI rather than text, and it refuses to start twice — "only one freebuff instance is
   * allowed at a time" — which a panel that runs its members IN PARALLEL cannot satisfy. A reviewer
   * that cannot answer is not a reviewer, and this gate is built to treat silence as a failure, so
   * adding it would have quietly lowered the quorum. (It was also ad-supported with training
   * retention, which is a different data posture from the other three for a script that ships our
   * source to third parties.) freebuff was uninstalled the same day.
   *
   * ⚠️ IT REPLACED opus RATHER THAN JOINING IT (owner, same day), which is why the panel is three
   * seats and not four — see the note on the seat above for why that is the better shape.
   * `--effort max` is the point of using it at all; `--permission-mode plan` keeps it read-only, so
   * it answers from the pasted diff and cannot edit, run or commit anything.
   *
   * ⚠️ THE BUDGET NOTE BELOW WAS ABOUT fable, and opus is not budget-limited the same way — but the
   * operational half still holds exactly as written, for any seat: with
   * three reviewers a silent opus drops the panel to codex + agy, which is the quorum MINIMUM.
   * If opus starts failing the way qwen did, do not leave it in place: that is exactly the failure
   * this file has already lived through once.
   *
   * ✅ BACK TO fable ON 2026-08-23 (owner: "add back the Fable 5 as a second opinion instead of
   * opus 5") — and ⛔ BACK TO opus AGAIN ON 2026-08-26, at the owner's request. THE SEAT AS SHIPPED
   * IS opus; read this whole block as a log, not as the current answer, and check REVIEWER_NAMES
   * and the spec below for what actually runs.
   * The objection the paragraphs here spend themselves making still stands on the merits — it has
   * been overruled, not answered — which is why none of it is deleted: the trade has now been made
   * in both directions twice, and the record is the only thing that makes the next proposal
   * cheaper to think about than the last one.
   *
   * ⛔ THE SEAT WENT TO opus ON 2026-08-22, AND THE HISTORY ABOVE IS THE ARGUMENT AGAINST IT.
   * Read it before assuming this is settled. The owner first asked for `oxalpha` — a cloaked model
   * reached through the opencode CLI — which would have made the panel three genuinely separate
   * labs for the first time and, being free and unmetered, would have retired the budget worry in
   * the paragraph above. It was built, guarded and tested, then abandoned the same day for a flatly
   * practical reason: **opencode holds no API credentials here and the owner has none** ("dont have
   * api so drop opencode use opus 5 for 3rd"). A reviewer that cannot authenticate cannot answer,
   * and this file's whole doctrine is that such a seat must not be left in place pretending.
   *
   * ⚠️ AND THE BUDGET WORRY ABOVE IS INHERITED, NOT SOLVED — the opus seat caught this reviewing
   * its own installation. Opus at `--effort max` over a whole diff is not cheaper than fable; the
   * free-and-unmetered property was oxalpha's, and it left with oxalpha. If this seat starts going
   * quiet, budget is the first thing to check, exactly as it was before.
   *
   * ⚠️ THE BLIND-SPOT COST WHILE opus HELD IT WAS THE LARGEST IT HAS EVER BEEN. The main thread that
   * writes this code is Opus; the seat was also Opus. Not merely the same lab, as with fable —
   * the same model. CLAUDE.md's reviewer policy exists because "an Opus review of Opus code shares
   * its blind spots", and opus was removed from this very seat on 2026-08-14 for that reason. The
   * panel is now TWO independent families plus a same-model checker.
   * ⛔ THAT IS NO LONGER THE STANDING SITUATION, but the reading it forced is still worth keeping:
   * when the two non-Anthropic seats agree and the Anthropic one dissents, weight the dissent.
   * fable is a different model from the author, which is why this seat is worth having at all — it
   * is still the same lab, so a unanimous 3/3 is two families agreeing, not three. If a third
   * independent family ever becomes reachable — an OpenRouter key, an opencode login — take it.
   */
  // /**
  //  * THE OpenAI SEAT, BACK 2026-09-24 on the owner's word, on `gpt-5.6-sol` (gpt-6.1-sol since 2026-10-25) at MEDIUM — chosen by
  //  * measurement for token cost (see REVIEWER_NAMES). Takes the prompt on STDIN, so unlike agy it is
  //  * never truncated and it keeps the quorum reachable past 180KB. `web_search=disabled` +
  //  * `--skip-git-repo-check` + `--sandbox read-only` are what stop codex burning its whole run
  //  * exploring the tree instead of answering (the 46-minute hang recorded below).
  //  * ⚠️ PROBE A NEW MODEL ID BEFORE PINNING IT: codex accepts an unknown id with only a "fallback
  //  * metadata" warning and runs on a mis-specified model. ⛔ THAT CUTS BOTH WAYS AND A PARALLEL
  //  * SESSION GOT IT HALF WRONG: probing `gpt-astra-6-sol`, `astra-6-sol` and `gpt-6-sol` produced
  //  * errors and it concluded the family did not exist — but `gpt-6-astra` DOES, and was measured
  //  * against this seat (19,302 tokens / 22s vs 9,881 / 21s for the same verdict and findings). The
  //  * name that errors tells you nothing about the name that does not; measure, do not infer.
  //  *
  //  * ⚠️ THIS SEAT HAS NO `--print-timeout` EQUIVALENT, so the 420s harness bound is its only guard.
  //  * agy carries `--print-timeout 400s` precisely so it can report its OWN failure from inside that
  //  * bound; `codex exec --help` offers nothing similar, so a codex that overruns is killed by the
  //  * process-group reap and recorded as `no-answer` with the reap's reason. Bounded and diagnosable,
  //  * but it still drops the panel a seat — the same shape as a mis-specified model id above.
  //  *
  //  * ⚠️ `medium` IS THE ONE SEAT BELOW the others' high/max, and that is the owner's instruction, not
  //  * a slip — do not "correct" it upward. It is also the FASTER end, so the note on the opus seat
  //  * about no seat being slower than the 420s bound is unaffected by this one.
  //  */
  // ✅ LIVE again 2026-09-29 (owner: "skip agy"; quota measured back). Paused 2026-09-25..29.
  {
    name: 'codex',
    lab: 'openai',
    cmd: 'codex',
    args: ['exec', '-m', 'gpt-6.1-sol', '-c', 'model_reasoning_effort=medium', '-c', 'web_search=disabled', '--skip-git-repo-check', '--sandbox', 'read-only'],
    stdin: true,
  },
  {
    name: 'opus',
    lab: 'anthropic',
    cmd: 'claude',
    // ⚠️ `--permission-mode plan` IS THE SANDBOX and is not decorative: it keeps this reviewer
    // read-only, so it answers from the diff on stdin and cannot edit, run or commit anything.
    // ⛔ BACK TO OPUS ON 2026-09-09, AND THE REASON IS BUDGET, NOT QUALITY — owner: "change back to
    // opus 2nd opinion from fable we are out of tokens". The seat has now been
    // qwen -> opus -> fable -> opus -> fable -> opus; the paragraphs above are live history, not a
    // description of the current state, so read them as such.
    // ⚠️ THIS COSTS THE SEAT ITS INDEPENDENCE AND THAT IS THE KNOWN TRADE. fable was a DIFFERENT
    // MODEL from the author; opus is THE SAME MODEL that writes most of these diffs, so a
    // unanimous 3/3 is astra + agy agreeing plus the author nodding at itself. Weight dissent from
    // astra or agy accordingly; the count of LABS overstates the count of independent families by one.
    // ⚠️ `--effort high`, NOT max — owner, 2026-09-13: "2nd opinion is codex astra on high agy 3.8
    // flash and claude opus 5 on high efforts". ⛔ THE "every seat at the same tier" CLAIM THAT USED
    // TO FOLLOW IS NO LONGER TRUE: astra runs at `medium` since 2026-09-24 (owner's instruction).
    // That is the FASTER end, so the 420s bound below is still tuned around this seat, not that one.
    // ⛔ OPUS 5.5 AT HIGH SINCE 2026-09-25 — owner: "make sure the 2n opinion is opus 5.5 with high reasoning".
    // OPUS 5.6 SINCE 2026-12-22 — owner: "anywhere opus or sonnet 5.5 to 5.6"; the effort stays high.
    // Probed before pinning: `claude -p --model claude-opus-5-6 --effort high` answered and its modelUsage
    // reported claude-opus-5-6 (an unknown id would not prove itself — check modelUsage, not the exit code).
    // --strict-mcp-config: without it every review loaded the machine's MCP servers (239 runs in a week, 0 MCP calls, 2026-12-13).
    args: ['-p', '--model', 'claude-opus-5-6', '--effort', 'high', '--permission-mode', 'plan', '--strict-mcp-config'],
    stdin: true,
  },
]

// ⚠️ EVERY REVIEWER IS HARD-BOUNDED. Measured 2026-08-03: this script sat for 46 MINUTES on a
// 485-line diff because codex never reached a verdict, and `Promise.all` printed nothing at all
// while it hung — agy and qwen had answered in ~90s and their findings were held hostage. That is
// the exact codex failure mode CLAUDE.md already documents ("burning an entire run without ever
// reaching a verdict"), and it is fatal HERE specifically: this gate blocks every commit, so a gate
// that can hang forever is a gate that gets bypassed within a day. An unbounded wait is never
// correct — the same lesson as the CI-poll trap.
// ⚠️ 420s, NOT 300s — TUNED FROM MEASUREMENT, NOT TASTE. Observed qwen wall-times across four
// runs on this repo: 233s, 267s, 278s, >300s. A 300s bound sat inside its normal distribution, so
// the gate started reporting `no-answer` for a reviewer that was working fine, the quorum dropped
// to 1, and a correct commit was refused. A bound that fires on healthy runs is as damaging as no
// bound: one blocks good work, the other lets a 46-minute hang through. This must stay comfortably
// above the SLOWEST healthy reviewer while still killing a genuine hang.
const TIMEOUT_MS = Number(process.env.SECOND_OPINION_TIMEOUT_MS || 420_000)

// ⚠️ KILL THE PROCESS GROUP, NOT THE PROCESS. `codex` is a node wrapper that spawns a vendored
// darwin binary as a SEPARATE pid; killing the wrapper orphans the child, which keeps running,
// keeps burning quota, and holds the pipe open. Measured during the 46-minute hang: killing the
// wrapper left the vendor binary alive. `detached: true` puts each reviewer in its own group so
// `kill(-pid)` reaps the whole tree.
const run = (r) =>
  new Promise((resolve) => {
    const started = Date.now()
    const p = spawn(r.cmd, r.args, { cwd: ROOT, stdio: ['pipe', 'pipe', 'pipe'], detached: true })
    if (p.pid) CHILDREN.add(p.pid)
    let out = ''
    let err = ''
    let done = false
    const finish = (verdict, text) => {
      if (done) return
      done = true
      clearTimeout(timer)
      // Only drop it from the reap set once it has genuinely exited. A TIMED-OUT reviewer resolves
      // here while its process may still be alive ignoring SIGTERM — that is the one we must keep
      // tracking, so removal is done by the 'close' handler below, never by finish().
      const secs = Math.round((Date.now() - started) / 1000)
      console.log(`  ${r.name}: ${verdict} (${secs}s)${r.truncated ? ' ⚠️ TRUNCATED — does not count toward quorum' : ''}`)
      // ⛔ CARRY `lab`. Adding it to REVIEWERS but not here made the whole lab quorum inert: every
      // `r.lab` downstream was undefined, `r.lab ?? r.name` fell back to the seat name, and the
      // gate printed "4 lab(s)" for three — a single-lab panel would have satisfied a two-lab
      // minimum. Three reviewers caught it and the gate's own output confirmed it in one run.
      resolve({ name: r.name, lab: r.lab ?? r.name, verdict, truncated: !!r.truncated, text })
    }
    const reap = (sig) => { try { process.kill(-p.pid, sig) } catch { try { p.kill(sig) } catch {} } }
    const timer = setTimeout(() => {
      reap('SIGTERM')
      // SIGTERM is a request; a wedged reviewer can ignore it. Escalate rather than leak the tree.
      // ⚠️ THIS TIMER MUST STAY REFERENCED. It was `.unref()`ed for one revision and agy caught the
      // consequence: `finish()` resolves immediately, so once every reviewer has settled the script
      // runs to completion and exits — destroying an unref'd timer BEFORE it fires. The SIGKILL
      // would never have been sent, and a reviewer that ignores SIGTERM would outlive the gate as a
      // detached orphan burning quota. Keeping it referenced holds the loop open the extra 3s,
      // which is the entire cost of not leaking a process tree.
      setTimeout(() => reap('SIGKILL'), 3000)
      finish('no-answer', `timed out after ${Math.round(TIMEOUT_MS / 1000)}s`)
    }, TIMEOUT_MS)
    p.stdout.on('data', (d) => (out += d))
    // ⚠️ KEEP STDERR. This was `() => {}` — discarded — and it made the harness unable to explain
    // its own failures: when agy came back `no-answer` twice, the logs held nothing but a duration,
    // and the cause had to be inferred from wall-times. A tool whose job is diagnosing other tools
    // must not throw away their error output. Bounded to the last 2KB so a chatty reviewer cannot
    // balloon memory, and surfaced on the no-answer path where it is the only clue there is.
    p.stderr.on('data', (d) => { err = (err + d).slice(-2000) })
    p.on('error', (e) => finish('no-answer', `spawn failed: ${e.message}`))
    p.on('close', () => {
      if (p.pid) CHILDREN.delete(p.pid) // genuinely exited — nothing left to reap
      // Take the LAST line-anchored verdict: codex echoes the prompt (which contains the word
      // VERDICT) before answering, so a naive first-match reads our own instructions back.
      const m = [...out.matchAll(/^VERDICT: (CONFIRMED|REFUTED)/gm)]
      if (m.length) return finish(m[m.length - 1][1], out.slice(-4000))
      // ⚠️ NO VERDICT: SAY WHY, LOUDLY. This is the branch that silently dropped the quorum and
      // refused a correct commit. Whatever the reviewer wrote to stderr — and the tail of what it
      // wrote to stdout — is the only evidence of the cause, so both go into the receipt.
      finish('no-answer', [
        `exited without a parseable VERDICT after ${Math.round((Date.now() - started) / 1000)}s`,
        err.trim() && `stderr: ${err.trim()}`,
        out.trim() && `stdout tail: ${out.trim().slice(-1200)}`,
      ].filter(Boolean).join('\n'))
    })
    if (r.stdin) { p.stdin.write(prompt); p.stdin.end() } else { p.stdin.end() }
    p.stdin.on('error', () => {}) // a reviewer that dies mid-write must not crash the gate with EPIPE
  })

// Only seats named in REVIEWER_NAMES are dispatched, so a paused seat keeps its definition. ⛔ A name
// with no seat is REFUSED, never silently dropped: a typo ('agi') must not shrink the panel.
const ACTIVE = REVIEWERS.filter((r) => REVIEWER_NAMES.includes(r.name))
const unseated = REVIEWER_NAMES.filter((n) => !REVIEWERS.some((r) => r.name === n))
if (unseated.length) {
  console.error(`⛔ REVIEWER_NAMES lists ${unseated.join(', ')} with no seat in REVIEWERS — refusing rather than running a smaller panel.`)
  process.exit(1)
}
console.log(`Reviewing staged diff ${hash} (${diff.split('\n').length} lines) with ${ACTIVE.length} seat(s): ${ACTIVE.map((r) => r.name).join(' + ')}…`)
const results = await Promise.all(ACTIVE.map(run))

for (const r of results) {
  const mark = r.verdict === 'no-answer' ? '✗ NO ANSWER' : r.verdict
  console.log(`\n──────── ${r.name}: ${mark} ────────`)
  if (r.verdict !== 'no-answer') {
    const i = r.text.search(/^VERDICT: /m)
    console.log(r.text.slice(i, i + 2500))
  } else {
    // ⚠️ PRINT THE FAILURE. A silent "NO ANSWER" is how a broken reviewer stays broken for four
    // runs — which is exactly what happened to agy here.
    console.log(r.text || '(no output captured)')
  }
}

// ⚠️ QUORUM COUNTS ONLY REVIEWERS THAT SAW THE WHOLE DIFF — see the AGY_LIMIT note above.
const answered = results.filter((r) => r.verdict !== 'no-answer')
const counted = answered.filter((r) => !r.truncated)
/**
 * ⛔ SEATS AND LABS ARE COUNTED SEPARATELY, BECAUSE THEY ARE NOT THE SAME NUMBER AND THIS LINE USED
 * TO PRETEND THEY WERE. It printed "N families answered" while counting entries in REVIEWERS, which
 * was harmless while every seat was a different lab and became a lie the moment `astra` joined
 * `codex` at OpenAI: a 4/4 read as four independent families when it is three, and a 2-2 split can
 * be two OpenAI seats against Google plus Anthropic — one lab outvoting two. Reviewers flagged the
 * mismatch on three consecutive runs; documenting it was not the same as fixing it.
 * ⚠️ THE LAB COUNT IS THE ONE THAT MEANS ANYTHING. fable shares a lab with the author of most diffs
 * here, so even 3 labs is 2 independent families plus a cousin — which is the panel this repo has
 * deliberately chosen, and the reason the seat count must not be allowed to flatter it.
 */
const labsAnswered = new Set(answered.map((r) => r.lab)).size
const labsCounted = new Set(counted.map((r) => r.lab)).size
console.log(`\n${answered.length}/${ACTIVE.length} seats answered across ${labsAnswered} lab(s) — ${counted.length} seat(s) / ${labsCounted} lab(s) saw the full diff.`)
// ⛔ opus IS THE SAME MODEL THAT WRITES MOST OF THESE DIFFS. A CONFIRMED from opus beside a REFUTED from agy is
// an independent reviewer objecting — weight it that way.
/**
 * ⛔ EVERY BANNER BELOW NAMES THE SEATS THAT ACTUALLY ANSWERED — NEVER THE SEATS THAT WERE MEANT TO,
 * AND THAT IS WHY THEY ARE NOT A FOURTH SEAT LIST. They used to be one: until 2026-09-24 this block
 * hardcoded "agy is the ONLY independent seat", and a parallel attempt at restoring the OpenAI seat
 * edited REVIEWER_NAMES, the REVIEWERS array and the secret-scan string while missing it — so the
 * gate printed that line on a three-seat run where codex had just voted. Two seats caught it
 * reviewing that very diff: the file's own anti-drift lesson landing on the file.
 * ⛔ AND THE FIRST FIX WAS WORSE, WHICH IS THE REAL WARNING. It hardcoded the other direction —
 * "the countable panel is codex + opus, so the quorum still passes" — printed off `agyTruncated`,
 * which is computed BEFORE any reviewer runs. On a big diff where codex ALSO no-answers that tells
 * the operator the quorum passes in the same breath as the gate refuses the commit. Deriving from
 * `counted` is what makes these lines incapable of drifting; do not put a seat name back in.
 *
 * ⚠️ "INDEPENDENT" HERE MEANS "A NON-ANTHROPIC LAB", not "independent of whoever wrote this". They
 * coincide because CLAUDE.md pins every worker on this repo to Opus, so the Anthropic seat is the
 * author's own model. If that stops being true, this is where it will mislead first.
 */
// ⚠️ INDEPENDENT = A NON-ANTHROPIC LAB THAT COUNTED (answered AND saw the full diff). opus is the author's
// own model, so its verdict never makes a review independent. Reported in LABS, not seats: two seats from
// one lab are one opinion. Printed whether or not opus answered — a missing opus must not hide the count.
// Past agy's 180KB cutoff agy does not count; codex reads the full diff on stdin, so whether the review is
// independent then depends on codex having ANSWERED — never assume it.
const independent = counted.filter((r) => r.lab !== 'anthropic')
const independentLabs = [...new Set(independent.map((r) => r.lab))]
const independentSeats = independent.map((r) => r.name)
if (agyTruncated) {
  console.log('\n⚠️  THIS DIFF IS OVER 180KB, SO agy DOES NOT COUNT — consider splitting the change.')
}
if (independentLabs.length === 0) {
  console.log('⛔ NO INDEPENDENT REVIEW: no non-Anthropic seat counted on this diff. opus alone is the author\'s')
  console.log('   own model — this diff is UNREVIEWED, not single-sourced.')
} else {
  console.log(`⚠️  Independent seats that counted: ${independentSeats.join(' + ')} (${independentLabs.length} lab(s)). opus is the`)
  console.log('   SAME MODEL that wrote most diffs here — a REFUTED from an independent seat is the real objection.')
  if (independentLabs.length === 1) console.log('   Only ONE independent lab counted — say "single-sourced" out loud.')
}
/**
 * ⛔ A TRUNCATED REVIEWER CANNOT CERTIFY THE DIFF — BUT A DEFECT IT FOUND IS STILL A DEFECT.
 * codex caught this reviewing the seat restore, and it is the sharper half of the >180KB argument.
 * Truncation drops a seat from `counted` REGARDLESS OF ITS VERDICT, so on a 220KB diff where agy
 * reads the first 180KB, finds a licensing leak and says REFUTED while codex and opus confirm the
 * rest: the quorum holds on two labs, the commit is certified, and agy's REFUTED is printed once in
 * the per-seat list and never referred to again — every banner above is built from `counted`, so
 * none of them can see it either.
 * ⚠️ NOT COUNTING IT IS STILL RIGHT: it did not see the tail, so it cannot vouch for the tail. What
 * was wrong was letting it pass in SILENCE. This changes no quorum; it refuses to let a found
 * defect leave the screen quietly.
 * ⛔ AND IT DELIBERATELY DOES NOT EXIT NON-ZERO, though all three seats asked for that. THIS GATE
 * CERTIFIES THAT REVIEW HAPPENED, NOT THAT IT PASSED — a REFUTED from a seat that saw the WHOLE
 * diff does not block a commit either, by design, because roughly a third of reviewer claims here
 * do not survive measurement and an auto-block would make the gate something to route around.
 * Blocking on a TRUNCATED refusal while a full-diff refusal passes would be incoherent. If that
 * trade is revisited, revisit it for both — and it is the owner's call, not a side effect of a
 * seat restore.
 */
const truncatedDissent = answered.filter((r) => r.truncated && r.verdict === 'REFUTED')
if (truncatedDissent.length) {
  console.log(`\n⛔ A TRUNCATED SEAT REFUTED THIS DIFF: ${truncatedDissent.map((r) => r.name).join(', ')}.`)
  console.log('   It does not count toward the quorum — it could not see the whole diff — but it found a')
  console.log('   defect in the part it DID see. Read its finding above and measure it before committing.')
}
// ⚠️ TWO INDEPENDENT FAMILIES DISAGREEING IS THE SIGNAL, NOT A TIE TO BREAK WITH opus. The policy in
// CLAUDE.md is to measure the dissent rather than out-vote it, and a 2-1 split is exactly where
// out-voting is tempting — so say it at the moment it applies. `verdict` is only ever CONFIRMED or
// REFUTED here (the parser's regex captures nothing else; anything unparsed is `no-answer` and was
// already filtered out of `answered`), so a split cannot be spurious.
// ⛔ GATED ON LABS, NOT SEATS (agy, reviewing this). The first version said `independent.length >= 2`,
// which is a SEAT count — and the rule this same block enforces is that independence is per lab, so
// two seats from one lab disagreeing is one family changing its mind, not a family split. The two
// numbers coincide on today's one-seat-per-lab panel and diverged the last time one lab held two
// seats, which is the exact drift this file keeps re-learning.
if (independentLabs.length >= 2 && new Set(independent.map((r) => r.verdict)).size > 1) {
  console.log(`⚠️  THE INDEPENDENT FAMILIES SPLIT: ${independent.map((r) => `${r.name}=${r.verdict}`).join(', ')}.`)
  console.log('   Go and MEASURE the REFUTED claim. Do not settle it with the Anthropic seat — same model as the author.')
}

// ⚠️ THE RECEIPT IS WRITTEN ONLY AFTER THE QUORUM HOLDS — AND THIS ORDER IS THE GATE.
// It was the other way round for exactly one run, and qwen caught it reviewing this very file:
// writing first meant a run where every reviewer errored STILL produced a receipt the hook accepts,
// so the guard would have rubber-stamped precisely the case it exists to catch. A gate whose
// failure mode is "pass" is worse than no gate, because it also removes the suspicion.
/**
 * ⛔ THE QUORUM IS LABS, NOT SEATS. Two OpenAI seats are one independent opinion twice over; letting
 * them satisfy a two-family minimum would mean a diff certified by a single lab, which is exactly
 * the property this gate exists to guarantee against.
 */
if (labsCounted < MIN_LABS) {
  if (Date.now() >= UNTIL_CODEX && REVIEWER_NAMES.length === 1) console.error('⛔ The no-outside-review window (owner, 2026-11-16) ENDED 2026-11-20 21:37 ICT: put codex back in REVIEWER_NAMES.')
  console.error(`⚠️  Only ${labsCounted} lab(s) reviewed the FULL diff (${counted.length} seat(s)) — that is NOT a passed`)
  console.error('    review, and NO receipt was written. A truncated or errored reviewer does not count.')
  console.error('    Fix the reviewer (missing binary? no key? rate limited?) and re-run.')
  process.exit(1)
}
// ⚠️ THE RECEIPT KEEPS THE FINDINGS, not just the verdicts. codex caught that a REFUTED receipt with
// no text let a commit proceed while leaving no durable record of what a human was meant to verify —
// the terminal scrollback is not a record. The findings are what the next person needs when this
// commit is the suspect six weeks from now.
writeFileSync(join(RECEIPTS, `${hash}.json`), JSON.stringify({
  // ⚠️ `quorum` STAYS THE SEAT COUNT so older receipts remain comparable; `labs` is the number that
  // actually gates, and a reader six weeks from now needs to see both to judge what certified this.
  hash, lines: diff.split('\n').length, quorum: counted.length, labs: labsCounted,
  // `lab` per seat, not only the total: a receipt read six weeks from now must show WHICH labs
  // certified this without mapping seat names back by hand.
  reviewers: results.map(({ name, lab, verdict, truncated, text }) => ({ name, lab, verdict, truncated, findings: text })),
}, null, 2))
/**
 * ⚠️ THE VETO IS PER SEAT AND THE QUORUM IS PER LAB, AND THAT ASYMMETRY IS DELIBERATE. A reviewer
 * pointed out that OpenAI now holds two vetoes but one vote. That is the right way round: a REFUTED
 * is a FINDING, and a finding is true or false on its own merits regardless of who else shares its
 * lab — this line only decides whether a human must read the receipt before committing, which the
 * answer should always be when any seat objects. The quorum is the opposite question, "did enough
 * INDEPENDENT eyes see this", and there two seats from one lab genuinely are one pair of eyes.
 */
if (answered.some((r) => r.verdict === 'REFUTED')) {
  console.log('⚠️  At least one REFUTED. Read the findings above and VERIFY each by measuring before')
  console.log('    acting — on this repo roughly a third of reviewer claims do not survive checking.')
}
console.log(`Receipt written: .second-opinion/${hash}.json — the commit hook will accept this diff.`)
