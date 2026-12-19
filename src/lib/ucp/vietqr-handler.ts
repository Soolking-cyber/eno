import { OAUTH_ISSUER } from '@/lib/api/oauth'

/**
 * ── VietQR AS A UCP PAYMENT HANDLER: `vn.eno.vietqr` (owner 2026-12-19: "mcp with vietqr") ──
 *
 * How an eno.vn ad is really paid (src/lib/ads/bank.ts): the listing's shop opens the checkout's `continue_url`, signs in on
 * eno.vn, presses Pay and scans a VietQR code for eno's bank account; an admin confirms the transfer. This module says so
 * in the spec's own terms (payment guide 2026-08-25): a handler name under eno.vn's namespace, one instrument type, and the
 * spec page and JSON schema it points at (the schema's host must be the name's authority: vn.eno.* ↔ eno.vn).
 *
 * ⛔ HOSTED BY eno, NO CREDENTIAL: a platform has nothing to collect and nothing to send. An instrument that carries a
 *   credential, or names another handler, is refused (`paymentRefusal`) and never stored, logged or echoed.
 * ⛔ THE QR AND THE ACCOUNT NUMBER ARE NOT HERE: they are drawn only on the signed-in pay page, for the shop's own order.
 * ⛔ FOR eno's OWN ADS ONLY. Goods are paid to their seller directly; `config.item_id_prefix` says so to a machine that reads
 *   only the profile, which also lists the catalog of goods (plan review 2026-12-19).
 * The profile declares it always (a static file); a checkout's answer is what counts, and lists it only while that checkout
 * can be paid and the account is set up.
 */
export const VIETQR_HANDLER = 'vn.eno.vietqr'
export const VIETQR_HANDLER_ID = 'eno_vietqr'
export const VIETQR_INSTRUMENT = 'vietqr_transfer'
export const VIETQR_VERSION = '2026-12-19'
export const VIETQR_SPEC_PATH = '/api/ucp/handlers/vietqr'
export const VIETQR_SCHEMA_PATH = '/api/ucp/handlers/vietqr/schema.json'

const CONFIG = { currency: 'VND', network: 'NAPAS 247', hosted_by: 'business', confirmation: 'manual', item_id_prefix: 'ad:' } as const
const entry = { id: VIETQR_HANDLER_ID, version: VIETQR_VERSION, available_instruments: [{ type: VIETQR_INSTRUMENT }], config: CONFIG }

/** For /.well-known/ucp (payment_handler.json `business_schema`). */
export const vietqrProfileHandlers = () => ({
  [VIETQR_HANDLER]: [{ ...entry, spec: `${OAUTH_ISSUER}${VIETQR_SPEC_PATH}`, schema: `${OAUTH_ISSUER}${VIETQR_SCHEMA_PATH}` }],
})
/** For a checkout that can still be paid (`response_schema`). */
export const vietqrCheckoutHandlers = () => ({ [VIETQR_HANDLER]: [entry] })

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)

/**
 * Why a Complete request's `payment` cannot be taken, or null. None at all is fine (the buyer pays at continue_url); so is
 * one `vietqr_transfer` of this handler. The words never repeat what was sent.
 */
export function paymentRefusal(body: unknown): { content: string; path: string } | null {
  const payment = isRecord(body) ? body.payment : undefined
  if (payment === undefined || payment === null) return null
  const list = isRecord(payment) ? payment.instruments : undefined
  if (isRecord(payment) && (list === undefined || (Array.isArray(list) && list.length === 0))) return null
  const path = '$.payment.instruments'
  if (!Array.isArray(list) || list.length !== 1) return { path, content: 'Send at most one payment instrument.' }
  const one = isRecord(list[0]) ? list[0] : {}
  if (one.handler_id !== VIETQR_HANDLER_ID || one.type !== VIETQR_INSTRUMENT) {
    return { path: `${path}[0]`, content: `Only ${VIETQR_HANDLER} (handler_id ${VIETQR_HANDLER_ID}, type ${VIETQR_INSTRUMENT}) is accepted: the shop pays by VietQR at continue_url.` }
  }
  if (one.credential !== undefined && one.credential !== null) return { path: `${path}[0].credential`, content: `A ${VIETQR_INSTRUMENT} instrument carries no credential: the shop pays by VietQR at continue_url.` }
  return null
}

