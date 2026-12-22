import { describe, expect, it } from 'vitest'
import { readPost } from './extract'
import { decide, type PostMeta } from './facts'

const NOW = new Date('2026-10-21T02:00:00Z') // Wed 21 Oct, 09:00 Vietnam
const COVER = 'URGENT: our centre needs a cover teacher tomorrow 6-7:30pm in Binh Thanh. Kids 8-10. 400k/h.'

describe('decide — ready / held / dropped', () => {
  const meta = (o: Partial<PostMeta> = {}): PostMeta => ({ source: 'fb', postedAt: NOW, receivedAt: NOW, groupPublic: true, url: 'https://www.facebook.com/groups/1/posts/2/', applyText: null, ...o })
  it('a public-group cover request from a school → ready, offered until its part of the day begins (evening: 17:00 ICT)', () => {
    const d = decide(readPost(COVER, NOW), meta(), NOW)
    expect(d.status).toBe('ready')
    expect(d.expiresAt.toISOString()).toBe('2026-10-22T10:00:00.000Z')
  })
  it('refusals are drops', () => {
    expect(decide(readPost('Looking for a female teacher for kindergarten in D7', NOW), meta(), NOW)).toMatchObject({ status: 'dropped', reason: 'deny:gender' })
    expect(decide(readPost("I'm a TEFL teacher looking for part-time classes in HCMC", NOW), meta(), NOW).status).toBe('dropped')
  })
  it('LinkedIn: role screens apply; Facebook: an undated post is held', () => {
    expect(decide(readPost('Sales Executive · Saigon Co · Ho Chi Minh City', NOW, { listing: true }), meta({ source: 'linkedin', url: 'https://www.linkedin.com/jobs/view/1/' }), NOW).reason).toBe('kind:other')
    expect(decide(readPost('English Teacher · ILA Vietnam · District 3', NOW, { listing: true }), meta({ source: 'linkedin', url: 'https://www.linkedin.com/jobs/view/1/' }), NOW).status).toBe('ready')
    expect(decide(readPost('Our English centre in District 3 is hiring a part-time teacher', NOW), meta({ postedAt: null }), NOW).reason).toBe('undated')
  })
  it('"(Vietnamese candidates ONLY)" in English is not a job for eno\'s teachers; the words in a post\'s body refuse nothing', () => {
    const title = '(Vietnamese candidates ONLY) Full-time Lecturer – Hotel Management Program'
    expect(readPost(`${title} · Hoa Sen University · Ho Chi Minh City, Vietnam`, NOW, { listing: true, title, fieldsOnly: true }).deny).toBe('vietnamese-oriented')
    expect(readPost('We only hire Vietnamese teachers? No: our centre in District 3 is hiring English teachers. The students speak Vietnamese only.', NOW).deny).toBeNull()
    expect(readPost('Our centre in District 7 is hiring an English teacher. Our Vietnamese teachers only assist.', NOW).deny).toBeNull()
  })
  it('a person-directed nationality, gender or age word holds the post', () => {
    expect(decide(readPost('[HIRING] ENGLISH TEACHER – Philipines Teacher, District 7, kindergarten', NOW), meta(), NOW).reason).toBe('mention:nation')
    expect(decide(readPost('Our centre in District 3 is hiring: 2 Female native for kindergarden', NOW), meta(), NOW).reason).toBe('deny:gender')
    expect(decide(readPost('Our centre in District 3 is hiring a kindergarten teacher. Female native preferred.', NOW), meta(), NOW).reason).toBe('mention:gender')
    expect(decide(readPost('Our centre in District 3 is hiring teachers. Pay depends on experience and country of passport', NOW), meta(), NOW).reason).toBe('mention:passport')
    expect(decide(readPost('British International School, District 2, is hiring a primary teacher', NOW), meta(), NOW).status).toBe('ready')
    expect(decide(readPost('Our centre in District 3 is hiring a teacher for a 6-year-old girl, learners aged 3 to 5 years old', NOW), meta(), NOW).status).toBe('ready')
  })
  it('holds: private/unknown group, cover from a teacher, HCMC cover with no district, forwarded with no Apply line', () => {
    expect(decide(readPost(COVER, NOW), meta({ groupPublic: null }), NOW).reason).toBe('group-privacy-unknown')
    expect(decide(readPost("I need someone to cover my class tomorrow 6pm in D2, can't make it", NOW), meta(), NOW).status).not.toBe('ready')
    expect(decide(readPost('Urgent cover teacher needed tomorrow evening in Saigon, our centre, 400k/h', NOW), meta(), NOW).reason).toBe('cover-hcmc-no-district')
    expect(decide(readPost(COVER, NOW), meta({ source: 'intake', url: null }), NOW).reason).toBe('no-apply-path')
  })
})

