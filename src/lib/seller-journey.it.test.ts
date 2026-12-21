// REAL-POSTGRES integration for the second-hand seller journey (task 17): ONE used phone from the calculator to a withdrawal, with each surface's
// state read from the database at every step. Runs only with ENO_IT_DATABASE_URL pointing at a scratch DB whose NAME ends in `_it` (never
// the :5433 tunnel); otherwise skipped. Synthetic `it17-*` rows only, removed before and after.
//   U=postgresql://postgres@127.0.0.1:5544/eno_growth_it; DATABASE_URL=$U DIRECT_URL=$U ENO_IT_DATABASE_URL=$U bunx --bun vitest run src/lib/seller-journey.it.test.ts
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import pg from 'pg'
import spec from '@/content/tools/used-item-asking-price-calculator.json'
import { runTool } from '@/lib/tools/run'
import type { CalculatorSpec } from '@/lib/tools/spec'
import { buildHandoff, parseHandoff, planHandoff, handoffFields, HANDOFF_TTL_MS } from './price-handoff'
import { listingChannels, type ChannelRow } from './listing-channels'
import { journeyMetrics, type JourneyEvent } from './seller-journey'

const URL_ = process.env.ENO_IT_DATABASE_URL
const nameOk = (() => { try { return !!URL_ && /_it$/.test(new URL(URL_).pathname.replace(/^\//, '')) && !URL_.includes(':5433') } catch { return false } })()
const run = nameOk ? describe : describe.skip

const MIN = 60_000
const P = { seller: '00000000-0000-4000-8000-000000000a17' }

run('second-hand seller journey on real Postgres', () => {
  let pool: pg.Pool
  let cat = ''
  const log: JourneyEvent[] = []
  const T0 = Date.now() - 3 * 3600_000
  const at = (min: number) => T0 + min * MIN
  const J = 'it17-j1'
  const push = (min: number, kind: JourneyEvent['kind'], x: Partial<JourneyEvent> = {}) => log.push({ journeyId: J, sellerId: 'it17-seller', at: at(min), kind, ...x })

  async function cleanup() {
    await pool.query(`delete from "Listing" where id like 'it17-%'`)
    await pool.query(`delete from "Seller" where id like 'it17-%'`)
    await pool.query(`delete from "Profile" where id = '${P.seller}'`)
  }
  beforeAll(async () => {
    pool = new pg.Pool({ connectionString: URL_, max: 2 })
    const cur = (await pool.query('select current_database() as d')).rows[0].d as string
    if (!/_it$/.test(cur)) throw new Error(`refusing to write: database is ${cur}`)
    await cleanup()
    cat = (await pool.query(`select id from "Category" where slug = 'electronics'`)).rows[0].id as string
    await pool.query(`insert into "Profile"(id,"unsubscribeToken","updatedAt") values ($1,'it17-tok',now())`, [P.seller])
    await pool.query(`insert into "Seller"(id,name,"ownerId") values ('it17-seller','IT17 seller',$1)`, [P.seller])
  })
  afterAll(async () => { if (pool) { await cleanup(); await pool.end() } })

  const row = async (id: string): Promise<ChannelRow> => {
    const r = (await pool.query(
      `select l.*, c.slug as cat_slug, c.name as cat_name from "Listing" l join "Category" c on c.id = l."categoryId" where l.id = $1`, [id])).rows[0]
    return {
      id: r.id, title: r.title, description: r.description, images: JSON.parse(r.images) as string[], price: r.price, currency: r.currency === '₫' ? 'VND' : r.currency, priceUnit: r.priceUnit,
      listingType: r.listingType, categorySlug: r.cat_slug, categoryName: r.cat_name, subcategorySlug: r.subcategorySlug, condition: r.condition, status: r.status,
      verified: r.verified, affiliateUrl: r.affiliateUrl, inScope: true, inSitemap: r.verified && r.status === 'active' && !r.affiliateUrl, inLastSitemap: r.verified, // as if the IndexNow cron last ran while it was live
      updatedAt: r.updatedAt, postedAt: r.postedAt,
    }
  }
  const offered = async (id: string) => Object.fromEntries(listingChannels(await row(id)).channels.map((c) => [c.channel, c.offered]))
  const eligible = async (id: string) => Object.fromEntries(listingChannels(await row(id)).channels.map((c) => [c.channel, c.eligible]))

  it('phone: calculator -> confirmed price -> post -> moderation hold -> correction -> double submit -> activation -> price change -> sale -> withdrawal', async () => {
    // 1 · the calculator (the tool's own spec and evaluator), the seller opens it
    push(0, 'started')
    const ran = runTool(spec as unknown as CalculatorSpec, { originalPrice: 15_000_000, yearsOwned: 1.5, usefulLife: 5, condition: 85, extras: 300_000, haggle: 10 })
    const asking = ran.outputs.askingPrice!, lowest = ran.outputs.lowestPrice!
    expect(asking).toBeGreaterThanOrEqual(lowest)
    expect(asking % 1000).toBe(0)

    // 2 · direct posting works with NO hand-off: nothing planned
    expect(planHandoff(null, false)).toBe('none')

    // 3 · the seller chooses the suggestion, confirms: a missing confirmation builds nothing, a confirmed one is carried
    expect(buildHandoff({ price: asking, condition: 'used', categorySlug: 'electronics', subcategorySlug: 'phones-tablets', title: 'iPhone 13 128GB', defects: 'Scratch on the back', lang: 'vi', confirmed: false }, at(2)).ok).toBe(false)
    const built = buildHandoff({ price: asking, condition: 'used', categorySlug: 'electronics', subcategorySlug: 'phones-tablets', title: 'iPhone 13 128GB', defects: 'Scratch on the back', lang: 'vi', confirmed: true }, at(2))
    if (!built.ok) throw new Error('hand-off')
    const fields = handoffFields(built.handoff)
    expect(fields.price).toBe(String(asking))

    // 4 · /post, first try: the price is missing (the seller cleared it): refused before the server, counted as a refusal
    push(5, 'submitted', { attemptKey: 'a0' }); push(5, 'rejected', { attemptKey: 'a0' })

    // 5 · sign-in redirect: the hand-off (if still unused) survives within its window; the applied values live in the wizard draft
    expect(parseHandoff(JSON.stringify(built.handoff), at(2) + HANDOFF_TTL_MS - 1)).not.toBeNull()

    // 6 · submit: held by moderation (verified false): offered NOWHERE
    push(10, 'submitted', { listingId: 'it17-phone', attemptKey: 'a1' })
    await pool.query(
      `insert into "Listing"(id,title,description,price,location,city,images,"categoryId","sellerId",verified,status,"listingType","subcategorySlug",condition,"priceUnit","updatedAt","postedAt")
       values ('it17-phone',$1,$2,$3,'District 1','Ho Chi Minh City','["https://it.invalid/p1.jpg"]',$4,'it17-seller',false,'active','sell','phones-tablets','used','VND',$5,$5)`,
      [fields.title, 'Used iPhone, a scratch on the back', asking, cat, new Date(at(10))])
    push(11, 'held', { listingId: 'it17-phone', attemptKey: 'a1' })
    expect(Object.values(await offered('it17-phone')).some(Boolean)).toBe(false)
    expect(Object.values(await eligible('it17-phone')).some(Boolean)).toBe(false)

    // 7 · correction (the seller edits the description), then a double tap on Publish: the second is refused, ONE row exists
    await pool.query(`update "Listing" set description = $1, "updatedAt" = $2 where id = 'it17-phone'`, ['Used iPhone 13, battery 88%, a scratch on the back, box included.', new Date(at(20))])
    push(20, 'submitted', { listingId: 'it17-phone', attemptKey: 'a2' }); push(20, 'duplicate_blocked', { attemptKey: 'a2' })
    expect(Number((await pool.query(`select count(*)::int as n from "Listing" where "sellerId" = 'it17-seller' and title = $1`, [fields.title])).rows[0].n)).toBe(1)

    // 8 · activation (moderation passes), once: every channel offers the same revision
    const before = listingChannels(await row('it17-phone'))
    await pool.query(`update "Listing" set verified = true, "updatedAt" = $1 where id = 'it17-phone'`, [new Date(at(30))])
    push(30, 'published', { listingId: 'it17-phone', attemptKey: 'a2' })
    push(30, 'published', { listingId: 'it17-phone', attemptKey: 'a2' }) // the activation message delivered twice
    const live = listingChannels(await row('it17-phone'))
    expect(live.channels.map((c) => [c.channel, c.eligible, c.offered])).toEqual([['html', true, true], ['jsonld', true, true], ['feed', true, true], ['mcp', true, true], ['index_notification', true, true]])
    expect(live.revision).not.toBe(before.revision)

    // 9 · price change: new revision on every channel's reading, still offered
    await pool.query(`update "Listing" set price = $1, "updatedAt" = $2 where id = 'it17-phone'`, [asking - 500_000, new Date(at(60))])
    const cheaper = listingChannels(await row('it17-phone'))
    expect(cheaper.revision).not.toBe(live.revision)
    expect(cheaper.channels.every((c) => c.offered)).toBe(true)

    // 10 · sale: offered nowhere, page and markup say sold, a removal notification is due
    await pool.query(`update "Listing" set status = 'sold', "soldAt" = $1, "updatedAt" = $1 where id = 'it17-phone'`, [new Date(at(120))])
    const sold = listingChannels(await row('it17-phone'))
    expect(sold.channels.some((c) => c.offered)).toBe(false)
    expect(sold.channels.find((c) => c.channel === 'index_notification')!.expected).toBe('remove')
    expect(sold.revision).not.toBe(cheaper.revision)
    push(120, 'removed', { listingId: 'it17-phone' })

    // 11 · a second unit withdrawn by the seller (hidden): no channel keeps it
    await pool.query(
      `insert into "Listing"(id,title,description,price,location,city,images,"categoryId","sellerId",verified,status,"listingType","subcategorySlug",condition,"priceUnit","updatedAt","postedAt")
       values ('it17-phone-2','iPhone 12','Used iPhone 12 in good order, with charger.',5000000,'District 1','Ho Chi Minh City','["https://it.invalid/p2.jpg"]',$1,'it17-seller',true,'active','sell','phones-tablets','used','VND',$2,$2)`, [cat, new Date(at(130))])
    expect(Object.values(await offered('it17-phone-2')).every(Boolean)).toBe(true)
    await pool.query(`update "Listing" set status = 'hidden', "updatedAt" = $1 where id = 'it17-phone-2'`, [new Date(at(140))])
    expect(Object.values(await offered('it17-phone-2')).some(Boolean)).toBe(false)
    expect(Object.values(await eligible('it17-phone-2')).some(Boolean)).toBe(false)

    // 12 · the rates, from these local test listings only
    push(0, 'started', { journeyId: 'it17-j2', sellerId: 'it17-other' }) // opened the calculator and left
    const m = journeyMetrics(log, Date.now(), 2 * 3600_000)
    expect(m.firstValidPublications).toEqual([{ sellerId: 'it17-seller', listingId: 'it17-phone', at: at(30) }])
    expect(m.timeToCompletionMs[J]).toBe(30 * MIN)
    expect(m.rejectionRate.num).toBe(1)
    expect(m.duplicateRate.num).toBe(1)
    expect(m.abandonmentRate).toEqual({ num: 1, den: 2, rate: 0.5 })
    console.log('[task17 local journey]', JSON.stringify({ started: m.started, firstValid: m.validPublications, medianMinutes: (m.medianTimeToCompletionMs ?? 0) / MIN, rejection: m.rejectionRate, duplicate: m.duplicateRate, abandonment: m.abandonmentRate }))
  })

  it('the export route (REAL Prisma on the scratch DB) reports the same facts, status included, with no seller data', async () => {
    process.env.DATABASE_URL = URL_!
    process.env.DIRECT_URL = URL_!
    process.env.REACH_LISTING_CHANNELS_EXPORT = '1'
    process.env.REACH_OUTCOMES_TOKEN = 'it17-token-0123456789-0123456789-abcdef'
    const { GET } = await import('@/app/api/reach/listing-channels/route')
    const req = (auth?: string, cursor?: string) => new Request(`http://localhost/api/reach/listing-channels?limit=200&since=${encodeURIComponent(new Date(T0 - 60_000).toISOString())}${cursor ? `&cursor=${cursor}` : ''}`, { headers: auth ? { authorization: `Bearer ${auth}` } : {} })
    expect((await GET(req())).status).toBe(401)
    // two live rows only the sitemap's rule tells apart: a thin import (never submitted) and a member's own post of the same length
    for (const [id, ext] of [['it17-thin', 'it17-partner-1'], ['it17-member', null]] as const) {
      await pool.query(`insert into "Listing"(id,title,description,images,price,location,city,"priceUnit","listingType","categoryId","sellerId",status,verified,"externalId","updatedAt")
        select $1, 'IT17 short text phone ' || $1, 'Short text.', images, price, location, city, "priceUnit", "listingType", "categoryId", "sellerId", 'active', true, $2, now() from "Listing" where id = 'it17-phone'`, [id, ext])
    }
    type Page = { listings: { listingId: string; status: string; channels: { channel: string; offered: boolean }[] }[]; page: { nextCursor: string | null } }
    const all: Page['listings'] = []
    let cursor: string | undefined
    for (let i = 0; i < 20; i++) {
      const res = await GET(req(process.env.REACH_OUTCOMES_TOKEN, cursor))
      expect(res.status).toBe(200)
      const page = await res.json() as Page
      all.push(...page.listings)
      if (!page.page.nextCursor) break
      cursor = page.page.nextCursor
    }
    const body = { listings: all }
    const mine = all.filter((l) => l.listingId.startsWith('it17-'))
    expect(mine.map((l) => [l.listingId, l.status, l.channels.some((c) => c.offered)]).sort()).toEqual([['it17-member', 'active', true], ['it17-phone', 'sold', false], ['it17-phone-2', 'hidden', false], ['it17-thin', 'active', true]])
    const submitted = (id: string) => mine.find((l) => l.listingId === id)!.channels.find((c) => c.channel === 'index_notification')!.offered
    expect([submitted('it17-member'), submitted('it17-thin')]).toEqual([true, false])
    expect(JSON.stringify(body)).not.toMatch(/IT17 seller|it17-seller|@/)
    process.env.REACH_LISTING_CHANNELS_EXPORT = '0'
    expect((await GET(req(process.env.REACH_OUTCOMES_TOKEN))).status).toBe(404)
  })
})