const UCP = 'https://ucp.dev/2026-08-25/schemas'
/** The JSON schema the handler entry points at (payment guide, "Defining the Schema"). */
export function vietqrSchema() {
  const config = {
    type: 'object',
    description: 'How eno.vn takes this payment. Nothing here needs setting up by a platform.',
    properties: {
      currency: { const: 'VND', description: 'Amounts are whole đồng.' },
      network: { const: 'NAPAS 247', description: 'The interbank transfer network the VietQR code uses.' },
      hosted_by: { const: 'business', description: 'eno.vn shows the code on its own page, at the checkout\'s continue_url.' },
      confirmation: { const: 'manual', description: 'eno.vn confirms the transfer by hand; the checkout is completed only then.' },
      item_id_prefix: { const: 'ad:', description: 'Only items whose id starts with this are paid this way: ads on eno.vn. Goods are paid to their seller directly.' },
    },
  }
  const variant = (name: 'platform_schema' | 'business_schema' | 'response_schema', title: string) => ({
    title: `VietQR (${title})`,
    allOf: [{ $ref: `${UCP}/payment_handler.json#/$defs/${name}` }, { type: 'object', properties: { config: { $ref: '#/$defs/config' } } }],
  })
  return {
    $schema: 'https://json-schema.org/draft/2020-12/schema',
    $id: `${OAUTH_ISSUER}${VIETQR_SCHEMA_PATH}`,
    title: 'VietQR bank transfer on eno.vn',
    description: `The ${VIETQR_HANDLER} payment handler: a VietQR bank transfer the buyer makes on eno.vn.`,
    name: VIETQR_HANDLER,
    version: VIETQR_VERSION,
    $defs: {
      config,
      [VIETQR_INSTRUMENT]: {
        title: 'VietQR transfer',
        description: 'Says the buyer will pay by VietQR at continue_url. It carries no credential.',
        allOf: [
          { $ref: `${UCP}/common/types/payment_instrument.json` },
          { type: 'object', properties: { type: { const: VIETQR_INSTRUMENT }, handler_id: { const: VIETQR_HANDLER_ID } }, not: { required: ['credential'] } },
        ],
      },
      [VIETQR_HANDLER]: {
        payment_instrument: { $ref: `#/$defs/${VIETQR_INSTRUMENT}` },
        platform_schema: variant('platform_schema', 'Platform'),
        business_schema: variant('business_schema', 'Business'),
        response_schema: variant('response_schema', 'Response'),
      },
    },
  }
}

/** The human-readable spec the handler entry points at, as markdown. */
export const vietqrSpec = () => `# VietQR payment handler for UCP: \`${VIETQR_HANDLER}\`

Version ${VIETQR_VERSION}, for UCP 2026-08-25. Schema: ${OAUTH_ISSUER}${VIETQR_SCHEMA_PATH}

eno.vn takes this payment for its own product only: an ad on a listing. Goods on eno.vn are paid to their seller directly and have no checkout here.

## Who takes part

- **Business:** eno.vn. It shows the VietQR code and confirms the transfer.
- **Platform:** the agent or app that opens the checkout. It needs no account, key or agreement.
- **Buyer:** the shop that owns the listing. It signs in on eno.vn and pays from any Vietnamese banking app.

## How a payment runs

1. Create a checkout. It answers \`requires_escalation\` with a \`continue_url\` on eno.vn.
2. Send the buyer to \`continue_url\`. They sign in, press Pay and scan the VietQR code.
3. eno.vn confirms the transfer by hand. This can take time after the buyer has paid.
4. Get the checkout again. It is \`completed\` once the transfer is confirmed, and the ad starts then.

A platform does not have to list this handler in its own profile: the whole payment happens on eno.vn, so any platform that can open \`continue_url\` supports it. eno.vn lists the handler in a checkout's answer only while that checkout can be paid.

## What a platform sends

Nothing is needed. On Complete, \`payment\` may be empty or hold one instrument:

\`\`\`json
{ "payment": { "instruments": [{ "id": "pay_1", "handler_id": "${VIETQR_HANDLER_ID}", "type": "${VIETQR_INSTRUMENT}" }] } }
\`\`\`

Complete does not take the money: while the transfer is not confirmed it answers \`requires_escalation\` with the same \`continue_url\`. Never send a card, a token or any other credential.

The API never returns the QR code or the bank account. Both are only on the signed-in page.

## When something goes wrong

| What happened | What the checkout says |
| --- | --- |
| The instrument has a credential, names another handler, or there is more than one | \`payment_failed\`, \`requires_buyer_input\`: send the buyer to \`continue_url\` |
| The transfer has not arrived or is not confirmed yet | \`buyer_handoff\`, \`requires_buyer_input\`: the code is still at \`continue_url\` |
| The order lapsed or the shop cancelled it | \`buyer_handoff\`, \`requires_buyer_input\`: money already sent is still matched by hand; otherwise start a new checkout |
| It was paid, but the listing is gone | \`buyer_handoff\`, \`requires_buyer_review\`: eno.vn refunds the transfer by hand |

## What ties a payment to its checkout

Each order has its own transfer reference and exact amount inside the VietQR code. eno.vn matches the transfer to the order by that reference.

## Currency

VND, in whole đồng.
`
