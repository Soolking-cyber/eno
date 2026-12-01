/**
 * SEED THE AI SEATS' DEMO CONVERSATION — the thread the AI-app marketplace reviewers (OpenAI's ChatGPT plugins first) use to
 * test the chat and offer tools: list_conversations, get_conversation, send_message, make_offer and decline_offer.
 *
 *   node --env-file=.env scripts/seed-ai-review-thread.mjs            # dry run (read-only)
 *   node --env-file=.env scripts/seed-ai-review-thread.mjs --apply
 *
 * WHY (owner 2026-12-01, "Demo chat first"): a review seat never messages a real person (src/lib/review-seat-accounts.ts),
 * so until now every chat write from the reviewer's account answered `test_account` and the 2.0 plugin's chat could not be
 * tested. The MCP now lets a seat write to ANOTHER seat only (messaging-tools.ts seatWritesOnlyToSeats); this gives the
 * two AI seats one thread to do it in.
 *
 * WHAT IT WRITES — each row only when it is missing (idempotent by the listing's externalId and the thread), ONE transaction:
 *   · ONE listing on the SECOND AI seat's storefront (ai-review-2@eno.vn, the seller): a used desk, ACTIVE and UNVERIFIED,
 *     marked REVIEW_SEAT_HELD_NOTE. Active, because an offer needs an active listing (api/conversations/[id]/messages and
 *     /offer answer listing_unavailable otherwise). Unverified, so it is public NOWHERE: every public reader needs
 *     `verified AND active` (the measured list in seed-ai-review-listings.mjs), and every admin publish refuses a seat's
 *     row (review-seat-accounts.ts REVIEW_SEAT_HELD_NOTE). It shows in the admin's pending count: ⛔ never approve it.
 *     Its text says plainly that it is a demo between two test accounts. searchText stays empty.
 *   · ONE conversation about it, the FIRST AI seat (ai-review@eno.vn, the account OpenAI's reviewer signs in with) as the
 *     BUYER, with three messages: the buyer asks, the seller answers, and the seller makes a PENDING offer of 4.200.000 đ,
 *     so the reviewer can counter it (make_offer), decline it (decline_offer) or reply (send_message). Accepting stays in
 *     the app, which is the plugin's own negative test.
 *   · The thread's counters as insertMessage (src/lib/messages.ts) keeps them: lastMessageAt/-Text, and buyerUnread 2 (the
 *     seller's two messages since the buyer last wrote) → the reviewer's "unread messages" test finds it.
 * Nothing else: no account, no storefront, no auth user, no notification (rows written here send no email or push).
 *
 * ⚠️ RE-SEEDING AFTER A REVIEW: the reviewer's own messages stay in the thread. A run on a thread that already has messages
 * writes nothing; to start over, delete the conversation (it cascades its messages) and re-run.
 */
import { randomBytes } from 'node:crypto'
import { REVIEW_SEATS } from './review-seats.mjs'
import { invokedDirectly } from './seed-app-review-thread.mjs'

export const BUYER_EMAIL = REVIEW_SEATS.ai.email
export const SELLER_EMAIL = REVIEW_SEATS.ai2.email
/** review-seat-accounts.ts REVIEW_SEAT_HELD_NOTE (a .mjs cannot import the .ts; the test pins the two together). */
export const REVIEW_SEAT_HELD_NOTE = 'review-seat:held'

export const LISTING = Object.freeze({
  externalId: 'seed-ai-review-thread:desk',
  title: 'Wooden study desk, 120 cm (demo)',
  titleVi: 'Bàn học gỗ 120 cm (tin mẫu)',
  description:
    'Wooden study desk, 120 x 60 cm, used. Pick-up in An Khánh, Hồ Chí Minh City.\n\n' +
    'Demo listing between two of eno\'s test accounts, for app reviewers to try messages and offers. It is not for sale ' +
    'and the photo is illustrative.',
  descriptionVi:
    'Bàn học gỗ 120 x 60 cm, đã qua sử dụng. Nhận hàng tại An Khánh, TP. Hồ Chí Minh.\n\n' +
    'Tin mẫu giữa hai tài khoản thử nghiệm của eno, để người duyệt ứng dụng thử nhắn tin và trả giá. Bàn không bán và ' +
    'ảnh chỉ mang tính minh họa.',
  price: 4_500_000,
  categorySlug: 'furniture-appliances',
  listingType: 'sell',
  condition: 'used',
  city: 'Hồ Chí Minh',
  district: 'An Khánh',
  location: 'An Khánh',
  images: Object.freeze(['/listings/furniture-sofa.png']),
})

