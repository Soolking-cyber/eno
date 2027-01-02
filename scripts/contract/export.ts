#!/usr/bin/env bun
// Writes the HTTP contract both servers are held to, from the TypeScript source itself, into rust/contract/.
//   bun scripts/contract/export.ts           write the files
//   bun scripts/contract/export.ts --check   exit 1 when a committed file no longer says what the code does; what only new
//                                            content changes (lib/content.ts) is named and does not fail
//   bun scripts/contract/export.ts --check --strict   exit 1 for that too
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { cleanRun, STAND_IN, OUT, PUBLIC_ENV, ROOT } from './lib/env'

cleanRun(fileURLToPath(import.meta.url))

const { state } = await import('./lib/stubs')
// First: it loads mt-job-words.ts with its own reader, which must happen before anything else imports that file.
// Throws when a line it edits is worded another way: without --strict a note as long as no address that is on reads it (see READS).
let mtWordsError: unknown
const mtWordsData = await (await import('./lib/mt-words')).mtWords().catch((e: unknown) => { mtWordsError = e; return null })
const { allLimitSites, edgeExemptions, parse } = await import('./lib/source')
const { guardCases } = await import('./lib/guard-cases')
const { matcherRegexes, withRegex } = await import('./lib/next-rules')
const { hasPageList, limitDrift, namedInRust, takePageLists } = await import('./lib/content')
const { documents, geoData } = await import('./lib/geo')
const { geoCases } = await import('./lib/geo-cases')
const { sourceDrift, sources } = await import('./lib/sources')
const { tables } = await import('./lib/tables')
type Private = import('./lib/stubs').WithPrivate
const priv = async <T>(m: Promise<T>) => (await m as T & Private)

const proxyMod = await priv(import('../../src/proxy'))
const hosts = await priv(import('../../src/lib/storefront-host'))
const handles = await priv(import('../../src/lib/handle-format'))
const iosApi = await priv(import('../../src/lib/ios-hide-visa-api'))
const ip = await priv(import('../../src/lib/client-ip'))
const { default: nextConfig } = await import('../../next.config') as unknown as { default: NextConfigLike }

type Rule = import('./lib/next-rules').Rule
type Header = { key: string; value: string }
type NextConfigLike = {
  headers: () => Promise<{ source: string; has?: unknown[]; missing?: unknown[]; headers: Header[] }[]>
  redirects: () => Promise<Rule[]>
  rewrites: () => Promise<{ beforeFiles: Rule[]; afterFiles: Rule[]; fallback: Rule[] }>
}
const list = (v: unknown) => [...(v as Iterable<string>)]
const re = (r: RegExp) => ({ source: r.source, flags: r.flags })

async function http() {
  const [headers, redirects, rewrites] = [await nextConfig.headers(), await nextConfig.redirects(), await nextConfig.rewrites()]
  const { mergedGuideRedirects } = await import('../../src/lib/guides/merged')
  const { retiredCategoryRedirects } = await import('../../src/lib/retired-categories')
  const content = new Set([...mergedGuideRedirects(), ...retiredCategoryRedirects()].map((r) => r.source))
  const accept = (rewrites.fallback[0]?.has?.[0] ?? null) as { type: string; key: string; value: string } | null
  if (accept?.key !== 'accept') throw new Error('next.config.ts: the fallback rewrite is not the Markdown one any more')
  // A rule over a list of pages is a page's own: Next keeps it, so it carries no expression.
  const all = <T extends { source: string }>(kind: 'header' | 'redirect' | 'rewrite', rules: T[]) => rules.map((r) => (hasPageList(r.source) ? r : withRegex(kind, r)))
  return {
    // In this order: when two rules set one header, the LAST matching rule wins.
    headers: all('header', headers),
    markdownAccept: { header: accept.key, wholeValuePattern: accept.value },
    redirects: all('redirect', redirects.filter((r) => !content.has(r.source))),
    rewrites: { beforeFiles: all('rewrite', rewrites.beforeFiles), afterFiles: all('rewrite', rewrites.afterFiles), fallback: all('rewrite', rewrites.fallback) },
  }
}

async function guard() {
  const { APP_REVIEW_GATES } = await import('../../src/lib/app-review-gates')
  const { IOS_APP_UNAVAILABLE } = await import('../../src/lib/ios-hide-visa')
  const { RAW_MARKS, ENCODED_MARKS } = await import('../../src/lib/link-junk')
  const { DOCS_HOST_LABELS } = await import('../../src/lib/docs-host')
  const { UCP_SUBDOMAIN } = await import('../../src/lib/ucp-host')
  const { TEACHER_SUBDOMAIN } = await import('../../src/lib/teachers/constants')
  const { SCHOOLS_SUBDOMAIN } = await import('../../src/lib/schools/constants')
  const { CLASSROOM_SUBDOMAIN, CLASSROOM_PATH } = await import('../../src/lib/classroom/constants')
  const { NextRequest } = await import('next/server')
  const p = proxyMod.__contract
  const appOrigins = list(p.APP_ORIGINS)

  const cspReportPath = /function isCspReport[^}]*pathname === '([^']+)'/.exec(parse(`${ROOT}/src/proxy.ts`).text)?.[1]
  if (!cspReportPath) throw new Error('src/proxy.ts: isCspReport() is not one exact path any more')
  process.env.EDGE_SECRET = ''
  const preflight = proxyMod.proxy(new NextRequest('https://eno.vn/api/listings', { method: 'OPTIONS', headers: { host: 'eno.vn', origin: appOrigins[0] } }))
  const cors = [...preflight.headers].filter(([k]) => k !== 'access-control-allow-origin' && !k.startsWith('x-middleware'))
  delete process.env.EDGE_SECRET

  return {
    writeOrigin: {
      methods: list(p.MUTATING),
      browserOrigins: ['https://eno.vn', 'https://www.eno.vn'].filter((origin) =>
        proxyMod.proxy(new NextRequest('https://eno.vn/api/listings', { method: 'POST', headers: { host: 'eno.vn', origin } })).status === 200),
      loopbackHosts: list(p.LOOPBACK),
      anyOriginPost: [cspReportPath],
      ownSubdomainPost: list(proxyMod.SUBDOMAIN_SELF_WRITES),
    },
    appCors: { origins: appOrigins, preflightStatus: preflight.status, headers: Object.fromEntries(cors) },
    edgePin: { header: 'x-eno-edge', env: 'EDGE_SECRET', pathPrefix: '/api', exempt: edgeExemptions(parse(`${ROOT}/src/proxy.ts`)) },
    clientIp: { offEdgeKey: ip.__contract.OFF_EDGE_BUCKET },
    iosGates: {
      env: 'NEXT_PUBLIC_APP_REVIEW_GATES',
      known: APP_REVIEW_GATES,
      passMethods: list(iosApi.__contract.ALLOWED_METHODS),
      refuses: {
        'ios-hide-visa': [...iosApi.IOS_HIDDEN_VISA_WRITE_PREFIXES, ...iosApi.IOS_HIDDEN_KYC_WRITE_PREFIXES],
        'ios-hide-kyc': iosApi.IOS_HIDDEN_KYC_WRITE_PREFIXES,
      },
      refusal: { status: 403, body: { error: IOS_APP_UNAVAILABLE } },
    },
    hosts: {
      base: hosts.storefrontBaseHost(PUBLIC_ENV.NEXT_PUBLIC_APP_URL),
      named: { teacher: TEACHER_SUBDOMAIN, ucp: UCP_SUBDOMAIN, schools: SCHOOLS_SUBDOMAIN, classroom: CLASSROOM_SUBDOMAIN, classroomPath: CLASSROOM_PATH, docs: DOCS_HOST_LABELS },
      infrastructureLabels: list(hosts.__contract.INFRA_SUBDOMAINS),
      handlePattern: re(handles.HANDLE_RE),
      handleLabel: 'lower case, underscores removed; refused when it is an infrastructure label, longer than 63, does not match the pattern, or is reserved (content-lists.json) as written or with - and _ removed',
    },
    siteFiles: re(p.APEX_FILE as RegExp),
    linkJunk: { raw: list(RAW_MARKS), encoded: ENCODED_MARKS },
    proxyMatcher: proxyMod.config.matcher,
    proxyMatcherRegexes: matcherRegexes(proxyMod.config.matcher),
  }
}

