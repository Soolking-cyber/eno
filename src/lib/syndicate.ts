import 'server-only'
import { formatMoneyFull } from './vnd'
import { priceUnitSuffix } from './price-unit'
import { db } from './db'
import { isSellerHiddenHere, isServicesDeskListing } from './edition-scope'
import { rateLimit } from './ratelimit'
import { EDITION } from './edition'

/**
 * Auto cross-post a newly-published listing to the platform's own social channels.
 * Each channel is OPTIONAL and env-gated — a channel with no credentials is simply
 * skipped, so this is dormant until you configure it. Every channel is best-effort
 * and isolated: one failing never blocks another or the request (call via after()).
 *
 * Channels implemented (no paid API / no app review needed):
 *   - Telegram channel  → TELEGRAM_BOT_TOKEN + TELEGRAM_CHAT_ID
 *   - Facebook Page     → FB_PAGE_ID + FB_PAGE_TOKEN
 * Instagram / X / Zalo need a developer app + approvals (Instagram) or paid tier (X)
 * or an Official Account (Zalo); add posters here once those credentials exist.
 */

export type SyndicationInput = {
  id: string
  title: string
  price: number
  currency: string
  /** Listing.listingType — a job's line is its SALARY ("Lương: … / tháng", "Lương: thỏa thuận"). */
  listingType?: string | null
  /** Listing.priceUnit — the period a job's salary is quoted per. */
  priceUnit?: string | null
  location: string
  district: string | null
  image: string | null
  categoryName: string
}

const APP_URL = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'

function listingUrl(id: string) {
  return `${APP_URL}/listings/${id}`
}

const VI_UNIT: Record<string, string> = { month: 'tháng', hour: 'giờ', week: 'tuần', day: 'ngày' }

/**
 * The money line of a caption. 'vi' money format: these channels broadcast to the Vietnamese-market
 * audience, where "12.000.000 đ" is the trusted native convention.
 * ⛔ A JOB'S LINE IS A SALARY (taxonomy.ts paysSalary). Its stored price is salaryM × 1,000,000 per
 * month, and 0 when the pay is agreed with the candidate — so the sale format posted a negotiable job
 * as "0 đ" and a paid one as "45.000.000 đ" with no period, which reads as a price tag on a job.
 */
export function priceLine(l: Pick<SyndicationInput, 'price' | 'currency' | 'listingType' | 'priceUnit'>): string {
  // ⚠️ A RENT CARRIES ITS PERIOD (A5, 2026-10-04): human rentals are now stamped per hour, day or week
  // as well as per month, and "150.000 đ" for a scooter by the day reads as a sale price. No unit
  // stored (a bare 'VND') → no period claimed.
  // The same for an HOURLY SERVICE (services › Pricing, 2026-10-14): "Dắt chó đi dạo — 150.000 đ" reads as a flat
  // fee when the stored unit says "/ giờ".
  if (l.listingType === 'rent' || l.listingType === 'service' || l.listingType === 'wanted') {
    const unit = priceUnitSuffix(l.priceUnit)
    const money = formatMoneyFull(l.price, l.currency, 'vi')
    return unit ? `${money} / ${VI_UNIT[unit] ?? unit}` : money
  }
  if (l.listingType !== 'job') return formatMoneyFull(l.price, l.currency, 'vi')
  if (!(l.price > 0)) return 'Lương: thỏa thuận'
  const unit = priceUnitSuffix(l.priceUnit) ?? 'month'
  return `Lương: ${formatMoneyFull(l.price, l.currency, 'vi')} / ${VI_UNIT[unit] ?? unit}`
}

function caption(l: SyndicationInput): string {
  const where = l.district || l.location
  return [
    l.title,
    `${priceLine(l)}${where ? ` · ${where}` : ''}`,
    listingUrl(l.id),
  ].join('\n')
}

async function postTelegram(l: SyndicationInput, text: string) {
  const token = process.env.TELEGRAM_BOT_TOKEN
  const chat = process.env.TELEGRAM_CHAT_ID
  if (!token || !chat) return
  const api = `https://api.telegram.org/bot${token}`
  const res = l.image
    ? await fetch(`${api}/sendPhoto`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ chat_id: chat, photo: l.image, caption: text }),
      })
    : await fetch(`${api}/sendMessage`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ chat_id: chat, text }),
      })
  if (!res.ok) throw new Error(`telegram ${res.status}: ${await res.text()}`)
}

/** False when the Page is not configured: nothing was posted. */
async function postFacebookPage(l: SyndicationInput, text: string): Promise<boolean> {
  const pageId = process.env.FB_PAGE_ID
  const token = process.env.FB_PAGE_TOKEN
  if (!pageId || !token) return false
  const base = `https://graph.facebook.com/v21.0/${pageId}`
  // A photo post with a caption gets the most reach; without an image, post a link.
  const body = l.image
    ? new URLSearchParams({ url: l.image, caption: text, access_token: token })
    : new URLSearchParams({ message: text, link: listingUrl(l.id), access_token: token })
  const res = await fetch(`${base}/${l.image ? 'photos' : 'feed'}`, { method: 'POST', body })
  if (!res.ok) throw new Error(`facebook ${res.status}: ${await res.text()}`)
  return true
}

