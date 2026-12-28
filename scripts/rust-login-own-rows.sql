-- What the login of the Rust service (scripts/db-gate/grants.toml) reads about the person who asks: it has no right on these columns, and
-- each function answers for the person it is given. role.mjs lets that login call them; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-own-rows.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them. They only read.

-- The own account (eno-session: admin.rs; eno-trust: trust.rs, enforcement.rs).
CREATE OR REPLACE FUNCTION public.own_account(who uuid)
RETURNS TABLE (id uuid, email text, "displayName" text, "avatarUrl" text, "avatarColor" text, phone text, "accountType" text, "businessName" text,
  "trustScore" integer, "trustTier" text, "availabilitySkips" integer, "lastSeenAt" timestamp(3), "createdAt" timestamp(3), "enforcementState" text,
  "enforcementUntil" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p.id, p.email, p."displayName", p."avatarUrl", p."avatarColor", p.phone, p."accountType", p."businessName", p."trustScore", p."trustTier",
         p."availabilitySkips", p."lastSeenAt", p."createdAt", p."enforcementState", p."enforcementUntil"
    FROM public."Profile" p WHERE p.id = who
$$;

-- The own shop with what only its owner sees (eno-account: me.rs; eno-metrics: dashboard.rs). Of an id number only whether one is on file.
CREATE OR REPLACE FUNCTION public.own_shop(who uuid)
RETURNS TABLE (id text, name text, handle text, "verifiedSeller" boolean, "officialPartner" boolean, "trustScore" integer, "trustTier" text,
  "responseRate" integer, bio text, location text, phone text, "avatarUrl" text, "bannerUrl" text, "legalName" text, "legalAddress" text,
  "hasIdNumber" boolean, "taxCode" text, "taxCheckedAt" timestamp(3), "taxRegisteredName" text, "taxActive" boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id, s.name, h.handle, s."verifiedSeller", s."officialPartner", s."trustScore", s."trustTier", s."responseRate", s.bio, s.location,
         s.phone, s."avatarUrl", s."bannerUrl", s."legalName", s."legalAddress", coalesce(s."idNumber", '') <> '', s."taxCode", s."taxCheckedAt",
         s."taxRegisteredName", s."taxActive"
    FROM public."Seller" s LEFT JOIN public."Handle" h ON h."sellerId" = s.id WHERE s."ownerId" = who
$$;

-- The bell (eno-account: notifications.rs): the newest 30, and how many are unread. `hidden`: the kinds this site does not show.
CREATE OR REPLACE FUNCTION public.own_notices(who uuid, hidden text[])
RETURNS TABLE (id text, type text, title text, body text, "actorName" text, "conversationId" text, "listingId" text, url text, read boolean,
  "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT n.id, n.type, n.title, n.body, n."actorName", n."conversationId", n."listingId", n.url, n.read, n."createdAt"
    FROM public."Notification" n WHERE n."recipientId" = who AND n.type <> ALL (hidden) ORDER BY n."createdAt" DESC, n.id DESC LIMIT 30
$$;

CREATE OR REPLACE FUNCTION public.own_unread_notices(who uuid, hidden text[]) RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT count(*) FROM public."Notification" n WHERE n."recipientId" = who AND n.type <> ALL (hidden) AND NOT n.read
$$;

-- The inbox (eno-chat: conversations.rs): the newest 100 threads of this person on either side, without those of the shops `never`, and of
-- `only_shops` alone where that is a list; `desk`: an operator also gets the threads of this desk in which something was written. Of the
-- messages only the line the inbox shows. An address comes back only where the buyer has no name, and is masked by the caller.
CREATE OR REPLACE FUNCTION public.own_inbox(who uuid, never text[], only_shops text[], desk text, hidden text[])
RETURNS TABLE (id text, last_message_at timestamp(3), last_message_text text, buyer uuid, buyer_unread integer, seller_unread integer,
  buyer_deleted_at timestamp(3), seller_deleted_at timestamp(3), listing_id text, listing_title text, images text, shop_name text, shop_color text,
  shop_picture text, owner_picture text, owner_type text, buyer_name text, buyer_email text, buyer_color text, buyer_picture text, sender uuid,
  message_kind text, offer_status text, offer_amount double precision)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT c.id, c."lastMessageAt", c."lastMessageText", c."buyerProfileId", c."buyerUnread", c."sellerUnread", c."buyerDeletedAt",
         c."sellerDeletedAt", l.id, l.title, l.images, s.name, s."avatarColor", s."avatarUrl", o."avatarUrl", o."accountType",
         b."displayName", CASE WHEN coalesce(b."displayName", '') = '' THEN b.email END, b."avatarColor", b."avatarUrl",
         m."senderProfileId", m.kind, m."offerStatus", m."offerAmount"
    FROM (SELECT t.* FROM public."Conversation" t
           WHERE (((t."buyerProfileId" = who OR t."sellerProfileId" = who)
                    AND t."sellerId" <> ALL (never) AND (only_shops IS NULL OR t."sellerId" = ANY (only_shops)))
                  OR (t."sellerId" = desk AND EXISTS (SELECT 1 FROM public."Message" e WHERE e."conversationId" = t.id)))
             AND t.id <> ALL (hidden)
           ORDER BY t."lastMessageAt" DESC, t.id DESC LIMIT 100) c
    JOIN public."Seller" s ON s.id = c."sellerId"
    LEFT JOIN public."Profile" o ON o.id = s."ownerId"
    JOIN public."Profile" b ON b.id = c."buyerProfileId"
    LEFT JOIN public."Listing" l ON l.id = c."listingId"
    LEFT JOIN LATERAL (SELECT n."senderProfileId", n.kind, n."offerStatus", n."offerAmount" FROM public."Message" n
                        WHERE n."conversationId" = c.id ORDER BY n."createdAt" DESC, n.id DESC LIMIT 1) m ON true
   ORDER BY c."lastMessageAt" DESC, c.id DESC
$$;

-- How many messages wait (eno-trust: unread.rs), without the shops `never`, of `only_shops` alone where that is a list, and without the threads
-- `hidden`. What waits at the `desk` counts for its operators alone, and then for whoever of them asks.
CREATE OR REPLACE FUNCTION public.own_unread_messages(who uuid, never text[], only_shops text[], hidden text[], desk text, operator boolean)
RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT coalesce(sum(CASE WHEN c."buyerProfileId" = who AND c.shown AND c.for_buyer THEN c."buyerUnread" ELSE 0 END
                    + CASE WHEN c.for_seller AND ((c."sellerProfileId" = who AND c."sellerId" <> desk AND c.shown) OR (operator AND c."sellerId" = desk))
                           THEN c."sellerUnread" ELSE 0 END), 0)::bigint
    FROM (SELECT t.*, t.id <> ALL (hidden) AND (never IS NULL OR t."sellerId" <> ALL (never))
                      AND (only_shops IS NULL OR t."sellerId" = ANY (only_shops)) AS shown,
                 t."buyerDeletedAt" IS NULL OR t."lastMessageAt" > t."buyerDeletedAt" AS for_buyer,
                 t."sellerDeletedAt" IS NULL OR t."lastMessageAt" > t."sellerDeletedAt" AS for_seller
            FROM public."Conversation" t
           WHERE t."buyerProfileId" = who OR t."sellerProfileId" = who OR (operator AND t."sellerId" = desk)) c
$$;

-- Whom this person has blocked, and the own threads with these people (eno-trust: user_blocks.rs).
CREATE OR REPLACE FUNCTION public.people_blocked_by(who uuid) RETURNS SETOF uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT b."blockedProfileId" FROM public."ForumUserBlock" b WHERE b."blockerProfileId" = who ORDER BY b."blockedProfileId"
$$;

CREATE OR REPLACE FUNCTION public.own_threads_with(who uuid, people uuid[]) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT c.id FROM public."Conversation" c
   WHERE (c."buyerProfileId" = who AND c."sellerProfileId" = ANY (people)) OR (c."sellerProfileId" = who AND c."buyerProfileId" = ANY (people))
   ORDER BY c.id
$$;

-- The saved listings that are shown here, the newest first (eno-listings: saved_listings.rs).
CREATE OR REPLACE FUNCTION public.own_saved_listings(who uuid, kept text[], only_shops text[], never text[], most bigint) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT v."listingId" FROM public."SavedListing" v JOIN public."Listing" l ON l.id = v."listingId"
   WHERE v."profileId" = who AND l.verified AND l.status = ANY (kept) AND (only_shops IS NULL OR l."sellerId" = ANY (only_shops))
     AND (never IS NULL OR l."sellerId" <> ALL (never))
   ORDER BY v."createdAt" DESC, v."listingId" LIMIT most
$$;

-- The unfinished teacher profile (eno-teachers: draft.rs). The dashboard makes "step 2 of 5" of it and sends nothing else.
CREATE OR REPLACE FUNCTION public.own_teacher_draft(who uuid)
RETURNS TABLE (data text, step text, rev integer, gen uuid, "updatedAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT d.data::text, d.step, d.rev, d.gen, d."updatedAt" FROM public."TeacherDraft" d WHERE d."profileId" = who
$$;

-- Whether there is a teacher profile (eno-account: dashboard.rs).
CREATE OR REPLACE FUNCTION public.has_teacher_profile(who uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."profileId" = who)
$$;

-- Whether there is a visa application (eno-account: dashboard.rs), and nothing about it.
CREATE OR REPLACE FUNCTION public.has_visa_application(who uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public.visa_applications v WHERE v.user_id = who)
$$;

-- What the account may not do and why (eno-account: dashboard.rs). `silent`: the reasons that are notes for the review team.
CREATE OR REPLACE FUNCTION public.own_standing_action(who uuid, silent text[])
RETURNS TABLE (id text, state text, reason text, notice text, "createdAt" timestamp(3), "expiresAt" timestamp(3), "appealedAt" timestamp(3),
  "appealOutcome" text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT a.id, a.state, a.reason, a."adminNote", a."createdAt", a."expiresAt", a."appealedAt", a."appealOutcome"
    FROM public."EnforcementAction" a WHERE a."profileId" = who AND a.status = 'active' AND a.reason <> ALL (silent)
   ORDER BY a."createdAt" DESC, a.id DESC LIMIT 1
$$;

-- The reports that wait for this person's word, never who filed them (eno-account: dashboard.rs).
CREATE OR REPLACE FUNCTION public.reports_to_answer(who uuid)
RETURNS TABLE (id text, reason text, detail text, "createdAt" timestamp(3), "evidenceUntil" timestamp(3), "listingId" text, title text, images text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, r.reason, r.detail, r."createdAt", r."evidenceUntil", l.id, l.title, l.images
    FROM public."Report" r LEFT JOIN public."Listing" l ON l.id = r."listingId"
   WHERE r.status = 'open' AND r."sellerRespondedAt" IS NULL
     AND (r."targetProfileId" = who OR r."targetSellerId" = (SELECT s.id FROM public."Seller" s WHERE s."ownerId" = who AND s.id <> ''))
   ORDER BY r."createdAt", r.id LIMIT 5
$$;

-- What the trust score is worked out from (eno-trust: trust.rs, kyc_identity.rs): the ledger of one person, the reports its penalties name,
-- the offers a shop has accepted (no text of a message), and the decisions about documents (no name, no number, nothing of the document).
CREATE OR REPLACE FUNCTION public.trust_ledger_of(who uuid)
RETURNS TABLE (id text, type text, delta integer, reason text, "reportId" text, "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT e.id, e.type, e.delta, e.reason, e."reportId", e."createdAt" FROM public."TrustEvent" e
   WHERE e."subjectProfileId" = who AND e.type IN ('report_confirmed', 'manual_adjust', 'report_dismissed', 'identity_gate')
   ORDER BY e."createdAt", e.id
$$;

CREATE OR REPLACE FUNCTION public.charged_reports_of(who uuid)
RETURNS TABLE (id text, severity text, "reporterProfileId" uuid, status text, "resolvedBy" text, remediated boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, r.severity, r."reporterProfileId", r.status, r."resolvedBy", r."remediatedAt" IS NOT NULL FROM public."Report" r
   WHERE r.id IN (SELECT e."reportId" FROM public."TrustEvent" e WHERE e."subjectProfileId" = who AND e.type = 'report_confirmed')
$$;

CREATE OR REPLACE FUNCTION public.accepted_offers_of(shop text, since timestamp)
RETURNS TABLE ("createdAt" timestamp(3), "listingId" text, denied boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT m."createdAt", c."listingId",
         EXISTS (SELECT 1 FROM public."Listing" l WHERE l.id = c."listingId" AND l."sellerId" = shop
                    AND l."saleDeclinedAt" IS NOT NULL AND l."soldToProfileId" = c."buyerProfileId")
    FROM public."Message" m JOIN public."Conversation" c ON c.id = m."conversationId"
   WHERE c."sellerId" = shop AND m.kind = 'offer' AND m."offerStatus" = 'accepted' AND m."createdAt" >= since
   ORDER BY m.id LIMIT 5000
$$;

-- Its sales: not what an import has run out of, nor what the named buyer denies.
CREATE OR REPLACE FUNCTION public.sales_of(shop text, since timestamp)
RETURNS TABLE (id text, "soldAt" timestamp(3), "updatedAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT l.id, l."soldAt", l."updatedAt" FROM public."Listing" l
   WHERE l."sellerId" = shop AND l.status = 'sold' AND l."affiliateUrl" IS NULL AND l."saleDeclinedAt" IS NULL
     AND NOT EXISTS (SELECT 1 FROM public."PartnerPurchaseLink" p WHERE p."listingId" = l.id)
     AND (l."soldAt" >= since OR (l."soldAt" IS NULL AND l."updatedAt" >= since))
   ORDER BY l.id LIMIT 5000
$$;

-- `basis` is null for a sale of goods only: a review after a rental or a lesson rests on the seller's own word.
CREATE OR REPLACE FUNCTION public.reviews_of_sales(shop text)
RETURNS TABLE (rating integer, "authorProfileId" uuid, "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.rating, r."authorProfileId", r."createdAt" FROM public."Review" r
   WHERE r."sellerId" = shop AND r."conversationId" IS NOT NULL AND r."authorProfileId" IS NOT NULL AND r.basis IS NULL
   ORDER BY r."createdAt" DESC, r.id LIMIT 2000
$$;

CREATE OR REPLACE FUNCTION public.threads_begun_with(shop text, since timestamp) RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT count(*) FROM public."Conversation" c WHERE c."sellerId" = shop AND c."createdAt" >= since
$$;

-- How much the word of these people counts: who reviewed the shop or confirmed a report.
CREATE OR REPLACE FUNCTION public.standing_of(people uuid[])
RETURNS TABLE (id uuid, "trustScore" integer, "createdAt" timestamp(3), "falseReportStrikes" integer)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p.id, p."trustScore", p."createdAt", p."falseReportStrikes" FROM public."Profile" p WHERE p.id = ANY (people)
$$;

CREATE OR REPLACE FUNCTION public.identity_decisions_of(people uuid[])
RETURNS TABLE ("profileId" uuid, status text, "decidedAt" timestamp(3), "documentExpiresAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT v."profileId", v.status, v."decidedAt", v."documentExpiresAt" FROM public.identity_verifications v
   WHERE v."profileId" = ANY (people) ORDER BY v.id
$$;

-- Which of these people have one of these addresses, in small letters (eno-trust: user_blocks.rs, for eno's own staff).
CREATE OR REPLACE FUNCTION public.people_with_address(people uuid[], addresses text[]) RETURNS SETOF uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p.id FROM public."Profile" p WHERE p.id = ANY (people) AND lower(p.email) = ANY (addresses)
$$;

REVOKE ALL ON FUNCTION public.own_account(uuid), public.own_shop(uuid), public.own_notices(uuid, text[]), public.own_unread_notices(uuid, text[]),
  public.own_inbox(uuid, text[], text[], text, text[]), public.own_saved_listings(uuid, text[], text[], text[], bigint), public.own_teacher_draft(uuid),
  public.has_visa_application(uuid), public.own_standing_action(uuid, text[]), public.reports_to_answer(uuid), public.trust_ledger_of(uuid),
  public.charged_reports_of(uuid), public.accepted_offers_of(text, timestamp), public.identity_decisions_of(uuid[]),
  public.people_with_address(uuid[], text[]), public.own_unread_messages(uuid, text[], text[], text[], text, boolean), public.people_blocked_by(uuid),
  public.own_threads_with(uuid, uuid[]), public.has_teacher_profile(uuid), public.sales_of(text, timestamp), public.reviews_of_sales(text),
  public.threads_begun_with(text, timestamp), public.standing_of(uuid[])
  FROM PUBLIC, anon, authenticated, service_role;
