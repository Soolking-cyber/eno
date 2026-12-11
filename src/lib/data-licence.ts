/**
 * ⛔ THE LICENCE OF ENO.VN'S OWN DATA (owner, 2026-12-09: "our datasets are missing licenses make sure we pick one for maximum
 * backlinks"; this REVERSES ruling R-f / decision 9 of 2026-09-27, which kept `license` out of the JSON-LD).
 *
 * CC BY 4.0, because its attribution is a credit WITH A LINK where that is reasonably practicable (§3(a)(1)(A)(v): "a URI or
 * hyperlink to the Licensed Material"), the licence Our World in Data publishes under, and one Google Dataset Search and
 * Google Images read. CC0 asks for nothing, and ODC-BY is less known outside databases.
 * ⚠️ THE LINK MAY BE NOFOLLOW, AND THE TERMS SAY SO: Google's spam policies count terms that require a link without letting the
 * linking site qualify it as link spam. CC BY does not dictate how a link is marked, and the cite box (each data page's #cite)
 * and the rent index's FAQ say a nofollow link is fine. So the licence is claimed only where such a page exists: each Dataset
 * points `usageInfo` at its cite box, a chart's ImageObject names the licence only with one, and each CSV's Link header names
 * both (rel="describedby" the cite box, rel="license" this).
 *
 * Covers what eno.vn computes and publishes: the HCMC Rent Index (and its CSV), the HCMC Teacher Cost & Pay Index (and its CSV),
 * eno Trading's own green Robusta asking prices (eno's first-party store; no other seller's listing is in that series), the iPhone
 * asking prices (src/lib/iphone-prices.ts: P25 and P75 over at least 5 listings from at least 3 sellers — a percentile can land on
 * one listing's price, which that listing already shows publicly; no lowest or highest listing is published),
 * and the charts of them (src/lib/infographics.ts). Not other sellers' listings, photos or guides.
 */
export const DATA_LICENCE_URL = 'https://creativecommons.org/licenses/by/4.0/'
export const DATA_LICENCE_NAME = 'CC BY 4.0'

/**
 * The licence as each copy-ready snippet carries it: CC BY §3(a)(1)(C) asks a reuser to name the licence with its URI or a link, so
 * what the cite box hands over (the HTML link, the plain citation, the chart embed) is a compliant credit as pasted (review,
 * 2026-12-09). The link to the licence is Creative Commons', not a second credit link to eno.vn: the brand anchor stays the one.
 */
export const LICENCE_HTML = `<a href="${DATA_LICENCE_URL}">${DATA_LICENCE_NAME}</a>`
export const LICENCE_TEXT = `Licence: ${DATA_LICENCE_NAME} (${DATA_LICENCE_URL}).`
