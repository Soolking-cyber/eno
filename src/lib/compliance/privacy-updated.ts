/**
 * /privacy's OWN publication date — for a change to the policy that ships OUTSIDE a legal amendment (D12, owner
 * 2026-10-08: one dated /privacy update, shipped with the Sign in with Apple dark deploy).
 *
 * The policy prints "Last updated" as the LATER of this and LEGAL_AMENDMENT.published (src/app/[lang]/privacy/page.tsx),
 * so a Terms amendment that re-dates /privacy still does, and a policy change between amendments carries its own
 * day — the RANKING_DISCLOSURE_UPDATED precedent (ranking-disclosure.ts).
 * What it dates today: the Sign in with Apple rows (Apple as a recipient, the account information, no email hash to
 * Meta for an Apple account or a relay address, Apple among the sign-in choices counted) and the teacher-profile
 * paragraph — none of them part of an amendment. And, the same Vietnamese day (2026-10-09), teacher job matching: the
 * Anthropic (Claude) recipient row, its purpose and the automated-decisions paragraph (owner: "apply recommended" —
 * immediate; its own record, PRIVACY_AMENDMENT, was dropped for this one). And 2026-10-11: the Meta row names
 * publishing a teacher profile among the actions reported (it is a listing posted — api/teachers/me PUT; deployed
 * c4b833d6e, 2026-10-11 20:03 in Vietnam). And 2026-10-12, in the deploy that carries this date: the unfinished
 * teacher profile saved to the account — the "Teacher profiles" paragraph, the on-device row and the sign-out line
 * (owner: live with the deploy, no 5-day notice — "Live with the deploy"). And, the same day (2026-10-12): TikTok as
 * a recipient (a new teacher profile's sign-up, sent by our server) — its recipients row, the Advertising paragraph and
 * the cross-border list; the consent card names TikTok the same day (CONSENT_COPY_VERSION).
 * ⛔ If that deploy slips past 2026-10-12, re-date BOTH this and TIKTOK_NAMED_FROM_S (src/lib/tiktok-consent.ts).
 * And 2026-10-13: the teacher DM ladder (owner — "Notify + privacy") — any signed-in account may message teachers, within
 * a daily limit set by identity / business verification, two messages until the teacher replies, the writer's
 * verification shown to the teacher; shared details and the private video go to "the account you are talking to"; the
 * identity-verification paragraph names the new use of the result. Deployed 2026-10-13 (b4d398f74); the teachers were
 * told the same day by a one-off in-app notice (37, no email — owner), whose route was then removed.
 * And 2026-10-15 (planned — the deploy day of the e-Visa subcategory, owner 2026-10-14: open to any seller on both
 * editions, live after eno's licence check): the shared "Messages to e-Visa sellers" paragraph and the partner e-Visa
 * section's narrowed first sentence — live with the deploy, no notice window (they describe what chat already does).
 * The /prohibited amendment in the same deploy has its own record and window (PROHIBITED_AMENDMENT).
 * And 2026-10-16 (planned — the deploy day of the teacher CV reader and Sign in with LinkedIn, owner 2026-10-15: "Add
 * LinkedIn sign-in too", "Gemini on Vertex"): Google reading a CV the teacher chooses (its recipients row, the teacher
 * paragraph, automated decisions), LinkedIn as a recipient (its row, the account information, withdrawing it), and the
 * email hash never sent for a LinkedIn account (D14). Live with the deploy — they describe new, opt-in features.
 * And 2026-10-16 as well (the deploy day of the KYC trust input and the teacher's "Identity verified" mark — efc3e64c9,
 * LIVE 2026-10-16; owner 2026-10-15: not material, live with the deploy): a verified identity counts toward the trust
 * score while it is current — every account, both editions (the identity and trust paragraphs; "a selfie"; "điểm uy tín"
 * throughout the Vietnamese) — and the teacher's "Identity verified" mark on the profile, its card in lists and the chats
 * about it (the teacher paragraph and its consent purpose), an OPT-IN in that deploy and automatic since (next).
 * And 2026-10-16 again (planned — the deploy day of the AUTOMATIC mark; owner 2026-10-16: "if they verify it should be
 * auto not need to ask they consent by uploading kyc", the identity-v1 cohort "Show theirs too", and the 5-day
 * material-change promise "On deploy" — treated as NOT material, the owner's call, recorded with counsel's questions in
 * docs/compliance/pdpl-dossier-draft.md): the identity paragraph's pointer; the teacher paragraph (shown while current
 * and the name matches, never the document, the identity declaration — identity-v2's clause 5 — as its consent and
 * record, the identity-v1 cohort shown on the same terms and told so, hidden at any time — before publishing too — and
 * what is recorded); the consent purpose; and the general "each is off until you turn it on", which now carves the mark
 * out by name. Live with its deploy.
 * ⛔ If that deploy is not on 2026-10-16, re-date in its commit: this; identity-v2's `effective`
 * (src/lib/compliance/declaration-text.ts — not hashed, so no record moves); the day /privacy gives as the earlier
 * declaration's last ("used until 16 October 2026" / "dùng đến ngày 16 tháng 10 năm 2026", in the teacher paragraph and
 * the consent purpose — page.test.tsx fails until it equals `effective`); then the fingerprint below. ⚠️ The deploy gate
 * cannot catch a forgotten re-date this time: production (efc3e64c9) already carries 2026-10-16, so an unchanged value
 * passes as "already live" and the page would print a stale "Last updated".
 * And 2026-10-16 (planned — the deploy day of speed plan item 5, owner 2026-10-16: "Anonymous, no consent", live with
 * the deploy): the "Page speed measurements" paragraph — anonymous daily totals of load and response times, counted
 * whatever the Analytics choice, like the sign-up reminder counts. ⛔ The value below did NOT change for it — and the
 * deploy gate only checks the day when the value DIFFERS from the deployed commit's (already 2026-10-16 there) — so it
 * cannot notice a slip: if item 5 deploys on a later Vietnamese day, re-date this to THAT day (and retake the fingerprint).
 * And 2026-10-17 (planned — the deploy day of teacher onboarding v3, owner 2026-10-16: "remove linkedin login and
 * profile read only from cv is enough … check uploaded profile pictures so it clearly shows face of the teacher … the cv
 * info like number and cv itself stays as default"): Sign in with LinkedIn is GONE (its recipients row, the account
 * information, the D14 mentions, the cookie note and the withdrawal paragraph — it was never switched on, so nobody's data
 * is affected); the CV reader no longer names a LinkedIn PDF, fills the phone into an empty field and attaches a PDF as
 * the private CV; and the teacher profile photo check (Google Gemini: a real photo showing a face) — the Google row, the
 * teacher paragraph and an automated-decision paragraph with its human route. And "Continue with Facebook" (owner, the same
 * day: "if needed add sign in with facebook"): its Meta recipients row, the account information, and Facebook among the
 * sign-in choices the sign-up counters name — dark until GoTrue has it on, so it describes a choice nobody can make
 * before the owner configures it — and the sign-up counters now also total the teacher profile form's first step and its
 * publishes (the same anonymous daily totals; signup-prompt.ts TEACHER_FORM_EVENTS). Live with the deploy — the photo check is the moderation of a listing photo the policy
 * already names (purpose 2, performance of contract); the rest removes, describes or adds an optional way to sign in.
 * ⛔ Re-date with the deploy, as above.
 * And 2026-10-18 (the deploy day of the teacher funnel's measurement — owner 2026-10-17: "rest recommended", the
 * bounce study's "count what is invisible", then "deploy" that evening; that deploy's box build hung past midnight in
 * Vietnam, so the text goes live on the 18th): the "Sign-up reminder counts" paragraph now also
 * names the teacher form's later steps reached, the intro video chosen / turned down in the browser / not prepared or uploaded / uploaded,
 * Publish tapped / refused (for the video, the photo, the kind of work or another answer) / did not go through, "Open in
 * Safari" or "Open in your browser" tapped, and — with step 1's Continue — the coarse source of the link (an ad's, a
 * Facebook group's, Zalo's, another, none; read from the page's own address, never stored apart from the total). The
 * same anonymous daily totals and classes; live with the deploy (it describes counting, no new recipient or purpose).
 * ⛔ The gate holds this one (production carries 2026-10-17): it refuses a deploy on any other Vietnamese day — re-date
 * it to that day and retake the fingerprint.
 * And the deploy day of TEACHER JOB MESSAGES (owner, 2026-10-20 — src/lib/teachers/job-dms): the "Job messages for
 * teachers" paragraph (the switch on its own page, the sources, the posts kept privately on our server and deleted 30 days
 * after we receive them, what of the profile is used, matched on our own server in Vietnam with no AI company abroad, the
 * caps, STOP, the one in-app invite), its consent purpose and its automated-decisions paragraph. Live with the deploy — a
 * new, opt-in feature, OFF until the teacher switches it on. Dated 2026-10-21 — still the PLANNED day: the owner said
 * "deploy" on 2026-10-21 (the first plan was 2026-10-20). Deployed on any other Vietnamese day, re-date it to that day in
 * the deploy's commit and retake the fingerprint (page.test.tsx says the value); the amendment gate refuses the deploy
 * until then. And the same day, in a later deploy (PLANNED for 2026-10-21 — the date stands): job messages are ON for
 * every teacher until they switch them off (owner: "turn on for all now and they can turn off after first one", then "On
 * for all today" over a 5-day notice — treated as not material, their call) — the paragraph's opening, its record and its
 * one notice, the purpose's basis ("as part of the teacher service", no longer consent) and the automated-decisions
 * opening. ⛔ Deployed on any later Vietnamese day, re-date both to that day, as above.
 * And 2026-10-22 (planned — the deploy day of two teacher changes, owner 2026-10-21: "add ai enhancement once they write
 * about them … use gemini 3.8 flash" and "it says cv is optional, its not they should include cv"): "Improve with AI"
 * under the teacher's About text — the Google row (what it receives: the About text without its contact-detail
 * sentences and the form's answers, never the name field, phone, email, photo, video, CV, salary, start date, cover
 * lessons or a consent; on the CV reader's terms) and its purpose, a teacher-paragraph passage (when it runs, the
 * suggestion replacing the form's text and published only with the profile, the consent and outcome records — counts,
 * never text — in the data export) and an automated-decisions paragraph; and the CV REQUIRED for a new teacher profile
 * — the teacher paragraph (a PDF of up to 10 MB uploaded at Publish, an upload no profile ends up using deleted
 * automatically, replaced at any time, deleted with the profile), the CV reader's "replace the CV on the last step", the
 * Google row's CV clause, and "the CV" among the counted Publish refusals (publish_refused_cv); and the Anthropic row's
 * about text "as the teacher saved them" (it may be a suggestion the teacher kept). Live with the deploy — the owner's
 * call: the rewrite is a new feature that runs only when the teacher asks (consent, recorded before anything is sent),
 * and the CV rule tightens what a new profile needs and changes no recipient (schools still get a CV only through the
 * Share tap).
 * ✅ That CV rule WENT LIVE on 2026-10-22, so its dates are facts now, no longer re-dated with this value:
 * TEACHER_CV_REQUIRED_FROM (src/lib/teachers/constants.ts) is 2026-10-23T00:00:00+07:00, and /privacy's "(a profile
 * created before 23 October 2026 can also remove it)" / "(hồ sơ tạo trước ngày 23 tháng 10 năm 2026 cũng có thể gỡ CV)"
 * are FIXED text — page.test.tsx pins all three as literals (until 2026-10-22 it derived them from this date). ⛔ A
 * later re-date of this value — the change below, or any after — must NEVER move them: a teacher who joined on the old
 * optional rule keeps the removal the policy promised.
 * ⇒ ENDED with the 2026-10-25 deploy (owner, 2026-10-25: "Allow removal"): every teacher may remove a CV, so the cutoff,
 *   its constant and both sentences are gone — the promise to older profiles is kept and extended to all.
 * And 2026-10-25 — decided on 2026-10-22, live with its own deploy three days later, the reason this value and the
 * day /privacy names were re-dated from the 22nd (owner, 2026-10-22 11:37 ICT: "also phone number is mandatory and all toggles should be on by default go"; asked, the phone
 * is "Everyone, on next save" and the toggles "On by default everywhere" — web and the native apps): the teacher PHONE
 * is required on every teacher-profile save — a new profile at Publish, an existing one without a phone the next time
 * it is saved, never for a save that only
 * hides the profile or switches something off (profile.ts phoneWaived) — and is never published, reaches a chat account
 * only through the Share tap, and is called by staff only while "Our staff may call me" is on; and the two JOB-MATCH
 * SWITCHES ("Email me jobs that match my profile", "Our staff may call me") are ON BY DEFAULT in the form of a NEW
 * teacher profile (an existing profile keeps its own choice), switched off at any time in the profile or from any
 * match email, with one 'teacher.optins.default' compliance record per new profile published with a default left on.
 * The Anthropic row and its purpose, the teacher paragraph, the consent purpose, the general basis's second carve-out and
 * the automated-decisions paragraph. Live with the deploy, NOT treated as material — no 5-day notice (the owner's call,
 * "live with the deploy"): the default is an accepted legal risk (PDP Law 91/2025 Art 9(4)(d), Decree 356/2025 Art 6(3),
 * Decree 91/2020 anti-spam, App Store 5.1.2(i)), recorded in docs/compliance/pdpl-dossier-draft.md
 * [OWNER DECISION 2026-10-22] with counsel's question (§8 question 15). AI_NOTICE_VERSION stays '2026-10-08': no
 * existing opt-in is asked again. The policy names the day in its own words ("since 25 October 2026" / "từ ngày 25
 * tháng 10 năm 2026" — the teacher paragraph, the consent purpose and the basis; a test derives them from this value) —
 * ⛔ if this deploy slips past 2026-10-25, re-date this value AND those words (and their pins in page.test.tsx and the
 * dossier's 25/10 dates) in the deploy's commit, then retake the fingerprint below; the CV dates above stay as they are.
 * And, LIVE on 2026-10-22 (deploy 7cb9dcba8), the way out first (owner 2026-10-22: "creatively route them to
 * normal browser"): the sign-up counters paragraph names the three new teacher-form totals — the screen offering the
 * browser shown, the visitor going on in the app, a page then opening in the browser from it (escape_shown /
 * escape_stay / escape_arrived — the same anonymous daily totals). Live with the deploy: no new data, no recipient.
 * It went live that day, under that day's date.
 * And 2026-10-25 as well, in a SECOND deploy that day — the phone's went live at ~14:35 ICT (2f31c854b) — so this text
 * must deploy on 2026-10-25 too, or re-date with its phone sentences pinned first (owner, 2026-10-22: "Publish before video/CV" — after the video and then the
 * CV became required, teachers publishing within a day fell 80% → 47% and real-browser publishes to a third): the teacher
 * paragraph's CV sentence — "A teacher profile can include a CV … you can upload it when you publish your profile or add it
 * later … you can replace or remove it at any time" (it said a new profile NEEDS one, and that only a profile created
 * before 23 October 2026 could remove it — owner, 2026-10-25: "Allow removal"; the cutoff text is gone with the rule),
 * and the CV-reading row's "which you can replace or remove at any time". Live with the deploy — it asks LESS of a
 * teacher and changes no recipient. It went live that day (deploy 495f3f20e, ~17:01 ICT).
 * And 2026-10-25 again — a THIRD deploy that day (planned for the 26th; owner at 23:03 ICT: "deploy now", so re-dated to the
 * day it runs) (owner, 2026-10-25: "Full fix" of Google inside an app's built-in browser — the pairing hand-off signed
 * in 2 of 62 visitors who started it): "Account information" says that choosing Google inside an app's browser opens the
 * page in the phone's own browser, and that the teacher form's step-1 answers wait on our server for that browser under a
 * link that works for 30 minutes — "delete them then, or otherwise within an hour" (src/lib/auth/carry.ts: dropped once
 * the form there has them; otherwise 30 minutes, then the 15-minute
 * kv_store sweep). New data held, for at most an hour, for the visitor's own continuation; no new recipient. The
 * job-match switches' "25 October 2026" became literal in page.test.tsx first (that deploy has run). In the same deploy
 * (owner, 2026-10-22: "VI visitors → See teachers"), the sign-up counters paragraph counts "how many times “See teachers”
 * was tapped in the teacher form or on that screen" (see_teachers — the same anonymous daily totals).
 *
 * And PLANNED for 2026-10-28 (owner, 2026-10-28: "ask for zalo number from teachers who opted in to cover … schools can
 * request their number and it can be show without them texting back. Schools can reveal 1 zalo number per day for more
 * they have to upload and go through business kyc"): the teacher paragraph's "only your Share tap" now names its ONE
 * exception — "Zalo for urgent cover (since 28 October 2026)": the teacher's own switch and number (usually the phone),
 * who may ask (a business account), the caps (zalo-rules.ts: 1 a day unverified, 2 per connection, 3 per teacher; 20
 * verified), the record of who saw it (TeacherZaloReveal, kept with the profile, the name kept after the account goes),
 * the in-app bell each time, and the deletion on switch-off or cover-off — plus, in "How long we keep your data", the
 * Zalo retention (the number while on; who saw it while the profile exists, the school's name kept after its account goes;
 * the connection code erased after the next day — zalo.ts sweepZalo). NEW DISCLOSURE, by the teacher's opt-in: the
 * deploy must carry it on the day the text says — ⛔ if it slips, re-date this value AND "28 October 2026" / "28 tháng 10
 * năm 2026" in the teacher paragraph and their pins in page.test.tsx, then retake the fingerprint.
 * The Zalo paragraphs went live on 2026-10-28 (f2dcc1dc8). And PLANNED for 2026-10-29 (owner, 2026-10-29: "go" on the
 * one-time Zalo invite — src/lib/teachers/zalo-invite.ts): "Job messages for teachers" gains its last sentence — once, a
 * teacher with cover lessons on who never gave a Zalo number is told about it, in the desk chat when job messages are on
 * and nothing there waits for a reply (counted toward the two until a reply), otherwise in the app only, never while
 * paused; the time is kept (TeacherPrivate.coverZaloInvitedAt) and in the download. No new recipient, no new data read.
 * And, the same day, PLANNED for 2026-10-29 too (owner, 2026-10-28: "processor not important add to privacy" — the voice guide's window no longer
 * names who processes the voice): OpenAI and Soniox as recipients (their rows, the cross-border list), Google's row names the
 * voice guide's backup answers, and "What personal data we collect" gains the voice guide — what goes where, nothing
 * recorded or transcribed, the day's time per account for the daily limit (two days), and when the guide closes itself.
 * NEW DISCLOSURE before the guide opens to every account (src/lib/concierge/config.ts VOICE_GUIDE_IN_PRIVACY): live with
 * the deploy. ⛔ If it slips, re-date this value, then retake the fingerprint.
 * ⛔ THE DAY THE DEPLOY THAT CARRIES THOSE PARAGRAPHS ACTUALLY RUNS — set in THAT deploy's commit. The value below is
 * the PLANNED day, not a fact, and infra/vn-node/legal-amendment-gate.sh holds it to the truth: a deploy whose value
 * differs from the deployed commit's PUBLISHES it, and refuses unless today in Vietnam is that day (re-date it,
 * commit, re-run — or PRIVACY_TEXT_ACK=<date> for a text that really went live then). Keep the declaration on one
 * line, `export const PRIVACY_TEXT_PUBLISHED: string = 'YYYY-MM-DD'`: that is the shape the gate reads.
 * ⚠️ Typed, never read from the clock: the page prerenders, and a build-time date would move with every rebuild.
 * And 2026-11-04, Connect Facebook (owner: "they can log in with fb" on an account made another way): the Meta row no longer
 * says Facebook is never added to an existing account; it says when it is, and that no email from Facebook now stops only a NEW account. ⛔ THE PLANNED DAY, like the rest: re-date it to
 * the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-05, Import from Facebook (owner, 2026-11-04): the Meta row says the reading happens, and the OpenAI row names each imported listing's text and first photo (src/lib/fb-import/luna.ts). ⛔ THE PLANNED DAY, like the rest:
 * the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-10, saved listings on the account (owner: "3 ok" to saves across devices; "1 yes" to deploying it came at
 * 23:5x ICT on 2026-11-09, so its deploy runs on the 10th — deploy-saves.sh refuses any other day): "What personal data we collect" gains "Saved listings" (kept with the account, a
 * device's guest saves added at sign-in, unsave deletes, account deletion removes them all). ⛔ THE PLANNED DAY, like the
 * rest: if the deploy slips again, re-date it to the day it runs (it needs the SavedListing DDL first), then retake the
 * fingerprint.
 * And 2026-11-12, LinkedIn jobs listed (owner, 2026-11-11: "the linkedin jobs that we send to teachers add them to jobs part of
 * eno.vn too", then "Amend privacy page"): "Job messages for teachers" says the collected posts are never published EXCEPT a job
 * advertised in a LinkedIn job-alert email for a role open to foreign teachers — its title, employer, city and link, listed like
 * a job-board job and kept as job listings are. No new personal data, no new recipient. ⛔ THE PLANNED DAY, like the rest:
 * re-date it to the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-13, translation providers (owner, 2026-11-13: "use azure free quota and gemini as fallback if quota ends", "wording
 * microsoft and google"): the translation recipients row names Google (Gemini on Vertex AI) beside Microsoft, used when Microsoft
 * cannot answer, and says Google does not train on the text. ⛔ THE PLANNED DAY, like the rest: re-date it to the day the deploy
 * that carries it runs, then retake the fingerprint.
 * And 2026-11-15, listing photos (owner, 2026-11-15: no flyers and no contact details in listing photos — src/lib/listing-photo-
 * check.ts): "Publish checks" gains the AI photo check at Publish (signed in, or a photo checked before; a refusal needs two
 * checks that agree; on jobs only contact details), and "AI moderation" the same check on published listings — the hold
 * until a real photo, a removed photo no longer shown on the site but kept up to 180 days to restore, then deleted, the
 * seller told each time. No new recipient (the Google row already names listing photos for moderation). ⛔ THE PLANNED DAY, like the rest: re-date it to the day the deploy that
 * carries it runs, then retake the fingerprint.
 * And 2026-11-15, ora (owner, 2026-11-15: connect ora "report only", then "Minimal: no personal data"): the recipients table
 * gains ora (era labs) on eno.vn — which page views of public pages by signed-out visitors are counted and the exact fields (a known crawler or AI agent by name, otherwise “browser” or “other”; a known referring AI or search site by name, otherwise “other”; the kind of page from a fixed list, never its address; the time sent without the seconds),
 * never an IP, cookie, account or identifier. No personal data, so no new cross-border recipient. ⛔ THE PLANNED DAY, like
 * the rest: re-date it to the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-16, connected apps and AI agents (owner, 2026-11-16: "plan well and build" — agent registration,
 * src/lib/api/agent-auth.ts; the plan review asked for this line): "What personal data we collect" gains the connection
 * record (Sign in with eno and agent registration: shop, access, made / last used, until Disconnect, 180 days or the shop
 * no longer eligible) and the agent's email kept only as a hash, deleted within an hour, never emailed. No new recipient.
 * ⛔ THE PLANNED DAY, like the rest: re-date it to the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-17, sign-in counts by the way they finished (owner, 2026-11-17: Facebook first inside Facebook's browser —
 * does it finish there?): "Sign-up reminder counts" adds, per place that asks, which of Google, Apple, Facebook or email was
 * chosen last before the sign-in that followed; and "For any sign-in window" (stored on the device) adds that last choice, kept
 * with the kind of place and the time for the same hour. And the places that ask gain the page for importing from Facebook (the
 * ad landing, src/lib/fb-import/landing.ts). Same anonymous daily totals.
 * ⛔ THE PLANNED DAY, like the rest: re-date it to the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-17 too (the deploy day of agent chat — owner 2026-11-17: "ok to agents for all", privacy "add the line",
 * then "deploy skip codex review", the same day): the "Connected apps and AI agents" paragraph now
 * covers an account as well as a shop, Settings › Privacy as the place to disconnect, and an app allowed to chat — it reads
 * the conversations, the other people's words included, and sends messages, offers, counter-offers and declines in the
 * person's name, each marked as an AI assistant's; its offer binds if accepted; accepting stays with the person; what it
 * reads goes to the app's company, possibly abroad, under its own terms; and the other side of a conversation is told the
 * same. ⛔ THE PLANNED DAY, like the rest: re-date it to the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-17, the Trustpilot invite (owner, 2026-11-17 — src/lib/trustpilot-invite.ts: "not material", one in-app note,
 * the bell only, nothing sent to Trustpilot): "Why we use your data" gains the one ask per account, a week after the first
 * message about a listing or the first listing live, and the record that it was asked, deleted with the account. No new
 * recipient. ⛔ THE PLANNED DAY, like the rest: re-date it — and TRUSTPILOT_INVITE.startsAt with it — to the day the
 * deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-17, price-drop alerts for saved listings (owner, 2026-11-17 — Reverb study, "explicit opt-in";
 * src/lib/price-alerts.ts): 'Saved listings' gains the switch on the Saved page — in-app and push, never push 22:00–07:00
 * ICT, at most once a day per listing, off until switched on, the on/off record with the words'
 * version — and a consent purpose. Live with the deploy: a new opt-in, off until switched on (job messages' precedent,
 * above). ⛔ THE PLANNED DAY, like the rest: re-date it to the day the deploy that carries it runs, then retake the
 * fingerprint — the amendment gate passes an unchanged date as routine, so a forgotten re-date is NOT caught.
 * And 2026-11-19, the layout-shift attribution (owner, 2026-11-19: "shift fix yes" — desktop home CLS p75 1.0 that no probe
 * reproduced; src/lib/rum/vitals.ts, shared.ts RUM_CLS_*): "Page speed measurements" names, beside how far the page shifted,
 * which part of it moved most (a landmark and an element kind, closed labels) and whether before or after a move to another
 * page of the site. Still anonymous daily totals, no new recipient. Live with the deploy (the paragraph's own rule, item 5).
 * ⛔ THE PLANNED DAY: re-date it to the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-22, the listing guard (owner, 2026-11-22: "add a proper jev guardrail so we dont have improper posts …";
 * src/lib/listing-guard.ts): a new recipient, TypeSafe AI (its Jev model), of a listing's words when it is posted or its words,
 * price or type change — never a photo or an account field — and two refusals in "Publish checks" (a price under 1,000 đ, and
 * an advert or a placeholder price as Jev reads them). Live with the deploy. ⛔ THE PLANNED DAY: re-date it to the day the
 * deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-25, the English heading only (owner, 2026-11-24, on Seobility's "H1 too short": "do it"): "Privacy Policy" →
 * "Privacy Policy: how we handle your data". No change to what the policy says. ⛔ THE PLANNED DAY: the deploy that carries it
 * runs after midnight in Vietnam on 2026-11-25; re-date it if it slips.
 * And 2026-11-25, Microsoft Clarity (owner, 2026-11-25: "finish clarity setup all properly"; src/lib/clarity.ts): a new
 * recipient, Microsoft (Microsoft Clarity), only with Analytics given to a consent card that names it — its recipients row
 * (an independent controller, with the Microsoft Privacy Statement link its Terms §4.4(b) require), the Analytics
 * paragraph (heatmaps and replays of public pages, typed text hidden, off on private pages, advertising sharing refused),
 * the purposes line, the cookie row and the "runs only if" / "deleted" sentences. Microsoft was already in the
 * cross-border list. ⛔ THE PLANNED DAY: re-date it to the day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-25 too, the renters' availability check removed (b6750b930; owner: "update legal pages no need to warn users"):
 * its device-storage row goes, "the rental check" leaves the sign-in places counted, and "Messages" says the requests already
 * sent stay in the conversation with our team until the account is deleted. That change is PART OF A LEGAL AMENDMENT — the
 * Terms' version 4, so LEGAL_AMENDMENT.published dates it (privacy/page.tsx prints the later of the two). Both say 2026-11-25:
 * ⛔ if the deploy slips, re-date this AND LEGAL_AMENDMENT / REGULATIONS_AMENDMENT (legal-amendment.ts) to the same day.
 * (Both shipped on 2026-11-25 — a971bc165 is live — so LEGAL_AMENDMENT keeps that day; this value moves on alone.)
 * And 2026-11-26, THE AI PROVIDER (owner, 2026-11-26: "replace all gemini models in app with claude" → "gemini fallback";
 * /privacy "Update now, no notice" — IMMEDIATE, in force with the deploy, no 5-day notice, no strip, no bell, and no
 * consent version or key moved, so nobody who said yes is asked again): every AI feature now asks Anthropic's Claude
 * first (Anthropic, PBC, United States) and Google's Gemini only when Claude fails (src/lib/ai/claude-first.ts). The
 * policy says so: the AI recipients row is "Anthropic (Claude), with Google (Vertex AI, Gemini) as backup" (what it gets
 * unchanged; Anthropic's terms — no training, deleted within 30 days, up to 2 years if flagged; search to Google alone,
 * Vertex AI Search), the translation row's backup (Claude, then Gemini), the voice guide's and Import from Facebook's
 * backup after OpenAI, the teacher paragraph (CV reading, "Improve with AI", the photo check), "Publish checks", "AI
 * moderation", the AI review of reports and three automated-decision paragraphs; on eno.vn the partner e-Visa photo
 * check, and on eno.forum the visa desk's (privacy-partner-visa-copy.ts, privacy-services-copy.ts). Only /privacy
 * moves — the Terms and the Quy chế name no AI provider. NOT a legal amendment: no LEGAL_AMENDMENT_IMMEDIATE ack — the
 * gate publishes this date only on that Vietnamese day (PRIVACY_TEXT_ACK otherwise). ⛔ THE PLANNED DAY: re-date it to the
 * day the deploy that carries it runs, then retake the fingerprint.
 * And 2026-11-29, eno.forum off eno.vn (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere no more eno.forum
 * it hosts our internal tool reach app"): the affiliation paragraph (AFFILIATION — eno.vn and eno.forum as related websites
 * in the same brand family) leaves "Who is responsible for your data", on both editions. That change is PART OF A LEGAL
 * AMENDMENT — the Terms' version 5 and the Quy chế's version 7, immediate (owner, asked: "Immediately (Recommended)") — so
 * LEGAL_AMENDMENT.published dates it too (privacy/page.tsx prints the later of the two). Both say 2026-11-29: ⛔ if the
 * deploy slips, re-date this AND LEGAL_AMENDMENT / REGULATIONS_AMENDMENT (legal-amendment.ts) to the same day; the deploy
 * runs with LEGAL_AMENDMENT_IMMEDIATE=<that day>.
 * And 2026-11-30, GOOGLE ADSENSE (owner, 2026-11-29: Google display ads in the feed and inline on public pages; asked who sees
 * them: "Only with Advertising consent (Recommended)"; asked when the texts take effect: "Immediate, same as today
 * (Recommended)"): Google (Google AdSense) as a recipient under Advertising — its recipients row (what the browser sends,
 * the __gads / __gpi / __eoi cookies, personalised ads, Google's policies), the consent purpose, an Advertising paragraph
 * (only with an Advertising choice given to the notice that names AdSense, the transfer abroad, eno's own panel otherwise,
 * withdrawal and the cookies deleted), the "runs only if" and "turning a use off" sentences and the device-storage row; Google
 * was already in the cross-border list. It ships with the Quy chế's version 8 (REGULATIONS_AMENDMENT — Article 14), which
 * /privacy does not read; the Terms did not change, so LEGAL_AMENDMENT keeps 29/11/2026 and THIS date alone dates the text
 * (privacy/page.tsx prints the later of the two). ⛔ THE PLANNED DAY: if the deploy slips, re-date this AND
 * REGULATIONS_AMENDMENT to the same day. Not an immediate-ack record: the gate publishes this date only on that Vietnamese
 * day (PRIVACY_TEXT_ACK otherwise).
 * And 2026-11-30 AGAIN (the same day), GOOGLE'S ADS FOR EVERY WEBSITE VISITOR (owner, 2026-11-30: "no need to ask just serve
 * everyone"; then "re-ask everyone and start serving"): the same places now say Google's ads are shown to every visitor and
 * only their personalisation needs Advertising (non-personalised ads otherwise, Google's cookies for fraud, frequency capping
 * and aggregated reporting, "limited ads" in the EEA/UK/CH), the AdSense cookies get their own device-storage row and are no
 * longer deleted on withdrawal, a purpose for showing them (no legal basis claimed — counsel's call), a carve-out in the basis
 * paragraph, and "or sooner" on the 12-month line (the one-time re-ask). It ships with the Quy chế's version 9, which re-used
 * REGULATIONS_AMENDMENT on the same day, so THIS DATE DOES NOT MOVE — only the fingerprint below. ⛔ THE GATE CANNOT HOLD IT:
 * the deployed commit (version 8) already carries '2026-11-30', so check_privacy_text reports it "already live" on any day.
 * If this text ships after 30/11/2026, re-date this AND REGULATIONS_AMENDMENT to that day by hand.
 * And 2026-11-30 A THIRD TIME (the same day), GOOGLE'S ADS IN THE APPS (owner, 2026-11-30: "ios and android apps next they
 * should show ads too" → "Same slots as website", "No prompt, non-personalised", legal "Immediate"): from iOS app version 1.4
 * and Android app version 1.0.6 the apps show Google's ads in the website's places through Google's Mobile Ads SDK (WebView
 * API for Ads), always non-personalised. The AdSense recipients row now covers the website AND the apps (what Google receives
 * there: IP and approximate location, device and OS details, app name and version, page address, ad interactions,
 * diagnostics, device identifiers — Android's advertising ID, iPhone's identifier for vendors (shared only by the eno apps), never the IDFA), a device-storage
 * row names the apps' identifiers, the purpose and the basis carve-out name the apps, the cookies paragraph drops "never in the
 * eno app", and the in-app sentence says "always off" is the switches, not the ads. It ships with the Quy chế's version 10,
 * which re-used REGULATIONS_AMENDMENT on the same day, so THIS DATE DOES NOT MOVE — only the fingerprint below. ⛔ THE GATE
 * CANNOT HOLD IT: the deployed commit already carries '2026-11-30'. If this text ships after 30/11/2026, re-date this AND
 * REGULATIONS_AMENDMENT to that day by hand.
 * And 2026-11-30 A FOURTH TIME (the same day), THE AD REQUEST'S TRIGGER (the Quy chế's version 11 — Google's in-feed ads in the
 * listing feeds, owner, 2026-11-30: "… no more than 1 ad per 10 products scrolled"): the policy names no feed placement, but
 * the ad slots now load only as they come near the screen, so the AdSense recipients row and the cookies paragraph say "when
 * an ad space on a page comes near your screen". It ships with the Quy chế's version 11 on the same record and day, so THIS
 * DATE DOES NOT MOVE — only the fingerprint below. ⛔ The gate cannot hold it; if it ships after 30/11/2026, re-date this AND
 * REGULATIONS_AMENDMENT to that day by hand.
 * And 2026-12-01, "REMOVE ADS" BESIDE EVERY AD (owner, 2026-12-01: "the tick in cookie that removes ad, remove from cookie and
 * put next to every adsense ad and mobi ads in apps"): the AdSense paragraph's exception and the "Small reminders" row name the
 * button instead of the cookie notice's "No ads" tick (an earlier tick still counts), it stays until the site's data is cleared
 * (no untick any more), and Google's news.google.com code loads once a page asked Google for an ad, not while the notice
 * shows. Outside any amendment, so this date moves; if the deploy slips past 2026-12-01 ICT, re-date it to that day.
 */
