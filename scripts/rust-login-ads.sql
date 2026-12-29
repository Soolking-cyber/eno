-- What the login of the Rust service (scripts/db-gate/grants.toml) reads about a shop's ads: of the tables it sees only what the feed shows, ads
-- that run and their approved pictures, and neither who booked them nor their figures. A
-- person's session, which the auth server must still have, gives the ads of that person's shop, and an API key those of its shop. Nothing here
-- changes a row. role.mjs lets the login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-ads.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- The shop's last 50 ads with what each shows (eno-ads: dashboard.rs). An order that waits for its transfer or was cancelled is no ad.
CREATE OR REPLACE FUNCTION public.own_ads(who uuid, session uuid)
RETURNS TABLE (id text, "listingId" text, "creativeId" text, status text, "startsAt" timestamp(3), "endsAt" timestamp(3), amount text, asset text,
  impressions integer, clicks integer, "durationSec" integer, title text, headline text, "advertiserName" text, "imageUrl" text, "creativeStatus" text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT a.id, a."listingId", a."creativeId", a.status, a."startsAt", a."endsAt", a.amount, a.asset, a.impressions, a.clicks, a."durationSec",
         l.title, c.headline, c."advertiserName", c."imageUrl", c.status
    FROM auth.sessions x JOIN public."Seller" s ON s."ownerId" = x.user_id JOIN public."ListingAd" a ON a."sellerId" = s.id
    LEFT JOIN public."Listing" l ON l.id = a."listingId" AND l."sellerId" = s.id
    LEFT JOIN public."AdCreative" c ON c.id = a."creativeId" AND c."sellerId" = s.id
   WHERE x.id = session AND x.user_id = who AND a.status IN ('active', 'pending', 'unknown', 'review')
   ORDER BY a."createdAt" DESC, a.id DESC LIMIT 50
$$;

-- The hours of these ads, as far as they are that shop's: the newest first, so that a limit ever reached drops the oldest.
CREATE OR REPLACE FUNCTION public.own_ad_hours(who uuid, session uuid, ads text[], since timestamp)
RETURNS TABLE ("adId" text, bucket timestamp(3), impressions integer, clicks integer, invalid integer, "reachNew" integer)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT h."adId", h.bucket, h.impressions, h.clicks, h.invalid, h."reachNew"
    FROM auth.sessions x JOIN public."Seller" s ON s."ownerId" = x.user_id JOIN public."ListingAd" a ON a."sellerId" = s.id
    JOIN public."AdStat" h ON h."adId" = a.id
   WHERE x.id = session AND x.user_id = who AND a.id = ANY (ads) AND h.bucket >= since
   ORDER BY h.bucket DESC, h."adId" LIMIT 20000
$$;

-- The shop's orders by bank transfer that still wait for it: what the list shows and nothing else, so no account, payer or signature.
CREATE OR REPLACE FUNCTION public.own_ad_orders(who uuid, session uuid, since timestamp)
RETURNS TABLE (id text, reference text, creative boolean, period text, amount text, "createdAt" timestamp(3), "payerPaidAt" text, target text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT a.id, a."authNonce", coalesce(a."creativeId", '') <> '',
         CASE WHEN jsonb_typeof(a."payloadJson" -> 'period') = 'string' THEN a."payloadJson" ->> 'period' END, a.amount, a."createdAt",
         CASE WHEN jsonb_typeof(a."payloadJson" -> 'payerPaidAt') = 'string' THEN a."payloadJson" ->> 'payerPaidAt' END,
         nullif(CASE WHEN coalesce(a."listingId", '') <> '' THEN l.title ELSE c.headline END, '')
    FROM auth.sessions x JOIN public."Seller" s ON s."ownerId" = x.user_id JOIN public."ListingAd" a ON a."sellerId" = s.id
    LEFT JOIN public."Listing" l ON l.id = a."listingId" AND l."sellerId" = s.id
    LEFT JOIN public."AdCreative" c ON c.id = a."creativeId" AND c."sellerId" = s.id
   WHERE x.id = session AND x.user_id = who AND a.via = 'bank' AND a.status = 'awaiting_transfer' AND a."createdAt" > since
   ORDER BY a."createdAt" DESC, a.id LIMIT 20
$$;

-- One ad of the shop of a key that may read figures, and all its hours (eno-ads: stats.rs). A run is at most 90 days, 2,160 hours.
CREATE OR REPLACE FUNCTION public.ad_of_key(key text, ad text)
RETURNS TABLE (id text, "listingId" text, "creativeId" text, status text, "startsAt" timestamp(3), "endsAt" timestamp(3), amount text, asset text,
  impressions integer, clicks integer)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT a.id, a."listingId", a."creativeId", a.status, a."startsAt", a."endsAt", a.amount, a.asset, a.impressions, a.clicks
    FROM public."ApiKey" k JOIN public."ListingAd" a ON a."sellerId" = k."sellerId"
   WHERE k.id = key AND k."revokedAt" IS NULL AND 'analytics:read' = ANY (regexp_split_to_array(k.scopes, '\s+'))
     AND a.id = ad AND a.status NOT IN ('awaiting_transfer', 'cancelled')
$$;

CREATE OR REPLACE FUNCTION public.ad_hours_of_key(key text, ad text)
RETURNS TABLE (bucket timestamp(3), impressions integer, clicks integer, invalid integer, "reachNew" integer)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT h.bucket, h.impressions, h.clicks, h.invalid, h."reachNew"
    FROM public."ApiKey" k JOIN public."ListingAd" a ON a."sellerId" = k."sellerId" JOIN public."AdStat" h ON h."adId" = a.id
   WHERE k.id = key AND k."revokedAt" IS NULL AND 'analytics:read' = ANY (regexp_split_to_array(k.scopes, '\s+'))
     AND a.id = ad AND a.status NOT IN ('awaiting_transfer', 'cancelled')
   ORDER BY h.bucket LIMIT 2200
$$;

REVOKE ALL ON FUNCTION public.own_ads(uuid, uuid), public.own_ad_hours(uuid, uuid, text[], timestamp), public.own_ad_orders(uuid, uuid, timestamp),
  public.ad_of_key(text, text), public.ad_hours_of_key(text, text)
  FROM PUBLIC, anon, authenticated, service_role;
