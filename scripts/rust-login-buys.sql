-- What a shopper reads about buying, where the login of the Rust service (scripts/db-gate/grants.toml) has no right on the columns behind it.
-- role.mjs lets that login call them; nobody else may but the owner. Both only read.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-buys.sql     as postgres, before `role.mjs --apply`
--
-- `who` and `session`: as in scripts/rust-login-teachers.sql, which must be there. Idempotent, and it only adds. Prisma does not know them.

-- Where "Buy at <shop>" sends a shopper (eno-listings: partner_buy.rs, for GET /api/buy/{id}): the paid link of a listing that is on sale in a shop
-- that eno runs, and only a link of a network that pays (src/lib/affiliate-commission.ts). Whoever presses the button sees it anyway. The other
-- addresses in the table, which lead to a partner's own page and are for staff, never come out here.
-- The pairs of shop and owner are those of src/lib/eno-run-partners.ts, and partner-buy.test.ts holds the two lists together. For a shop that is not
-- here yet the Rust service gets no link and hands the shopper on to Next, so a new one loses nothing until this file has run again.
CREATE OR REPLACE FUNCTION public.shop_buy_link(listing text) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p.url FROM public."PartnerPurchaseLink" p JOIN public."Listing" l ON l.id = p."listingId" JOIN public."Seller" s ON s.id = l."sellerId"
   WHERE p."listingId" = listing AND l.verified AND l.status = 'active' AND s."officialPartner"
     AND (s.id, s."ownerId") IN (
       ('cmt78nvif0000gpq48kvzmxjw', 'a7dcc001-3521-4732-a07b-fda02d50b3b6'::uuid),
       ('cmtr9qva90000glq44fkjs18b', '26101f3e-bb4a-45bc-8bf1-d2f0720e41cc'::uuid),
       ('cmwgyb5m10000rjq4xxjkwwaz', '18e1fa7c-0a61-4441-9afa-4ed15ca35d25'::uuid),
       ('cmwgyb5sl0001rjq4yuj9b2sq', 'ea489372-35f3-4b81-9d91-d8ce5b840b4d'::uuid))
     AND p.url LIKE 'https://%' AND p.url ~* '^https://(www\.)?(go\.isclix\.com|shorten\.asia|click\.accesstrade\.vn)(:[0-9]+)?([/?#]|$)'
$$;

-- The sales of a shop that name this person as the buyer and wait for their answer (eno-listings: sale_loop.rs). The earlier buyers of such a listing
-- come only where the person is among them.
CREATE OR REPLACE FUNCTION public.own_sale_questions(who uuid, session uuid, shop text)
RETURNS TABLE (listing text, compliance text, sold_at timestamp(3), sale_price double precision, history text, prompted_at timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT l.id, l."complianceStatus", l."soldAt", l."salePrice", CASE WHEN strpos(l."saleBuyerHistory", who::text) > 0 THEN l."saleBuyerHistory" END,
         l."saleConfirmPromptedAt"
    FROM public."Listing" l
   WHERE l."sellerId" = shop AND l."soldToProfileId" = who AND l.status = 'sold' AND l."soldChannel" = 'eno' AND l."saleConfirmedAt" IS NULL
     AND l."saleDeclinedAt" IS NULL AND l."complianceStatus" <> 'taken_down' AND public.is_own_session(who, session)
   ORDER BY l."soldAt" DESC, l.id LIMIT 200
$$;

REVOKE ALL ON FUNCTION public.shop_buy_link(text), public.own_sale_questions(uuid, uuid, text) FROM PUBLIC, anon, authenticated, service_role;