// 2026-12-02 (owner: "up the cap to 5 messages until techer replies"): eno.vn's jobs desk may send a teacher at most FIVE
// messages until the teacher replies (was two; every other account keeps two) — the teacher-messaging and job-messages
// paragraphs; and one job the team picks may go to every job-messages teacher living in Vietnam (JOB_DM_BROADCAST).
// Live with the deploy, as the other job-messages changes. ⛔ If that deploy slips past 2026-12-02 ICT, re-date
// this to the day it runs and retake the fingerprint.
// 2026-12-03 (owner: "also double the frequency of adds and make the remove ads button that will pop out nicely …", "if user clicks
// button and goes back without signing in to google to prefer or is not in the list put ads back on for that user"): the AdSense
// paragraph's exception — "Remove ads" turns Google's ads off only when Google confirms eno.vn is in the reader's favorites, what
// Google sends back, the page /google-favorites, and earlier taps and ticks no longer count; "a few" left the ad places; the
// device-storage rows name eno:noads, eno:fav-asked and eno:fav-code. It ships with the Quy chế's version 13, on its day
// (REGULATIONS_AMENDMENT). ⛔ If that deploy slips past 2026-12-03 ICT, re-date both, and the "3 December 2026" the paragraph
// prints, and retake the fingerprint. The owner, asked about the timing: "1 yes" (2026-12-03).
// 2026-12-13 (owner, asked for "the privacy-policy line for the tracking session": "1 ok"): "Visit outcomes" — the consent-gated
// visit record (Analytics only; 28 weeks; deleted on withdrawal), its on-device row (eno_osid) and the legal-basis sentence.
// Outside any amendment; live with the deploy that carries it, BEFORE OUTCOME_SESSIONS is switched on (release notes step 4).
// ⛔ If that deploy slips past 2026-12-13 ICT, re-date this to the day it runs and retake the fingerprint.
// 2026-12-13 AGAIN (the same day, the next deploy): "Visit outcomes" counts only a choice made after the consent question named eno's own
// count, and account deletion erases its records; and "Sign-in records" (owner: "we have to legally keep user data for 12 months") — account,
// times and IP address, at least 12 months, kept past an account deletion (src/lib/sign-in-record.ts; Decree 333/2026 Art 16.6).
// ⛔ The day THAT deploy runs: re-date and retake if it is not 2026-12-13 ICT — the gate cannot notice, the live value is already this day.
// 2026-12-13 A THIRD TIME (the next deploy): the "Unfinished listing" row names what the asking-price calculator's "Continue to post with this
// price" keeps on the device (eno-price-handoff), with NEXT_PUBLIC_SELLER_PRICE_HANDOFF switched on in the same build. ⛔ Same rule: re-date and
// retake if that deploy is not on 2026-12-13 ICT.
// 2026-12-14 (owner: "put visit counter on all pages", shown on every page): "Page visit count" — the page's address sent once a page is open, the
// number per page, the mail links' second number, the half-hour fingerprint in memory, nothing stored on the device. Outside any amendment.
// ⛔ If that deploy slips past 2026-12-14 ICT, re-date this to the day it runs.
// 2026-12-15 (owner: "remove entirely we dont need that metric shown"): "Page visit count" no longer says a number is shown at the foot of a page, and
// says the numbers are shown nowhere. Counting is unchanged. ⛔ If that deploy slips past 2026-12-15 ICT, re-date this to the day it runs.
// 2026-12-15 AGAIN (owner: "reach app should get the user info" of whoever texts a partner shop): "Enquiries to partner shops" — what eno's
// team records (the account, name, email, phone, language, listing, when they wrote; never the messages, nor a link to them), why, and its deletion (12 months after
// the last message or update; within a day of an account's deletion). Outside any amendment. ⛔ The deploy that carries it is the owner's
// call: re-date this to the day it runs and retake the fingerprint — the gate cannot notice, the live value is already this day.
// 2026-12-20 (owner: "improve time spent"): "Page speed measurements" also counts how long the site stayed on the visitor's screen and how many of
// its pages they opened in that visit (families `stay` and `steps`, src/lib/rum/ops.ts), as the same daily totals: no identifier, nothing on the
// device. Outside any amendment. ⛔ If that deploy slips past 2026-12-20 ICT, re-date this to the day it runs and retake the fingerprint.
// 2026-12-22 (owner: "stop laya and use jev conservatively only for whats important"): "Job messages for teachers" — the AI model on our own server
// is gone; TypeSafe's Jev checks the words of a post about to be sent, contact details removed (job-dms/offer-check.ts) — and the TypeSafe row says so.
// Outside any amendment. ⛔ If that deploy slips past 2026-12-22 ICT, re-date this to the day it runs and retake the fingerprint.
// 2026-12-25 (owner-approved wording, after hub question 79): "Teacher profiles" — the photo check also notes how high the face sits, saved with the
// profile for the card's crop (src/lib/teachers/photo-focus.ts). Outside any amendment. ⛔ If that deploy slips past 2026-12-25 ICT, re-date this
// to the day it runs and retake the fingerprint.
// 2026-12-30 (owner, 12-29: "all good now enable it for everyone"): the voice guide is heard by eno's own speech server in Vietnam, Soniox when it is
// busy or down (src/lib/concierge/own-ears.ts) — the Soniox row and the "Voice guide" paragraph. Outside any amendment. ⛔ If that deploy is not on
// 2026-12-30 ICT, re-date this to the day it runs and retake the fingerprint.
// 2026-12-31 (owner: "add all whats recommended as many as possible"): what an AI assistant built into the browser can do while its reader is signed in
// (src/lib/webmcp-tools.ts), the daily count per tool in "Page speed measurements", and the post form it can fill in. Outside any amendment.
// ⛔ If that deploy is not on 2026-12-31 ICT, re-date this to the day it runs and retake the fingerprint.
export const PRIVACY_TEXT_PUBLISHED: string = '2026-12-31'