async function languages() {
  const L = await import('../../src/lib/i18n/langs')
  const pinned = await import('../../src/lib/lang-pinned')
  const { LANG_COOKIE, LANG_VARIANTS } = await import('../../src/lib/lang-variant')
  return {
    cookie: LANG_COOKIE,
    variants: LANG_VARIANTS,
    supported: L.LANGS,
    rightToLeft: L.RTL_LANGS,
    interfaceOnly: list(L.UI_ONLY_LANGS),
    listings: L.LISTING_LANGS,
    tagTable: L.LANG_TAG_TABLE,
    folders: Object.fromEntries(pinned.LIVE_FOLDERS.map((l) => [l, pinned.folderOf(l)])),
    indexedFolders: pinned.INDEXED_FOLDERS,
    folderFamilies: pinned.FOLDER_FAMILIES.map(re),
    folderExclude: pinned.FOLDER_EXCLUDE.map(re),
    viPrefixPaths: pinned.VI_PREFIX_PATHS,
    viRetiredPaths: pinned.VI_RETIRED_PATHS,
    viTwinFamilies: pinned.VI_TWIN_FAMILIES.map(re),
    viRowFamilies: pinned.VI_ROW_FAMILIES.map(re),
    viRetiredFamilies: pinned.VI_RETIRED_FAMILIES.map(re),
  }
}

/** Lists that grow with new guides and new pages, with the ones taken out of the patterns of http.json and languages.json. */
async function contentLists() {
  const { FIXED_LANG } = await import('../../src/lib/lang-pinned')
  const { FOLDER_MISSING } = await import('../../src/generated/folder-missing')
  const { mergedGuideRedirects } = await import('../../src/lib/guides/merged')
  const { retiredCategoryRedirects } = await import('../../src/lib/retired-categories')
  return {
    reservedHandles: list(handles.__contract.RESERVED).sort(),
    fixedLanguagePaths: FIXED_LANG,
    folderMissing: FOLDER_MISSING,
    redirects: [...retiredCategoryRedirects(), ...mergedGuideRedirects()],
  }
}

/** Run the real wrapper into each of its own answers and keep what came out. */
async function errors() {
  const { route, apiFail, ApiError } = await import('../../src/lib/api/handler')
  const { JSON_BODY_CAP } = await import('../../src/lib/api/body')
  const { z } = await import('zod')
  const errorsFile = parse(`${ROOT}/src/lib/api/errors.ts`)
  const codes = (name: string, file: typeof errorsFile) => {
    const m = new RegExp(`const ${name} = \\[([\\s\\S]*?)\\] as const`).exec(file.text.replace(/\/\*[\s\S]*?\*\/|\/\/.*$/gm, ''))
    if (!m) throw new Error(`${file.fileName}: ${name} is not a list any more`)
    return [...m[1].matchAll(/'([^']+)'/g)].map((x) => x[1])
  }
  const show = async (res: Response) => {
    const text = await res.text()
    return { status: res.status, headers: Object.fromEntries([...res.headers].sort(([a], [b]) => (a < b ? -1 : 1))), body: text }
  }
  const ok = async () => ({ ok: true })
  const post = (body: BodyInit | null, headers: Record<string, string> = {}) => new Request('https://eno.vn/api/x', { method: 'POST', body, headers })
  const get = (headers: Record<string, string> = {}) => new Request('https://eno.vn/api/x', { headers })
  const body = z.object({ id: z.string().min(1) })
  const bearer = { authorization: `Bearer ${STAND_IN.cron}` }

  const wrapper: Record<string, unknown> = {}
  wrapper['auth userId or profile, nobody signed in'] = await show(await route({ auth: 'profile' }, ok)(get()))
  wrapper['auth admin, not an admin'] = await show(await route({ auth: 'admin' }, ok)(get()))
  delete process.env.CRON_SECRET
  wrapper['auth cron, CRON_SECRET unset on the server'] = await show(await route({ auth: 'cron' }, ok)(get(bearer)))
  process.env.CRON_SECRET = STAND_IN.cron
  wrapper['auth cron, wrong token'] = await show(await route({ auth: 'cron' }, ok)(get({ authorization: 'Bearer wrong' })))
  wrapper['auth cron, right token'] = await show(await route({ auth: 'cron' }, ok)(get(bearer)))
  delete process.env.CRON_SECRET
  state.limited = true
  wrapper[`rate limited, window resets in ${state.resetSec} s`] = await show(await route({ rateLimit: { bucket: 'x', limit: 1, window: '1 m' } }, ok)(get()))
  state.limited = false
  wrapper['body missing'] = await show(await route({ body }, ok)(post(null)))
  wrapper['body not JSON'] = await show(await route({ body }, ok)(post('{')))
  wrapper['body fails validation'] = await show(await route({ body }, ok)(post('{"id":""}')))
  wrapper['body fails validation, the route names invalid_body'] = await show(await route({ body, invalidBodyCode: 'invalid_body' }, ok)(post('{}')))
  wrapper[`body over ${JSON_BODY_CAP} bytes`] = await show(await route({ body }, ok)(post(JSON.stringify({ id: 'a'.repeat(JSON_BODY_CAP) }))))
  wrapper['handler throws ApiError(not_found, 404)'] = await show(await route({}, async () => { throw new ApiError('not_found', 404) })(get()))
  wrapper['handler throws anything else'] = await show(await route({}, async () => { throw new Error('detail that must not leak') })(get()))
  wrapper['handler returns nothing'] = await show(await route({}, async () => undefined)(get()))
  wrapper['apiFail(code) with no status'] = await show(apiFail('bad_request'))

  return {
    codes: codes('ALL', errorsFile),
    servicesOnlyCodes: codes('SERVICES_ALL', parse(`${ROOT}/src/lib/api/errors-services.ts`)),
    jsonBodyCapBytes: JSON_BODY_CAP,
    // Checked in this order: caller, rate limit, body. `body` is the exact text.
    wrapper,
  }
}

