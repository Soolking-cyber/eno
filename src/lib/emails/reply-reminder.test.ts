import { describe, expect, it } from 'vitest'
import { senderIdentityText } from './layout'
import { renderReadUnanswered, renderSellerMessages } from './reply-reminder'

const base = { origin: 'https://eno.vn', unsubscribeUrl: 'https://eno.vn/unsubscribe?token=t&list=messages', siteName: 'eno.vn' }

describe('the reply reminders', () => {
  it('a seller’s first and second email, in the account’s language', () => {
    expect(renderSellerMessages({ ...base, lang: 'en', counts: { 1: 1, 2: 0 } }).subject).toBe('You have a new message about your listing on eno.vn')
    expect(renderSellerMessages({ ...base, lang: 'vi', counts: { 1: 1, 2: 0 } }).subject).toBe('Bạn có tin nhắn mới về tin đăng trên eno.vn')
    const last = renderSellerMessages({ ...base, lang: 'en', counts: { 1: 0, 2: 1 } })
    expect(last.subject).toBe('Someone is still waiting for your reply on eno.vn')
    expect(last.text).toContain('This is the last email we will send about that message.')
    expect(renderSellerMessages({ ...base, lang: 'vi', counts: { 1: 0, 2: 2 } }).text).toContain('2 cuộc trò chuyện vẫn đang chờ bạn trả lời')
    expect(renderSellerMessages({ ...base, lang: 'en', counts: { 1: 2, 2: 1 } }).text).toContain('Another chat is still waiting')
  })
  it('⛔ counts chats, never people: one buyer may ask about two listings', () => {
    const r = renderSellerMessages({ ...base, lang: 'en', counts: { 1: 2, 2: 2 } })
    expect(r.subject + r.text).not.toMatch(/\d (other )?people/)
  })
  it('the teacher’s says it is the last one', () => {
    const r = renderReadUnanswered({ ...base, people: 1 })
    expect(r.subject).toBe('Did you mean to reply?')
    expect(r.text).toContain('This is the last email we will send about it.')
    expect(renderReadUnanswered({ ...base, people: 3 }).text).toContain('messages from 3 people')
  })
  it('⛔ every one carries the inbox link, the unsubscribe link and the full sender', () => {
    for (const r of [renderReadUnanswered({ ...base, people: 1 }), ...(['en', 'vi'] as const).map((lang) => renderSellerMessages({ ...base, lang, counts: { 1: 1, 2: 1 } }))]) {
      expect(r.text).toContain('https://eno.vn/messages')
      for (const part of [r.text, r.html]) expect(part).toContain('list=messages')
      expect(r.text).toContain(senderIdentityText())
    }
  })
})
