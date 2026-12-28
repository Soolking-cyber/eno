import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { isKeepReply, isStopReply, mayBeOptOut } from './replies'

/** The Rust server reads replies too (rust/crates/eno-base/src/teachers_job_dms_replies.rs): both are held to these answers. */
it('reads every recorded reply as the Rust server does', () => {
  const { cases } = JSON.parse(readFileSync('rust/contract/job-reply-cases.json', 'utf8')) as { cases: [string, string][] }
  for (const [text, read] of cases) expect(`${+isStopReply(text)}${+isKeepReply(text)}${+mayBeOptOut(text)}`, text).toBe(read)
  expect(cases.length).toBeGreaterThan(500)
})
