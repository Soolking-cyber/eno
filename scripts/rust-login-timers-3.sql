-- What the login of the Rust service (scripts/db-gate/grants.toml) may do in the weekly job secondhand-showcase: hide a listing that is one too many on
-- the shelf of eSIMs or of rental cars, and nothing else. role.mjs lets that login call it; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-timers-3.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know it. Undo: drop the function named in the REVOKE at the end. In TypeScript: src/lib/secondhand-showcase-run.ts.
-- ⛔ The job also sells, hides, prices and publishes the goods of second-hand shops, while src/lib/partner-stores.ts has one that is not retired. Today it
-- has none, so there is no function for that: with such a shop the job fails here, and goes back to Next.

-- `seen`: when the listing was last changed, as the job read it; one that has changed since stays. `stamp`: the time the job writes in its journal, by
-- which scripts/secondhand-showcase.ts --rollback finds the row again. The shelves and their sizes are SHELF_CAPS of src/lib/secondhand-showcase.ts, and
-- its test holds the two lists together. Never below its size: neither the shop's part nor the whole shelf, and one call at a time. A listing that is as it
-- was read and may not be hidden is an error, not a listing that has changed: then the lists here are not those of the job. ⛔ Read committed only: any
-- other level counts the shelf as it was before the wait for the lock.
CREATE OR REPLACE FUNCTION public.shelf_extra_hidden(listing text, seen text, stamp timestamp) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION 'only at read committed';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtext('shelf_extra_hidden'));
  UPDATE public."Listing" l SET status = 'hidden', "updatedAt" = stamp
    FROM (VALUES ('esim', ARRAY['iTel', 'Local', 'MobiFone', 'SIM FPT', 'Vietnamobile', 'Viettel', 'VinaPhone', 'VNSKY', 'Wintel'], 2, 10),
                 ('car-rental', ARRAY['Mioto', 'BonbonCar'], 3, 6)) AS cap (shelf, shops, each_shop, in_all)
   WHERE l.id = listing AND l.status = 'active' AND l."updatedAt"::text = seen AND l."subcategorySlug" = cap.shelf
     AND stamp <= now() AT TIME ZONE 'utc' + interval '5 minutes'
     AND EXISTS (SELECT 1 FROM public."Seller" s WHERE s.id = l."sellerId" AND s."ownerId" IS NULL AND s.name = ANY (cap.shops))
     AND ((SELECT count(*) FROM public."Listing" x WHERE x."sellerId" = l."sellerId" AND x.status = 'active' AND x."subcategorySlug" = cap.shelf) > cap.each_shop
          OR (SELECT count(*) FROM public."Listing" x JOIN public."Seller" s ON s.id = x."sellerId"
               WHERE s."ownerId" IS NULL AND s.name = ANY (cap.shops) AND x.status = 'active' AND x."subcategorySlug" = cap.shelf) > cap.in_all);
  GET DIAGNOSTICS n = ROW_COUNT;
  IF n = 0 AND EXISTS (SELECT 1 FROM public."Listing" l WHERE l.id = listing AND l.status = 'active' AND l."updatedAt"::text = seen) THEN
    RAISE EXCEPTION 'not one too many on its shelf';
  END IF;
  RETURN n;
END $$;

REVOKE ALL ON FUNCTION public.shelf_extra_hidden(text, text, timestamp) FROM PUBLIC, anon, authenticated, service_role;
