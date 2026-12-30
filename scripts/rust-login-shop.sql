-- The name and picture of a person, the public words and pictures of their shop, and the address (@handle) of either, for a signed-in person. The
-- login of the Rust service (scripts/db-gate/grants.toml) has no right to change a profile, a shop or a handle, nor to read a phone, the words of a
-- shop, its approval or a trust event. role.mjs lets that login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-shop.sql     as postgres, before `role.mjs --apply`
--
-- `who` and `session`: a person and a session of theirs that the auth server still has, as in scripts/rust-login-teachers.sql, which must be there.
-- Without such a session nothing is written and the answer is empty.
-- ⛔ None of these writes a phone, a legal name, an address, a number or a tax code, or touches an approval: whatever would is Next's. What a name may
-- hold and which handles are reserved is the service's to check, with the lists of the site; here stand the shapes alone.
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- A picture of the site's own public storage in its one spelling, as `isListingImageUrl` says it (src/lib/listing-image.ts): plain segments, an
-- extension of a picture, no query and no escape. ⛔ The address is NEXT_PUBLIC_SUPABASE_URL of the site: one that moves its storage changes it here.
CREATE OR REPLACE FUNCTION public.is_our_picture(url text) RETURNS boolean
LANGUAGE sql IMMUTABLE SET search_path = pg_catalog, pg_temp AS $$
  SELECT starts_with(url, 'https://sb.eno.vn/storage/v1/object/public/listings/')
     AND substr(url, 1 + length('https://sb.eno.vn/storage/v1/object/public/listings/'))
         ~ '^([A-Za-z0-9][A-Za-z0-9._-]*/)*[A-Za-z0-9][A-Za-z0-9._-]*[.]([Ww][Ee][Bb][Pp]|[Jj][Pp][Ee]?[Gg]|[Pp][Nn][Gg]|[Aa][Vv][Ii][Ff]|[Gg][Ii][Ff])$'
$$;

-- ── The person (eno-account: routes/profile.rs) ──

