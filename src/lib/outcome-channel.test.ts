import { describe, expect, it } from 'vitest'
import { classifyChannel, labelLanding, landingFamily, landingMarket, resolveLanguage } from './outcome-channel'

describe('classifyChannel', () => {
  it('Gemini is an AI referral BEFORE the broad Google rule', () => {
    expect(classifyChannel({ refHost: 'gemini.google.com' })).toBe('ai_referral')
    expect(classifyChannel({ refHost: 'bard.google.com' })).toBe('ai_referral')
    expect(classifyChannel({ refHost: 'www.google.com' })).toBe('google_organic')
    expect(classifyChannel({ refHost: 'www.google.com.vn' })).toBe('google_organic')
  })
  it('keeps Google generative activity (AI Overviews / AI Mode arrive as google.com) inside Google organic', () => {
    expect(classifyChannel({ refHost: 'www.google.com', utmSource: '' })).toBe('google_organic')
    expect(classifyChannel({ refHost: 'android-app://com.google.android.googlequicksearchbox' })).toBe('google_organic')
  })
  it('recognises other AI hosts and AI utm_source', () => {
    for (const h of ['chatgpt.com', 'chat.openai.com', 'www.perplexity.ai', 'copilot.microsoft.com', 'claude.ai']) expect(classifyChannel({ refHost: h })).toBe('ai_referral')
    expect(classifyChannel({ refHost: '', utmSource: 'chatgpt.com' })).toBe('ai_referral')
  })
  it('Bing organic; Bing Copilot chat inside bing.com stays Bing', () => {
    expect(classifyChannel({ refHost: 'www.bing.com' })).toBe('bing_organic')
    expect(classifyChannel({ refHost: 'copilot.microsoft.com' })).toBe('ai_referral')
  })
  it('ad traffic is paid whatever the referrer says', () => {
    expect(classifyChannel({ refHost: 'www.google.com', adClickId: true })).toBe('paid')
    expect(classifyChannel({ refHost: 'www.bing.com', utmMedium: 'CPC' })).toBe('paid')
    expect(classifyChannel({ utmSource: 'facebook', utmMedium: 'paid-social' })).toBe('paid')
    expect(classifyChannel({ refHost: 'chatgpt.com', adClickId: true })).toBe('paid')
  })
  it('outreach, publisher referral, unknown', () => {
    expect(classifyChannel({ utmSource: 'newsletter', utmMedium: 'email' })).toBe('outreach')
    expect(classifyChannel({ refHost: 'eno.forum' })).toBe('outreach')
    expect(classifyChannel({ refHost: 'someblog.example.com' })).toBe('publisher_referral')
    expect(classifyChannel({ refHost: 'duckduckgo.com' })).toBe('other_search')
    expect(classifyChannel({})).toBe('unknown')
    expect(classifyChannel({ refHost: 'www.eno.vn' })).toBe('unknown')
  })
  it('matches hosts on label boundaries, not substrings', () => {
    expect(classifyChannel({ refHost: 'notgoogle.com' })).toBe('publisher_referral')
    expect(classifyChannel({ refHost: 'google.evil.example' })).toBe('publisher_referral')
    expect(classifyChannel({ refHost: 'fakebing.com' })).toBe('publisher_referral')
    expect(classifyChannel({ refHost: 'xchatgpt.com' })).toBe('publisher_referral')
  })
})

describe('landing labels', () => {
  it('families, language, market; never a query string', () => {
    expect(landingFamily('/vi/listings/abc?utm_source=x&q=0912345678')).toBe('listing')
    expect(landingFamily('/')).toBe('home')
    expect(landingFamily('/en/guides/housing')).toBe('guide')
    expect(landingFamily('/teachers')).toBe('teachers')
    expect(resolveLanguage('/vi/c/phones', 'en')).toBe('vi')
    expect(resolveLanguage('/c/phones', 'vi-VN')).toBe('vi')
    expect(resolveLanguage('/c/phones', 'zz')).toBe('en')
    expect(landingMarket('/hcmc-rent-check')).toBe('hcmc')
    expect(landingMarket('/c/phones')).toBe('national')
    const l = labelLanding({ refHost: 'www.google.com', path: '/vi/listings/x?gclid=SECRET', htmlLang: 'vi' })
    expect(JSON.stringify(l)).not.toMatch(/SECRET|gclid/)
    expect(l.channel).toBe('google_organic')
  })
})
