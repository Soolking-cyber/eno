import { after } from 'next/server'
import { z } from 'zod'
import { route } from '@/lib/api/handler'
import { neverStored } from '@/lib/api/internal-caller'
import { db } from '@/lib/db'
import { tellFirstLead } from '@/lib/first-lead'
import { followUps } from '@/lib/message-follow-up'
import { isRemovedStatus } from '@/lib/listing-removed'
import { recordFixedPriceOfferAttempt } from '@/lib/offer-guard'
import { kv } from '@/lib/ratelimit'
import { offerlessType } from '@/lib/taxonomy'
import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { isQuietGap } from '@/lib/teachers/notify'

export const dynamic = 'force-dynamic'

const BODY_CAP = 4 * 1024
/** Only what was just saved: an old message rings nobody. */
const FRESH_MS = 5 * 60_000
const ONCE_SEC = 3600
const isFresh = (at: Date) => Date.now() - at.getTime() < FRESH_MS

const rowId = z.string().regex(/^[\w-]{1,64}$/)

const chatRequest = z.union([
  /** A person's message is saved. `before`: the time of the thread's last message until then. */
  z.strictObject({ sent: rowId, before: z.iso.datetime() }),
  /** A person's thread is made, with its first message if there was one. */
  z.strictObject({ began: rowId }),
  /** An offer on a fixed price was refused in this thread. */
  z.strictObject({ fixedPriceOfferBy: z.uuid(), in: rowId }),
])

/**
 * What the Rust service hands over when it takes a message in or begins a thread: the keys of the other transports and the trust score stay here. It names the
 * message, and who gets what is read from the row. Called once, after the commit; a second call for the same row does nothing.
 */
export const POST = neverStored(route(
  { auth: 'internal', body: chatRequest, maxBodyBytes: BODY_CAP },
  async ({ body }) => {
    if ('fixedPriceOfferBy' in body) {
      const thread = await db.conversation.findUnique({
        where: { id: body.in },
        select: { buyerProfileId: true, listing: { select: { negotiable: true, listingType: true, status: true } } },
      })
      const listing = thread?.buyerProfileId === body.fixedPriceOfferBy ? thread.listing : null
      if (listing && !listing.negotiable && !offerlessType(listing.listingType) && !isRemovedStatus(listing.status)) {
        await recordFixedPriceOfferAttempt(body.fixedPriceOfferBy)
      }
      return { ok: true }
    }
    if ('began' in body) {
      const thread = await db.conversation.findUnique({
        where: { id: body.began },
        select: { createdAt: true, sellerProfileId: true, listing: { select: { id: true, title: true, listingType: true } } },
      })
      const { listing, sellerProfileId } = thread ?? {}
      const tells = thread && listing && sellerProfileId && listing.listingType !== TEACHER_LISTING_TYPE && isFresh(thread.createdAt)
      if (!tells || !(await kv.set(`thread-begun:${body.began}`, 1, { nx: true, ex: ONCE_SEC }))) return { ok: true }
      after(() => tellFirstLead({ conversationId: body.began, listingId: listing.id, listingTitle: listing.title, sellerProfileId }))
      return { ok: true }
    }
    const message = await db.message.findUnique({
      where: { id: body.sent },
      select: {
        body: true, kind: true, createdAt: true, senderProfileId: true,
        conversation: { select: { id: true, buyerProfileId: true, sellerProfileId: true, listing: { select: { id: true, listingType: true, status: true } } } },
      },
    })
    const fresh = message && (message.kind === 'text' || message.kind === 'offer') && isFresh(message.createdAt)
    if (!fresh || !(await kv.set(`message-sent:${body.sent}`, 1, { nx: true, ex: ONCE_SEC }))) return { ok: true }
    const { id: conversationId, buyerProfileId, sellerProfileId, listing } = message.conversation
    const fromBuyer = message.senderProfileId === buyerProfileId
    const rings = fromBuyer && listing?.listingType === TEACHER_LISTING_TYPE && listing.status === 'active' && isQuietGap(body.before)
    const ring = rings && sellerProfileId ? { teacherProfileId: sellerProfileId, listingId: listing.id } : null
    for (const work of followUps({ conversationId, fromBuyer, text: message.body, ring })) after(work)
    return { ok: true }
  },
))
