import { DATA_LICENCE_URL } from '@/lib/data-licence'
import { IPHONE_PRICES_HOME, iphonePricesCsv, loadIphonePrices } from '@/lib/iphone-prices'

/**
 * /iphone-prices-vietnam.csv — the table on /buying-a-used-iphone-vietnam as a file, under the same licence as eno.vn's other data:
 * CC BY 4.0, credit eno.vn with a link (nofollow is fine), the terms in that page's cite box, #cite (src/lib/data-licence.ts).
 *
 * ⛔ THE SAME SNAPSHOT AS THE PAGE (src/lib/iphone-prices.ts loadIphonePrices): one hourly computation, every row stamped with it.
 * ⚠️ OUTSIDE `[lang]` ON PURPOSE, like /hcmc-rent-index.csv: a data file has no language, and src/proxy.ts never rewrites a dotted path.
 */
export const dynamic = 'force-dynamic'

const ORIGIN = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'

export async function GET() {
  const prices = await loadIphonePrices().catch(() => null)
  // ⚠️ 503 + no-store, never a header-only 200 a script would save as "the data" (the rent index CSV's rule).
  if (!prices?.rows.length) {
    return new Response('The iPhone prices could not be read just now. Please try again shortly.\n', {
      status: 503,
      headers: { 'Content-Type': 'text/plain; charset=utf-8', 'Cache-Control': 'no-store', 'Retry-After': '300' },
    })
  }
  return new Response(iphonePricesCsv(prices, ORIGIN), {
    headers: {
      'Content-Type': 'text/csv; charset=utf-8',
      'Content-Disposition': 'inline; filename="iphone-prices-vietnam.csv"',
      // no-cache: Cloudflare caches `.csv` by extension; the body comes from the hourly snapshot, so revalidating costs no query.
      'Cache-Control': 'no-cache',
      Link: `<${ORIGIN}${IPHONE_PRICES_HOME}#cite>; rel="describedby", <${DATA_LICENCE_URL}>; rel="license"`,
    },
  })
}