-- Whether `sent` (E.164, or empty) is the number this account has already, and no other person's shop holds it: then a form that sends the number
-- with every save changes nothing about it. Says nothing about any other number.
CREATE OR REPLACE FUNCTION public.own_phone_stands(who uuid, session uuid, sent text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT public.is_own_session(who, session) AND EXISTS (SELECT 1 FROM public."Profile" p WHERE p.id = who AND coalesce(p.phone, '') = sent
    AND (sent = '' OR NOT EXISTS (SELECT 1 FROM public."Seller" s WHERE s.phone = sent AND s."ownerId" <> who)))
$$;

-- The name (null: it stays) and, with `photo_sent`, the picture (null: taken away). One row when it is saved. `shop`: the listing pages of this shop
-- show another picture now. ⛔ Only a person lends a face to a shop that has no picture of its own (src/lib/storefront-avatar.ts), never a business.
CREATE OR REPLACE FUNCTION public.own_profile_save(who uuid, session uuid, new_name text, photo_sent boolean, photo text) RETURNS TABLE (shop text)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE was record;
BEGIN
  IF public.is_own_session(who, session) IS NOT TRUE THEN RETURN; END IF;
  IF (photo_sent IS NOT NULL AND (new_name IS NULL OR length(new_name) BETWEEN 1 AND 80)
      AND (coalesce(photo, '') = '' OR public.is_our_picture(photo))) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a profile' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  SELECT p."avatarUrl" AS face, p."accountType" AS kind INTO was FROM public."Profile" p WHERE p.id = who FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN; END IF;
  UPDATE public."Profile" p SET "displayName" = coalesce(new_name, p."displayName"), "avatarUrl" = CASE WHEN photo_sent THEN photo ELSE p."avatarUrl" END,
         "updatedAt" = clock_timestamp() AT TIME ZONE 'UTC' WHERE p.id = who;
  IF photo_sent AND was.kind = 'individual' AND was.face IS DISTINCT FROM photo THEN
    shop := (SELECT s.id FROM public."Seller" s WHERE s."ownerId" = who AND coalesce(s."avatarUrl", '') = '');
  END IF;
  RETURN NEXT;
END $$;

-- ── The shop (eno-listings: seller.rs) ──

-- `said`: of name, bio, location, avatarUrl, bannerUrl and bannerMobileUrl those that change, each a text or null. `saved`; `none`, the person has no
-- shop; or `next`, and nothing was written: a new name of a shop with an approval, which must be weighed against the approved identity, and a save
-- that leaves the shop filled out before its one trust event was given (src/lib/trust.ts recordProfileComplete).
CREATE OR REPLACE FUNCTION public.own_shop_save(who uuid, session uuid, said jsonb) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE s public."Seller";
BEGIN
  IF public.is_own_session(who, session) IS NOT TRUE THEN RETURN NULL; END IF;
  IF (jsonb_typeof(said) = 'object' AND said <> '{}' AND said - ARRAY['name', 'bio', 'location', 'avatarUrl', 'bannerUrl', 'bannerMobileUrl'] = '{}'
      AND NOT EXISTS (SELECT 1 FROM jsonb_each(said) e WHERE jsonb_typeof(e.value) NOT IN ('string', 'null') OR e.value = '""'
        OR (e.key IN ('avatarUrl', 'bannerUrl', 'bannerMobileUrl') AND e.value <> 'null' AND NOT public.is_our_picture(e.value #>> '{}')))
      AND (NOT said ? 'name' OR length(said ->> 'name') BETWEEN 1 AND 120)
      AND length(coalesce(said ->> 'bio', '')) <= 1000 AND length(coalesce(said ->> 'location', '')) <= 120) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a shop' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  -- Held to the end: an approval that is given at this moment waits, or is seen.
  SELECT * INTO s FROM public."Seller" o WHERE o."ownerId" = who FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN 'none'; END IF;
  IF said ? 'name' AND coalesce(s."verifiedIdentityHash", '') <> '' THEN RETURN 'next'; END IF;
  s := jsonb_populate_record(s, said);
  IF s.name <> '' AND s.bio <> '' AND s.location <> '' AND s."avatarUrl" <> '' AND s.phone <> '' AND NOT EXISTS (
      SELECT 1 FROM public."TrustEvent" t WHERE t."subjectProfileId" = who AND t.type = 'engagement' AND t.reason = 'profile_complete') THEN
    RETURN 'next';
  END IF;
  UPDATE public."Seller" o SET name = s.name, bio = s.bio, location = s.location, "avatarUrl" = s."avatarUrl", "bannerUrl" = s."bannerUrl",
         "bannerMobileUrl" = s."bannerMobileUrl" WHERE o.id = s.id;
  RETURN 'saved';
END $$;

-- ── The address (eno-listings: routes/handle.rs) ──

-- Claims `wanted` for the person, or for their shop, and frees the name that owner had: both or neither. `claimed`; `taken`, by its name or by another
-- handle that is the same without underscores, which would be the same host (src/lib/handle.ts); or `no_shop`.
CREATE OR REPLACE FUNCTION public.own_handle_claim(who uuid, session uuid, for_shop boolean, wanted text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  shop text;
  held text;
BEGIN
  IF public.is_own_session(who, session) IS NOT TRUE THEN RETURN NULL; END IF;
  IF (wanted ~ '^[a-z][a-z0-9_-]{1,28}[a-z0-9]$' AND for_shop IS NOT NULL) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a handle' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  IF for_shop THEN
    shop := (SELECT s.id FROM public."Seller" s WHERE s."ownerId" = who);
    IF shop IS NULL THEN RETURN 'no_shop'; END IF;
  END IF;
  -- One claim at a time, here and in `claimHandle` of src/lib/handle.ts, which takes the same lock: the key of the table is the name, so it does not
  -- stop two spellings of one host in the same moment.
  PERFORM pg_advisory_xact_lock(hashtext('handle-claim'));
  held := (SELECT h.handle FROM public."Handle" h WHERE CASE WHEN for_shop THEN h."sellerId" = shop ELSE h."profileId" = who END);
  IF held = wanted THEN RETURN 'claimed'; END IF;
  -- A block with an exception is a savepoint: when the name turns out to be taken, the old one is back.
  BEGIN
    DELETE FROM public."Handle" h WHERE h.handle = held;
    -- After the delete, so that an own `sdc_store` can become `sdcstore`.
    IF EXISTS (SELECT 1 FROM public."Handle" h WHERE replace(h.handle, '_', '') = replace(wanted, '_', '')) THEN
      RAISE unique_violation;
    END IF;
    INSERT INTO public."Handle" (handle, "profileId", "sellerId", "createdAt")
    VALUES (wanted, CASE WHEN NOT for_shop THEN who END, shop, clock_timestamp() AT TIME ZONE 'UTC');
  EXCEPTION WHEN unique_violation THEN
    RETURN 'taken';
  END;
  RETURN 'claimed';
END $$;

REVOKE ALL ON FUNCTION public.is_our_picture(text), public.own_phone_stands(uuid, uuid, text), public.own_profile_save(uuid, uuid, text, boolean, text),
  public.own_shop_save(uuid, uuid, jsonb), public.own_handle_claim(uuid, uuid, boolean, text)
  FROM PUBLIC, anon, authenticated, service_role;
