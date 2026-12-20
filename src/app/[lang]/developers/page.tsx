import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { MCP_NPM_PACKAGE, MCP_NPM_URL, MCP_REGISTRY_NAME, MCP_REGISTRY_URL } from '@/lib/mcp-registry'
import { AGENT_SKILLS_REPO_URL } from '@/lib/agent-skills'
import type { Metadata } from 'next'
import { withShare } from '@/lib/site-identity'
import Link from 'next/link'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { Badge } from '@/components/ui/badge'
import { ChevronDown } from '@/components/ui/icons'
import { API_BASE, API_NAME, API_TITLE_NAME, DISCOVERY, MEDIA_ORIGIN, SCOPES, SITE_ORIGIN, SUPPORT_EMAIL } from './reference'
import { C, Code } from './doc-parts'
import { DOC_PATHS } from '@/lib/api/discovery-links'
import { TOOLS } from '@/lib/mcp/tools'
import { SANDBOX_CATEGORIES } from '@/lib/api/sandbox'

/**
 * ⚠️ EVERY SELF-NAMING VALUE ON THIS PAGE COMES FROM ./reference, WHICH DERIVES IT FROM THE
 * EDITION. Read that file's header before typing a hostname, a scope or a support address here:
 * this component compiles into BOTH builds, and until 2026-08-23 it opened with a hardcoded
 * `const BASE = 'https://eno.vn/api/v1'` that made eno.forum's own documentation point partners
 * at the other deployment's API.
 *
 * ⚠️ THE TITLE LEADS WITH THE PRODUCT NAME, WHICH IS THE FIX, NOT A STYLE PREFERENCE. It read
 * "API for developers | eno.vn". An agent audit on 2026-08-23 searched for "eno" developer
 * resources and reported finding nothing relevant — a name-based query is matched against the
 * head of the title, and ours spent the first three words on generic vocabulary before reaching
 * the only distinctive token on the page. The <h1> had no product name at all ("Developer API"),
 * so the strongest heading on the site's only developer surface named neither product nor company.
 *
 * ⚠️ THIS PAGE IS A SERVER COMPONENT AND MUST STAY ONE. Its whole audience is machines that do
 * not execute JavaScript: an agent fetching the URL, a crawler indexing it. Marking it
 * `'use client'` would leave the useful half of the page in an RSC payload rather than in the
 * HTML, which is indistinguishable from the page not existing to everything that matters here.
 */

export const metadata: Metadata = withShare({
  title: `${API_TITLE_NAME}: developer documentation | ${SITE_NAME}`,
  description: `${API_NAME} — manage your shop programmatically over REST or MCP. Bearer keys or OAuth 2.0 client credentials, five scopes, OpenAPI 3.1 spec.`,
  alternates: { canonical: '/developers' },
})

const BASE = API_BASE

/**
 * Discovery documents a CLIENT reads rather than a person opens — the spec's original path and the OAuth and MCP metadata —
 * listed under one native <details> row in Specs & discovery (2026-11-06 audit): eight equal rows put four aliases and
 * protocol files between a reader and Authentication. Still real anchors in the server HTML (the header note: agents and
 * crawlers follow an <a href>, and a closed <details> keeps its children in the document); opening it runs no script.
 */
const TUCKED = new Set(['/api/v1/openapi.json', '/.well-known/oauth-authorization-server', '/.well-known/oauth-protected-resource/api/v1', '/.well-known/mcp.json', DOC_PATHS.apiCatalog])

/** One discovery document: its path as the link, what it is under it. */
function DiscoveryItem({ href, label, note }: { href: string; label: string; note: string }) {
  return (
    <li className="border-t border-border pt-3">
      <a href={href} className="font-mono text-sm font-semibold text-accent-foreground hover:underline">
        {label}
      </a>
      <p className="mt-1 text-sm leading-relaxed text-body">{note}</p>
    </li>
  )
}

/**
 * The hosted MCP server's tools, one chip each below — the names from `TOOLS`, the array the server dispatches (2026-11-11:
 * this was a hand-typed copy, and /developers/mcp renders the same array, so the two lists can no longer disagree).
 */
const MCP_TOOLS = TOOLS.map((t) => t.name)

function Endpoint({ method, path, desc, children }: { method: string; path: string; desc: string; children?: React.ReactNode }) {
  return (
    <section className="border-t border-border pt-6">
      <div className="flex flex-wrap items-center gap-2">
        <Badge variant="brand" size="sm" className="rounded-lg font-mono">{method}</Badge>
        <code className="font-mono text-sm font-semibold text-foreground">{path}</code>
      </div>
      <p className="mt-2 text-sm leading-relaxed text-body">{desc}</p>
      <div className="mt-3 space-y-3">{children}</div>
    </section>
  )
}