/**
 * ⛔ THE TEXT THAT DATE DATES — a fingerprint of /privacy as rendered (both editions, English and Vietnamese), checked
 * by src/app/[lang]/privacy/page.test.tsx (commit gate B2: the deploy gate holds the DAY, nothing held the TEXT, so an
 * edit that left the date alone shipped under a stale "Last updated"). A change to the policy fails that test until it
 * decides its date: outside a legal amendment, re-date PRIVACY_TEXT_PUBLISHED to the day it deploys; then paste the
 * fingerprint the failure prints here, in the same commit.
 */
// 2026-11-26 again (same day): the closing section's contact said in its own sentence (CONTACT_CLOSING, privacy/page.tsx) —
// the identical paragraph printed twice was Seobility's duplicate paragraph; same contact details. Retaken then.
// 2026-11-29: the affiliation paragraph (AFFILIATION, naming eno.forum) left "Who is responsible for your data" — the Terms'
// version 5, dated above. Retaken then.
// 2026-11-30: Google AdSense under Advertising (the recipients row, the consent purpose, the Advertising paragraph, the "runs
// only if" / "turning a use off" sentences, the device-storage row) — dated above, with the Quy chế's version 8. Retaken then.
// 2026-11-30 again (same day): Google's ads for every website visitor, personalised only with Advertising, and the one-time
// re-ask ("or sooner") — dated above, with the Quy chế's version 9. Retaken then.
// 2026-11-30 a third time (same day): Google's ads in the eno apps from iOS 1.4 and Android 1.0.6, always non-personalised,
// and the identifiers Google receives there — dated above, with the Quy chế's version 10. Retaken then.
// 2026-11-30 a fourth time (same day): the ad request waits for its space to come near the screen — dated above, with the Quy
// chế's version 11. Retaken then.
// 2026-11-30 a fifth time (same day): the cookie notice's "No ads" tick (Google's ads off in the browser or app where the reader ticked it, and
// the flag under "Small reminders", and Google's news.google.com code loaded while that notice shows on the website) — outside any Quy chế amendment (Article 14 never said every visitor); if it deploys
// after 2026-11-30 ICT, re-date PRIVACY_TEXT_PUBLISHED to that day. Retaken then.
// 2026-12-01: "Remove ads" beside every ad replaces the cookie notice's "No ads" tick (the AdSense paragraph's exception, the
// "Small reminders" row, when news.google.com's code loads) — dated above, outside any amendment. Retaken here.
// 2026-12-02 again (same day): "How long we keep your data" — removed listings' information one year, as text; transaction
// records at least three — with the Quy chế's version 12, dated above. ⛔ Re-date both together if that deploy slips. Retaken then.
// 2026-12-03: more ad places and "Remove ads" on Google's word — with the Quy chế's version 13, dated above. Retaken here.
// 2026-12-13: "Visit outcomes" (the consent-gated visit record, its eno_osid row, the legal-basis sentence) — dated above. Retaken here.
// 2026-12-13 again (same day): the "Visit outcomes" conditions and "Sign-in records" — dated above. Retaken here.
// 2026-12-13 a third time (same day): the price carried over from the calculator — dated above. Retaken here.
// 2026-12-14: "Page visit count" — dated above. Retaken here.
// 2026-12-15: "Page visit count", no number shown — dated above. Retaken here.
// 2026-12-15 again: "Enquiries to partner shops" (why, and how long) — dated above. Retaken here.
// 2026-12-20: time on screen and pages opened, in "Page speed measurements" — dated above. Retaken here.
// 2026-12-22: Jev's look at a job post before it is sent, in place of the model on our server — dated above. Retaken here.
// 2026-12-25: where the face sits in a teacher's photo — dated above. Retaken here.
// 2026-12-30: eno's own ears in the voice guide — dated above. Retaken here.
// 2026-12-31: the browser's own AI assistant — dated above. Retaken here.
// 2026-12-31 again (planned, the same deploy day): "Say it", one spoken answer of a visitor without an account, heard by our own server
// alone (owner: the mascot searches for a signed-out person). ⛔ Deployed on a later Vietnamese day, re-date both. Retaken here.
// The same, before any deploy: the answers of one conversation, the microphone opening again by itself after the bird's question
// (owner: "it doesn't ask follow up questions"). Retaken here.
export const PRIVACY_TEXT_FINGERPRINT = '4383a2a5a7cb7fe4'
