// ── MRZ, on a neutral import path ───────────────────────────────────────────────────────────────
//
// Identity/KYC code imports MRZ parsing from HERE, never from `@/lib/visa/mrz` directly.
//
// ⚠️ THIS DOES **NOT** REMOVE `lib/visa` FROM eno.vn'S MODULE GRAPH, AND AN EARLIER VERSION OF THIS
// COMMENT CLAIMED IT DID. codex and agy both called that out and they are right: a re-export is a
// compile-time alias, so the visa module is still bundled, still in stack traces, still in
// sourcemaps. If the licensing concern is real, this file does not answer it — only MOVING the
// source here (and having the visa modules re-export from it) does, which is a follow-up.
//
// What this file DOES buy, honestly stated:
//   ONE import path for compliance code, so the eventual move is a one-line change here rather
//      than a sweep across every KYC call site.
//
// ⚠️ THIS RE-EXPORTS RATHER THAN COPIES, ON PURPOSE. A second implementation of ICAO 9303 check
// digits is the exact shape of bug this repo has already paid for once — three copies of the
// ranking formula drifting apart in silence. One implementation, one behaviour.
//
// The clean end state is the reverse: move the source HERE and have the visa modules re-export from
// it. That is a follow-up.

export { parsePassportMrz, type PassportMrzResult } from '@/lib/visa/mrz'
