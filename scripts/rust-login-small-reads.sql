-- What a shop's page for the apps, and "Skip for now" on the daily review of a seller's listings, need of rows on which the login of the Rust service
-- (scripts/db-gate/grants.toml) has no right. role.mjs lets that login call shop_page_facts(), shown_reviews_of() and own_review_skip(); nobody else
-- may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-small-reads.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- fold() of src/lib/fold.ts: small letters without marks, one space for any white space, none at the ends. ICU lowers as JavaScript does. Only for the
-- function below.
CREATE OR REPLACE FUNCTION public.folded_name(said text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = pg_catalog, pg_temp AS $$
  SELECT btrim(replace(regexp_replace(regexp_replace(normalize(lower(coalesce(said, '') COLLATE "und-x-icu"), NFD), '[\u0300-\u036f]', '', 'g'),
    '[\u0009-\u000d\u0020\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000\ufeff]+', ' ', 'g'), 'đ', 'd'), ' ')
$$;

-- isBusinessVerified() of src/lib/business-verification.ts: the approval has not run out, the identity is still the approved one, and the tax register, asked
-- in the last 180 days, confirms the name. The Rust twin is eno-base: business_verification.rs; a test holds the two together. Only for the function below:
-- of the legal identity nothing but this yes or no leaves the database.
CREATE OR REPLACE FUNCTION public.shop_is_verified(shop text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT coalesce((SELECT s."verifiedUntil" > t.at
      AND s."verifiedIdentityHash" = encode(sha256(convert_to(concat_ws('␟', public.folded_name(s.name), public.folded_name(s."legalName"),
            public.folded_name(s."legalAddress"), regexp_replace(coalesce(s."idNumber", ''), '[^0-9]', '', 'g'),
            regexp_replace(coalesce(s."taxCode", ''), '[^0-9-]', '', 'g')), 'UTF8')), 'hex')
      AND s."taxCode" <> '' AND s."taxActive" AND s."taxCheckedAt" >= t.at - interval '180 days'
      AND n.registered <> '' AND n.claimed <> ''
      -- A part of the name is enough from eight UTF-16 units on, as JavaScript counts them.
      AND (n.registered = n.claimed OR (strpos(n.registered, n.claimed) > 0 OR strpos(n.claimed, n.registered) > 0)
        AND least(length(n.registered) + length(regexp_replace(n.registered, '[\u0001-\uffff]', '', 'g')),
                  length(n.claimed) + length(regexp_replace(n.claimed, '[\u0001-\uffff]', '', 'g'))) >= 8)
    FROM public."Seller" s,
      LATERAL (SELECT date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC') AS at) t,
      LATERAL (SELECT public.folded_name(s."taxRegisteredName") AS registered, public.folded_name(coalesce(nullif(s."legalName", ''), s.name)) AS claimed) n
   WHERE s.id = shop), false)
$$;

-- A shop's public page (eno-browse: sellers_id.rs), beside what the login reads itself: what the shop says about itself, the day its owner was last here, the
-- owner's picture where it stands for the shop's own, and whether the business is verified.
CREATE OR REPLACE FUNCTION public.shop_page_facts(shop text)
RETURNS TABLE (bio text, location text, "ownerLastSeenDay" timestamp(3), "ownerAvatarUrl" text, "businessVerified" boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.bio, s.location, date_trunc('day', o."lastSeenAt")::timestamp(3),
         CASE WHEN coalesce(s."avatarUrl", '') = '' AND o."accountType" = 'individual' THEN o."avatarUrl" END,
         coalesce(o."accountType" = 'business', false) AND public.shop_is_verified(s.id)
    FROM public."Seller" s LEFT JOIN public."Profile" o ON o.id = s."ownerId" WHERE s.id = shop
$$;

-- The newest reviews of a shop as its page shows them (eno-listings: seller_metrics.rs). Not who wrote one, only whether it hangs on a chat or an account;
-- the basis goes with that alone.
CREATE OR REPLACE FUNCTION public.shown_reviews_of(shop text, most bigint)
RETURNS TABLE (id text, author text, rating integer, text text, "createdAt" timestamp(3), verified boolean, basis text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, r.author, r.rating, r.text, r."createdAt", v.yes, CASE WHEN v.yes THEN r.basis END
    FROM public."Review" r, LATERAL (SELECT coalesce(r."conversationId", '') <> '' OR r."authorProfileId" IS NOT NULL AS yes) v
   WHERE r."sellerId" = shop ORDER BY r."createdAt" DESC, r.id DESC LIMIT least(most, 100)
$$;

-- "Skip for now" (eno-listings: availability_skip.rs): one more for this person, and the new number. Nothing without a session of theirs that the auth server
-- still has.
CREATE OR REPLACE FUNCTION public.own_review_skip(who uuid, session uuid) RETURNS integer
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  UPDATE public."Profile" p SET "availabilitySkips" = p."availabilitySkips" + 1, "updatedAt" = date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC')
   WHERE p.id = who AND EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who)
  RETURNING p."availabilitySkips"
$$;

REVOKE ALL ON FUNCTION public.folded_name(text), public.shop_is_verified(text), public.shop_page_facts(text), public.shown_reviews_of(text, bigint),
  public.own_review_skip(uuid, uuid) FROM PUBLIC, anon, authenticated, service_role;
