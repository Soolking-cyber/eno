import { describe, expect, it } from 'vitest'
import { cardJobPay, dropStatedPay, jobPayText, readJobPayLabel } from './job-pay-label'

const en = (e: string) => e
const vi = (_: string, v: string) => v
const say = (t: string) => { const p = readJobPayLabel(t); return p && jobPayText(p, 'en', en) }
const noi = (t: string) => { const p = readJobPayLabel(t); return p && jobPayText(p, 'vi', vi) }

describe('readJobPayLabel + jobPayText', () => {
  // The left side is what live postings said on 2026-12-24.
  it.each([
    ['1800 - 2000USD/month', '$1,800–2,000 / month', '1.800–2.000 USD / tháng'],
    ['1,000,000 VND/ teaching hour', '1M đ / teaching hour', '1 triệu / giờ dạy'],
    ['400–800 USD / month', '$400–800 / month', '400–800 USD / tháng'],
    ['25–28 million VND/month', '25–28M đ / month', '25–28 triệu / tháng'],
    ['Up to VND 650K/hour', 'Up to 650,000 đ / hour', 'Đến 650.000 đ / giờ'],
    ['From $1200/month', 'From $1,200 / month', 'Từ 1.200 USD / tháng'],
    ['Đến 40 triệu/tháng', 'Up to 40M đ / month', 'Đến 40 triệu / tháng'],
    ['từ 15 đến 20 triệu/tháng', '15–20M đ / month', '15–20 triệu / tháng'],
    ['Salary: 45,000,000 VND/month', '45M đ / month', '45 triệu / tháng'],
    ['$400–$800/month', '$400–800 / month', '400–800 USD / tháng'],
    ['VND 13,500,000/month', '13.5M đ / month', '13,5 triệu / tháng'],
    ['From 12.000.000 VNĐ/tháng', 'From 12M đ / month', 'Từ 12 triệu / tháng'],
    ['15 - 20 triệu/tháng', '15–20M đ / month', '15–20 triệu / tháng'],
    ['20,000,000 VND per month maximum', 'Up to 20M đ / month', 'Đến 20 triệu / tháng'],
    ['20,000,000 VND/month (max)', 'Up to 20M đ / month', 'Đến 20 triệu / tháng'],
    ['20,000,000 VND/month, maximum', 'Up to 20M đ / month', 'Đến 20 triệu / tháng'],
    ['$25/hour', '$25 / hour', '25 USD / giờ'],
    ['$12.50/hour', '$12.50 / hour', '12,50 USD / giờ'],
    ['15–20 triệu đồng/tháng', '15–20M đ / month', '15–20 triệu / tháng'],
    ['13,550,000 VND/month', '13,550,000 đ / month', '13.550.000 đ / tháng'],
  ])('%s', (line, e, v) => { expect(say(line)).toBe(e); expect(noi(line)).toBe(v) })

  it.each(['Negotiation', 'Thương lượng', 'Competitive', 'Competitive package; details provided during the selection process.', '', null,
    '550,000 VND / month', '9,000,000 VND/hour', '500/hour', '20,000,000 VND', '$30,000 / year', '20,000,000 VND/month or 500,000 VND/hour',
    '3,000,000 VND/month (housing allowance)', '20,000,000 VND/month (max, depending on experience)', '500,000 VND/hour, max 15 students per class',
    '$2,000/month (gross)', '500,000 VND/hour, depending on experience', '45,000,000 VND/month + housing', '250.000đ/tiết dạy', '$2,000–2,500/month gross', '2,000 USD net/month',
    '2000-1800 USD/month', 'Competitive salary + 3,000,000 VND/month housing allowance', '3,000,000 VND/month housing allowance', 'dưới 40 triệu/tháng', 'under 500,000 VND/hour',
    'Trên 20 triệu/tháng', 'average income of up to 500,000 VND/hour for new teachers', 'over 70 centres and 30 years', '1000 VND/USD month'])('says nothing for %s', (t) => { expect(readJobPayLabel(t)).toBeNull() })
})

