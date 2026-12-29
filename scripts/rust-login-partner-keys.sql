-- What the login of the Rust service (scripts/db-gate/grants.toml) may ask about the caller of the partner API: it has no right on "ApiKey" or
-- "WebhookEndpoint". A key is found by the hash of what the caller showed; everything after that by the id of that key, which nothing this
-- login can read names. role.mjs lets it call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-partner-keys.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them. All but `api_key_used` only read.

-- Whose key this is (eno-oauth: auth.rs). A revoked key, and a sign-in without a shop, is no key here.
CREATE OR REPLACE FUNCTION public.api_key_caller(hash text)
RETURNS TABLE (id text, "sellerId" text, "profileId" uuid, scopes text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT k.id, k."sellerId", k."profileId", k.scopes
    FROM public."ApiKey" k WHERE k."hashedKey" = hash AND k."revokedAt" IS NULL AND k."sellerId" IS NOT NULL
$$;

-- The one write: when the key was last used, which its owner sees in the dashboard.
CREATE OR REPLACE FUNCTION public.api_key_used(key text) RETURNS void
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  UPDATE public."ApiKey" SET "lastUsedAt" = now() AT TIME ZONE 'UTC' WHERE id = key AND "revokedAt" IS NULL AND "sellerId" IS NOT NULL
$$;

-- The shop of a key as its owner sees it, its number too (eno-partner: v1_shop.rs; eno-agents: mcp_tools.rs).
CREATE OR REPLACE FUNCTION public.shop_of_key(key text)
RETURNS TABLE (id text, "ownerId" uuid, name text, bio text, location text, phone text, "avatarUrl" text, "trustScore" integer, "trustTier" text,
  "responseRate" integer, "memberSince" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id, s."ownerId", s.name, s.bio, s.location, s.phone, s."avatarUrl", s."trustScore", s."trustTier", s."responseRate", s."memberSince"
    FROM public."ApiKey" k JOIN public."Seller" s ON s.id = k."sellerId" WHERE k.id = key AND k."revokedAt" IS NULL
$$;

-- Where the shop of a key has its events sent, newest first. The secrets that sign them are never in an answer.
CREATE OR REPLACE FUNCTION public.webhooks_of_key(key text)
RETURNS TABLE (id text, url text, events text, enabled boolean, "failureCount" integer, "lastError" text, "lastDeliveryAt" timestamp(3),
  "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT w.id, w.url, w.events, w.enabled, w."failureCount", w."lastError", w."lastDeliveryAt", w."createdAt"
    FROM public."ApiKey" k JOIN public."WebhookEndpoint" w ON w."sellerId" = k."sellerId" WHERE k.id = key AND k."revokedAt" IS NULL
    ORDER BY w."createdAt" DESC, w.id DESC
$$;

REVOKE ALL ON FUNCTION public.api_key_caller(text), public.api_key_used(text), public.shop_of_key(text), public.webhooks_of_key(text)
  FROM PUBLIC, anon, authenticated, service_role;
