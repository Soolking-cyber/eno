/**
 * WHICH SUPPORT THREADS THE DESK LISTS (owner, 2026-12-24: "only support tickets that matter with text").
 * "Message support" opens a thread on the TAP, before a word is typed (support-thread.ts), so most rows were empty.
 *   inbox: the customer wrote to us (a message they removed later still counts), and there is something to read or an unread mark.
 *   sent:  we wrote, they have not. It moves to the inbox by itself when they answer.
 * An empty thread is in neither, and still opens by its link.
 * ⚠️ RAW SQL because Prisma cannot compare a message's sender with its own conversation's buyer in a `where`.
 */
export const DESK_LIST_MAX = 300

export type DeskList = 'inbox' | 'sent'
type RawDb = { $queryRaw: <T>(q: TemplateStringsArray, ...v: unknown[]) => PromiseLike<T> }

export async function deskThreadIds(db: RawDb, sellerId: string, list: DeskList): Promise<string[]> {
  const wrote = list === 'inbox'
  const rows = await db.$queryRaw<{ id: string }[]>`
    select c.id from "Conversation" c
    where c."sellerId" = ${sellerId}
      and (c."sellerUnread" > 0 or exists (select 1 from "Message" m where m."conversationId" = c.id and m."deletedAt" is null))
      and exists (select 1 from "Message" m where m."conversationId" = c.id)
      and exists (select 1 from "Message" m where m."conversationId" = c.id
                  and m."senderProfileId" = c."buyerProfileId") = ${wrote}
    order by c."lastMessageAt" desc
    limit ${DESK_LIST_MAX}`
  return rows.map((r) => r.id)
}
