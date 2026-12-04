import { OAUTH_ISSUER, SIGN_IN_SCOPES } from '@/lib/api/oauth'
import { SITE_NAME } from '@/lib/edition'
import { MCP_SERVER_TITLE } from '@/lib/mcp-registry'
import { ALL_VERSIONS } from '@/lib/mcp/modern'
import { bearerCardHeader } from '@/lib/mcp/server-card-auth'
import { MCP_ADS_PATH } from '@/lib/mcp/surfaces'

/**
 * The ADS address's Server Card (src/app/api/mcp/ads/server-card/route.ts). In the MCP Registry as `vn.eno/ads` since 2026-12-02, so directories
 * reach it on its own: ora.ai scored it as the site's MCP server and found no card (2026-12-04). ⛔ Every field is true of /api/mcp/ads; its
 * title/version are its serverInfo's (server-card.test.ts pins them); `name` is its registry name. It stays out of the site-wide card and the AI catalog, which describe
 * /api/mcp (surfaces.ts).
 */
const RDNS = SITE_NAME.split('.').reverse().join('.')

export function adsServerCard() {
  return {
    $schema: 'https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json',
    name: `${RDNS}/ads`,
    version: '2.0.0',
    // ⚠️ 100 characters at most (the card schema). The registry entry's own sentence.
    description: `Buy ads on ${SITE_NAME} for AI agents: get an offer, promote a listing or create an ad, read its stats.`,
    title: MCP_SERVER_TITLE,
    websiteUrl: `${OAUTH_ISSUER}/developers/mcp`,
    icons: [{ src: `${OAUTH_ISSUER}/icon-512.png`, mimeType: 'image/png', sizes: ['512x512'] }],
    remotes: [
      { type: 'streamable-http', url: `${OAUTH_ISSUER}${MCP_ADS_PATH}`, supportedProtocolVersions: ALL_VERSIONS, headers: [bearerCardHeader('search tools')] },
    ],
    _meta: {
      [`${RDNS}/ads`]: {
        authorizationServer: OAUTH_ISSUER,
        protectedResourceMetadata: `${OAUTH_ISSUER}/.well-known/oauth-protected-resource${MCP_ADS_PATH}`,
        authorizationServerMetadata: `${OAUTH_ISSUER}/.well-known/oauth-authorization-server`,
        scopes: [...SIGN_IN_SCOPES],
        documentation: `${OAUTH_ISSUER}/developers/mcp`,
      },
    },
  }
}