/** The tables that put the marks back on Vietnamese typed without them (api/messages/translate). */
async function viRestore() {
  const { UNI, BIG } = await import('../../src/lib/vi-restore-data')
  const { PHRASES, WORDS, TAIL } = (await priv(import('../../src/lib/vi-restore'))).__contract
  return { phrases: PHRASES, words: WORDS, tail: TAIL, uni: UNI, big: BIG }
}

/** Every sentence eno offers for one tap, in both languages; the first messages by name as well. */
async function oneTap() {
  const { ONE_TAP_PHRASES } = await import('../../src/lib/chat-phrases')
  const { quickChatOpener, teacherOpener } = await import('../../src/lib/teachers/first-message')
  const both = (f: (tr: (en: string, vi: string) => string) => string) => ({ en: f((en) => en), vi: f((_en, vi) => vi) })
  return {
    firstMessage: {
      item: both((t) => quickChatOpener(null, t)),
      job: both((t) => quickChatOpener('job', t)),
      person: both((t) => teacherOpener(t, 'hire', 'person')),
      schoolHire: both((t) => teacherOpener(t, 'hire', 'school')),
      schoolCover: both((t) => teacherOpener(t, 'cover', 'school')),
    },
    phrases: ONE_TAP_PHRASES,
  }
}

function rateLimits() {
  return {
    note: 'A limit is shared by the two servers only when bucket AND key are byte-equal. {"expr"} = decided at run time; read the file. key = the source of the argument.',
    sites: allLimitSites(),
  }
}

async function rum() {
  const s = await import('../../src/lib/rum/shared')
  return {
    version: s.RUM_VERSION, routes: s.RUM_ROUTES, metrics: s.RUM_METRICS, colos: s.RUM_COLOS, edgeStates: s.RUM_EDGE_STATES,
    appCache: s.RUM_APP_CACHE, lcpKinds: s.RUM_LCP_KINDS, clsWhere: s.RUM_CLS_WHERE, clsWhat: s.RUM_CLS_WHAT, clsWhen: s.RUM_CLS_WHEN,
    edges: s.RUM_EDGES, max: s.RUM_MAX, maxNavs: s.RUM_MAX_NAVS,
  }
}

/** A value under one of these names would be a secret; none of them is part of the environment this runs in. */
function refuseSecrets(name: string, text: string): void {
  const bad = /-----BEGIN|\bsk-(?:ant|proj|live)|\bAIza[0-9A-Za-z_-]{20}|\bsb_secret_|\beyJ[\w-]{20,}\.|postgres(?:ql)?:\/\/|@(?:gmail|eno)\.\w+/.exec(text)
  if (bad) throw new Error(`${name}: refusing to write something that looks like a secret or a person's address near "${text.slice(Math.max(0, bad.index - 40), bad.index)}"`)
}

/** What each landing page's rail selects by: every src/app/[lang]/<page>/landing-target.ts, by its page. */
async function landingTargets() {
  const dir = `${ROOT}/src/app/[lang]`
  const pages = readdirSync(dir).filter((page) => existsSync(`${dir}/${page}/landing-target.ts`)).sort()
  return Object.fromEntries(await Promise.all(pages.map(async (page) => [page, (await import(`${dir}/${page}/landing-target`)).LANDING_TARGET])))
}

/** The fixed lines and word lists of the concierge in its nine languages besides English; each pattern is the source of a JavaScript expression. */
async function conciergeLexicon() {
  const { LEXICON, EN_SPEECH_BAN } = await import('../../src/lib/concierge/i18n/lexicon')
  return { LEXICON, EN_SPEECH_BAN }
}

/** The skills of /api/mcp as built: text, digest and size. */
async function mcpSkills() {
  const { listSkills, readSkill } = await import('@/lib/mcp/skills')
  const open = new Set(listSkills({ ads: false }).map((e) => e.uri))
  return { skills: listSkills({ ads: true }).map((e) => ({ ...e.frontmatter, ads: !open.has(e.uri), uri: e.uri, digest: e.resources[0].digest, size: e.resources[0].size, text: readSkill(e.uri, { ads: true })!.contents[0].text })) }
}

/** What /api/mcp/search says of its tools, and the note a GoPlus apartment's description starts with. */
async function mcpSearch() {
  const { searchToolDescriptors } = await import('@/app/api/mcp/search/tools')
  const { GOPLUS_TENANT_NOTE_EN } = await import('@/lib/goplus-listing')
  return { tools: searchToolDescriptors(), tenantNote: GOPLUS_TENANT_NOTE_EN }
}

/** The five ad tools as tools/list shows them (src/lib/mcp/ad-tools.ts through tools.ts' schema post-processing). */
async function mcpAdTools() {
  const { toolDescriptors } = await import('@/lib/mcp/tools')
  const { AD_TOOLS } = await import('@/lib/mcp/ad-tools')
  const names = new Set(AD_TOOLS.map((t) => t.name))
  return toolDescriptors().filter((t) => names.has(t.name))
}

/** The MCP Apps card page with its two per-site parts left open (src/lib/mcp/apps.ts). */
async function mcpApps() {
  const { listingCardsHtml } = await import('@/lib/mcp/apps')
  const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
  const { SITE_NAME } = await import('@/lib/edition')
  const cfg = JSON.stringify({ site: new URL(OAUTH_ISSUER).origin, siteName: SITE_NAME })
  const cardsPage = listingCardsHtml().replace(cfg, () => '__CFG__').replace(`<title>${SITE_NAME} listings`, '<title>__SITE_NAME__ listings')
  if (!cardsPage.includes('__CFG__') || !cardsPage.includes('__SITE_NAME__')) throw new Error('mcp-apps: the card page no longer has its two per-site parts')
  return { cardsPage }
}

/** The six chat tools of the signed-in MCP server, as tools/list prints them, with what the server itself reads of each. */
async function mcpMessagingTools() {
  const { toolDescriptors } = await import('@/lib/mcp/tools')
  const { MESSAGING_TOOLS } = await import('@/lib/mcp/messaging-tools')
  const listed = new Map(toolDescriptors().map((d) => [d.name, d]))
  return { tools: MESSAGING_TOOLS.map((t) => ({ ...listed.get(t.name)!, scope: t.scope, retired: Object.entries(t.retired ?? {}) })) }
}