/** Oldest first. The last one is the seller's pending offer the reviewer answers. No contact details, no payment talk. */
export const MESSAGES = Object.freeze([
  Object.freeze({ from: 'buyer', body: 'Hi! Is the desk still available?' }),
  Object.freeze({ from: 'seller', body: 'Yes, it is. I can take a little off the asking price.' }),
  Object.freeze({ from: 'seller', body: 'My best price for the desk.', offerAmount: 4_200_000 }),
])

const newId = () => 'c' + randomBytes(12).toString('hex')

async function readState(c) {
  const refusals = []
  const buyer = (await c.query(`select id from "Profile" where lower(trim(email)) = $1`, [BUYER_EMAIL])).rows[0] ?? null
  if (!buyer) refusals.push(`No Profile for ${BUYER_EMAIL}: create the AI seat first (register-play-reviewer.mjs --for=ai).`)
  const seller = (await c.query(
    `select p.id as "profileId", s.id as "sellerId", s."trustScore"
       from "Profile" p join "Seller" s on s."ownerId" = p.id
      where lower(trim(p.email)) = $1`,
    [SELLER_EMAIL],
  )).rows
  if (seller.length !== 1) refusals.push(`${SELLER_EMAIL} must own exactly one storefront (found ${seller.length}): register-play-reviewer.mjs --for=ai2.`)
  const s = seller[0] ?? null
  const category = (await c.query(`select id from "Category" where slug = $1`, [LISTING.categorySlug])).rows[0] ?? null
  if (!category) refusals.push(`No Category with slug "${LISTING.categorySlug}".`)
  const listing = s
    ? (await c.query(`select id, status, verified from "Listing" where "sellerId" = $1 and "externalId" = $2`, [s.sellerId, LISTING.externalId])).rows[0] ?? null
    : null
  if (listing && (listing.verified || listing.status !== 'active')) {
    refusals.push(`The demo listing ${listing.id} is ${listing.verified ? 'VERIFIED (public!)' : listing.status}: fix it by hand (it must be active and unverified) before seeding.`)
  }
  const convo = listing && buyer
    ? (await c.query(`select id from "Conversation" where "listingId" = $1 and "buyerProfileId" = $2`, [listing.id, buyer.id])).rows[0] ?? null
    : null
  const messageCount = convo ? Number((await c.query(`select count(*)::int as n from "Message" where "conversationId" = $1`, [convo.id])).rows[0].n) : 0
  return { refusals, buyer, seller: s, category, listing, convo, messageCount }
}

