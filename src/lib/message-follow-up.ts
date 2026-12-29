import { logError } from '@/lib/log'
import { maybeSendPartnerWelcome } from '@/lib/partner-welcome'
import { notifyTeacherOfSchoolMessage } from '@/lib/teachers/notify'
import { sendWhatsAppText } from '@/lib/whatsapp'
import { whatsappRecipientFor } from '@/lib/whatsapp-bridge'

export type SentMessage = {
  conversationId: string
  fromBuyer: boolean
  text: string
  /** The teacher to ring: only the live profile of a thread that had gone quiet. */
  ring: { teacherProfileId: string; listingId: string } | null
}

/**
 * What happens after a message is saved, each to run once and after the answer: nothing here delays or takes back a send. Used by the send
 * route, and by /api/internal/chat for the messages the Rust service saves.
 */
export function followUps({ conversationId, fromBuyer, text, ring }: SentMessage): (() => Promise<unknown>)[] {
  const work: (() => Promise<unknown>)[] = []
  // A customer's message to a partner shop that has been quiet: the shop's welcome, which asks for their phone
  // (src/lib/partner-welcome.ts decides; it never throws).
  if (fromBuyer) work.push(() => maybeSendPartnerWelcome(conversationId))

  // A message into a teacher thread that had gone quiet rings the teacher — a fresh cover request in an old chat must
  // not wait for them to open the app (src/lib/teachers/notify.ts). Any sender since the DM ladder (2026-10-13): the
  // alert no longer says "a school or company", so the account type is not re-read.
  if (ring) work.push(() => notifyTeacherOfSchoolMessage({ ...ring, conversationId }))

  /**
   * ⛔ THE OTHER HALF OF THE WHATSAPP BRIDGE — a support reply goes back out over WhatsApp.
   * Owner: *"backwards user should receive messages from our admin in app messages"*.
   *
   * ⚠️ ONLY THE SUPPORT SIDE IS RELAYED. A buyer's messages came FROM that person — echoing
   * them back would send someone their own words.
   * ⚠️ AND ONLY WHEN THEY OPENED THE CHANNEL. `whatsappRecipientFor` answers from the inbound
   * table, never from `Profile.phone`: a phone on a profile is not permission for a business
   * account to message someone, and unsolicited sends are what get a WhatsApp sender banned.
   * ⚠️ AFTER THE ANSWER, SO GRAPH LATENCY NEVER DELAYS THE SEND. The message is already committed;
   * the relay is a best-effort second transport, and a WhatsApp outage must not 500 a reply that
   * is safely in the thread. A failure — including the 24-hour-window rejection, which no retry
   * can fix — is logged rather than surfaced, because the in-app message stands either way.
   */
  if (!fromBuyer && text) {
    work.push(async () => {
      try {
        const to = await whatsappRecipientFor(conversationId)
        if (!to) return
        const sent = await sendWhatsAppText(to, text)
        if (!sent.ok) {
          logError(new Error(`whatsapp relay failed: ${sent.error}${sent.outsideWindow ? ' (24h window closed)' : ''}`),
            { op: 'whatsapp.relayOut' })
        }
      } catch (e) { logError(e, { op: 'whatsapp.relayOut' }) }
    })
  }
  return work
}
