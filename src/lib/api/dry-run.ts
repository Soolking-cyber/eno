import { ApiError } from '@/lib/api/api-error'

const DRY_NAME = /^dry([_-]?run)?$/i

/**
 * ⛔ THE ONE READER OF A SCHEDULED JOB'S DRY-RUN PARAMETER (route() calls it for every `auth: 'cron'` route, so a new job
 * cannot spell it its own way). `dry` and `dryRun` (any case, `_` or `-` between) with 1 / true / yes is a dry run; with
 * 0 / false / no, or absent, a real one. Anything else — another value, another name with "dry" in it, or a dry run asked of a job
 * that has none — is a 400 and NOTHING RUNS: somebody who typed "dry" never gets a real run.
 */
export function readDryRun(url: string, supported: boolean): boolean {
  let dry = false
  for (const [name, raw] of new URL(url).searchParams) {
    if (!/dry/i.test(name)) continue
    const value = raw.trim()
    if (DRY_NAME.test(name) && /^(0|false|no)$/i.test(value)) continue
    if (!supported || !DRY_NAME.test(name) || !/^(1|true|yes)$/i.test(value)) throw new ApiError('bad_request', 400)
    dry = true
  }
  return dry
}
