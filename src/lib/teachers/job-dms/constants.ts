/**
 * TEACHER JOB DMs (owner, 2026-10-20) — the shared constants. "Hi, this is Alex from eno.vn, we've found these jobs that
 * match your profile …": job and cover-lesson posts from Facebook groups, LinkedIn job alerts, posts the outreach team
 * forwards and eno.vn's own teaching listings, matched on the box (rules decide; Jev checks what is about to be sent) and sent in
 * eno chat from the jobs desk.
 *
 * ⛔ IMPORT-FREE (like rental-check/desk-ids.ts): edition-scope.ts and the chat UI read these ids, and neither may pick up
 * a server module through this file.
 */

/**
 * THE JOBS DESK — the counterpart of every job-DM thread: an UNOWNED Seller (never a storefront, no listings), with the
 * operator Profile as the thread's sellerProfileId so teachers' replies land in that person's /messages inbox (the
 * rental-desk pattern, src/lib/rental-check/desk.ts). Teachers live on eno.vn only, so there is ONE desk and it is
 * marketplace-only: eno.forum hides it (edition-scope.ts).
 */
export const JOBS_DESK_SELLER_ID = 'eno-jobs-desk'
/** What the teacher sees as the thread's name (the desk Seller's name). */
export const JOBS_DESK_NAME = 'Alex · eno.vn'

/**
 * The notice the "Message me matching jobs" switch is shown with (TeacherJobDmConsent.noticeVersion of a teacher's OWN
 * switch-on). An own switch-on counts only under THIS version: change what the notice says is used, by whom or where, and
 * bump it in the same change (an older one then stops counting until the teacher switches it on again — finish-step.tsx's
 * AI-notice rule). ⚠️ NOT bumped on 2026-10-21, when the notice gained "on … until you switch them off"
 * (JOB_DM_DEFAULT_ON): who sends, from where, what is used and where it runs are unchanged — and a bump would have
 * switched OFF exactly the teachers who had switched it on themselves (codex + opus, gate 11a).
 */
export const JOB_DM_NOTICE_VERSION = '2026-10-20'

/**
 * ⛔ JOB MESSAGES ARE ON BY DEFAULT (owner, 2026-10-21: "turn on for all now and they can turn off after first one" —
 * chosen over a 5-day notice and over opt-in, treated as not material: their call). eno switches them on for every
 * live teacher who has not switched them off (consent.ts enrolDefaultOn, each run): a row with `optIn` true, `optInAt`
 * the time eno did it and THIS as its `noticeVersion` — never the teacher's own switch-on, which records
 * JOB_DM_NOTICE_VERSION. A teacher who switched off, replied STOP or let a pause lapse has a row saying so and is never
 * switched on again by eno. Counted wherever an own switch-on is (consent.ts JOB_DM_ON_VERSIONS).
 */
export const JOB_DM_DEFAULT_ON = 'default-on-2026-10-21'

export const JOB_DM_RULES = {
  /** at most this many jobs in one message */
  jobsPerDm: 5,
  /** one JOBS message and one COVER message per teacher per Vietnam day, at most */
  perDayPerKind: 1,
  /**
   * ⛔ /privacy: the jobs desk may send a teacher at most FIVE messages until the teacher replies (owner, 2026-12-02: "up
   * the cap to 5 messages until teacher replies" — 158 of 197 live teachers sat at the old two). Every other account
   * keeps the two of the teacher-messaging paragraph (dm-quota.ts). Desk messages since the teacher's last message in
   * the thread; at the cap the desk waits for a reply.
   */
  unansweredMax: 5,
  /** sends per run (the cron runs every 30 minutes in the daytime) */
  maxDmsPerRun: 60,
  /** a regular job is offered only this long after it was posted */
  jobFreshDays: 5,
  /** a cover request without a date is offered only this long after it was posted */
  coverUndatedHours: 30,
  /** no message 21:00–08:00 Vietnam time (a run inside this window stops with `quiet`) */
  quietFromHour: 21,
  quietToHour: 8,
  /** ExternalJobPost rows older than this are deleted (the post text is third-party content) */
  retentionDays: 30,
  /** a purged post's shell (source, key, signature — no content) stops it being stored and sent again; gone after this */
  shellDays: 180,
  /** a PAUSE nobody lifted becomes a withdrawal after this many days — the consent record then says what happened */
  pauseToWithdrawDays: 14,
} as const

/** kv_store key of the send mode. kv_store is UNLOGGED: after a crash the mode reads shadow until kv_keep puts the last
 *  written value back, within 5 minutes (scripts/kv-keep-ddl.mjs). */
export const JOB_DMS_MODE_KEY = 'job-dms:mode'
/**
 * eno.vn job listings the owner sends to EVERY job-messages teacher living in Vietnam, not only to those whose areas, job type,
 * age groups and pay fit (gates.ts fit, audience 'in-vietnam'). Owner, 2026-12-02, of La Mia Casa Montessori's preschool job:
 * "send to everyone". Nationality is never a criterion (Labour Code art 3(8); Decree 283/2026 art 10(1)). Every other rule
 * still holds: consent, STOP and pauses, quiet hours, one jobs message a day, unansweredMax, never the same job twice, and
 * the listing's own 14 days (run.ts loadJobs).
 */
export const JOB_DM_BROADCAST: Readonly<Record<string, { audience: 'in-vietnam'; title: string }>> = {
  // La Mia Casa Montessori, preschool English teacher, Gia Định (2026-12-02). Pinned to its TITLE: an edit that makes it another
  // job ends the broadcast (opus, commit gate) — it is then matched like any other listing.
  cmx5kf8qi00dv01mrj6fvsfs1: { audience: 'in-vietnam', title: 'Preschool English Teacher – La Mia Casa Montessori (Gia Dinh Ward, HCMC)' },
}
/** The broadcast audience of an eno.vn listing, while its title is still the one the owner chose to send. */
export const broadcastOf = (l: { id: string; title: string }): 'in-vietnam' | undefined => {
  const b = JOB_DM_BROADCAST[l.id]
  return b && b.title === l.title ? b.audience : undefined
}

export type JobDmsMode = 'shadow' | 'live'

export type JobSource = 'fb' | 'linkedin' | 'intake'
export const JOB_SOURCES: readonly JobSource[] = ['fb', 'linkedin', 'intake']

/** ExternalJobPost.status — new (not read yet) → ready | held | dropped; expired after its lifetime. */
export type JobPostStatus = 'new' | 'ready' | 'held' | 'dropped' | 'expired'