/** The 15 shop tools of the signed-in MCP server, as tools/list prints them, with what the server itself reads of each. */
async function mcpShopTools() {
  const { TOOLS, toolDescriptors } = await import('@/lib/mcp/tools')
  const { MESSAGING_TOOLS } = await import('@/lib/mcp/messaging-tools')
  const { AD_TOOLS } = await import('@/lib/mcp/ad-tools')
  const listed = new Map(toolDescriptors().map((d) => [d.name, d]))
  const others = new Set([...MESSAGING_TOOLS, ...AD_TOOLS].map((t) => t.name))
  const { DELETE_HOLD_MESSAGE } = await import('@/lib/core/listings')
  // The one long sentence that tools.ts writes inline.
  const licence = /throw new ToolError\(e\.code, '(This reads as[^'\n]*)'\)/.exec(readFileSync(new URL('../../src/lib/mcp/tools.ts', import.meta.url), 'utf8'))
  if (!licence) throw new Error('the provider licence sentence of create_listing is gone')
  return { providerLicenceRequired: licence[1], deleteHoldMessages: DELETE_HOLD_MESSAGE, tools: TOOLS.filter((t) => !others.has(t.name)).map((t) => ({ ...listed.get(t.name)!, scope: t.scope, retired: Object.entries(t.retired ?? {}) })) }
}

/** The A2A Agent Card with placeholders for what a deployment says of itself. */
async function a2aCard() {
  const { agentCard } = await import('@/lib/a2a/agent')
  const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
  const { SITE_NAME } = await import('@/lib/edition')
  const { COMPANY } = await import('@/lib/site-legal')
  return JSON.parse(JSON.stringify(agentCard()).replaceAll(OAUTH_ISSUER, '{{issuer}}').replaceAll(SITE_NAME, '{{site}}').replaceAll(COMPANY.nameEn, '{{company}}'))
}

/** The ODP Service Document and the words of eno.vn's own offering; the site's address, the prices and the days are left open. */
async function odpContract() {
  const { serviceDocument, listOfferings } = await import('../../src/lib/odp/service')
  const { OAUTH_ISSUER } = await import('../../src/lib/api/oauth')
  const { BANK_PERIOD } = await import('../../src/lib/ads/bank-periods')
  const { formatMoneyFull, moneyLocale } = await import('../../src/lib/vnd')
  const service = JSON.stringify(serviceDocument()).replaceAll(`${OAUTH_ISSUER}/`, '{origin}/')
  const ad = ((await listOfferings(new URL('https://x.invalid/?limit=1&representation=full'))).items as Record<string, string>[])[0]
  let description = ad.description
  for (const p of ['week', 'month', 'quarter'] as const) {
    const { days, priceVnd } = BANK_PERIOD[p]
    const said = `${formatMoneyFull(priceVnd, '₫', moneyLocale('en'))} for ${days} days`
    if (!description.includes(said)) throw new Error(`odp: the ad no longer says "${said}"`)
    description = description.replace(said, `{${p}Price} for {${p}Days} days`)
  }
  return { service: JSON.parse(service), adName: ad.name, adDescription: description }
}

/** The words of `GET /agents.md`, with the site's address and the tool list left open (rust/crates/eno-agents). */
async function agentsMd() {
  const { GET } = await import('../../src/app/md/agents/route')
  const { SITE_ORIGIN } = await import('../../src/app/md/markdown-response')
  const { mainToolDescriptors } = await import('../../src/lib/mcp/all-tools')
  const list = mainToolDescriptors().map((t) => `- \`${t.name}\` — ${t.description}`).join('\n')
  const text = await (await GET()).text()
  const body = text.slice(text.indexOf('\n---\n\n') + 6)
  if (!body.startsWith('# ') || !body.includes(list)) throw new Error('agents-md.json: the tool list is not in the document')
  return { body: body.replace(list, () => '{TOOLS}').replaceAll(SITE_ORIGIN, '{SITE_ORIGIN}') }
}

/** The words of /md/privacy, /md/terms and /md/not-found, and the pages that have a .md twin (rust/crates/eno-agents). */
async function mdPages() {
  const { SITE_ORIGIN } = await import('../../src/app/md/markdown-response')
  const open = (s: string) => s.replaceAll(SITE_ORIGIN, '{SITE_ORIGIN}')
  const text = async (route: Promise<{ GET: () => Response | Promise<Response> }>) => (await (await route).GET()).text()
  const terms = await text(import('../../src/app/md/terms/route'))
  const line = terms.split('\n').find((l) => l.startsWith('Version in force: '))
  if (!line) throw new Error('md-pages.json: /md/terms has no version line any more')
  return {
    note: 'The words of /md/privacy, /md/terms and /md/not-found, and the pages that have a .md twin (rust/crates/eno-agents).',
    privacy: open(await text(import('../../src/app/md/privacy/route'))),
    terms: open(terms.replace(line, () => '{VERSION_LINE}')),
    notFound: open(await text(import('../../src/app/md/not-found/route'))),
    twinRoots: ((nextConfig as unknown as { env: { ENO_TWIN_ROOTS: string } }).env.ENO_TWIN_ROOTS).split(',').filter(Boolean),
  }
}

/** The fixed parts of /webmcp.js: the script around the read tools' lines, the two write tools' lines, the short descriptions and the answers. */
async function webmcp() {
  const { buildWebmcpScript, SITE_TEXT_ONLY_TOOLS, WEBMCP_DESCRIPTIONS, WEBMCP_OUTPUTS } = await import('@/lib/webmcp-script')
  const empty = buildWebmcpScript([])
  const mark = '\n    register('
  const at = empty.indexOf(mark)
  const end = empty.indexOf('\n', empty.lastIndexOf(mark) + 1)
  return { head: empty.slice(0, at), writes: empty.slice(at + 1, end), tail: empty.slice(end), descriptions: WEBMCP_DESCRIPTIONS, outputs: WEBMCP_OUTPUTS, siteTextOnly: [...SITE_TEXT_ONLY_TOOLS] }
}

async function conciergeUnderstand() {
  const u = await import('../../src/lib/concierge/understand')
  const { WORDS } = await import('../../src/lib/concierge/converse-words')
  return {
    enNumber: Object.entries(u.EN_NUMBER), viNumber: Object.entries(u.VI_NUMBER), clues: u.CLUES, jobAisles: u.JOB_AISLES, notAClue: u.NOT_A_CLUE,
    rent: u.RENT, buy: u.BUY, cheap: u.CHEAP, newest: u.NEWEST, dearest: u.DEAREST, free: u.FREE, asking: list(u.ASKING),
    askingAtEnds: list(u.ASKING_AT_ENDS), alsoVietnamese: list(u.ALSO_VIETNAMESE), cityNames: u.CITY_NAMES, namedAisles: u.NAMED_AISLES,
    rented: u.RENTED, meant: WORDS,
  }
}

