import { SITE_NAME } from '@/lib/edition'

/**
 * ⛔ THE CREDENTIAL IS A CONNECTION HEADER, NEVER A TOOL ARGUMENT — that is the security
 * property this whole surface is built on (see the header comment in src/lib/mcp/tools.ts).
 * Modelling it as a KeyValueInput with a `{api_key}` variable is what lets a client PROMPT
 * for it and store it in connection config, so the model never sees it. `isSecret` is what
 * tells the client to mask and not to log it.
 *
 * ⚠️ BOTH CREDENTIAL FORMS FIT THIS ONE HEADER, WHICH IS WHY THERE IS ONLY ONE ENTRY.
 * resolveApiKey accepts a raw `eno_live_…`/`eno_test_…` key OR an HS256 access token minted
 * from one at /api/v1/oauth/token, on the SAME `Authorization: Bearer` header and nothing
 * else — no query parameter, no form field (see the RFC 9728 document's
 * `bearer_methods_supported: ['header']`). The placeholder shows the key form because that
 * is the one a partner holds; the token form is documented at the OAuth metadata URL in
 * the card's `_meta`. `open`: the address's tools that need no credential.
 */
export function bearerCardHeader(open: string) {
  return {
    name: 'Authorization',
    // ⚠️ NOT "never passed to the model" (corrected 2026-11-11): the server never asks the model for the key, but a
    // client can show its own settings to a model. Say only what the server controls — the MCP Registry entry
    // (vn.eno/commerce) carries this same sentence.
    description: `Bearer credential for one shop, set in the client and sent on every request. No tool takes it as an argument. The ${open} need none.`,
    // Optional since "Sign in with eno" (2026-11-14): a client that leaves it out gets the 401 on tools/call and signs in
    // through the OAuth documents in `_meta`; required here, a client would ask for a key and never offer sign-in.
    isRequired: false,
    isSecret: true,
    value: 'Bearer {api_key}',
    variables: {
      api_key: {
        description: `Partner API key, issued in the ${SITE_NAME} dashboard under Developers. Leave it out to sign in with ${SITE_NAME} instead; an OAuth 2.0 access token works here too.`,
        isRequired: false,
        isSecret: true,
        format: 'string',
        placeholder: 'eno_live_…',
      },
    },
  }
}
