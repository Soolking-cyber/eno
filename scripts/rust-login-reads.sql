-- What the login of the Rust service (scripts/db-gate/grants.toml) reads through a function, because it has no right on the columns the
-- answer is worked out from. role.mjs lets that login call them; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-reads.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know them.

-- The shops of these owner addresses: eno's own desks (eno-core: edition_scope.rs). Shop ids only.
CREATE OR REPLACE FUNCTION public.desk_seller_ids(emails text[]) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id FROM public."Seller" s JOIN public."Profile" p ON p.id = s."ownerId" WHERE p.email = ANY (emails) ORDER BY s.id
$$;

-- The shops of teachers: with a teacher profile, or any teacher row (eno-listings: schema_feed.rs). Shop ids only.
CREATE OR REPLACE FUNCTION public.teacher_shop_ids() RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id FROM public."Seller" s
   WHERE EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."profileId" = s."ownerId")
      OR EXISTS (SELECT 1 FROM public."Listing" l WHERE l."sellerId" = s.id AND l."listingType" = 'teacher')
$$;

-- What decides whether search engines may have a teacher's page (eno-listings: teachers_search_index.rs), for the pages that are live now:
-- the name and the words that page shows. A video sent only on request is left out.
CREATE OR REPLACE FUNCTION public.live_teacher_search_facts()
RETURNS TABLE (id text, video text, "fullName" text, bio text, "videoUrl" text, "videoOnRequest" boolean, "hideFromSearch" boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT l.id, CASE WHEN t."videoOnRequest" THEN NULL ELSE l.video END, t."fullName", t.bio, CASE WHEN t."videoOnRequest" THEN NULL ELSE t."videoUrl" END, t."videoOnRequest", t."hideFromSearch"
    FROM public."Listing" l LEFT JOIN public."TeacherProfile" t ON t."listingId" = l.id
   WHERE l."listingType" = 'teacher' AND l.verified AND l.status = 'active' ORDER BY l.id
$$;

-- How many public reviews each school has and when the newest was let through (eno-schools: queries.rs, `Switches::SITE`), for the sitemap.
-- Which reviews are public depends on their authors' accounts; the answer names none.
CREATE OR REPLACE FUNCTION public.school_review_facts() RETURNS TABLE ("schoolId" text, reviews bigint, newest timestamp)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r."schoolId", count(*), max(r."moderatedAt")
    FROM public."SchoolReview" r JOIN public."Profile" p ON p.id = r."profileId" JOIN public."School" s ON s.id = r."schoolId"
   WHERE r.status = 'published' AND s.status = 'active'
     AND p."createdAt" <= (now() AT TIME ZONE 'UTC')
     AND coalesce(p."accountType", 'individual') <> 'business' AND p."enforcementState" = 'good_standing' AND p."trustTier" <> 'restricted'
     AND (s."sellerId" IS NULL OR NOT EXISTS (SELECT 1 FROM public."Seller" se WHERE se.id = s."sellerId" AND se."ownerId" = p.id))
     AND EXISTS (SELECT 1 FROM public."TeacherProfile" tp WHERE tp."profileId" = p.id)
     AND NOT EXISTS (SELECT 1 FROM public."SchoolEmployment" x WHERE x."profileId" = p.id AND x."schoolId" = s.id AND x.status = 'rejected')
   GROUP BY r."schoolId" ORDER BY r."schoolId"
$$;

REVOKE ALL ON FUNCTION public.desk_seller_ids(text[]), public.teacher_shop_ids(), public.live_teacher_search_facts(), public.school_review_facts()
  FROM PUBLIC, anon, authenticated, service_role;
