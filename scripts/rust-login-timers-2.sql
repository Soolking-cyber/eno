-- What the login of the Rust service (scripts/db-gate/grants.toml) may do in the nightly job new-apple: status and price of the new goods of three shops
-- eno runs, and the day their staff link was last confirmed. It cannot change a listing itself or see the staff's purchase links. A row of these functions
-- is always one with an "externalId" that starts with `new:` in one of those three shops; whatever other ids are named, nothing happens to them.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-timers-2.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know it. Undo: drop the functions named in the REVOKE at the end.
-- In TypeScript: src/lib/new-apple-night.ts, src/lib/affiliate-price-refresh.ts.

-- The shops with new goods (src/lib/new-apple.ts) while eno runs them (src/lib/eno-run-partners.ts): a pinned pair of shop and owner that is an official
-- partner. Only the functions below ask.
CREATE OR REPLACE FUNCTION public.new_goods_shops() RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id FROM public."Seller" s WHERE s."officialPartner" AND (s.id, s."ownerId") IN (
    ('cmwgyb5sl0001rjq4yuj9b2sq', 'ea489372-35f3-4b81-9d91-d8ce5b840b4d'::uuid),
    ('cmt78nvif0000gpq48kvzmxjw', 'a7dcc001-3521-4732-a07b-fda02d50b3b6'::uuid),
    ('cmwgyb5m10000rjq4xxjkwwaz', '18e1fa7c-0a61-4441-9afa-4ed15ca35d25'::uuid))
$$;

-- The staff's purchase links of the new goods of one of those shops, with the time each was last confirmed.
CREATE OR REPLACE FUNCTION public.new_goods_links(shop text) RETURNS TABLE (listing text, url text, confirmed timestamp)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."listingId", p.url, p."updatedAt" FROM public."Listing" l JOIN public."PartnerPurchaseLink" p ON p."listingId" = l.id
   WHERE l."sellerId" = shop AND l."externalId" LIKE 'new:%' AND shop IN (SELECT public.new_goods_shops())
$$;

-- Gone from the shop: sold.
CREATE OR REPLACE FUNCTION public.new_goods_sold(ids text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET status = 'sold', "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE l.id = ANY (ids) AND l.status = 'active' AND l."externalId" LIKE 'new:%' AND l."sellerId" IN (SELECT public.new_goods_shops());
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- sellStaleNewApple of new-apple-night.ts: the goods whose link nobody confirmed since `before`, and those sold. It asks for the shops by id alone, as
-- there: also while one of them is not eno's for a moment. Never what was confirmed in the last six days, whatever time is named. ⛔ No login may call these
-- two: only the night of affiliate-prices does, which is not mounted. The night of new-apple has the same rule and sells through `new_goods_sold`.
CREATE OR REPLACE FUNCTION public.new_goods_unconfirmed(before timestamp) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT l.id FROM public."Listing" l LEFT JOIN public."PartnerPurchaseLink" p ON p."listingId" = l.id
   WHERE l."sellerId" IN ('cmwgyb5sl0001rjq4yuj9b2sq', 'cmt78nvif0000gpq48kvzmxjw', 'cmwgyb5m10000rjq4xxjkwwaz') AND l."externalId" LIKE 'new:%'
     AND l.status = 'active' AND (p."listingId" IS NULL OR p."updatedAt" < least(before, now() AT TIME ZONE 'utc' - interval '6 days')) ORDER BY l.id
$$;

CREATE OR REPLACE FUNCTION public.new_goods_expired(before timestamp) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET status = 'sold', "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE l.id IN (SELECT public.new_goods_unconfirmed(before)) AND l.status = 'active';
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- Back in the shop: on sale again, unless a person marked it sold or it waits for a licence check (licenceClearedSql of src/lib/licence-stamp.ts).
CREATE OR REPLACE FUNCTION public.new_goods_back(ids text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET status = 'active', "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE l.id = ANY (ids) AND l.status = 'sold' AND l."soldChannel" IS NULL AND l."soldAt" IS NULL
     AND l."externalId" LIKE 'new:%' AND l."sellerId" IN (SELECT public.new_goods_shops())
     AND (l."subcategorySlug" IS NULL OR l."subcategorySlug" NOT IN ('visa-legal','legal-permits') OR (l."sellerId" = 'b6b7b817-6af9-4d37-a762-cf54f6ec74e6' AND l."subcategorySlug" IN ('visa-legal')) OR l."verificationMethod" LIKE 'licence:v1:%');
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- Back in the shop, and its text may not be shown (src/lib/restock-screen.ts): hidden instead.
CREATE OR REPLACE FUNCTION public.new_goods_refused(ids text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET status = 'hidden', "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE l.id = ANY (ids) AND l.status = 'sold' AND l."externalId" LIKE 'new:%' AND l."sellerId" IN (SELECT public.new_goods_shops());
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- The price of today, if it can be one: between the cheapest headphones at half price and the dearest Mac (plausible_new_price), and no more than 40 % from
-- the stored one (plausible_move). The public link of these shops stays empty, so none can be given.
CREATE OR REPLACE FUNCTION public.new_goods_priced(ids text[], prices double precision[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  IF greatest(cardinality(ids), cardinality(prices)) > 200 THEN
    RAISE EXCEPTION 'more than 200 prices at once';
  END IF;
  UPDATE public."Listing" l SET price = v.price, "updatedAt" = now() AT TIME ZONE 'utc' FROM unnest(ids, prices) AS v (id, price)
   WHERE l.id = v.id AND l.status IN ('active', 'sold') AND v.price BETWEEN 400000 AND 250000000 AND v.price BETWEEN l.price * 0.6 AND l.price * 1.4
     AND l."externalId" LIKE 'new:%' AND l."sellerId" IN (SELECT public.new_goods_shops());
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- The goods whose page was read tonight: their links count as fresh again. The listing is not touched.
CREATE OR REPLACE FUNCTION public.new_goods_confirmed(shop text, ids text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."PartnerPurchaseLink" p SET "updatedAt" = now() AT TIME ZONE 'utc' FROM public."Listing" l
   WHERE l.id = p."listingId" AND p."listingId" = ANY (ids) AND l."externalId" LIKE 'new:%' AND l."sellerId" = shop AND shop IN (SELECT public.new_goods_shops());
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- Status, price and links of all those goods, as one word, for the comparison of the two servers. By id alone, as `new_goods_unconfirmed`. No time is in it.
CREATE OR REPLACE FUNCTION public.new_goods_digest() RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT md5(coalesce(string_agg(concat_ws(chr(31), l.id, l.status, l.price, coalesce(l."affiliateUrl", '-'), coalesce(p.url, '-')), chr(30) ORDER BY l.id COLLATE "C"), ''))
    FROM public."Listing" l LEFT JOIN public."PartnerPurchaseLink" p ON p."listingId" = l.id
   WHERE l."externalId" LIKE 'new:%' AND l."sellerId" IN ('cmwgyb5sl0001rjq4yuj9b2sq', 'cmt78nvif0000gpq48kvzmxjw', 'cmwgyb5m10000rjq4xxjkwwaz')
$$;

REVOKE ALL ON FUNCTION public.new_goods_shops(), public.new_goods_links(text), public.new_goods_unconfirmed(timestamp), public.new_goods_expired(timestamp),
  public.new_goods_sold(text[]), public.new_goods_back(text[]), public.new_goods_refused(text[]), public.new_goods_priced(text[], double precision[]),
  public.new_goods_confirmed(text, text[]), public.new_goods_digest()
  FROM PUBLIC, anon, authenticated, service_role;
