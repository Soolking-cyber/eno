import { NextResponse } from 'next/server'
import { IS_SERVICES } from '@/lib/edition'
import { ADS_TXT } from '../ads.txt/route'

/**
 * /app-ads.txt — the sellers allowed to sell ads in eno's APPS (IAB Tech Lab app-ads.txt). Owner, 2026-11-30: "ios and
 * android apps next they should show ads too". AdMob reads it from the developer website named in the App Store and
 * Google Play listings (eno.vn) to verify the apps' ad inventory; the line is the same as /ads.txt — one publisher,
 * pub-8024177228787683, DIRECT. ⛔ eno.vn only, by route (as /ads.txt).
 */
export const dynamic = 'force-static'

export function GET() {
  if (IS_SERVICES) return new NextResponse('Not found\n', { status: 404, headers: { 'content-type': 'text/plain; charset=utf-8' } })
  return new NextResponse(ADS_TXT, {
    headers: { 'content-type': 'text/plain; charset=utf-8', 'cache-control': 'public, max-age=86400' },
  })
}