describe('cardJobPay', () => {
  const job = (p: object) => cardJobPay({ title: 'English Teacher', salaryText: null, price: 0, priceUnit: 'VND/month', ...p })
  it('null where the price already says it, or disagrees with the line', () => {
    expect(job({ salaryText: '500,000 VND / hour', price: 500_000, priceUnit: 'VND/hour' })).toBeNull()
    expect(job({ salaryText: '25–28 million VND/month', price: 30_000_000 })).toBeNull()
    expect(job({ salaryText: '500,000 VND/hour', price: 500_000 })).toBeNull()
  })
  it('a range whose price is its lower end', () => { expect(job({ salaryText: '25–28 million VND/month', price: 25_000_000 })).toEqual({ lo: 25e6, hi: 28e6, per: 'month' }) })
  it('⛔ a title\'s "Up to" makes the same bare figure a ceiling', () => {
    expect(job({ title: 'Native/European Teacher – Up to 40,000,000 VND/month — INschool', salaryText: '40,000,000 VND / month', price: 40_000_000 })).toEqual({ lo: 40e6, per: 'month', bound: 'max' })
  })
  it('⛔ a number before a title\'s dash is a place or a grade, never the low end of a range', () => {
    for (const title of ['English Teacher – District 7 – 20 million VND/month', 'English Teacher, District 7 – $25/hour', 'Teacher, Grade 5 – 25 million VND/month']) expect(job({ title })).toBeNull()
    expect(job({ title: 'English Teacher – Hanoi – 20 million VND/month' })).toEqual({ lo: 20e6, per: 'month' })
    expect(job({ title: 'Teacher – 500,000 VND/hour – max 15 students', salaryText: '500,000 VND/hour', price: 500_000, priceUnit: 'VND/hour' })).toBeNull()
  })
  it('⛔ a title\'s spaced range is never read as its top figure, nor its first part as a pay', () => {
    for (const title of ['English Teacher – $400 – $800/month', 'Teacher – 25 – 28 million VND/month', 'Teacher – from 400 USD – 800 USD/month', 'Teacher – 400k VND/hour – 600k VND/hour', 'English Teacher $400 – $800/month', 'Teacher – Salary 400 – 800 USD/month']) expect(job({ title })).toBeNull()
  })
  it('⛔ a pay line with a figure this cannot read is not replaced by the title\'s', () => {
    expect(job({ title: 'Teacher – 40,000,000 VND/month', salaryText: 'Average income up to 40,000,000 VND/month' })).toBeNull()
    expect(job({ title: 'Teacher – 40,000,000 VND/month', salaryText: 'Competitive' })).toEqual({ lo: 40e6, per: 'month' })
  })
  it('⛔ a limit in the title is never dropped: read, or no pay at all', () => {
    expect(job({ title: 'English Teacher, District 7 – Up to $2,000/month', salaryText: '$2,000/month' })).toEqual({ lo: 2000, usd: true, per: 'month', bound: 'max' })
    expect(job({ title: 'Teacher (up to $2,000/month)', salaryText: '$2,000/month' })).toBeNull()
  })
  it('the title, where no line states a figure', () => {
    expect(job({ title: 'Full time Secondary Math teacher – Up to VND 650K/hour – Up to VND 650K/hour — The English Connection' })).toEqual({ lo: 650_000, per: 'hour', bound: 'max' })
  })
})

describe('dropStatedPay', () => {
  const cap = { lo: 650_000, per: 'hour', bound: 'max' } as const
  it('drops the parts the tag repeats, and nothing else', () => {
    expect(dropStatedPay('Native/European Teacher – Up to 40,000,000 VND/month', { lo: 40e6, per: 'month', bound: 'max' })).toBe('Native/European Teacher')
    expect(dropStatedPay('Full time Secondary Math teacher – Up to VND 650K/hour – Up to VND 650K/hour', cap)).toBe('Full time Secondary Math teacher')
    expect(dropStatedPay('English Teacher – $400–$800/month', { lo: 400, hi: 800, usd: true, per: 'month' })).toBe('English Teacher')
    expect(dropStatedPay('Part-time Teacher – Hanoi – 650,000 VND/hour + bonus', cap)).toBe('Part-time Teacher – Hanoi – 650,000 VND/hour + bonus')
  })
  it('keeps a different pay, a bound the tag lacks, a title that is only pay, and everything with no tag', () => {
    expect(dropStatedPay('Teacher – 400,000 – 500,000 VND/hour', { lo: 500_000, per: 'hour' })).toBe('Teacher – 400,000 – 500,000 VND/hour')
    expect(dropStatedPay('Teacher – 400k VND/hour – 600k VND/hour', { lo: 400_000, per: 'hour' })).toBe('Teacher – 400k VND/hour – 600k VND/hour')
    expect(dropStatedPay('Teacher – VND 700K/hour', cap)).toBe('Teacher – VND 700K/hour')
    expect(dropStatedPay('Teacher – Up to VND 650K/hour', { lo: 650_000, per: 'hour' })).toBe('Teacher – Up to VND 650K/hour')
    expect(dropStatedPay('Teacher – 25,000,000 VND/month gross', { lo: 25e6, per: 'month' })).toContain('gross')
    expect(dropStatedPay('Teacher – 500,000 VND/teaching hour', { lo: 500_000, per: 'hour' })).toContain('teaching hour')
    expect(dropStatedPay('Up to VND 650K/hour', cap)).toBe('Up to VND 650K/hour')
    expect(dropStatedPay('Teacher – Up to VND 650K/hour', null)).toBe('Teacher – Up to VND 650K/hour')
  })
})