/**
 * ⛔ RECORD THE PUBLISH-TIME POST IN `social_posts` TOO — REVIEWER-CAUGHT DUPLICATE, AND IT WOULD
 * HAVE HIT THE ONLY LIVE CHANNEL.
 *
 * This function and the daily job (src/lib/social/daily.ts) both post to the same Facebook Page,
 * and until now only the daily job wrote to `social_posts`. The daily selector orders NEWEST FIRST,
 * so the worst case was also the common one: a seller publishes at 20:00 and the listing goes out
 * once here, then the 02:00 run picks that very listing — newest, and unclaimed as far as the table
 * knows — and posts it to the same Page a second time. Two identical posts overnight is what a bot
 * looks like to both a reader and to Facebook.
 *
 * ⚠️ BEST-EFFORT AND NON-BLOCKING. A failure to record must never fail a publish: the listing is
 * already live and the post already went out. The cost of a missed record is one duplicate, which
 * is the situation this fixes rather than a new one it creates.
 */
async function claimForDaily(listingId: string, channel: string): Promise<void> {
  try {
    await db.$executeRaw`
      insert into social_posts (listing_id, channel, status)
      values (${listingId}, ${channel}, 'posted')
      on conflict (listing_id, channel) do nothing
    `
  } catch (e) {
    console.error('[syndicate:claim]', e)
  }
}

// ⛔ NOT EXPORTED: every caller goes through syndicateListingIfPublic, so a future path (a republish,
// an approve-after-hold) cannot reopen audit finding #22 by calling the ungated poster directly.
async function syndicateListing(l: SyndicationInput): Promise<void> {
  const text = caption(l)
  const channels: [string, () => Promise<boolean | void>][] = [
    ['telegram', () => postTelegram(l, text)],
    ['facebook', () => postFacebookPage(l, text)],
  ]
  await Promise.all(
    channels.map(async ([name, fn]) => {
      try {
        const posted = await fn()
        // ⚠️ Only `facebook` is shared with the daily job — Telegram is not one of its channels, so
        // recording it would put rows in the table for a channel that never reads them.
        if (name === 'facebook' && posted) await claimForDaily(l.id, 'facebook')
      } catch (e) {
        console.error(`[syndicate:${name}]`, e)
      }
    }),
  )
}

/**
 * Posts per day across both channels. A partner-API loop or a bulk seller can create hundreds of
 * listings; broadcasting each from eno's Page would be spam (and a quick way to get the Page limited).
 */
export const SYNDICATION_DAILY_CAP = 40

/**
 * Syndicate a listing ONLY if it is public, here, now — the check the publish-time path never made.
 *
 * ⛔ IT POSTED EVERY CREATED LISTING, UNSCOPED (audit finding #22). The daily poster reads through
 * scopedListingWhere; this path did not, so a seller eno.vn deliberately hides (not allow-listed, or
 * the services desk) still had each listing broadcast from eno's own Page and Telegram, linking to a
 * PDP the edition will not serve. The Page and channel belong to the licensed eno.vn brand, so the
 * desk exclusion applies whichever edition created the listing.
 * ⚠️ RE-READ AFTER MODERATION. Called once the AI-moderation and image-provenance checks have settled
 * (createListingCore), so a listing they held seconds after creation is not broadcast.
 * Fails CLOSED: any doubt (row gone, desk check errors) means no post.
 */
export async function syndicateListingIfPublic(l: SyndicationInput): Promise<void> {
  try {
    const row = await db.listing.findUnique({ where: { id: l.id }, select: { verified: true, status: true, sellerId: true } })
    if (!row || !row.verified || row.status !== 'active') return
    if (await isSellerHiddenHere(row.sellerId)) return
    if (await isServicesDeskListing({ sellerId: row.sellerId })) return
    // Keyed by DESTINATION: the cap protects a Page/channel from spam, so two builds posting to the
    // SAME Page share one allowance, and builds with their own channels get their own. (Both editions
    // share one database and limiter; keying by edition would double a shared Page's quota, and one
    // global key would let one site starve the other's separate Page.)
    const day = new Date().toISOString().slice(0, 10)
    const dest = process.env.FB_PAGE_ID || process.env.TELEGRAM_CHAT_ID || EDITION
    const quota = await rateLimit('syndicate', `${dest}:${day}`, SYNDICATION_DAILY_CAP, '1 d', { strict: true })
    if (!quota.success) return
  } catch (e) {
    console.error('[syndicate:gate] not posting', l.id, e)
    return
  }
  await syndicateListing(l)
}