/** The shelves' names that a language folder's own files hold, for a shelf without a row in the table (ui-dict.server.ts). */
async function conciergeNames() {
  const { NAMED_AISLES } = await import('../../src/lib/concierge/understand')
  const { folderCopy } = await import('../../src/lib/i18n/article-text')
  const { LIVE_FOLDERS } = await import('../../src/lib/lang-pinned')
  const { TAXONOMY } = await import('../../src/lib/taxonomy')
  const shelves = NAMED_AISLES.map(([category, sub]) => { const c = TAXONOMY.find((x) => x.slug === category); return sub ? c?.subcategories.find((x) => x.slug === sub)?.name : c?.name })
  const out: Record<string, Record<string, string>> = {}
  for (const lang of LIVE_FOLDERS) { const copy = await folderCopy(lang); out[lang] = Object.fromEntries(shelves.flatMap((en) => (en && Object.hasOwn(copy, en) ? [[en, copy[en]]] : []))) }
  return out
}

/** The tools /api/webmcp/used counts. */
async function webmcpUsed() {
  const { WEBMCP_TOOL_NAMES } = await import('../../src/lib/webmcp-script')
  return [...WEBMCP_TOOL_NAMES]
}

async function electronicsSpecs() {
  const { SPECS, COMPAT_DISPLAY_PREFIXES } = await import('../../src/lib/electronics-specs')
  return { specs: SPECS, compatDisplayPrefixes: COMPAT_DISPLAY_PREFIXES }
}

/** The wording that runtime code refuses (copy-rules.ts). Bun writes non-ASCII letters of `.source` as escapes. */
async function copyRules() {
  const { RETIRED_TRUST_CLAIMS, TEACHERS_COUNSEL_WORDS } = await import('../../src/lib/copy-rules')
  const { regexSourceText } = await import('../../src/lib/regex-source')
  const r = (x: RegExp) => ({ source: regexSourceText(x.source, x.flags), flags: x.flags })
  return { retiredTrustClaims: RETIRED_TRUST_CLAIMS.map(r), teachersCounselWords: r(TEACHERS_COUNSEL_WORDS) }
}

/** What the model is told when it drafts an avatar's persona, and must answer (eno-classroom: persona_ai.rs). */
async function classroomPersona() {
  const { personaAsk } = await import('../../src/lib/classroom/persona-ai')
  const { DEFAULT_TRAITS } = await import('../../src/lib/classroom/persona')
  const ask = personaAsk({ avatarName: '', traits: DEFAULT_TRAITS, facts: [], ownText: '' })
  return { note: 'The avatar persona drafted by the model (eno-classroom: persona_ai.rs).', instruction: ask.system, schema: ask.schema }
}

const pageLists: string[][] = []
const files: Record<string, unknown> = {
  'http.json': takePageLists(await http(), pageLists),
  'guard.json': await guard(),
  'languages.json': takePageLists(await languages(), pageLists),
  'content-lists.json': { ...await contentLists(), pageLists },
  'errors.json': await errors(),
  'rate-limits.json': rateLimits(),
  'vi-restore.json': await viRestore(),
  'one-tap.json': await oneTap(),
  'guard-cases.json': await guardCases(proxyMod.proxy, proxyMod.config, nextConfig),
  'rum.json': await rum(),
  'documents.json': await documents(),
  'geo.json': await geoData(),
  'geo-cases.json': await geoCases(),
  'concierge-lexicon.json': await conciergeLexicon(),
  'concierge-understand.json': await conciergeUnderstand(),
  'concierge-names.json': await conciergeNames(),
  'webmcp-used.json': await webmcpUsed(),
  'copy-rules.json': await copyRules(),
  'classroom-persona.json': await classroomPersona(),
  'partner-stores.json': (await import('../../src/lib/partner-stores')).PARTNER_STORES,
  'iso-alpha3.json': [...(await import('../../src/lib/payments/eligibility')).ISO_ALPHA3],
  'vn-banks.json': (await import('../../src/lib/payments/vn-banks')).VN_BANKS,
  'landing-targets.json': await landingTargets(),
  'electronics-specs.json': await electronicsSpecs(),
  'mcp-skills.json': await mcpSkills(),
  'coffee-rows.json': Object.entries((await import('../../src/lib/coffee-sync')).COFFEE_ROWS),
  'a2a-card.json': await a2aCard(),
  'agents-md.json': await agentsMd(),
  'md-pages.json': await mdPages(),
  'odp.json': await odpContract(),
  // tools/list of /api/ucp/mcp.
  'ucp-mcp-tools.json': (await import('../../src/lib/ucp/mcp')).ucpMcpDescriptors(),
  'webmcp.json': await webmcp(),
  'mcp-ad-tools.json': await mcpAdTools(),
  'mcp-apps.json': await mcpApps(),
  'mcp-docs-tools.json': (await import('@/lib/mcp/docs-tools')).docsToolDescriptors(),
  'mcp-messaging-tools.json': await mcpMessagingTools(),
  'mcp-search.json': await mcpSearch(),
  'mcp-shop-tools.json': await mcpShopTools(),
  ...await tables(),
  'rental-size-pages.json': { closedToForeigners: (await import('../../src/lib/goplus-seller')).GOPLUS_SELLER_ID, pages: (await import('../../src/lib/rental-size-pages')).RENTAL_SIZE_PAGES },
  'rever-buildings.json': (await import('../../src/generated/rever-buildings')).REVER_BUILDINGS,
  'delete-hold-copy.json': (await import('../../src/lib/delete-hold-copy')).DELETE_HOLD_COPY,
  'mt-words.json': mtWordsData,
  'sources.json': sources(),
}

/** One case, rule or call per line, so that a changed one is a one-line diff. */
function layout(v: unknown, depth = 0, room = 160): string {
  const flat = JSON.stringify(v)
  if (flat.length <= room || depth >= 3 || typeof v !== 'object' || v === null) return flat
  const pad = ' '.repeat(depth + 1)
  const rows = Array.isArray(v) ? v.map((x) => layout(x, depth + 1, 700)) : Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => `${JSON.stringify(k)}: ${layout(x, depth + 1)}`)
  const [open, close] = Array.isArray(v) ? '[]' : '{}'
  return `${open}\n${rows.map((r) => pad + r).join(',\n')}\n${' '.repeat(depth)}${close}`
}