async function write(st, c) {
  const listingId = st.listing?.id ?? newId()
  const convoId = st.convo?.id ?? newId()
  await c.query('begin')
  try {
    if (!st.listing) {
      // CREATE-ONLY, unpublished (verified false) and held by the seat rule — see the header. Defaults carry the rest
      // (VND, negotiable true, postedAt now, identityHold false, searchText '').
      await c.query(
        `insert into "Listing" (id, "externalId", title, "titleVi", description, "descriptionVi", price, condition,
                                "listingType", "categoryId", city, district, location, images,
                                "sellerId", "sellerTrustScore", verified, "verificationNotes", status, "updatedAt")
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, false, $17, 'active', now())`,
        [
          listingId, LISTING.externalId, LISTING.title, LISTING.titleVi, LISTING.description, LISTING.descriptionVi,
          LISTING.price, LISTING.condition, LISTING.listingType, st.category.id, LISTING.city, LISTING.district,
          LISTING.location, JSON.stringify(LISTING.images), st.seller.sellerId, st.seller.trustScore ?? 60, REVIEW_SEAT_HELD_NOTE,
        ],
      )
    }
    if (!st.convo) {
      await c.query(
        `insert into "Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId") values ($1, $2, $3, $4, $5)`,
        [convoId, listingId, st.buyer.id, st.seller.sellerId, st.seller.profileId],
      )
    }
    if (st.messageCount === 0) {
      for (let i = 0; i < MESSAGES.length; i++) {
        const m = MESSAGES[i]
        const offer = m.offerAmount !== undefined
        await c.query(
          `insert into "Message" (id, "conversationId", "senderProfileId", body, kind, "offerAmount", "offerStatus", "createdAt")
           values ($1, $2, $3, $4, $5, $6, $7, now() - make_interval(mins => $8::int))`,
          [newId(), convoId, m.from === 'buyer' ? st.buyer.id : st.seller.profileId, m.body, offer ? 'offer' : 'text',
            offer ? m.offerAmount : null, offer ? 'pending' : null, MESSAGES.length - i],
        )
      }
      const last = MESSAGES[MESSAGES.length - 1]
      const sellerRun = MESSAGES.length - 1 - MESSAGES.map((m) => m.from).lastIndexOf('buyer')
      await c.query(
        `update "Conversation" set "lastMessageAt" = now() - make_interval(mins => 1), "lastMessageText" = $2,
                "buyerUnread" = $3, "sellerUnread" = 0 where id = $1`,
        [convoId, last.body, sellerRun],
      )
    }
    await c.query('commit')
  } catch (e) {
    await c.query('rollback').catch(() => {})
    throw e
  }
  return { listingId, convoId }
}

async function main() {
  const extra = process.argv.slice(2).filter((a) => a !== '--apply')
  if (extra.length) {
    console.error(`unknown argument ${extra[0]} — usage: node --env-file=.env scripts/seed-ai-review-thread.mjs [--apply]`)
    process.exitCode = 1
    return
  }
  const apply = process.argv.includes('--apply')
  const DB = process.env.DIRECT_URL
  if (!DB) {
    console.error('Missing DIRECT_URL — run with node --env-file=.env')
    process.exitCode = 1
    return
  }
  const { Client } = await import('pg')
  const c = new Client({ connectionString: DB })
  await c.connect()
  try {
    // The dry run's reads run in a READ ONLY transaction that is rolled back: it cannot write, even through a bug.
    if (!apply) await c.query('begin transaction read only')
    let st
    try {
      st = await readState(c)
    } finally {
      if (!apply) await c.query('rollback')
    }
    console.log(`buyer  ${BUYER_EMAIL}: ${st.buyer?.id ?? 'MISSING'}`)
    console.log(`seller ${SELLER_EMAIL}: profile ${st.seller?.profileId ?? 'MISSING'}, storefront ${st.seller?.sellerId ?? 'MISSING'}`)
    console.log(`listing: ${st.listing ? `${st.listing.id} (exists, ${st.listing.status})` : `NEW "${LISTING.title}", ${LISTING.price} VND, active + unverified`}`)
    console.log(`thread : ${st.convo ? `${st.convo.id} (exists, ${st.messageCount} messages)` : 'NEW'}${st.messageCount ? '' : `, ${MESSAGES.length} messages, the last a pending offer of 4.200.000 đ from the seller`}`)
    if (st.refusals.length) {
      for (const r of st.refusals) console.error(`⛔ ${r}`)
      process.exitCode = 1
      return
    }
    if (!apply) {
      console.log('\nDRY RUN — nothing was written. Re-run with --apply to write.')
      return
    }
    const ids = await write(st, c)
    console.log(`\nDone. listing ${ids.listingId} · thread /messages/${ids.convoId} (sign in as ${BUYER_EMAIL})`)
  } catch (e) {
    console.error('FAILED:', e.message)
    process.exitCode = 1
  } finally {
    await c.end()
  }
}

if (invokedDirectly(import.meta.url)) await main()
