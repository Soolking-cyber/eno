import { renderBrandEmail, esc, EMAIL, senderIdentityText } from './layout'

/**
 * THE REPLY REMINDERS (owner, 2026-12-22; /api/cron/reply-reminders). Two emails, both service notices about the reader's own
 * chats under the rules of teacher-messages.ts: ⛔ no sender name, no message text, nothing promotional, the full sender line and
 * an unsubscribe link.
 *   · renderSellerMessages — an unread message about a listing (jobs, homes, things): an hour after it, then a day after it, and
 *     the second says it is the last. In the ACCOUNT'S language: these are Vietnamese and foreign sellers alike.
 *   · renderReadUnanswered — a teacher opened a message and wrote nothing back. English only, as every teacher email.
 */
type Rendered = { subject: string; html: string; text: string }

function render(o: { lang: 'en' | 'vi'; subject: string; lines: string[]; muted: string[]; cta: string; audience: string; origin: string; unsubscribeUrl: string }): Rendered {
  const vi = o.lang === 'vi'
  const hi = vi ? 'Xin chào,' : 'Hi,'
  const url = `${o.origin}/messages`
  const p = (l: string, color: string) => `<p style="margin:6px 0 0;font-size:14px;color:${color};line-height:1.5;">${esc(l)}</p>`
  const html = renderBrandEmail({
    preheader: o.lines[0],
    bodyHtml: `
      <tr><td style="padding:4px 24px 8px;">
        <p style="margin:12px 0 0;font-size:15px;color:${EMAIL.INK};">${hi}</p>
        ${[...o.lines.map((l) => p(l, EMAIL.INK)), ...o.muted.map((l) => p(l, EMAIL.MUTED))].join('\n        ')}
      </td></tr>`,
    origin: o.origin,
    cta: { label: o.cta, url },
    audienceNote: o.audience,
    unsubscribeUrl: o.unsubscribeUrl,
    sender: 'full',
    lang: o.lang,
  })
  const text = [
    hi, '', ...o.lines, ...o.muted, '',
    `${o.cta}: ${url}`,
    `${vi ? 'Ngừng nhận các email này' : 'Stop these emails'}: ${o.unsubscribeUrl}`, '',
    o.audience, `${vi ? 'Gửi bởi' : 'Sent by'} ${senderIdentityText()}`,
  ].join('\n')
  return { subject: o.subject, html, text }
}

/** `counts`: CHATS by stage — never people: a chat is one per listing, so one person may be in two (opus, commit gate). The subject is the newest news, as in teacher-messages.ts. */
export function renderSellerMessages(o: { counts: { 1: number; 2: number }; lang: 'en' | 'vi'; origin: string; unsubscribeUrl: string; siteName: string }): Rendered {
  const [n1, n2] = [o.counts[1], o.counts[2]]
  const { lang, siteName, origin, unsubscribeUrl } = o
  if (lang === 'vi') {
    const lines = [
      ...(n1 ? [n1 === 1 ? 'Có người nhắn cho bạn về tin đăng và đang chờ trả lời.' : `Có tin nhắn mới trong ${n1} cuộc trò chuyện về tin đăng của bạn, đang chờ trả lời.`] : []),
      ...(n2 ? [`${n2 === 1 ? (n1 ? 'Một cuộc trò chuyện khác' : 'Một người') : `${n2} cuộc trò chuyện${n1 ? ' khác' : ''}`} vẫn đang chờ bạn trả lời về tin đăng. Đây là email cuối cùng chúng tôi gửi về tin nhắn này.`] : []),
    ]
    return render({
      lang, lines, origin, unsubscribeUrl,
      subject: n1 ? (n1 === 1 ? `Bạn có tin nhắn mới về tin đăng trên ${siteName}` : `Bạn có tin nhắn mới trong ${n1} cuộc trò chuyện trên ${siteName}`)
        : n2 === 1 ? `Vẫn có người đang chờ bạn trả lời trên ${siteName}` : `${n2} cuộc trò chuyện vẫn đang chờ bạn trả lời trên ${siteName}`,
      muted: ['Chỉ cần trả lời ngắn gọn, kể cả khi tin không còn hiệu lực.'],
      cta: 'Đọc tin nhắn',
      audience: `Bạn nhận được email này vì mọi người có thể nhắn tin cho bạn qua tin đăng trên ${siteName}.`,
    })
  }
  const lines = [
    ...(n1 ? [n1 === 1 ? 'Someone wrote to you about your listing and is waiting for an answer.' : `You have new messages in ${n1} chats about your listings, waiting for an answer.`] : []),
    ...(n2 ? [n2 === 1
      ? `${n1 ? 'Another chat' : 'Someone'} is still waiting for your reply about your listing. This is the last email we will send about that message.`
      : `${n2} ${n1 ? 'other ' : ''}chats are still waiting for your reply about your listings. This is the last email we will send about those messages.`] : []),
  ]
  return render({
    lang, lines, origin, unsubscribeUrl,
    subject: n1 ? (n1 === 1 ? `You have a new message about your listing on ${siteName}` : `You have new messages in ${n1} chats on ${siteName}`)
      : n2 === 1 ? `Someone is still waiting for your reply on ${siteName}` : `${n2} chats are still waiting for your reply on ${siteName}`,
    muted: ['A short reply is enough, even if it’s no longer available.'],
    cta: n1 + n2 === 1 ? 'Read your message' : 'Read your messages',
    audience: `You’re receiving this because people can message you through your listings on ${siteName}.`,
  })
}

/** `people`: chats the teacher read and left — one per person, as a teacher has one listing. */
export function renderReadUnanswered(o: { people: number; origin: string; unsubscribeUrl: string; siteName: string }): Rendered {
  const one = o.people === 1
  return render({
    lang: 'en', origin: o.origin, unsubscribeUrl: o.unsubscribeUrl,
    subject: 'Did you mean to reply?',
    lines: [one ? 'You read a message about your teacher profile but haven’t answered yet.' : `You read messages from ${o.people} people about your teacher profile but haven’t answered yet.`],
    muted: [
      `If you’re not available, a quick “no, thank you” helps ${one ? 'them' : 'everyone'} move on.`,
      `This is the last email we will send about ${one ? 'it' : 'them'}.`,
    ],
    cta: 'Reply',
    audience: `You’re receiving this because people can message you through your teacher profile on ${o.siteName}.`,
  })
}
