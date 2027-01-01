-- What the login of the Rust service (scripts/db-gate/grants.toml) reads about the bank order behind a checkout of the Universal Commerce
-- Protocol (eno-agents: ucp_checkout.rs). It has no right on orders. An order carries the id of the checkout that made it, 128 random bits,
-- and both functions want that id. They give the state of the order and what it costs: no account, payer, reference or signature. Nothing here
-- changes a row. role.mjs lets the login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-checkout.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- The orders that a checkout made for its listing since it began, the newest first. Pay makes one.
CREATE OR REPLACE FUNCTION public.orders_of_checkout(checkout text, listing text, since timestamp)
RETURNS TABLE (id text, "sellerId" text, status text, amount text, "failReason" text, period text, "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT a.id, a."sellerId", a.status, a.amount, a."failReason",
         CASE WHEN jsonb_typeof(a."payloadJson" -> 'period') = 'string' THEN a."payloadJson" ->> 'period' END, a."createdAt"
    FROM public."ListingAd" a
   WHERE a."listingId" = listing AND a.via = 'bank' AND a."createdAt" >= since AND a."payloadJson" #> '{ucpCheckout}' = to_jsonb(checkout)
   ORDER BY a."createdAt" DESC, a.id LIMIT 50
$$;

-- The order a checkout is linked to.
CREATE OR REPLACE FUNCTION public.order_of_checkout(checkout text, ad text)
RETURNS TABLE (id text, "sellerId" text, status text, amount text, "failReason" text, period text, "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT a.id, a."sellerId", a.status, a.amount, a."failReason",
         CASE WHEN jsonb_typeof(a."payloadJson" -> 'period') = 'string' THEN a."payloadJson" ->> 'period' END, a."createdAt"
    FROM public."ListingAd" a
   WHERE a.id = ad AND a.via = 'bank' AND a."payloadJson" #> '{ucpCheckout}' = to_jsonb(checkout)
$$;

REVOKE ALL ON FUNCTION public.orders_of_checkout(text, text, timestamp), public.order_of_checkout(text, text)
  FROM PUBLIC, anon, authenticated, service_role;
