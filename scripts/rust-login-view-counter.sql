-- The views of a listing (eno-listings: routes/id_view.rs). The login of the Rust service (scripts/db-gate/grants.toml) has no right to write a
-- "Listing": this adds one to the counter, and nothing else can be done with it. role.mjs lets that login call it; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-view-counter.sql     as postgres, before `role.mjs --apply`
--
-- Whether the visitor was counted in the last six hours is asked before, of the limiter that Next asks too.
-- Idempotent. Prisma does not know it.

-- False: no such listing, or it is not shown, or `viewer` is its seller. A view is not an edit: "updatedAt" stays.
CREATE OR REPLACE FUNCTION public.count_listing_view(which text, viewer uuid) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  UPDATE public."Listing" l SET views = l.views + 1
   WHERE l.id = which AND l.verified AND l.status = 'active'
     AND NOT EXISTS (SELECT 1 FROM public."Seller" s WHERE s.id = l."sellerId" AND s."ownerId" = viewer);
  RETURN FOUND;
END $$;

REVOKE ALL ON FUNCTION public.count_listing_view(text, uuid) FROM PUBLIC, anon, authenticated, service_role;