describe('expiry of a timed cover with no date (codex, gate 1e)', () => {
  it('is the post day\'s part, or the next day\'s once it has begun', () => {
    const meta = (postedAt: Date): PostMeta => ({ source: 'fb', postedAt, receivedAt: postedAt, groupPublic: true, url: 'https://www.facebook.com/groups/1/posts/2/', applyText: null })
    const morning = new Date('2026-10-21T02:00:00Z') // 09:00 ICT
    expect(decide(readPost('Urgent: our centre needs a cover teacher at 6pm in District 3, kids class', morning), meta(morning), morning).expiresAt.toISOString()).toBe('2026-10-21T10:00:00.000Z')
    const late = new Date('2026-10-21T14:30:00Z') // 21:30 ICT — that evening is over: tomorrow's
    expect(decide(readPost('Urgent: our centre needs a cover teacher at 6pm in District 3, kids class', late), meta(late), late).expiresAt.toISOString()).toBe('2026-10-22T10:00:00.000Z')
  })
  it('posted while that part of the day is under way, it is too late to offer (opus, gate 2a)', () => {
    const meta = (postedAt: Date): PostMeta => ({ source: 'fb', postedAt, receivedAt: postedAt, groupPublic: true, url: 'https://www.facebook.com/groups/1/posts/2/', applyText: null })
    const evening = new Date('2026-10-21T10:30:00Z') // 17:30 ICT
    expect(decide(readPost('Urgent: our centre needs a cover teacher at 6pm in District 3, kids class', evening), meta(evening), evening)).toMatchObject({ status: 'dropped', reason: 'expired' })
  })
})

describe('same-evening covers with a clock time (opus, gate 2b)', () => {
  const meta = (postedAt: Date): PostMeta => ({ source: 'fb', postedAt, receivedAt: postedAt, groupPublic: true, url: 'https://www.facebook.com/groups/1/posts/2/', applyText: null })
  const POST = 'Urgent: our centre needs a cover teacher at 8pm in District 3, kids class'
  it('posted at 18:00 for 8pm: offered until 19:00 that evening', () => {
    const at = new Date('2026-10-21T11:00:00Z') // 18:00 ICT
    expect(decide(readPost(POST, at), meta(at), at)).toMatchObject({ status: 'ready', expiresAt: new Date('2026-10-21T12:00:00.000Z') })
  })
  it('posted at 19:30 for 8pm: too late — dropped', () => {
    const at = new Date('2026-10-21T12:30:00Z') // 19:30 ICT
    expect(decide(readPost(POST, at), meta(at), at)).toMatchObject({ status: 'dropped', reason: 'expired' })
  })
  it('a dated cover with a time: an hour before it', () => {
    const at = new Date('2026-10-21T02:00:00Z')
    expect(decide(readPost('Our centre needs a cover teacher tomorrow at 6pm in District 3, kids class', at), meta(at), at).expiresAt.toISOString()).toBe('2026-10-22T10:00:00.000Z')
  })
})

describe('gate 2c: a timed cover posted just after it began is a no-show tonight, not tomorrow', () => {
  const meta = (postedAt: Date): PostMeta => ({ source: 'fb', postedAt, receivedAt: postedAt, groupPublic: true, url: 'https://www.facebook.com/groups/1/posts/2/', applyText: null })
  it('18:05 for 6pm → dropped; 21:30 for 6pm → tomorrow 17:00', () => {
    const POST = 'Urgent: our centre needs a cover teacher at 6pm in District 3, kids class'
    const just = new Date('2026-10-21T11:05:00Z')
    expect(decide(readPost(POST, just), meta(just), just)).toMatchObject({ status: 'dropped', reason: 'expired' })
    const late = new Date('2026-10-21T14:30:00Z')
    expect(decide(readPost(POST, late), meta(late), late).expiresAt.toISOString()).toBe('2026-10-22T10:00:00.000Z')
  })
})
