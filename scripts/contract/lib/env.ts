// The contract is made from the source with ONE fixed, public environment, whatever the shell holds: a developer's .env must
// neither change the JSON nor reach it. Every script here that loads application code re-runs itself through `cleanRun`.
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

export const ROOT = fileURLToPath(new URL('../../..', import.meta.url)).replace(/\/$/, '')
export const OUT = `${ROOT}/rust/contract`

/** Stand-ins, never real values: the contract needs to know that a value is set, not what it is. */
export const STAND_IN = { edge: 'contract-edge-secret', cron: 'contract-cron-secret', google: 'contract-google-key', other: 'contract-placeholder', password: 'contract-password-for-this-machine' } as const

export const PUBLIC_ENV: Readonly<Record<string, string>> = {
  NEXT_PUBLIC_ENO_EDITION: 'marketplace',
  NEXT_PUBLIC_APP_URL: 'https://eno.vn',
  NEXT_PUBLIC_SUPABASE_URL: 'https://sb.eno.vn',
  // Production sets a Google client id; the headers only depend on its being set.
  NEXT_PUBLIC_GOOGLE_CLIENT_ID: 'contract.apps.googleusercontent.com',
}

const MARK = 'ENO_CONTRACT_CLEAN'

/** The variables a child needs to start at all. Nothing else of the caller's environment is passed on. */
export function baseEnv(more: Record<string, string> = {}): NodeJS.ProcessEnv {
  const keep: Record<string, string> = {}
  for (const k of ['PATH', 'HOME', 'TMPDIR', 'LANG']) if (process.env[k]) keep[k] = process.env[k] as string
  return { ...keep, ...more } as NodeJS.ProcessEnv // Next's types demand a NODE_ENV; leaving it unset is the point
}

/** Re-runs the calling script with only PUBLIC_ENV; returns in that child, exits in the parent. */
export function cleanRun(script: string): void {
  if (process.env[MARK] === '1') return
  const r = spawnSync(process.execPath, ['--no-env-file', script, ...process.argv.slice(2)], {
    cwd: ROOT,
    stdio: 'inherit',
    env: baseEnv({ ...PUBLIC_ENV, TZ: 'UTC', [MARK]: '1' }),
  })
  process.exit(r.status ?? 1)
}
