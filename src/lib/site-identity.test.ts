import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, it, expect, vi, afterEach } from 'vitest'
import {
  aboutPageJsonLd,
  ENTITY_PROFILES,
  marketplaceOrganizationFields,
  ORGANIZATION_TYPE,
  isoFromCertificateDate,
  organizationAliasNode,
  organizationId,
  registeredOperatorFields,
  siteOrigin,
  toE164VN,
  websiteId,
} from './site-identity'
import { SOCIALS } from './socials'
import { LANGS } from './i18n/langs'
import { OPERATORS } from './site-legal'
import { SITE_NAME } from './edition'

afterEach(() => { vi.unstubAllEnvs() })

describe('the Organization entity fields', () => {
  it('sameAs is every profile eno OWNS — the nine socials (GitHub org included) plus the entity profiles, never the community group or a chat line', () => {
    const f = marketplaceOrganizationFields('https://eno.vn')
    expect(f.sameAs).toEqual([...SOCIALS.filter((s) => s.me).map((s) => s.href), ...ENTITY_PROFILES])
    expect(f.sameAs).toHaveLength(15)
    // eno.vn's own Wikidata item (the marketplace, not its operator Q142299861): the entity link that separates eno.vn from the
    // ENO antacid brand in AI answers (2026-11-29).
    expect(f.sameAs).toContain('https://www.wikidata.org/wiki/Q142299893')
    // The public Telegram channel; the footer's chat account and the WhatsApp line are contact routes, not profiles.
    expect(f.sameAs).toContain('https://t.me/enovietnam')
    expect(f.sameAs.filter((u) => u.startsWith('https://t.me/'))).toEqual(['https://t.me/enovietnam'])
    expect(f.sameAs.some((u) => /wa\.me|whatsapp/i.test(u))).toBe(false)
    // Both app stores' developer pages: the publisher there is ENO Company Limited, the operator.
    expect(f.sameAs).toContain('https://apps.apple.com/vn/developer/eno-company-limited/id6819638571')
    expect(f.sameAs).toContain('https://play.google.com/store/apps/developer?id=Eno+Company+Limited')
    // eno's GitHub organisation (the agent-skills repo's owner) — never a personal account.
    expect(f.sameAs).toContain('https://github.com/eno-vn')
    expect(f.sameAs.filter((u) => u.startsWith('https://github.com/'))).toEqual(['https://github.com/eno-vn'])
    expect(f.sameAs).toContain('https://www.crunchbase.com/organization/eno-vn-9f19')
    expect(f.sameAs).toContain('https://www.pinterest.com/enovietnam/')
    expect(new Set(f.sameAs).size).toBe(f.sameAs.length)
    expect(f.sameAs).toContain('https://www.linkedin.com/company/eno-vn/')
    expect(f.sameAs.some((u) => u.includes('/groups/'))).toBe(false)
  })

  it('says what eno.vn is not: the disambiguatingDescription separates it from the ENO antacid', () => {
    const f = marketplaceOrganizationFields('https://eno.vn') as Record<string, unknown>
    expect(f.disambiguatingDescription).toMatch(/^eno\.vn is an online classifieds marketplace in Vietnam/)
    expect(f.disambiguatingDescription).toMatch(/not related to ENO fruit salt/)
  })

  it('publishingPrinciples points at how the guides are written and approved (the guides hub\'s "How these are made")', () => {
    expect(marketplaceOrganizationFields('https://eno.vn').publishingPrinciples).toBe('https://eno.vn/guides#how')
  })

  it('knowsAbout names topics, short, plain and country-wide (no city, as areaServed)', () => {
    const f = marketplaceOrganizationFields('https://eno.vn')
    expect(f.knowsAbout.length).toBeGreaterThan(0)
    for (const t of f.knowsAbout) expect(t).toMatch(/^[A-Z][A-Za-z -]{5,60}$/)
    for (const t of f.knowsAbout) expect(t, 'no city: stock moves').not.toMatch(/Ho Chi Minh|Hanoi|Ha Noi|Da Nang|Saigon/i)
  })

  it('carries the @id every referring page uses, the country, and the interface languages', () => {
    const f = marketplaceOrganizationFields('https://eno.vn')
    expect(f['@id']).toBe('https://eno.vn/#organization')
    expect(f['@id']).toBe(organizationId('https://eno.vn'))
    // ⚠️ The country only: a city list here would be a static claim about where stock is.
    expect(f.areaServed).toEqual({ '@type': 'Country', name: 'Vietnam' })
    expect(f.knowsLanguage).toEqual([...LANGS])
    expect(f.knowsLanguage).toHaveLength(11)
  })
})

