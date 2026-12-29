-- A partner's key takes a listing of its shop off the site: sold, hidden or deleted, where the login of the Rust service (scripts/db-gate/grants.toml)
-- may not write "Listing". role.mjs lets that login call the first and the last two; nobody else may but the owner. Putting a listing back on sale, and everything about
-- a teacher's profile, stays with Next. Every value but the status is written here.
--
-- What follows (pages, search index, webhooks) is Next's: each change writes a note in the same transaction, which src/lib/core/listing-effects.ts takes.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-partner-listings.sql     as postgres, before `role.mjs --apply`
--
-- After rust-login-partner-writes.sql. Idempotent, and it only adds. Prisma does not know them.

-- What Next has still to do about a listing that was changed here. A logged table of its own: kv_store does not survive a crash, and is swept.
-- Rows are few and short-lived, and name no person. Only the owner may read or write it: the functions below, and Next.
CREATE TABLE IF NOT EXISTS public.listing_note (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  note jsonb NOT NULL,
  written timestamptz NOT NULL DEFAULT clock_timestamp(),
  told boolean NOT NULL DEFAULT false   -- the shop's webhooks; what is left is the search index
);
ALTER TABLE public.listing_note ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON public.listing_note FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON SEQUENCE public.listing_note_id_seq FROM PUBLIC, anon, authenticated, service_role;

-- Whether a listing is a teacher's profile: a public page says so. Asked before a request is counted, because Next answers those (eno-server:
-- down_split.rs).
CREATE OR REPLACE FUNCTION public.listing_is_profile(listing text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."Listing" l WHERE l.id = listing AND l."listingType" = 'teacher')
      OR EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."listingId" = listing)
$$;