export default function DevelopersPage() {
  return (
    <div className="flex min-h-page flex-col blob-bg">
      <Header />
      <main id="main" tabIndex={-1} className="mx-auto w-full max-w-3xl flex-1 px-3 pt-10 pb-16 sm:px-6 lg:px-8">
        {/* No "<site> API" kicker above the h1: API_NAME already leads with the product name, and
            pure-label eyebrows are retired (owner, 2026-08-05; C-KICKERS). */}
        <h1 className="h-display text-foreground">{API_NAME} documentation</h1>
        {/* 2026-11-06 audit: the lede is the reference's map. Its own words link the three sections a reader comes for (the
            MCP server, the endpoints, the key), so the long page has direct routes without a contents block, which would
            bring the rail's client script to a page that must ship none (header note). 16px, the family's lede size. */}
        <p className="mt-3 text-base leading-relaxed text-body">
          Manage your {SITE_NAME} storefront programmatically — from your own systems or an{' '}
          <a href="#mcp" className="font-semibold text-accent-foreground hover:underline">AI agent</a>. A{' '}
          <a href="#endpoints" className="font-semibold text-accent-foreground hover:underline">REST API</a> with{' '}
          <a href="#authentication" className="font-semibold text-accent-foreground hover:underline">bearer-key auth</a>, supporting{' '}
          <strong className="text-foreground">read and write</strong>. This documentation covers every endpoint, with the OpenAPI spec.
        </p>

        <section className="mt-8">
          <h2 className="h-section text-foreground">Base URL</h2>
          <div className="mt-3"><Code whole>{BASE}</Code></div>
          {/* The sibling deployment and its shared keys are explained in Authentication, beside the key they are about
              (2026-11-06 audit): here they stood between the base URL and the first request. */}
          <p className="mt-3 text-sm leading-relaxed text-body">
            Everything below is served from <strong className="text-foreground">{SITE_ORIGIN}</strong>.
          </p>
        </section>

        {/*
          ⚠️ REAL ANCHORS, NOT A PROSE MENTION — AND THE COUNT COMES FROM `DISCOVERY`, NOT FROM
          THIS COMMENT. It used to say "six" in three places while DISCOVERY rendered seven, because
          /api/v1/status was added after the prose was written; a reviewer caught the page whose
          whole pitch is machine-trustworthy precision miscounting its own list. Never hardcode the
          number again — render it.
          The audit that produced this section reported
          "searched for developer resources but found nothing relevant" while /openapi.json,
          /llms.txt, both .well-known documents and /sitemap.xml were all answering 200 on both
          deployments. Nothing linked to them from any page, and an <a href> is the only form of
          "this exists" that a crawler or an agent can follow. Each href is curled before it is
          written down — see the verification table in ./reference.
        */}
        <section className="mt-8">
          <h2 className="h-section text-foreground">Specs &amp; discovery</h2>
          <p className="mt-2 text-sm leading-relaxed text-body">
            Machine-readable descriptions of this API. All {DISCOVERY.length} are public, need no credentials, and are served from this
            same origin.
          </p>
          {/* The starting points in view (status, the canonical spec, llms.txt, the sitemap); TUCKED one tap below. */}
          <ul className="mt-4 space-y-3">
            {DISCOVERY.filter((d) => !TUCKED.has(d.href)).map((d) => (
              <DiscoveryItem key={d.href} {...d} />
            ))}
          </ul>
          <details className="group mt-3 border-t border-border">
            <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between gap-3 text-sm font-semibold text-foreground [&::-webkit-details-marker]:hidden">
              <span>OAuth, MCP and catalogue metadata, and the spec alias</span>
              <ChevronDown className="size-5 shrink-0 text-foreground transition-transform duration-200 group-open:rotate-180 motion-reduce:transition-none" aria-hidden />
            </summary>
            <ul className="space-y-3 pb-1">
              {DISCOVERY.filter((d) => TUCKED.has(d.href)).map((d) => (
                <DiscoveryItem key={d.href} {...d} />
              ))}
            </ul>
          </details>
          {/* ⛔ INLINE <code>, NEVER <Code> INSIDE A <p>. <Code> renders a <pre>, the HTML parser closes
              the <p> in front of it, and the server DOM stops matching React's tree — React #418 on
              every cold load, and the duplicated layout JSON-LD from the client re-render that follows
              (C-HYDRATION, 2026-09-29). src/app/[lang]/html-nesting-contract.test.ts holds the line. */}
          <p className="mt-4 text-sm leading-relaxed text-body">
            Nothing here requires an account. Together with <code className="font-mono text-foreground">GET /status</code> below, this is what you can
            call before you have a key:
          </p>
          <div className="mt-3"><Code whole>{`curl ${SITE_ORIGIN}/openapi.json`}</Code></div>
          {/* 2026-11-11: the CLI, beside the first request a reader makes, rather than a new section. */}
          <p className="mt-3 text-sm leading-relaxed text-body">
            Or from a terminal, with the <Link href={DOC_PATHS.cli} className="font-semibold text-accent-foreground hover:underline">{SITE_NAME} CLI</Link>:{' '}
            {/* The CLI defaults to https://eno.vn; any other edition names its own origin (as /developers/cli does). */}
            <code className="font-mono text-foreground">{SITE_ORIGIN === 'https://eno.vn' ? '' : `ENO_BASE_URL=${SITE_ORIGIN} `}npx eno-vn status</code>.
          </p>
        </section>

        {/* Authentication BEFORE the MCP server (2026-11-06 audit): the MCP setup connects with the key minted here, so
            the page reads discovery → a key → what the key opens. */}
        <section id="authentication" className="mt-8 scroll-mt-24">
          <h2 className="h-section text-foreground">Authentication</h2>
          <p className="mt-2 text-sm leading-relaxed text-body">
            {/* 2026-11-07 audit: that every key is live leads the section, ahead of how to make one. It was the third of four
                bullets under the header example, among the routine notes on scopes and revoking; same words as that bullet. */}
            {/* 2026-11-18: the sandbox exists (src/lib/api/sandbox.ts); a live key still acts on real data from the start. */}
            <strong className="text-foreground">A key is live from the moment it is issued</strong> — to try the API first, use the{' '}
            <a href="#sandbox" className="font-semibold text-accent-foreground hover:underline">sandbox</a>.{' '}
            {/* ⚠️ THE KEY PAGE'S OWN ADDRESS, /dashboard/settings?tab=developers (2026-11-26, Seobility crawl 10 "link to a
                redirect"): /dashboard/dev now 307s there, and /dashboard?tab=dev before it. A redirect costs the reader a hop
                and documents an old shape as the current one, so every /developers page links the address itself. */}
            Create a key in your <Link href="/dashboard/settings?tab=developers" rel="nofollow" className="font-semibold text-accent-foreground hover:underline">dashboard → Developers</Link> section
            (business accounts). The full secret is shown once — store it safely. Send it as a Bearer token on every request:
          </p>
          <div className="mt-3"><Code whole>{`Authorization: Bearer eno_live_…`}</Code></div>
          {/* ⚠️ RENDERED FROM `OAUTH_SCOPES`, THE CONSTANT THE TOKEN ENDPOINT ENFORCES AND BOTH
              .well-known DOCUMENTS ADVERTISE. Hand-typing the list is how a fifth scope ships
              undocumented, or a renamed one keeps being documented after it stops being accepted —
              and here the documentation and the metadata would then disagree in public. */}
          {/* 2026-11-06 audit: what a key opens and how it behaves, as labelled lines in the Conventions list's form (they were the
              closing clauses of one paragraph). That a key is live leads the paragraph above since 2026-11-07. */}
          <ul className="mt-3 space-y-1.5 text-sm leading-relaxed text-body">
            <li>
              • <strong className="text-foreground">Scopes:</strong>{' '}
              {SCOPES.map((s, i) => (
                <span key={s}>
                  <code className="rounded-lg bg-muted px-1 text-xs font-semibold">{s}</code>
                  {i < SCOPES.length - 1 ? ', ' : ' '}
                </span>
              ))}
              (write is opt-in when you mint the key).
            </li>
            <li>• <strong className="text-foreground">One shop per key:</strong> requests only ever see that shop&apos;s own data.</li>
            {/* ⚠️ Corrected 2026-11-11: access tokens are stateless (src/lib/api/oauth.ts header), so one minted before the
                revoke lives out its hour; only the raw key stops at once. */}
            <li>• <strong className="text-foreground">Revoke anytime:</strong> the key stops working at once; an OAuth token already minted from it keeps working until its one-hour lifetime ends.</li>
          </ul>
          <p className="mt-3 text-sm leading-relaxed text-body">
            {SITE_NAME} and its sibling site run the same software on separate deployments, and they share one database — so a key
            issued by either one authenticates at both. Send requests to the host you got your key from anyway: that is the
            host whose catalogue and storefront the responses describe. Treat a key as a credential for your shop, not
            for a single hostname, and revoke it in the dashboard if it leaks.
          </p>

          {/* 2026-11-06 audit: the sub-heads in the heading ink at 16px, in their own case. As faint 12px capitals they read
              fainter than the body under them, and printed the case-sensitive scope names as LISTINGS:WRITE. */}
          <h3 className="mt-6 text-base font-semibold text-foreground">OAuth 2.0 (optional) — short-lived tokens</h3>
          <p className="mt-2 text-sm leading-relaxed text-body">
            Prefer not to put the long-lived key on every request? Exchange it for a 1-hour bearer token via the
            client-credentials grant — <code className="rounded-lg bg-muted px-1 text-xs font-semibold">client_id</code> is the
            key&apos;s prefix, <code className="rounded-lg bg-muted px-1 text-xs font-semibold">client_secret</code> is the full key.
            Optionally pass <code className="rounded-lg bg-muted px-1 text-xs">scope</code> to narrow the token (it can never
            exceed the key&apos;s scopes). The returned token works anywhere the key does, including the MCP server.
            Tokens last one hour. Credentials may go in the body as below, or in an HTTP Basic header.
          </p>
          <p className="mt-2 text-sm leading-relaxed text-body">
            A client that would rather discover this than read it: the token endpoint, the one supported grant and the
            scope list are published at{' '}
            <a href="/.well-known/oauth-authorization-server" className="font-mono font-semibold text-accent-foreground hover:underline">/.well-known/oauth-authorization-server</a>,
            and the resource those tokens are for at{' '}
            <a href="/.well-known/oauth-protected-resource/api/v1" className="font-mono font-semibold text-accent-foreground hover:underline">/.well-known/oauth-protected-resource/api/v1</a>.
          </p>
          <div className="mt-3"><Code>{`curl -X POST ${BASE}/oauth/token \\
  -d grant_type=client_credentials \\
  -d client_id=eno_live_PREFIX -d client_secret=eno_live_FULLKEY

# → { "access_token": "eyJ…", "token_type": "Bearer", "expires_in": 3600, "scope": "listings:read analytics:read" }
# then:  Authorization: Bearer eyJ…`}</Code></div>
        </section>

        {/* 2026-11-18 (owner, ora sandbox + async-job checks): no account, sample data, nothing stored. Mechanism and limits:
            src/lib/api/sandbox.ts; the operations are in the OpenAPI document under /sandbox. */}
        <section id="sandbox" className="mt-8 scroll-mt-24 border-t border-border pt-6">
          <h2 className="h-section text-foreground">Sandbox</h2>
          <p className="mt-2 text-sm leading-relaxed text-body">
            Try the API without an account or real data. A test key needs no sign-up, lasts 24 hours and works only under{' '}
            <code className="font-mono text-foreground">{BASE}/sandbox</code>: sample listings in the live shapes, create and update
            calls that run the live checks and store nothing, and an export that runs as an async job. Every response there
            carries <code className="font-mono text-foreground">X-Sandbox: true</code>. Step by step:{' '}
            <Link href={DOC_PATHS.sandbox} className="font-semibold text-accent-foreground hover:underline">the sandbox page</Link>.
          </p>
          {/* 2026-12-10 (Netlify AXIS: an agent writing a client from this page alone found only the key flow): every sandbox
              route, with the create's required fields. The categories come from the fixture the route checks against. */}
          <ul className="mt-3 space-y-1.5 text-sm leading-relaxed text-body">
            <li>• <C>POST /keys</C> — a test key, no credential needed.</li>
            <li>• <C>GET /listings</C> (<C>q</C>, <C>categorySlug</C>, <C>limit</C>, <C>cursor</C>) and <C>{'GET /listings/{id}'}</C> — the sample listings, and <C>GET /categories</C>.</li>
            <li>
              • <C>POST /listings</C> needs <C>categorySlug</C> ({SANDBOX_CATEGORIES.map((c) => c.slug).join(', ')}), <C>title</C> (3 characters or more)
              and <C>price</C> (VND); <C>description</C> and <C>listingType</C> are optional. <C>{'PATCH /listings/{id}'}</C> takes any of them.
            </li>
            <li>• <strong className="text-foreground">Nothing is stored:</strong> a write is checked and echoed under <C>received</C>, so a created id does not read back (404). Read and update the sample ids.</li>
            <li>• <C>POST /exports</C> answers 202 with a job; poll <C>{'GET /exports/{jobId}'}</C> until it is done.</li>
          </ul>
          <p className="mt-3 text-sm leading-relaxed text-body">
            The sandbox alone, as a short OpenAPI document:{' '}
            <a href={DOC_PATHS.sandboxOpenapi} className="font-mono font-semibold text-accent-foreground hover:underline">{DOC_PATHS.sandboxOpenapi}</a>.
          </p>
          <div className="mt-3"><Code>{`curl -X POST ${BASE}/sandbox/keys
# → { "key": "eno_test_…", "type": "test", "expires_at": "…", "base_url": "${BASE}/sandbox", "sandbox": true }

curl -X POST ${BASE}/sandbox/listings -H "Authorization: Bearer eno_test_…" \\
  -H "Content-Type: application/json" -d '{"categorySlug":"electronics","title":"iPhone 13, 128 GB","price":9000000}'
# → 201 { "listing": { "id": "sbx_new_…", "verified": true }, "stored": false, "received": { … }, "note": "…", "sandbox": true }

curl -i -X POST ${BASE}/sandbox/exports -H "Authorization: Bearer eno_test_…"
# → 202 Accepted, Location: ${BASE}/sandbox/exports/job_…
# poll that URL until "status": "done"; the result is in the same response`}</Code></div>
        </section>

        {/* A section on the canvas like every other one here — a hairline, not a tinted box and a
            "New" kicker (flat-surface canon §3b; C-BOXES, C-KICKERS). The code wells stay wells. */}
        <section id="mcp" className="mt-8 scroll-mt-24 border-t border-border pt-6">
          <h2 className="h-section text-foreground">Manage your shop with AI (MCP)</h2>
          <p className="mt-2 text-sm leading-relaxed text-body">
            {SITE_NAME} runs a hosted <a href="https://modelcontextprotocol.io" className="font-semibold text-accent-foreground hover:underline">Model Context Protocol</a> server,
            so an AI agent (Claude, etc.) can manage your storefront directly — list, create, edit, bulk-import, sync a catalogue,
            read analytics, and manage webhooks. Add it as a remote MCP server with your API key as the Bearer token:
          </p>
          {/* ⚠️ DERIVED, LIKE EVERY OTHER HOST HERE. This was `https://eno.vn/api/mcp` verbatim, so a
              forum partner pasting it into an MCP client pointed the agent at the other deployment
              and got a 401 it had no way to interpret. Verified 2026-08-23: GET /api/mcp answers 405
              (POST-only JSON-RPC) on BOTH origins, so the endpoint is real on both. */}
          <div className="mt-3"><Code>{`${SITE_ORIGIN}/api/mcp
Authorization: Bearer eno_live_…`}</Code></div>
          <p className="mt-3 text-sm leading-relaxed text-body">
            {/* ⚠️ NOT "so it never reaches the model" (corrected 2026-11-11): the server never asks for it, but a client can show its
                settings to a model, and a person can paste the key into a chat. Claim only what the server controls. */}
            Your key stays in the client&apos;s connection settings — <strong className="text-foreground">no tool takes it as an argument</strong>, so the server never asks the model for it. Keep it out of chats.
            {/* ⚠️ NOT "a read-only key exposes only the read tools": tools/list answers WITHOUT a key (src/app/api/mcp/route.ts,
                discovery is open), so every key sees every tool; the scope is enforced on tools/call. Corrected 2026-11-11. */}
            Tools are scoped exactly like the REST API: a call whose key lacks the tool&apos;s scope is refused. Available tools:
          </p>
          {/* One chip per tool (2026-11-06 audit): fifteen names run together with dots wrapped mid-list and could not be scanned. */}
          <ul className="mt-2 flex flex-wrap gap-1.5">
            {MCP_TOOLS.map((tool) => (
              <li key={tool}>
                <code className="rounded-lg bg-muted px-1.5 py-0.5 font-mono text-xs font-semibold text-foreground">{tool}</code>
              </li>
            ))}
          </ul>
          {/* 2026-11-11: the server's own page (setup per client, each tool with its scope), so a search for the MCP server
              lands on a page named for it rather than on a section of this one. */}
          <p className="mt-3 text-sm leading-relaxed text-body">
            Setup for Claude Code and other clients, and what each tool needs:{' '}
            <Link href={DOC_PATHS.mcp} className="font-semibold text-accent-foreground hover:underline">{SITE_NAME} MCP server</Link>.
            {/* The package, the registry records and the skills repo, from the docs' own entry page too (owner 2026-11-17 —
                ora's mcp-registry-listed and agent-rules-repo read "your homepage or docs"). eno.vn's only, like their lines
                in llms.txt. Inline links in body text are underlined (axe link-in-text-block). */}
            {!IS_SERVICES && (
              <>
                {' '}Also on npm as <a href={MCP_NPM_URL} className="font-mono font-semibold text-accent-foreground underline">{MCP_NPM_PACKAGE}</a>, in the
                official MCP Registry as <a href={MCP_REGISTRY_URL} className="font-mono font-semibold text-accent-foreground underline">{MCP_REGISTRY_NAME}</a>, with agent skills
                and an AGENTS.md at <a href={AGENT_SKILLS_REPO_URL} className="font-semibold text-accent-foreground underline">eno-agent-skills</a>.
              </>
            )}
          </p>
        </section>

        {/* 2026-11-17: the public listing search as an A2A agent (src/lib/a2a/agent.ts). Every claim here is one the card makes. */}
        <section id="a2a" className="mt-8 scroll-mt-24 border-t border-border pt-6">
          <h2 className="h-section text-foreground">Search with an A2A agent</h2>
          <p className="mt-2 text-sm leading-relaxed text-body">
            The listing search also answers over <a href="https://a2a-protocol.org" className="font-semibold text-accent-foreground underline">Agent2Agent (A2A)</a>,
            JSON-RPC, versions 1.0 and 0.3, with no key. Its Agent Card is at{' '}
            <a href="/.well-known/agent-card.json" className="font-mono font-semibold text-accent-foreground underline">/.well-known/agent-card.json</a>.
            Send a text part (what to look for, or a listing&apos;s URL) or a data part with the search fields. The answer is one message: a short summary and the results as JSON.
            Read-only: no sign-in, no tasks, no streaming.
          </p>
          <div className="mt-3"><Code>{`POST ${SITE_ORIGIN}/api/a2a
A2A-Version: 1.0
{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"messageId":"1","role":"ROLE_USER","parts":[{"text":"honda vision district 3"}]}}}`}</Code></div>
        </section>

        <section className="mt-8">
          <h2 className="h-section text-foreground">Conventions</h2>
          <ul className="mt-2 space-y-1.5 text-sm leading-relaxed text-body">
            <li>• <strong className="text-foreground">Rate limit:</strong> 600 requests/min per key. Responses carry <code className="rounded-lg bg-muted px-1 text-xs">X-RateLimit-Limit</code> / <code className="rounded-lg bg-muted px-1 text-xs">X-RateLimit-Remaining</code> and an <code className="rounded-lg bg-muted px-1 text-xs">X-Request-Id</code>.</li>
            <li>• <strong className="text-foreground">Pagination:</strong> list endpoints are keyset-paged — pass <code className="rounded-lg bg-muted px-1 text-xs">?limit=</code> (≤100) and <code className="rounded-lg bg-muted px-1 text-xs">?cursor=</code>; follow <code className="rounded-lg bg-muted px-1 text-xs">next_cursor</code> until it&apos;s <code className="rounded-lg bg-muted px-1 text-xs">null</code>.</li>
            <li>• <strong className="text-foreground">Errors:</strong> <code className="rounded-lg bg-muted px-1 text-xs">{`{ "error": { "code", "message" } }`}</code> — e.g. <code className="rounded-lg bg-muted px-1 text-xs">401 unauthorized</code>, <code className="rounded-lg bg-muted px-1 text-xs">403 insufficient_scope</code>, <code className="rounded-lg bg-muted px-1 text-xs">404 not_found</code>, <code className="rounded-lg bg-muted px-1 text-xs">422 invalid_input</code>, <code className="rounded-lg bg-muted px-1 text-xs">429 rate_limited</code>.</li>
            {/* 2026-11-11: the policy agents look for before integrating; every response names it in `Link: rel="deprecation"`. */}
            <li>• <strong className="text-foreground">Versioning:</strong> the version is in the path (<code className="rounded-lg bg-muted px-1 text-xs">/api/v1</code>); additions ship without notice, a breaking change ships as a new path. How a deprecation is announced: <Link href={DOC_PATHS.versioning} className="font-semibold text-accent-foreground hover:underline">versioning and deprecation policy</Link>.</li>
            <li>• <strong className="text-foreground">Idempotency:</strong> on a create, send <code className="rounded-lg bg-muted px-1 text-xs">Idempotency-Key: &lt;unique-id&gt;</code> — a retry replays the first result instead of creating twice.</li>
          </ul>
        </section>

        {/* ⚠️ PATHS HERE ARE RELATIVE TO `BASE`, WHICH ALREADY ENDS IN `/api/v1` — SO NO `/v1` PREFIX.
            They used to read `/v1/shop` while the Base URL block above renders `…/api/v1`, and the
            one thing a codegen or an agent does with those two strings is concatenate them:
            `https://eno.vn/api/v1` + `/v1/shop` = `/api/v1/v1/shop`, which 404s. The curl examples
            below were always correct because they interpolate BASE directly; only the labels lied,
            which is why a human reading the page never noticed. A reviewer caught it. */}
        <h2 id="endpoints" className="mt-10 scroll-mt-24 h-section text-foreground">Endpoints</h2>
        <div className="mt-4 space-y-6">
          <Endpoint method="GET" path="/status" desc="Service status and discovery. The only endpoint here that needs NO credential — and the one to call first, because its RateLimit headers tell you the throttle before you have a key.">
            <Code>{`curl -i ${BASE}/status`}</Code>
          </Endpoint>

          <Endpoint method="GET" path="/shop" desc="Your storefront profile, trust score, and live listing count.">
            <Code>{`curl ${BASE}/shop \\
  -H "Authorization: Bearer eno_live_…"`}</Code>
            <Code>{`{ "shop": { "id", "name", "bio", "location", "phone",
  "avatar_url", "trust_score", "trust_tier",
  "response_rate", "member_since", "active_listings" } }`}</Code>
          </Endpoint>

          <Endpoint method="GET" path="/listings" desc="Your listings — ALL statuses (active, sold, hidden, held). Keyset-paginated.">
            <Code>{`curl "${BASE}/listings?limit=50" \\
  -H "Authorization: Bearer eno_live_…"`}</Code>
            <Code>{`{ "listings": [ { "id", "title", "price", "status",
  "verified", "images", "category", … } ],
  "next_cursor": "eyJ…" | null }`}</Code>
          </Endpoint>

          <Endpoint method="GET" path="/listings/{id}" desc="A single listing of yours, any status. 404 if it isn't yours.">
            <Code>{`curl ${BASE}/listings/LISTING_ID \\
  -H "Authorization: Bearer eno_live_…"`}</Code>
            <Code>{`{ "listing": { "id", "title", "price", "status", … } }`}</Code>
          </Endpoint>

          <Endpoint method="GET" path="/analytics/summary" desc="Shop rollup: total views + leads and listing counts by status.">
            <Code>{`curl ${BASE}/analytics/summary \\
  -H "Authorization: Bearer eno_live_…"`}</Code>
            <Code>{`{ "summary": { "total_listings", "total_views",
  "total_leads", "active", "sold", "hidden", "held" } }`}</Code>
          </Endpoint>

          <h3 className="pt-4 text-base font-semibold text-foreground">Write — scopes: listings:write / media:write</h3>

          <Endpoint method="POST" path="/listings" desc="Create a listing. Body: categorySlug, title, price + optional description, images[], district, condition, listingType, brand, model… Send an Idempotency-Key to make retries safe.">
            <Code>{`curl -X POST ${BASE}/listings \\
  -H "Authorization: Bearer eno_live_…" \\
  -H "Idempotency-Key: $(uuidgen)" \\
  -H "Content-Type: application/json" \\
  -d '{"categorySlug":"electronics","title":"iPhone 14 Pro",
       "price":18000000,"images":["https://…/api/….webp"]}'`}</Code>
            <Code>{`{ "listing": { "id", "verified" } }`}</Code>
          </Endpoint>

          <Endpoint method="PATCH" path="/listings/{id}" desc="Edit a listing (sparse — only the fields you send change).">
            <Code>{`curl -X PATCH ${BASE}/listings/LISTING_ID \\
  -H "Authorization: Bearer eno_live_…" -H "Content-Type: application/json" \\
  -d '{"price":16500000,"condition":"used"}'`}</Code>
          </Endpoint>

          <Endpoint method="POST" path="/listings/{id}/status" desc="Set availability: active | sold | hidden.">
            <Code>{`curl -X POST ${BASE}/listings/LISTING_ID/status \\
  -H "Authorization: Bearer eno_live_…" -H "Content-Type: application/json" \\
  -d '{"status":"sold"}'`}</Code>
          </Endpoint>

          <Endpoint method="DELETE" path="/listings/{id}" desc="Remove a listing.">
            <Code>{`curl -X DELETE ${BASE}/listings/LISTING_ID \\
  -H "Authorization: Bearer eno_live_…"`}</Code>
          </Endpoint>

          <Endpoint method="POST" path="/media" desc="Upload an image (multipart `file`, or a raw JPEG/PNG/WebP body). Returns a first-party URL to use in images[]. Scope: media:write.">
            <Code>{`curl -X POST ${BASE}/media \\
  -H "Authorization: Bearer eno_live_…" \\
  -F file=@photo.jpg`}</Code>
            {/* ⚠️ NOT `…supabase.co`. That was the RETIRED Supabase Cloud project; media has been
                served from the self-hosted stack since the 2026-08-22 cutover, and this page is the
                one a partner copies a URL shape from. A reviewer caught it still advertising the
                dead host on a page the same change set was rewriting to be edition-correct. */}
            <Code>{`{ "url": "${MEDIA_ORIGIN}/storage/v1/object/public/listings/….webp" }`}</Code>
          </Endpoint>

          <Endpoint method="PATCH" path="/shop" desc="Edit your storefront profile (name, bio, location, avatarUrl, phone).">
            <Code>{`curl -X PATCH ${BASE}/shop \\
  -H "Authorization: Bearer eno_live_…" -H "Content-Type: application/json" \\
  -d '{"bio":"Authorized reseller in District 1"}'`}</Code>
          </Endpoint>

          <h3 className="pt-4 text-base font-semibold text-foreground">Bulk &amp; catalogue sync — scope: listings:write</h3>

          <Endpoint method="POST" path="/listings/bulk" desc="Create up to 200 listings in one call. Each row is independent (one bad row never aborts the batch); remote image URLs are re-hosted. Send an Idempotency-Key so a retry can't import twice. Returns per-row results.">
            <Code>{`curl -X POST ${BASE}/listings/bulk \\
  -H "Authorization: Bearer eno_live_…" \\
  -H "Idempotency-Key: $(uuidgen)" -H "Content-Type: application/json" \\
  -d '{"listings":[
        {"categorySlug":"electronics","title":"iPhone 14","price":15000000,
         "images":["https://your-cdn/iphone.jpg"],"externalId":"SKU-1"},
        {"categorySlug":"electronics","title":"AirPods Pro","price":4500000}
      ]}'`}</Code>
            <Code>{`{ "created": 2, "failed": 0, "image_budget_reached": false,
  "results": [ { "row": 1, "id": "…", "external_id": "SKU-1", "error": null }, … ] }`}</Code>
          </Endpoint>

          <Endpoint method="POST" path="/listings/sync" desc="Upsert your catalogue by your OWN id (externalId, unique per shop) — create new SKUs, update existing ones in place. mode: 'partial' (default) only touches the rows you send; 'full' also RETIRES (hides) any active listing whose externalId is NOT in the payload, so your storefront mirrors your system. Naturally idempotent. Up to 200 rows.">
            <Code>{`curl -X POST ${BASE}/listings/sync \\
  -H "Authorization: Bearer eno_live_…" -H "Content-Type: application/json" \\
  -d '{"mode":"full","listings":[
        {"externalId":"SKU-1","categorySlug":"electronics","title":"iPhone 14",
         "price":14500000,"status":"active","images":["https://your-cdn/iphone.jpg"]},
        {"externalId":"SKU-2","categorySlug":"electronics","title":"iPad Air","price":12000000}
      ]}'`}</Code>
            <Code>{`{ "mode": "full", "created": 1, "updated": 1, "retired": 3, "failed": 0,
  "results": [ { "external_id": "SKU-1", "id": "…", "action": "updated" }, … ] }`}</Code>
          </Endpoint>

          <h3 className="pt-4 text-base font-semibold text-foreground">Per-listing analytics — scope: analytics:read</h3>

          <Endpoint method="GET" path="/analytics/listings" desc="Daily views + leads (per-day deltas) for each of your listings over a date range, plus current totals. Keyset-paginated by listing. ?from=YYYY-MM-DD&to=YYYY-MM-DD (default last 30 days, max 92).">
            <Code>{`curl "${BASE}/analytics/listings?from=2026-06-01&to=2026-06-29&limit=50" \\
  -H "Authorization: Bearer eno_live_…"`}</Code>
            <Code>{`{ "range": { "from", "to" },
  "listings": [ { "id", "external_id", "title", "status",
    "views_total", "leads_total",
    "daily": [ { "day": "2026-06-28", "views": 12, "leads": 1 }, … ] } ],
  "next_cursor": "eyJ…" | null }`}</Code>
          </Endpoint>

          {/* ⛔ eno.vn only, like llms.txt's paragraph: the ad routes answer on both editions, but only eno.vn sells them. */}
          {!IS_SERVICES && (
            <>
              <h3 className="pt-4 text-base font-semibold text-foreground">Ads (x402, USDC) — scopes: listings:write (a listing) / ads:write (your own ad) / analytics:read (figures)</h3>

              <p className="text-sm text-body">People can also pay by VietQR bank transfer in đồng (a week, a month or a quarter) at /dashboard/ads; eno confirms each transfer by hand. That is for people, not agents: an agent pays over x402.</p>

              <Endpoint method="GET" path="/ads/offer" desc="The public offer, no credential: the price (any whole number of hours, pro rata from the weekly price), the placements, the feed card's spec, what the review refuses, the review → 402 → pay flow, and bank_transfer (for people at /dashboard/ads).">
                <Code>{`curl ${BASE}/ads/offer`}</Code>
              </Endpoint>

              <Endpoint method="POST" path="/ads" desc="Your own ad in the feed card (the first card of the home feed, category and search results, labelled “Ad” in the viewer’s language), 1 to 168 hours. eno reviews it BEFORE any price is offered: refused → 422 with review.reasons (nothing to pay); approved → 402 with PAYMENT-REQUIRED and Eno-Ad-Creative-Id; repeat with PAYMENT-SIGNATURE to pay. Any lawful advertiser, in Vietnam or abroad: legalName is required, taxCode is optional (a Vietnamese MST, or a foreign company registration number). A listing ad is the same call with {listingId, hours}.">
                <Code>{`curl -X POST ${BASE}/ads \\
  -H "Authorization: Bearer eno_live_…" -H "Content-Type: application/json" \\
  -d '{"creative":{"advertiserName":"Saigon Bean","legalName":"Saigon Bean Co., Ltd",
       "taxCode":"0312345678","headline":"Cà phê rang xay mỗi sáng",
       "imageUrl":"https://your-cdn/ad.jpg","clickUrl":"https://your-site/"},"hours":24}'`}</Code>
                <Code>{`422 { "error": { "code": "ad_refused" },
      "review": { "status": "refused", "reasons": [ { "code", "en", "vi" } ] } }
402 PAYMENT-REQUIRED: …   Eno-Ad-Creative-Id: cm…`}</Code>
              </Endpoint>

              <Endpoint method="GET" path="/ads/{id}/stats" desc="One ad's figures, live: viewable impressions (≥ 50 % on screen for 1 s), clicks, CTR, invalid traffic, reach, frequency, spend pro rata, eCPM, eCPC and the hourly series. Scope: analytics:read.">
                <Code>{`curl ${BASE}/ads/AD_ID/stats -H "Authorization: Bearer eno_live_…"`}</Code>
                <Code>{`{ "stats": { "totals": { "impressions", "clicks", "ctr", "reach",
  "frequency", "currency", "spend_usdc", "ecpm_usdc", "ecpc_usdc",
  "spend_vnd", … },
  "hourly": [ { "hour_utc", "hour_ict", "impressions", "clicks" }, … ] } }`}</Code>
              </Endpoint>
            </>
          )}

          <h3 className="pt-4 text-base font-semibold text-foreground">Webhooks — scope: listings:write (register) / listings:read (list)</h3>

          <Endpoint method="POST" path="/webhooks" desc="Register an HTTPS endpoint to receive SIGNED listing events (listing.created / .updated / .status_changed / .deleted), or pass events:'*' for all. The signing secret is returned ONCE — store it. Up to 10 endpoints per shop. The url must be a public HTTPS address.">
            <Code>{`curl -X POST ${BASE}/webhooks \\
  -H "Authorization: Bearer eno_live_…" -H "Content-Type: application/json" \\
  -d '{"url":"https://your-app/webhooks/eno","events":["listing.created","listing.updated"]}'`}</Code>
            <Code>{`{ "webhook": { "id", "url", "events": ["listing.created","listing.updated"],
  "enabled": true, "created_at", "secret": "whsec_…" } }`}</Code>
          </Endpoint>

          <Endpoint method="GET" path="/webhooks" desc="List your registered webhook endpoints (secrets are never returned). Shows delivery health: failure_count, last_error, last_delivery_at. An endpoint auto-disables after repeated failures.">
            <Code>{`curl ${BASE}/webhooks -H "Authorization: Bearer eno_live_…"`}</Code>
          </Endpoint>

          <Endpoint method="DELETE" path="/webhooks/{id}" desc="Unregister a webhook endpoint.">
            <Code>{`curl -X DELETE ${BASE}/webhooks/WEBHOOK_ID -H "Authorization: Bearer eno_live_…"`}</Code>
          </Endpoint>

          <section className="border-t border-border pt-6">
            <p className="text-sm leading-relaxed text-body">
              <strong className="text-foreground">Verifying webhooks.</strong> Deliveries follow the{' '}
              <a href="https://www.standardwebhooks.com" className="font-semibold text-accent-foreground hover:underline">Standard Webhooks</a>{' '}
              spec, so any off-the-shelf verifier works. Each POST carries <code className="rounded-lg bg-muted px-1 text-xs">webhook-id</code>,{' '}
              <code className="rounded-lg bg-muted px-1 text-xs">webhook-timestamp</code> and{' '}
              <code className="rounded-lg bg-muted px-1 text-xs">webhook-signature</code> (<code className="rounded-lg bg-muted px-1 text-xs">v1,&lt;base64&gt;</code>) — an
              HMAC-SHA256 of <code className="rounded-lg bg-muted px-1 text-xs">{`${'${id}.${timestamp}.${body}'}`}</code> keyed by your <code className="rounded-lg bg-muted px-1 text-xs">whsec_</code> secret. Reject anything that doesn&apos;t verify.
            </p>
            <div className="mt-3"><Code>{`{ "id": "msg_…", "type": "listing.updated",
  "created_at": "2026-06-29T…Z",
  "data": { "listing_id": "…", "status": "sold" } }`}</Code></div>
          </section>
        </div>

        <p className="mt-10 border-t border-border pt-6 text-sm text-body">
          {/* ⚠️ COMPANY.email VIA ./reference, NOT A LITERAL — the same fix the footer records at
              its own mailto. This read `support@eno.vn` on both editions, so eno.forum's developer
              page sent its partners to the other operator's inbox. */}
          Questions or need write access early? <a href={`mailto:${SUPPORT_EMAIL}`} className="font-semibold text-accent-foreground hover:underline">{SUPPORT_EMAIL}</a>.
        </p>
        {/* A tools directory's badge (owner 2026-12-09: "put this somewhere without visitors"): launched.tools lists eno.vn once
            its badge links back from the site. Here, at the foot of the developer docs, rather than on a page a buyer reads. Their
            markup in the design canon's tokens. TheSaaSDir (owner 2026-12-14) asks the same; it removes a free listing whose badge
            has been missing for 21 days. ⛔ rel="nofollow" on both (owner 2026-12-21, Google audit): a link placed in return for a
            listing is a link exchange in Google's spam policies ("Exchanging goods or services for links") unless it is qualified.
            launched.tools' check asked for a followed link: if a directory drops eno.vn for the nofollow, that is the owner's call,
            never a reason to remove it here. */}
        <div className="mt-6 flex flex-wrap gap-2">
          <a
            href="https://launched.tools/tools/eno"
            target="_blank"
            rel="nofollow noopener"
            className="inline-flex items-center gap-2 rounded-xl border border-border px-3 py-2 text-foreground hover:bg-tint"
          >
            <svg aria-hidden="true" width="13" height="13" viewBox="128 120 264 264" className="shrink-0">
              <path d="M214 120 L392 120 L392 298 Z" fill="currentColor" />
              <path d="M156 356 L322 190" stroke="currentColor" strokeWidth="78" fill="none" />
            </svg>
            <span className="flex flex-col leading-tight">
              <span className="text-t-meta font-bold">Featured on launched.tools</span>
              <span className="text-t-meta text-ink-4">Reviewed ✓</span>
            </span>
          </a>
          <a
            href="https://thesaasdir.com/product/enovn?ref=badge"
            target="_blank"
            rel="nofollow noopener"
            className="inline-flex items-center rounded-xl border border-border px-3 py-2 text-t-meta font-bold text-foreground hover:bg-tint"
          >
            Featured on TheSaaSDir
          </a>
        </div>
      </main>
      <Footer />
    </div>
  )
}
