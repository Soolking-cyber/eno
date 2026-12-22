import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { quickChatOpener } from '@/lib/teachers/first-message'

/**
 * THE READY QUESTIONS A GUEST PICKS FROM BEFORE SIGNING IN (owner, 2026-12-23, hub question 58: "ask first, sign in after").
 * Four per kind of listing; the first is the one already picked. Signed-in people never see them: their tap still sends
 * the opener at once (contact-composer.tsx `chatNow`).
 *
 * ⛔ A TEACHER AND A "WANTED" AD HAVE NONE (null): a teacher is not asked after like an item (first-message.ts), and a wanted
 * ad's poster is the one buying. Their guests go straight to sign-in, as before.
 * ⛔ EVERY PAIR IS IN `GUEST_QUESTION_PAIRS`, which chat-phrases.ts reads, so the seller sees it in their own language. One
 * English half belongs to one Vietnamese half there: a question worded differently for homes needs different English too.
 * No question about bargaining: most listings are fixed price.
 */
type Tr = (en: string, vi: string) => string
export type GuestQuestionKind = 'home' | 'rent' | 'job' | 'service' | 'goods'

export function guestQuestionKind(listingType: string | null | undefined, homeRental = false): GuestQuestionKind | null {
  if (listingType === TEACHER_LISTING_TYPE || listingType === 'wanted') return null
  if (listingType === 'rent') return homeRental ? 'home' : 'rent'
  if (listingType === 'job') return 'job'
  if (listingType === 'service' || listingType === 'event') return 'service'
  return 'goods'
}

export function guestQuestions(kind: GuestQuestionKind, tr: Tr): string[] {
  const opener = quickChatOpener(kind === 'job' ? 'job' : null, tr)
  switch (kind) {
    case 'home': return [
      tr('Is it still available?', 'Căn này còn không?'),
      tr('Can I see it this week?', 'Tuần này xem nhà được không?'),
      tr('What are the extra costs?', 'Chi phí khác gồm những gì?'),
      tr('How long is the lease?', 'Hợp đồng bao lâu?'),
    ]
    case 'rent': return [
      opener,
      tr('How much is the deposit?', 'Đặt cọc bao nhiêu?'),
      tr('What are the extra costs?', 'Chi phí khác gồm những gì?'),
      tr('When can I see it?', 'Khi nào mình xem được?'),
    ]
    case 'job': return [
      opener,
      tr('What are the working hours?', 'Giờ làm việc thế nào?'),
      tr('How much experience do you need?', 'Cần bao nhiêu kinh nghiệm?'),
      tr('When does the job start?', 'Khi nào bắt đầu làm?'),
    ]
    case 'service': return [
      opener,
      tr('What is included in the price?', 'Giá đã gồm những gì?'),
      tr('When are you available?', 'Khi nào bạn nhận lịch được?'),
      tr('How do I book?', 'Đặt lịch thế nào?'),
    ]
    case 'goods': return [
      opener,
      tr('What condition is it in?', 'Tình trạng thế nào?'),
      tr('Can you deliver it?', 'Bạn có giao hàng không?'),
      tr('Where can I see it?', 'Xem hàng ở đâu?'),
    ]
  }
}

const KINDS: readonly GuestQuestionKind[] = ['home', 'rent', 'job', 'service', 'goods']

/** Every question with both its halves, each once. */
export const GUEST_QUESTION_PAIRS: readonly { en: string; vi: string }[] = [...new Map(
  KINDS.flatMap((k) => {
    const vi = guestQuestions(k, (_en, v) => v)
    return guestQuestions(k, (en) => en).map((en, i) => [en, { en, vi: vi[i] }] as const)
  }),
).values()]