-- src/lib/core/listings.ts setStatusCore for `sold` and `hidden`: 'ok', 'gone', or 'teacher', where nothing was changed.
CREATE OR REPLACE FUNCTION public.listing_take_down(shop text, listing text, wanted text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE l record; at timestamp(3); note jsonb;
BEGIN
  IF shop IS NULL THEN
    RAISE EXCEPTION 'no shop to change' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF (wanted IN ('sold', 'hidden')) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a status to take down' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  SELECT x.status INTO l FROM public."Listing" x WHERE x.id = listing AND x."sellerId" = shop FOR UPDATE;
  IF NOT FOUND OR l.status = 'removed' THEN RETURN 'gone'; END IF;
  IF public.listing_is_profile(listing) THEN RETURN 'teacher'; END IF;
  at := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  IF wanted = 'sold' AND l.status = 'sold' THEN
    note := jsonb_build_object('kind', 'again', 'id', listing);   -- no new sale, and no new time
  ELSE
    -- The time of a sale is kept: trust counts the sales after an event by it. A sold one without a time gets the one trust has read until now.
    UPDATE public."Listing" x SET status = wanted, "updatedAt" = at, "soldAt" =
        CASE WHEN wanted = 'sold' THEN coalesce(x."soldAt", at) WHEN x.status = 'sold' THEN coalesce(x."soldAt", x."updatedAt") ELSE x."soldAt" END
     WHERE x.id = listing;
    note := jsonb_build_object('kind', 'down', 'id', listing, 'status', wanted, 'wasActive', l.status = 'active');
  END IF;
  INSERT INTO public.listing_note (note) VALUES (note);
  RETURN 'ok';
END $$;

-- deleteListingCore and tombstoneListingsTx (src/lib/core/listing-tombstone.ts): 'deleted'; 'gone'; 'teacher', where nothing was changed; or why it was
-- only hidden: 'account_suspended', 'account_held', 'open_report'. The row stays as the record the law asks for, with its photos, and its line in the audit
-- log is written with it: the row and the hash that appendAudit (src/lib/compliance/audit.ts) writes, under the same lock.
CREATE OR REPLACE FUNCTION public.listing_remove(shop text, listing text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE l record; owner uuid; hold text; at timestamp(3); prev text; actor text; detail text;
BEGIN
  IF shop IS NULL THEN
    RAISE EXCEPTION 'no shop to change' USING ERRCODE = 'insufficient_privilege';
  END IF;
  -- A new report of this listing waits for this lock.
  SELECT x.status, x.verified, x."externalId", x."brandSlug" INTO l
    FROM public."Listing" x WHERE x.id = listing AND x."sellerId" = shop FOR UPDATE;
  IF NOT FOUND OR l.status = 'removed' THEN RETURN 'gone'; END IF;
  IF public.listing_is_profile(listing) THEN RETURN 'teacher'; END IF;
  SELECT s."ownerId", CASE p."enforcementState" WHEN 'suspended' THEN 'account_suspended' WHEN 'held' THEN 'account_held' END INTO owner, hold
    FROM public."Seller" s LEFT JOIN public."Profile" p ON p.id = s."ownerId" WHERE s.id = shop;
  IF hold IS NULL AND EXISTS (SELECT 1 FROM public."Report" r WHERE r.status = 'open'
      AND (r."listingId" = listing OR r."targetSellerId" = shop OR r."targetProfileId" = owner)) THEN
    hold := 'open_report';
  END IF;
  IF hold IS NOT NULL THEN
    IF l.status <> 'hidden' THEN PERFORM public.listing_take_down(shop, listing, 'hidden'); END IF;
    UPDATE public."Listing" x SET "identityMarkNotice" = NULL WHERE x.id = listing AND x."identityMarkNotice" IS NOT NULL;
    RETURN hold;
  END IF;

  at := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  UPDATE public."Listing" x SET status = 'removed', verified = false, "identityHold" = false, featured = false, "externalId" = NULL, "updatedAt" = at
   WHERE x.id = listing;
  actor := coalesce(owner::text, 'seller:' || shop);
  -- canonicalJson: the names in order, no spaces.
  detail := '{"by":"seller",' || coalesce('"externalId":' || to_json(nullif(l."externalId", '')) || ',', '') || '"priorStatus":' || to_json(l.status)
    || ',"priorVerified":' || l.verified || ',"reason":"seller_deleted","sellerId":' || to_json(shop) || '}';
  PERFORM pg_advisory_xact_lock(hashtext('compliance_audit'));
  SELECT a."rowHash" INTO prev FROM public.compliance_audit a ORDER BY a.id DESC LIMIT 1;
  at := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  INSERT INTO public.compliance_audit ("occurredAt", "actorType", "actorId", action, "subjectType", "subjectId", detail, "legalBasis", "prevHash", "rowHash")
  VALUES (at, 'user', actor, 'listing.removed', 'listing', listing, detail::jsonb, 'ecommerceLaw', prev,
    encode(sha256(convert_to(coalesce(prev, '') || '|{"action":"listing.removed","actorId":' || to_json(actor) || ',"actorIp":null,"actorType":"user","detail":'
      || detail || ',"legalBasis":"ecommerceLaw","occurredAt":"' || to_char(at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') || '","subjectId":' || to_json(listing)
      || ',"subjectType":"listing"}', 'UTF8')), 'hex'));
  INSERT INTO public.listing_note (note) VALUES (jsonb_build_object('kind', 'deleted', 'id', listing, 'sellerId', shop, 'brandSlug', nullif(l."brandSlug", '')));
  RETURN 'deleted';
END $$;

-- The two doors to them (eno-partner: listing_down.rs).
CREATE OR REPLACE FUNCTION public.listing_down_by_key(key text, listing text, wanted text) RETURNS text
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT public.listing_take_down(public.shop_of_writing_key(key), listing, wanted)
$$;

CREATE OR REPLACE FUNCTION public.listing_remove_by_key(key text, listing text) RETURNS text
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT public.listing_remove(public.shop_of_writing_key(key), listing)
$$;

REVOKE ALL ON FUNCTION public.listing_is_profile(text), public.listing_take_down(text, text, text), public.listing_remove(text, text),
  public.listing_down_by_key(text, text, text), public.listing_remove_by_key(text, text)
  FROM PUBLIC, anon, authenticated, service_role;
