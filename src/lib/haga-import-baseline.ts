/**
 * WHAT THE 2026-11-25 IMPORT WROTE AS HAGA'S DATED PRICE LINES IN EACH REPAIR LISTING — the nightly sync's first record that
 * a repair table is still exactly eno's (src/lib/haga-sync.ts sectionSha: the "Prices as HAGA publishes them (read …)"
 * sentence and the "# Prices by model" table, in both languages). Owner, 2026-12-17: the sync replaces ONLY HAGA's dated
 * price lines, and holds for staff when those lines were changed. Key: the externalId after `hagasmartech:`.
 *
 * Computed on 2026-12-17 from production read-only (all twelve repair listings), and the same from the import's own research
 * (~/eno-haga-partner-2026-11-25/data.json) through src/lib/haga-partner.ts: all twelve agree.
 * ⛔ A FROZEN RECORD, NEVER RECOMPUTED: once the sync rewrites a table, the record it reads is the one it keeps itself (kv
 * `haga-sync:v1:tables`); this file only answers for a table the sync has never written. A used device needs no record: its
 * one dated line is recognised verbatim at the row's own price (haga-sync.ts swapUsedPrice).
 */
export const HAGA_IMPORT_TABLES: Readonly<Record<string, string>> = {
  'service-iphone-battery': 'f690b4bda360709a1d329e59',
  'service-iphone-board': 'f6a3649f5c95172e02674b77',
  'service-iphone-camera': 'f9fc5cccb0773b0996de9fee',
  'service-iphone-care': 'a819eb09575961e1ff1adb02',
  'service-iphone-charging': '3c44c7b25c589f9ec3c25a13',
  'service-iphone-housing': 'e988103d18f7a3694b8c862f',
  'service-iphone-parts': '61d1d3076f1a8f9614ec577f',
  'service-iphone-screen': '524d934dc6e55d0dd0c8fd22',
  'service-macbook-other': '5b780f17a5bcffda5aa1738a',
  'service-macbook-screen': 'c0f36fd6825c3aecfd1eb088',
  'service-samsung-other': '809cf91012950ab4465aeea3',
  'service-samsung-screen': '8416d4af26805329b19ddae0',
}