const check = process.argv.includes('--check')
const strict = process.argv.includes('--strict')
const dir = process.argv.find((a) => a.startsWith('--dir='))?.slice(6) ?? OUT // another folder, for the test of --check itself
let stale = 0
/** What a guide or tool carry changes, and what a script writes anew from the site's data. */
const CONTENT = new Set(['content-lists.json', 'guides.json', 'teach-guides.json', 'marketplace-guides.json', 'phone-guides.json', 'page-pictures.json', 'tools-registry.json', 'tools-content.json', 'model-lineage.json', 'school-logos.json', 'ui-strings.json'])
/** Files that every address needs, and by group of rust/routes.toml those that its routes read. A group that is on must stand here. */
const EVERY = ['errors.json', 'fixed-answers.json', 'guard-cases.json', 'guard.json', 'http.json', 'languages.json', 'rate-limits.json', 'sources.json']
const GEO = ['geo-cases.json', 'geo.json']
const SITEMAP = ['guides.json', 'teach-guides.json', 'marketplace-guides.json', 'phone-guides.json', 'tools-registry.json', 'tools-content.json', 'help-topics.json', 'regulations-change-log.json', 'landing-targets.json', 'taxonomy.json', 'listings-districts.json', 'district-words.json', 'i18n.json', 'rental-size-pages.json']
/** A sitemap that is on lists what these hold: a guide carry without a new export is then an error, not a note. */
const LISTED = new Set(['guides.json', 'teach-guides.json', 'marketplace-guides.json', 'phone-guides.json', 'tools-registry.json', 'tools-content.json'])
/** What a partner's listing passes before it is stored: words, photos, models, translation, the search index. */
const PARTNER_WRITES = ['ad-banned.json', 'brand-icons.json', 'compliance-texts.json', 'delete-hold-copy.json', 'electronics-specs.json', 'enforcement-notices.json', 'feed.json', 'i18n.json', 'job-listing.json', 'language-names.json', 'listing-photo.json', 'listings-districts.json', 'moderation-prompt.json', 'mt-job.json', 'mt-words.json', 'partner-shops.json', 'partner-stores.json', 'price-rules.json', 'publish-refusals.json', 'publish-words.json', 'retired-imports.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json', 'teacher-places.json', 'vertex-search.json', 'watermark.json']
const READS: Record<string, string[]> = {
  'categories': ['feed.json', 'small-lists.json', 'taxonomy.json'], 'businesses-top': ['i18n.json', 'small-lists.json', 'taxonomy.json'], 'sellers-id': ['i18n.json', 'small-lists.json', 'taxonomy.json'], 'availability-skip': [], 'webmcp-used': ['webmcp-used.json'],
  'brand-logo-by-slug': ['brand-icons.json'],
  'agent-search': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'mcp-search.json', 'model-lineage.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json', 'guides.json'],
  'search-understand': ['concierge-names.json', 'concierge-understand.json', 'ui-strings.json', 'district-words.json', 'electronics-specs.json', 'feed.json', 'geo.json', 'geo-places.json', 'i18n.json', 'listings-districts.json', 'model-lineage.json', 'picker-provinces.json', 'rever-buildings.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json', 'teacher-places.json'],
  'webmcp': ['chat-lines.json', 'content-lists.json', 'copy-rules.json', 'electronics-specs.json', 'feed.json', 'i18n.json', 'mcp-messaging-tools.json', 'mcp-shop-tools.json', 'partner-shops.json', 'publish-words.json', 'seats-and-shelves.json', 'severe-abuse-words.json', 'small-lists.json', 'taxonomy.json', 'vi-restore.json'],
  'canary': [], 'health': [], 'fx': [], 'translate': ['i18n.json'],
  'geo': GEO, 'geo-boundaries': GEO, 'geo-boundary': GEO, 'geo-ward-areas': GEO, 'geocode-search': GEO, 'geocode-suggest': GEO, 'reverse-geocode': GEO,
  'ads': ['documents.json'], 'schemamap': ['documents.json'], 'openapi': ['openapi.json', 'documents.json'], 'app-link': ['app-page.json'],
  'auth-md': ['auth-md.json'], 'pricing-md': ['pricing-md.json'], 'md-legal': ['md-pages.json'], 'md-twin': ['md-pages.json'],
  'agents-md': ['agents-md.json'], 'index-md': ['llms-txt.json', 'geo.json', 'picker-provinces.json', 'guides.json', 'teach-guides.json', 'taxonomy.json', 'tools-content.json', 'tools-registry.json'], 'llms-full': ['llms-txt.json', 'geo.json', 'picker-provinces.json', 'guides.json', 'teach-guides.json', 'taxonomy.json', 'tools-content.json', 'tools-registry.json'], 'llms-sections': ['llms-txt.json', 'geo.json', 'picker-provinces.json', 'guides.json', 'teach-guides.json', 'taxonomy.json', 'tools-content.json', 'tools-registry.json'], 'md-home': ['llms-txt.json', 'geo.json', 'picker-provinces.json', 'guides.json', 'teach-guides.json', 'taxonomy.json', 'tools-content.json', 'tools-registry.json', 'listings-districts.json', 'feed.json', 'i18n.json', 'district-words.json', 'electronics-specs.json', 'geo-places.json', 'model-lineage.json', 'rever-buildings.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'teacher-places.json'], 'promo-slides': ['promo-slides.json'], 'robots': ['robots-txt.json'],
  // Launch wave L1.
  'listing-documents': ['product-feed.json', 'taxonomy.json'],
  'native-widget': ['i18n.json'],
  'llms': ['llms-txt.json', 'geo.json', 'picker-provinces.json', 'guides.json', 'teach-guides.json', 'taxonomy.json', 'tools-content.json', 'tools-registry.json'],
  // Its tables are byte copies of src/content/teacher-cost-index, which sources.json watches.
  'teacher-cost-csv': [],
  'price-guidance': ['taxonomy.json'],
  'shop-feeds': ['product-feed.json', 'taxonomy.json', 'partner-shops.json', 'small-lists.json', 'i18n.json', 'district-words.json', 'listings-districts.json'],
  'well-known-oauth': [], 'well-known-mcp': [], 'well-known-apple': [], 'well-known-files': [],
  'well-known-cards': ['a2a-card.json', 'mcp-ad-tools.json', 'mcp-docs-tools.json', 'mcp-messaging-tools.json', 'mcp-search.json', 'mcp-shop-tools.json'],
  'well-known-ucp': [], 'webmcp-js': ['mcp-search.json', 'webmcp.json'],
  // Public reads that follow the launch waves.
  'v1-status': [], 'v1-root': [], 'v1-root-refusals': [], 'v1-sandbox': ['sandbox.json', 'geo.json', 'i18n.json', 'small-lists.json', 'taxonomy.json'], 'auth-providers': [],
  'category-rails': ['feed.json', 'i18n.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json'],
  'home-cards': ['i18n.json', 'small-lists.json', 'taxonomy.json'],
  'recommendations': ['feed.json', 'i18n.json', 'small-lists.json', 'taxonomy.json'],
  'search-suggest': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'model-lineage.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json'],
  'sitemap-listings': ['i18n.json'],
  'sitemap-root': SITEMAP, 'sitemap-pages': SITEMAP, 'listing-images': [],
  'listings-map': ['district-words.json', 'feed.json', 'geo.json', 'geo-places.json', 'i18n.json', 'listings-districts.json', 'model-lineage.json', 'rever-buildings.json', 'school-logos.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json', 'teacher-places.json'],
  'brand-models': ['small-lists.json'],
  'listings-feed': ['district-words.json', 'electronics-specs.json', 'feed.json', 'geo.json', 'geo-places.json', 'i18n.json', 'listings-districts.json', 'model-lineage.json', 'picker-provinces.json', 'rever-buildings.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json', 'teacher-places.json'],
  'listings-buildings': ['district-words.json', 'electronics-specs.json', 'feed.json', 'geo.json', 'geo-places.json', 'i18n.json', 'listings-districts.json', 'model-lineage.json', 'picker-provinces.json', 'rever-buildings.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json', 'teacher-places.json'],
  'brands': ['brand-icons.json', 'small-lists.json'], 'brand-logo': ['brand-icons.json'],
  // What a signed-in person reads.
  'notifications': [], 'conversations': [], 'conversations-unread': [], 'me': [], 'saved-listings': [],
  'dashboard': ['dispute-copy.json', 'i18n.json', 'small-lists.json', 'taxonomy.json', 'teacher-places.json'],
  'calls-config': ['calls-protocol.json'],
  'calls-reads': ['calls-protocol.json'], 'calls-writes': ['calls-protocol.json', 'chat-lines.json', 'seats-and-shelves.json'],
  // Uploads.
  'upload': [], 'upload-video': [], 'upload-video-transcode': [],
  // What a signed-in person writes.
  'saved-listings-write': [], 'notifications-read': [], 'notifications-delete': [], 'feedback': [], 'price-alerts': [], 'consent': [],
  'typing': [], 'conversation-hide': [], 'message-unsend': [], 'offer-answer': [], 'message-send': [], 'thread-read': ['small-lists.json', 'taxonomy.json'], 'chat-begin': ['small-lists.json', 'taxonomy.json'], 'reactions': ['small-lists.json'], 'report-supplement': [],
  'disputes': ['reported-content.json'], 'disputes-write': ['dispute-copy.json'], 'blocked-shops': [],
  'report': ['dispute-copy.json', 'reported-content.json', 'i18n.json'], 'report-appeal': ['dispute-copy.json'],
  'search-resolve': ['small-lists.json', 'taxonomy.json'], 'search-trending': ['search-synonyms.json', 'small-lists.json', 'taxonomy.json'], 'search-log': [],
  // Everyday settings of a signed-in person.
  'saved-searches': ['district-words.json', 'i18n.json', 'listings-districts.json', 'taxonomy.json'],
  'saved-searches-write': ['district-words.json', 'i18n.json', 'listings-districts.json', 'taxonomy.json'],
  'saved-searches-change': [], 'mail-switches': [], 'profile-language': ['i18n.json'], 'push-browser': [], 'push-app': [],
  'handle-check': ['content-lists.json'], 'handle-claim': ['content-lists.json'], 'profile-edit': [], 'shop-edit': [],
  'listing-status': [], 'listing-sold': [], 'listing-delete': [],
  'concierge-config': [], 'staff-link': [], 'sale-question': [], 'shop-buy': ['guard.json', 'content-lists.json'],
  // Teachers, schools and the search of the assistants.
  'ask': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'mcp-search.json', 'model-lineage.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json'],
  'schools-state': [], 'schools-own': [], 'schools-write': ['publish-words.json'], 'school-review-write': ['publish-words.json'],
  'teachers-own': ['listings-districts.json', 'teacher-names.json', 'teacher-places.json'], 'teachers-own-write': [],
  'teacher-draft-write': ['listings-districts.json', 'teacher-names.json', 'teacher-places.json'],
  'teacher-contact': ['guard.json', 'seats-and-shelves.json'], 'teacher-files': ['guard.json', 'seats-and-shelves.json'],
  // The checkout of UCP: whether a listing can be advertised is the public detail of the assistants and the feed's own filter.
  'ucp-checkout': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'mcp-search.json', 'model-lineage.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json'],
  'ucp-checkout-session': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'mcp-search.json', 'model-lineage.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json'],
  // Partners and AI agents.
  'openapi-sandbox': ['openapi-sandbox.json'], 'partner-shop': [], 'partner-webhooks': [], 'partner-analytics': [],
  'partner-listings': ['i18n.json', 'small-lists.json', 'taxonomy.json'],
  'partner-webhook-end': [], 'partner-webhook-new': [], 'partner-shop-edit': ['ad-banned.json', 'publish-words.json'], 'partner-media': ['watermark.json'],
  'partner-changes': PARTNER_WRITES, 'partner-posts': PARTNER_WRITES,
  'mcp': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'mcp-ad-tools.json', 'mcp-apps.json', 'mcp-docs-tools.json', 'mcp-messaging-tools.json', 'mcp-search.json', 'mcp-shop-tools.json', 'mcp-skills.json', 'model-lineage.json', 'search-synonyms.json', 'small-lists.json', 'taxonomy.json'],
  'mcp-search': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'mcp-apps.json', 'mcp-search.json', 'model-lineage.json', 'search-synonyms.json', 'small-lists.json', 'taxonomy.json'],
  // The same server at two more addresses.
  'mcp-chatgpt': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'mcp-ad-tools.json', 'mcp-apps.json', 'mcp-docs-tools.json', 'mcp-messaging-tools.json', 'mcp-search.json', 'mcp-shop-tools.json', 'mcp-skills.json', 'model-lineage.json', 'search-synonyms.json', 'small-lists.json', 'taxonomy.json'],
  'mcp-ads': ['district-words.json', 'feed.json', 'i18n.json', 'listings-districts.json', 'mcp-ad-tools.json', 'mcp-apps.json', 'mcp-docs-tools.json', 'mcp-messaging-tools.json', 'mcp-search.json', 'mcp-shop-tools.json', 'mcp-skills.json', 'model-lineage.json', 'search-synonyms.json', 'small-lists.json', 'taxonomy.json'],
  'mcp-docs': ['mcp-docs-tools.json'], 'mcp-cards': [], 'mcp-clients': [],
  // Steps of a sign-in that make no session.
  'native-config': [], 'sign-in-carry': ['teacher-places.json'], 'handoff-url': [], 'handoff': [], 'apple-nonce': [],
  // Signing in by mail and with a password, and out.
  'otp-channel': [], 'signed-out': [], 'native-session': [], 'verify-code': [], 'email-link': ['email-sender.json'], 'password': [],
  // The account itself, and who a seller is.
  'business-intake': [], 'account-read': [], 'account-type': ['content-lists.json', 'publish-words.json'], 'account-export': ['compliance-texts.json'], 'account-delete': ['calls-protocol.json', 'chat-lines.json'],
  'seller-identity-status': [], 'seller-verification': [], 'seller-identity-challenge': ['compliance-texts.json'], 'seller-verification-submit': [],
  'seller-verification-documents': [], 'seller-identity-documents': [], 'seller-identity-submit': ['iso-alpha3.json', 'small-lists.json', 'taxonomy.json'],
  // The AI helpers.
  'ai-rephrase': [], 'ai-visual-search': ['taxonomy.json'], 'ai-classify': ['taxonomy.json'],
  'ai-concierge': ['concierge-brief.json', 'concierge-guards.json', 'concierge-lexicon.json', 'electronics-specs.json', 'feed.json', 'i18n.json', 'language-names.json', 'search-synonyms.json', 'seats-and-shelves.json', 'small-lists.json', 'taxonomy.json', 'vertex-search.json'],
  // The classroom: what a teacher sets up.
  'classroom-tutor-reads': ['classroom-constants.json', 'classroom-persona.json', 'classroom-report.json', 'classroom-texts.json'], 'classroom-tutor-new': ['classroom-constants.json', 'classroom-persona.json', 'classroom-report.json', 'classroom-texts.json', 'publish-words.json'], 'classroom-tutor-changes': ['classroom-constants.json', 'classroom-persona.json', 'classroom-report.json', 'classroom-texts.json', 'publish-words.json'],
  'classroom-write-with-ai': ['classroom-constants.json', 'classroom-persona.json', 'classroom-texts.json', 'publish-words.json', 'teacher-places.json'], 'classroom-likeness': ['classroom-constants.json', 'classroom-texts.json'],
  'classroom-room-upload': ['classroom-constants.json', 'classroom-room-check.json'], 'classroom-room-removal': [],
  'classroom-own-voice': ['classroom-constants.json', 'classroom-texts.json'], 'classroom-own-voice-changes': ['classroom-constants.json', 'classroom-texts.json'], 'classroom-own-voice-writes': ['classroom-constants.json', 'classroom-texts.json'],
  'classroom-face': ['classroom-constants.json', 'classroom-persona.json', 'classroom-report.json', 'classroom-texts.json'], 'classroom-voice-sample': ['classroom-constants.json'],
  // A shop's own ads with their figures.
  'own-ads': [],
  // Launch wave L2.
  'csp-report': [], 'signup-prompt': [], 'site-stats': [], 'listing-view': ['small-lists.json'],
  'track-view': ['i18n.json', 'languages.json', 'language-names.json'],
  'track-outcome': ['i18n.json', 'languages.json', 'language-names.json'],
  'track-rental-journey': ['district-words.json', 'listings-districts.json'],
  'page-speed': ['rum.json'],
  'page-visits': ['guard.json', 'content-lists.json'],
}
const routesFile = process.argv.find((a) => a.startsWith('--routes='))?.slice(9) ?? `${ROOT}/rust/routes.toml`
const groupsOn = readFileSync(routesFile, 'utf8').split(/^\[\[group\]\]/m).slice(1).filter((g) => !/^on = false\s*(?:#.*)?$/m.test(g)).map((g) => /^name = "([^"]+)"/m.exec(g)?.[1] ?? '(no name)')
/** A difference in any other file is only a note: work on the site is not held up by code that nobody can reach yet. */
const SERVED = new Set([...EVERY, ...groupsOn.flatMap((g) => READS[g] ?? [])])
for (const name of [...EVERY, ...Object.values(READS).flat()]) if (!Object.hasOwn(files, name)) throw new Error(`READS names ${name}, which this script does not write`)
for (const g of check ? groupsOn.filter((g) => !Object.hasOwn(READS, g)) : []) {
  stale++
  console.error(`✗ rust/routes.toml: the group ${g} is on, but READS in scripts/contract/export.ts does not say which files its routes read`)
}
let otherSource = false
for (const [name, value] of Object.entries(files)) {
  if (value === null) {
    if (!check || strict || SERVED.has(name)) throw mtWordsError
    console.log(`· ${name}: ${mtWordsError instanceof Error ? mtWordsError.message : mtWordsError}; no address of the Rust service reads it yet`)
    continue
  }
  const text = `${layout(value)}\n`
  if (JSON.stringify(JSON.parse(text)) !== JSON.stringify(value)) throw new Error(`${name}: the layout changed the data`)
  // Every mail shows the company's own address, and so do the interface and the Markdown of the legal pages: that one address, in those three files.
  const checked = name === 'email-sender.json' ? text.replace('"email": "support@eno.vn"', '') : name === 'ui-strings.json' || name === 'md-pages.json' ? text.replace(/\bsupport@eno\.vn\b/g, '') : text
  refuseSecrets(name, checked)
  const path = `${dir}/${name}`
  if (!check) { writeFileSync(path, text); console.log(`wrote ${relative(ROOT, path)} (${text.length} bytes)`); continue }
  const had = existsSync(path) ? readFileSync(path, 'utf8') : ''
  if (had === text) continue
  if (!strict && CONTENT.has(name) && had && !(LISTED.has(name) && groupsOn.some((g) => g === 'sitemap-root' || g === 'sitemap-pages'))) { console.log(`· ${name}: new content since the last export; not a rule`); continue }
  if (!strict && !SERVED.has(name) && had) { console.log(`· ${name}: differs from the code; no address of the Rust service reads it yet`); continue }
  // The list of guides with a page of their own grows with a carry; the rest of the file is a rule.
  const rules = (s: string) => JSON.stringify({ ...JSON.parse(s), guidesSection: '' })
  if (!strict && name === 'llms-txt.json' && had && rules(had) === rules(text)) { console.log(`· ${name}: new guides since the last export; not a rule`); continue }
  if (!strict && name === 'rate-limits.json' && had) {
    const { used, unused } = limitDrift(JSON.parse(had), JSON.parse(text), namedInRust())
    for (const line of unused) console.log(`· ${name}: ${line}; no Rust code names this limit yet`)
    if (!used.length) continue
    for (const line of used) console.error(`  ${line}`)
  }
  stale++
  if (name === 'sources.json' && had) {
    otherSource = true
    console.error(`✗ ${relative(ROOT, path)}: the TypeScript of a ported route is another one\n${sourceDrift(JSON.parse(had), JSON.parse(text)).map((l) => `    ${l}`).join('\n')}`)
    continue
  }
  const a = had.split('\n'), b = text.split('\n')
  const at = b.findIndex((l, i) => l !== a[i])
  console.error(`✗ ${relative(ROOT, path)} differs from the code, first at line ${at + 1}\n    file: ${a[at] ?? '(ends)'}\n    code: ${b[at] ?? '(ends)'}`)
}
if (stale) {
  console.error('Run `bun scripts/contract/export.ts` and review the change: the Rust server must follow it.')
  if (otherSource) console.error('If the named files did not change, a possible cause is a TypeScript upgrade that writes the same code another way: then the export alone is enough.')
  process.exit(1)
}
if (check) console.log('contract: every rule matches the code')
