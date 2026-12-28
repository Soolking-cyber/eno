-- How many people have an account, for the four numbers of the footer (/api/site-stats): everybody but eno's own two addresses, and those
-- without an address too. For the login of the Rust service (scripts/db-gate/grants.toml), which may not read an address.
-- The two addresses are ENO_STAFF_EMAILS of src/lib/site-stats.ts. They are no argument, so the answer says nothing about any other one.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/site-member-count.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know it. Nobody but the owner may call it until role.mjs grants it.
CREATE OR REPLACE FUNCTION public.site_member_count() RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT count(*) FROM public."Profile" WHERE email IS NULL OR email NOT IN ('support@eno.vn', 'support@eno.forum')
$$;
REVOKE ALL ON FUNCTION public.site_member_count() FROM PUBLIC, anon, authenticated, service_role;
