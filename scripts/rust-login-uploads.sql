-- What the login of the Rust service (scripts/db-gate/grants.toml) may do about files nobody was told of yet (eno-account: upload.rs).
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-uploads.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know it.

-- Puts photos of the bucket `listings` on the list of files to delete (src/lib/storage-tombstones), as `listing_image_rehost_pending`: the nightly
-- clean-up looks after an hour whether anything shows them. ⛔ No other bucket, no other reason, only names of the kind the site gives out,
-- and a note that is there already stays as it is. Says how many are new.
CREATE OR REPLACE FUNCTION public.note_untold_photos(names text[]) RETURNS bigint
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  WITH added AS (
    INSERT INTO public."StorageTombstone" (id, bucket, path, reason, "notBefore")
    SELECT gen_random_uuid()::text, 'listings', n, 'listing_image_rehost_pending', (now() AT TIME ZONE 'utc') + interval '1 hour'
      FROM (SELECT DISTINCT unnest(names[1:8]) AS n) AS given WHERE n ~ '^[0-9]{13}-[a-z0-9]{1,6}(-i[dl]{2}-[0-9]+x[0-9]+)?(-h[0-9a-f]{16})?\.webp$'
    ON CONFLICT (bucket, path) DO NOTHING RETURNING 1)
  SELECT count(*) FROM added
$$;

-- Takes such notes off the list again, just before a visitor is told the addresses. ⛔ Only notes of the function above, by the same names and
-- the same reason, and none that is due. Says how many.
CREATE OR REPLACE FUNCTION public.keep_told_photos(names text[]) RETURNS bigint
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  WITH gone AS (
    DELETE FROM public."StorageTombstone"
     WHERE bucket = 'listings' AND reason = 'listing_image_rehost_pending' AND path = ANY (names[1:8]) AND "notBefore" > (now() AT TIME ZONE 'utc')
       AND path ~ '^[0-9]{13}-[a-z0-9]{1,6}(-i[dl]{2}-[0-9]+x[0-9]+)?(-h[0-9a-f]{16})?\.webp$'
    RETURNING 1)
  SELECT count(*) FROM gone
$$;

REVOKE ALL ON FUNCTION public.keep_told_photos(text[]) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION public.note_untold_photos(text[]) FROM PUBLIC, anon, authenticated, service_role;