describe('organizationAliasNode', () => {
  it('is the layout node under its own @id, typed plain Organization, with the same name, logo and sameAs', () => {
    const n = organizationAliasNode('https://eno.vn')
    expect(n).toEqual({
      '@context': 'https://schema.org', '@type': 'Organization', '@id': organizationId('https://eno.vn'),
      name: SITE_NAME, url: 'https://eno.vn', logo: 'https://eno.vn/logo.svg', sameAs: marketplaceOrganizationFields('https://eno.vn').sameAs,
    })
  })
  it('the layout emits it after the main node, on the marketplace only', () => {
    const src = readFileSync(join(__dirname, '../app/[lang]/layout.tsx'), 'utf8')
    expect(src).toContain('...organizationBrandFields(SITE_ORIGIN),')
    expect(src).toMatch(/\{!IS_SERVICES && \(\s*<script\s+type="application\/ld\+json"\s+dangerouslySetInnerHTML=\{\{ __html: JSON\.stringify\(organizationAliasNode\(SITE_ORIGIN, ORG_ALIAS_DETAILS\)\)/)
  })
  it('repeats the node\'s description, founding date and contact when given them — the same constants the node spreads (Geordy 2026-11-30)', () => {
    const contactPoint = [{ '@type': 'ContactPoint', contactType: 'customer support', email: 'support@eno.vn' }]
    const n = organizationAliasNode('https://eno.vn', { description: 'D', foundingDate: '2026-08-14', contactPoint })
    expect(n).toMatchObject({ '@type': 'Organization', '@id': organizationId('https://eno.vn'), description: 'D', foundingDate: '2026-08-14', contactPoint })
    const src = readFileSync(join(__dirname, '../app/[lang]/layout.tsx'), 'utf8')
    // One constant each, read by both the OnlineBusiness node and the alias: the two can never disagree.
    expect(src).toContain('description: ORG_DESCRIPTION,')
    expect(src).toContain('...(ORG_CONTACT_POINT ? { contactPoint: ORG_CONTACT_POINT } : {}),')
    expect(src.match(/ORG_CONTACT_POINT \? \{ contactPoint: ORG_CONTACT_POINT \}/g)).toHaveLength(2)
  })
})

describe('what using the marketplace costs, as data (ora.ai pricing-info)', () => {
  async function fieldsOn(edition: 'marketplace' | 'services') {
    vi.resetModules()
    vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', edition)
    return import('./site-identity')
  }

  it('⛔ an Offer at 0 VND for exactly what the fees clauses name, pointing at /pricing.md — on eno.vn', async () => {
    const m = await fieldsOn('marketplace')
    const f = m.marketplaceOrganizationFields('https://eno.vn') as Record<string, unknown>
    expect(f.makesOffer).toEqual(m.marketplacePriceOffer('https://eno.vn'))
    const offer = m.marketplacePriceOffer('https://eno.vn')
    expect(offer).toMatchObject({ '@type': 'Offer', price: '0', priceCurrency: 'VND', url: 'https://eno.vn/pricing.md' })
    expect(offer.name).toBe('Browsing, posting your own listings and contacting sellers')
    expect(offer.itemOffered.provider).toEqual({ '@id': m.organizationId('https://eno.vn') })
  })

  it('⛔ never on the services edition, which makes no "free" claim', async () => {
    const m = await fieldsOn('services')
    expect((m.marketplaceOrganizationFields('https://www.eno.forum') as Record<string, unknown>).makesOffer).toBeUndefined()
  })
})

describe('registeredOperatorFields', () => {
  it('⛔ emits nothing for an operator that is not registered — no placeholder as a legal name', () => {
    expect(registeredOperatorFields(OPERATORS.services)).toEqual({})
    expect(registeredOperatorFields({ registered: false, name: 'X', erc: '1' })).toEqual({})
  })

  it('emits the certificate’s own name and number once it is', () => {
    const op = OPERATORS.marketplace
    const f = registeredOperatorFields(op)
    if (!op.registered) return expect(f).toEqual({})
    expect(f).toEqual({
      legalName: op.name,
      identifier: { '@type': 'PropertyValue', propertyID: expect.any(String), value: op.erc },
      foundingDate: isoFromCertificateDate(op.ercIssued),
    })
    // Công ty TNHH ENO's ERC was issued 14/08/2026 (site-legal.ts, transcribed from the certificate).
    expect(registeredOperatorFields(OPERATORS.marketplace)).toMatchObject({ foundingDate: '2026-08-14' })
  })

  it('⛔ leaves foundingDate out when the issue date is missing or not a real dd/mm/yyyy date', () => {
    expect(registeredOperatorFields({ registered: true, name: 'X', erc: '1' })).not.toHaveProperty('foundingDate')
    expect(registeredOperatorFields({ registered: true, name: 'X', erc: '1', ercIssued: 'đang cập nhật' })).not.toHaveProperty('foundingDate')
  })
})

describe('isoFromCertificateDate', () => {
  it('turns the certificate\'s dd/mm/yyyy into ISO and refuses anything else', () => {
    expect(isoFromCertificateDate('14/08/2026')).toBe('2026-08-14')
    expect(isoFromCertificateDate(' 01/12/2025 ')).toBe('2025-12-01')
    expect(isoFromCertificateDate('31/02/2026')).toBeNull()
    expect(isoFromCertificateDate('2026-08-14')).toBeNull()
    expect(isoFromCertificateDate('Đang đăng ký')).toBeNull()
  })
})

describe('toE164VN', () => {
  it('turns the certificate’s local form into E.164, which Google asks for', () => {
    expect(toE164VN('0772007921')).toBe('+84772007921')
    expect(toE164VN(OPERATORS.marketplace.phone)).toBe('+84772007921')
  })

  it('passes an existing +84 number through, spacing and punctuation stripped', () => {
    expect(toE164VN('+84772007921')).toBe('+84772007921')
    expect(toE164VN('+84 77 200 7921')).toBe('+84772007921')
    expect(toE164VN('84772007921')).toBe('+84772007921')
    // A landline: +84, a two-digit area code, eight digits.
    expect(toE164VN('028 3822 1234')).toBe('+842838221234')
  })

  it('⛔ is null for the PENDING placeholder, an empty value and anything not Vietnamese — never a guess', () => {
    expect(toE164VN(OPERATORS.services.phone)).toBeNull()
    expect(toE164VN('đang cập nhật')).toBeNull()
    expect(toE164VN('')).toBeNull()
    expect(toE164VN(null)).toBeNull()
    expect(toE164VN(undefined)).toBeNull()
    expect(toE164VN('+1 202 555 0100')).toBeNull()
    expect(toE164VN('0084 772 007 921')).toBeNull() // international prefix: not re-prefixed into a wrong number
    expect(toE164VN('077200792')).toBeNull() // a digit short
  })
})

describe('ORGANIZATION_TYPE', () => {
  it('is OnlineBusiness: the true subtype for a site that sells nothing itself (not OnlineStore)', () => {
    expect(ORGANIZATION_TYPE).toBe('OnlineBusiness')
  })
})

describe('aboutPageJsonLd', () => {
  it('points at the layout’s Organization and WebSite nodes by @id instead of restating them', () => {
    const ld = aboutPageJsonLd('https://eno.vn', { name: 'About eno.vn', description: 'd' })
    expect(ld['@type']).toBe('AboutPage')
    expect(ld.url).toBe('https://eno.vn/about')
    expect(ld.mainEntity).toEqual({ '@id': organizationId('https://eno.vn') })
    expect(ld.about).toEqual({ '@id': organizationId('https://eno.vn') })
    expect(ld.isPartOf).toEqual({ '@id': websiteId('https://eno.vn') })
  })
})

describe('siteOrigin', () => {
  it('is the configured origin, with an edition-correct fallback', () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://www.eno.forum')
    expect(siteOrigin()).toBe('https://www.eno.forum')
  })
})

/**
 * ⛔ THE ONE-ENTITY GUARD, READ FROM THE LAYOUT SOURCE. The root layout's JSON-LD is inline JSX, so the
 * gate cannot be exercised without rendering the whole document; the gate's SHAPE can be pinned.
 * Each entity field must sit behind `IS_SERVICES ? {} :` — the day one of them is spread
 * unconditionally, eno.forum starts telling search engines it is eno.vn.
 */
describe('root layout JSON-LD wiring', () => {
  const src = readFileSync(join(process.cwd(), 'src/app/[lang]/layout.tsx'), 'utf8')

  it('spreads the marketplace entity fields and the WebSite publisher only off the services edition', () => {
    expect(src).toContain('...(IS_SERVICES ? {} : marketplaceOrganizationFields(SITE_ORIGIN))')
    expect(src).toContain('...(IS_SERVICES ? {} : { "@id": websiteId(SITE_ORIGIN), publisher: { "@id": organizationId(SITE_ORIGIN) } })')
    expect(src).toContain('...registeredOperatorFields(COMPANY)')
  })

  it('types the node OnlineBusiness off the services edition and Organization on it', () => {
    expect(src).toContain('"@type": IS_SERVICES ? "Organization" : ORGANIZATION_TYPE')
  })

  it('states the phone in E.164 only, at the top level and on the contactPoint, and drops it when null', () => {
    expect(src).toContain('const ORG_TELEPHONE = toE164VN(COMPANY.phone)')
    expect(src.split('...(ORG_TELEPHONE ? { telephone: ORG_TELEPHONE } : {})')).toHaveLength(3)
    // The certificate's local form never reaches the markup.
    expect(src).not.toMatch(/telephone:\s*COMPANY\.phone/)
    // Both phones sit inside a registered-operator gate: the contactPoint's in ORG_CONTACT_POINT's own (one constant, shared
    // with the plain-Organization alias since 2026-11-30), the top-level one inside the node's, after it opens.
    const contactGate = src.indexOf('const ORG_CONTACT_POINT = OPERATOR_REGISTERED')
    expect(contactGate).toBeGreaterThan(-1)
    const contactEnd = src.indexOf(': null;', contactGate)
    const first = src.indexOf('...(ORG_TELEPHONE ?')
    expect(first).toBeGreaterThan(contactGate)
    expect(first).toBeLessThan(contactEnd)
    const gate = src.indexOf('...(OPERATOR_REGISTERED ? {')
    expect(gate).toBeGreaterThan(-1)
    expect(src.indexOf('...(ORG_TELEPHONE ?', contactEnd)).toBeGreaterThan(gate)
    // No taxID key until the owner confirms the MST number (the comments may name it).
    expect(src).not.toMatch(/["']?taxID["']?\s*:/)
  })

  it('no longer hand-copies social profile URLs (the registry is the one list)', () => {
    for (const s of SOCIALS) expect(src).not.toContain(s.href)
  })
})
