-- What the login of the Rust service (scripts/db-gate/grants.toml) may do in three more nightly jobs: identity-marks, new-apple and affiliate-prices.
-- It cannot change a listing itself, read an identity check or see the staff's purchase links. Each function here does one step of a job, for the few
-- listings that job is about, and nothing else.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-timers-2.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know it. Undo: drop the functions named in the REVOKE at the end.

-- ── identity-marks: src/lib/teachers/identity-mark-card.ts, src/lib/compliance/identity-reconcile.ts ──

-- The teachers whose card may be out of date: with an identity check, with a mark on the card, or who hid it since `since`.
CREATE OR REPLACE FUNCTION public.teachers_with_marks(since timestamp) RETURNS TABLE (profile uuid, full_name text, mark_on boolean, withdrawn_at timestamp,
  holds_identity boolean, listing text, status text, notice text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT * FROM (
    SELECT t."profileId", t."fullName", t."identityMarkOn", t."identityMarkWithdrawnAt" AS withdrawn_at,
           EXISTS (SELECT 1 FROM public.identity_verifications i WHERE i."profileId" = t."profileId") AS holds_identity, l.id, l.status, l."identityMarkNotice" AS notice
      FROM public."TeacherProfile" t LEFT JOIN public."Listing" l ON l.id = t."listingId") m
   WHERE m.holds_identity OR m.notice IS NOT NULL OR m.withdrawn_at >= since ORDER BY m."profileId"
$$;

-- One teacher, as the mark is judged and as the pages to refresh are found.
CREATE OR REPLACE FUNCTION public.teacher_mark_of(teacher uuid) RETURNS TABLE ("profileId" uuid, "fullName" text, "identityMarkOn" boolean,
  "identityMarkWithdrawnAt" timestamp, "listingId" text, "currentDistrictKey" text, "currentDistrict" text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT t."profileId", t."fullName", t."identityMarkOn", t."identityMarkWithdrawnAt", t."listingId", t."currentDistrictKey", t."currentDistrict"
    FROM public."TeacherProfile" t WHERE t."profileId" = teacher
$$;

-- The decisions about one teacher. The two names on the document only of a check that passed, and only while the teacher has a listing and did not hide the
-- mark: without that nobody compares them.
CREATE OR REPLACE FUNCTION public.identity_checks_of_teacher(teacher uuid) RETURNS TABLE ("profileId" uuid, status text, "decidedAt" timestamp,
  "documentExpiresAt" timestamp, surname text, "givenNames" text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT i."profileId", i.status, i."decidedAt", i."documentExpiresAt",
         CASE WHEN named.so AND jsonb_typeof(i.evidence #> '{decisionInput,surname}') = 'string' THEN i.evidence #>> '{decisionInput,surname}' END,
         CASE WHEN named.so AND jsonb_typeof(i.evidence #> '{decisionInput,givenNames}') = 'string' THEN i.evidence #>> '{decisionInput,givenNames}' END
    FROM public.identity_verifications i JOIN public."TeacherProfile" t ON t."profileId" = i."profileId",
         LATERAL (SELECT i.status = 'verified' AND t."listingId" IS NOT NULL AND (t."identityMarkOn" OR t."identityMarkWithdrawnAt" IS NULL) AS so) named
   WHERE i."profileId" = teacher ORDER BY i.id
$$;

-- Writes one teacher's mark and says whether it changed. The service compares the names; here is the rest of the rule, so that a mark is never set without a
-- check that passed, still holds and was not taken back, nor against the teacher's own wish, nor on a removed listing. Taking one off always works.
-- '2026-10-16-auto' is IDENTITY_MARK_NOTICE_VERSION. "updatedAt" stays: the mark is no edit of the listing.
CREATE OR REPLACE FUNCTION public.set_identity_mark(teacher uuid, shown boolean) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE target text;
BEGIN
  IF shown AND NOT EXISTS (
    SELECT 1 FROM public."TeacherProfile" t JOIN public.identity_verifications i ON i."profileId" = t."profileId"
     WHERE t."profileId" = teacher AND (t."identityMarkOn" OR t."identityMarkWithdrawnAt" IS NULL) AND i.status = 'verified'
       AND (i."documentExpiresAt" IS NULL OR i."documentExpiresAt" >= date_trunc('day', now() AT TIME ZONE 'Asia/Ho_Chi_Minh') - interval '7 hours')   -- the clock
       AND NOT EXISTS (SELECT 1 FROM public.identity_verifications r WHERE r."profileId" = teacher AND r.status = 'revoked')) THEN
    RAISE EXCEPTION 'no identity check of this teacher allows the mark';
  END IF;
  target := CASE WHEN shown THEN '2026-10-16-auto' END;
  UPDATE public."Listing" l SET "identityMarkNotice" = target FROM public."TeacherProfile" t
   WHERE t."profileId" = teacher AND l.id = t."listingId" AND l."identityMarkNotice" IS DISTINCT FROM target AND (target IS NULL OR l.status <> 'removed');
  RETURN FOUND;
END $$;

-- Marks on listings that no teacher stands behind any more: how many, and off with them.
CREATE OR REPLACE FUNCTION public.count_orphan_marks() RETURNS integer
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT count(*)::int FROM public."Listing" l
   WHERE l."identityMarkNotice" IS NOT NULL AND NOT EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."listingId" = l.id)
$$;

CREATE OR REPLACE FUNCTION public.clear_orphan_marks() RETURNS SETOF text
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  UPDATE public."Listing" l SET "identityMarkNotice" = NULL
   WHERE l."identityMarkNotice" IS NOT NULL AND NOT EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."listingId" = l.id)
  RETURNING l.id
$$;

-- Every mark there is, as one word: what the job leaves, for the comparison of the two servers.
CREATE OR REPLACE FUNCTION public.marks_digest() RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT md5(coalesce(string_agg(l.id || '=' || l."identityMarkNotice", ',' ORDER BY l.id COLLATE "C"), '')) FROM public."Listing" l WHERE l."identityMarkNotice" IS NOT NULL
$$;

-- ── new-apple and affiliate-prices: src/lib/new-apple-night.ts, src/lib/affiliate-night.ts, src/lib/affiliate-price-refresh.ts ──

-- The shops eno runs (src/lib/eno-run-partners.ts): a pinned pair of shop and owner, while it is an official partner. Only the functions below ask.
CREATE OR REPLACE FUNCTION public.shops_eno_runs() RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id FROM public."Seller" s WHERE s."officialPartner" AND (s.id, s."ownerId") IN (
    ('cmt78nvif0000gpq48kvzmxjw', 'a7dcc001-3521-4732-a07b-fda02d50b3b6'::uuid),
    ('cmtr9qva90000glq44fkjs18b', '26101f3e-bb4a-45bc-8bf1-d2f0720e41cc'::uuid),
    ('cmwgyb5m10000rjq4xxjkwwaz', '18e1fa7c-0a61-4441-9afa-4ed15ca35d25'::uuid),
    ('cmwgyb5sl0001rjq4yuj9b2sq', 'ea489372-35f3-4b81-9d91-d8ce5b840b4d'::uuid))
$$;

-- The staff's purchase links of one of those shops, with the time each was last confirmed.
CREATE OR REPLACE FUNCTION public.shop_links(shop text) RETURNS TABLE (listing text, url text, confirmed timestamp)
LANGUAGE sql STABLE ROWS 3000 SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."listingId", p.url, p."updatedAt" FROM public."Listing" l JOIN public."PartnerPurchaseLink" p ON p."listingId" = l.id
   WHERE l."sellerId" = shop AND shop IN (SELECT public.shops_eno_runs())
$$;

-- Gone from the shop: sold.
CREATE OR REPLACE FUNCTION public.shop_goods_sold(ids text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET status = 'sold', "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE l.id = ANY (ids) AND l.status = 'active' AND l."externalId" IS NOT NULL AND l."sellerId" IN (SELECT public.shops_eno_runs());
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- sellStaleNewApple of new-apple-night.ts: the new goods of its three shops whose link nobody confirmed since `before`, and those sold. It asks for the shops
-- by id alone, as there: also while one of them is not eno's for a moment. Never what was confirmed in the last six days, whatever time is named.
CREATE OR REPLACE FUNCTION public.unconfirmed_goods(before timestamp) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT l.id FROM public."Listing" l LEFT JOIN public."PartnerPurchaseLink" p ON p."listingId" = l.id
   WHERE l."sellerId" IN ('cmwgyb5sl0001rjq4yuj9b2sq', 'cmt78nvif0000gpq48kvzmxjw', 'cmwgyb5m10000rjq4xxjkwwaz') AND l."externalId" LIKE 'new:%'
     AND l.status = 'active' AND (p."listingId" IS NULL OR p."updatedAt" < least(before, now() AT TIME ZONE 'utc' - interval '6 days')) ORDER BY l.id
$$;

CREATE OR REPLACE FUNCTION public.sell_unconfirmed_goods(before timestamp) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET status = 'sold', "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE l.id IN (SELECT public.unconfirmed_goods(before)) AND l.status = 'active';
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- Back in the shop: on sale again, unless a person marked it sold or it waits for a licence check (licenceClearedSql of src/lib/licence-stamp.ts).
CREATE OR REPLACE FUNCTION public.shop_goods_back(ids text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET status = 'active', "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE l.id = ANY (ids) AND l.status = 'sold' AND l."soldChannel" IS NULL AND l."soldAt" IS NULL
     AND l."externalId" IS NOT NULL AND l."sellerId" IN (SELECT public.shops_eno_runs())
     AND (l."subcategorySlug" IS NULL OR l."subcategorySlug" NOT IN ('visa-legal','legal-permits') OR (l."sellerId" = 'b6b7b817-6af9-4d37-a762-cf54f6ec74e6' AND l."subcategorySlug" IN ('visa-legal')) OR l."verificationMethod" LIKE 'licence:v1:%');
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- Back in the shop, and its text may not be shown (src/lib/restock-screen.ts): hidden instead.
CREATE OR REPLACE FUNCTION public.shop_goods_refused(ids text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET status = 'hidden', "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE l.id = ANY (ids) AND l.status = 'sold' AND l."externalId" IS NOT NULL AND l."sellerId" IN (SELECT public.shops_eno_runs());
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- The price of today. The public link of these shops stays empty, so none can be given.
CREATE OR REPLACE FUNCTION public.shop_goods_priced(ids text[], prices double precision[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."Listing" l SET price = v.price, "updatedAt" = now() AT TIME ZONE 'utc' FROM unnest(ids, prices) AS v (id, price)
   WHERE l.id = v.id AND l.status IN ('active', 'sold') AND v.price > 0 AND v.price < 'Infinity'
     AND l."externalId" IS NOT NULL AND l."sellerId" IN (SELECT public.shops_eno_runs());
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- The new goods whose page was read tonight: their links count as fresh again. The listing is not touched.
CREATE OR REPLACE FUNCTION public.shop_links_confirmed(shop text, ids text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public."PartnerPurchaseLink" p SET "updatedAt" = now() AT TIME ZONE 'utc' FROM public."Listing" l
   WHERE l.id = p."listingId" AND p."listingId" = ANY (ids) AND l."externalId" LIKE 'new:%' AND l."sellerId" = shop AND shop IN (SELECT public.shops_eno_runs());
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- The purchase links as the shop's feed has them today; an equal one is left as it was.
CREATE OR REPLACE FUNCTION public.save_shop_links(ids text[], urls text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  INSERT INTO public."PartnerPurchaseLink" ("listingId", url, "updatedAt")
  SELECT l.id, v.url, now() AT TIME ZONE 'utc' FROM unnest(ids, urls) AS v (id, url) JOIN public."Listing" l ON l.id = v.id
   WHERE v.url ~ '^https?://' AND l."externalId" IS NOT NULL AND l."sellerId" IN (SELECT public.shops_eno_runs())
  ON CONFLICT ("listingId") DO UPDATE SET url = EXCLUDED.url, "updatedAt" = EXCLUDED."updatedAt"
   WHERE "PartnerPurchaseLink".url IS DISTINCT FROM EXCLUDED.url;
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- movePublicLinksToStaff of src/lib/partner-purchase-link.ts for one of those shops, as one: no link written meanwhile is lost.
CREATE OR REPLACE FUNCTION public.shop_links_to_staff(shop text) RETURNS SETOF text
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  WITH old AS (
    SELECT l.id, l."affiliateUrl" AS url FROM public."Listing" l
     WHERE l."sellerId" = shop AND l."affiliateUrl" IS NOT NULL AND shop IN (SELECT public.shops_eno_runs()) FOR UPDATE
  ), staff AS (
    INSERT INTO public."PartnerPurchaseLink" ("listingId", url, "updatedAt") SELECT old.id, old.url, now() AT TIME ZONE 'utc' FROM old
    ON CONFLICT ("listingId") DO NOTHING
  )
  UPDATE public."Listing" l SET "affiliateUrl" = NULL,
         "updatedAt" = CASE WHEN l.status IN ('active', 'sold') THEN now() AT TIME ZONE 'utc' ELSE l."updatedAt" END
    FROM old WHERE l.id = old.id RETURNING l.id
$$;

-- Status, price and links of all those goods, as one word, for the comparison of the two servers. No time is in it.
CREATE OR REPLACE FUNCTION public.shop_goods_digest() RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT md5(coalesce(string_agg(concat_ws(chr(31), l.id, l.status, l.price, coalesce(l."affiliateUrl", '-'), coalesce(p.url, '-')), chr(30) ORDER BY l.id COLLATE "C"), ''))
    FROM public."Listing" l LEFT JOIN public."PartnerPurchaseLink" p ON p."listingId" = l.id
   WHERE l."externalId" IS NOT NULL AND l."sellerId" IN (SELECT public.shops_eno_runs())
$$;

REVOKE ALL ON FUNCTION public.teachers_with_marks(timestamp), public.teacher_mark_of(uuid), public.identity_checks_of_teacher(uuid),
  public.set_identity_mark(uuid, boolean), public.count_orphan_marks(), public.clear_orphan_marks(), public.marks_digest(), public.shops_eno_runs(),
  public.shop_links(text), public.unconfirmed_goods(timestamp),
  public.sell_unconfirmed_goods(timestamp), public.shop_goods_sold(text[]), public.shop_goods_back(text[]), public.shop_goods_refused(text[]),
  public.shop_goods_priced(text[], double precision[]), public.shop_links_confirmed(text, text[]), public.save_shop_links(text[], text[]),
  public.shop_links_to_staff(text), public.shop_goods_digest()
  FROM PUBLIC, anon, authenticated, service_role;
