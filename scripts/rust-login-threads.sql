-- What opening a chat and beginning one need of rows on which the login of the Rust service (scripts/db-gate/grants.toml) has no right.
-- role.mjs lets that login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-threads.sql     as postgres, after
--   rust-login-own-rows.sql and before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them.
-- Each takes the person and a session of that person which the auth server still has. The service has the id of a session from the visitor's
-- token alone; no right of its login shows one.

-- Whether this session is this person's, and the person one of the two of this thread. Only for the functions below.
CREATE OR REPLACE FUNCTION public.in_thread(thread text, who uuid, session uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who)
     AND EXISTS (SELECT 1 FROM public."Conversation" c WHERE c.id = thread AND who IN (c."buyerProfileId", c."sellerProfileId"))
$$;

-- An own thread (eno-chat: conversations_id.rs): the two people as the page shows them, and of the listing what the login cannot read. No phone. An
-- address only where the buyer has no name; the caller masks it. Of a sale only this person's part: `sold_to` is the person or nobody by name, and
-- the earlier buyers come only where the person is among them. `purchase_url` is the partner link that staff keep.
CREATE OR REPLACE FUNCTION public.own_thread(thread text, who uuid, session uuid, desk_owners text[])
RETURNS TABLE (id text, buyer_unread integer, seller_unread integer, owner_seen timestamp(3), owner_locale text, owner_avatar text, owner_type text,
  owner_is_desk boolean, buyer_name text, buyer_email text, buyer_color text, buyer_avatar text, buyer_seen timestamp(3), buyer_locale text,
  compliance text, licence_held boolean, sold_channel text, sold_to text, sale_confirmed_at timestamp(3), sale_declined_at timestamp(3), sale_history text,
  purchase_url text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT c.id, c."buyerUnread", c."sellerUnread", o."lastSeenAt", o.locale, o."avatarUrl", o."accountType", coalesce(lower(o.email) = ANY (desk_owners), false),
         b."displayName", CASE WHEN coalesce(b."displayName", '') = '' THEN b.email END, b."avatarColor", b."avatarUrl", b."lastSeenAt", b.locale,
         l."complianceStatus", coalesce(l."verificationNotes" = 'licence:held', false), l."soldChannel",
         CASE WHEN l."soldToProfileId" = who THEN who::text WHEN l."soldToProfileId" IS NOT NULL THEN 'another' END,
         l."saleConfirmedAt", l."saleDeclinedAt", CASE WHEN strpos(l."saleBuyerHistory", who::text) > 0 THEN l."saleBuyerHistory" END, p.url
    FROM public."Conversation" c
    JOIN public."Seller" s ON s.id = c."sellerId"
    JOIN public."Profile" b ON b.id = c."buyerProfileId"
    LEFT JOIN public."Profile" o ON o.id = s."ownerId"
    LEFT JOIN public."Listing" l ON l.id = c."listingId"
    LEFT JOIN public."PartnerPurchaseLink" p ON p."listingId" = l.id
   WHERE c.id = thread AND public.in_thread(thread, who, session)
$$;

-- Its newest messages with what they answer and the reactions. Of a message that was taken back only that it was there.
CREATE OR REPLACE FUNCTION public.own_messages(thread text, who uuid, session uuid, most integer)
RETURNS TABLE (id text, "senderProfileId" uuid, body text, "createdAt" timestamp(3), kind text, "offerAmount" double precision, "offerStatus" text,
  "metaJson" text, "deletedAt" timestamp(3), "quotedId" text, "quotedBody" text, "quotedSender" uuid, "quotedDeletedAt" timestamp(3), emojis text[], reactors uuid[])
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT m.id, m."senderProfileId", CASE WHEN m."deletedAt" IS NULL THEN m.body ELSE '' END, m."createdAt", m.kind, m."offerAmount", m."offerStatus",
         CASE WHEN m."deletedAt" IS NULL THEN m."metaJson" END, m."deletedAt", q.id, CASE WHEN q."deletedAt" IS NULL THEN left(q.body, 200) ELSE '' END,
         q."senderProfileId", q."deletedAt", r.emojis, r.reactors
    FROM (SELECT public.in_thread(thread, who, session) AS yes) own
    JOIN LATERAL (SELECT * FROM public."Message" n WHERE own.yes AND n."conversationId" = thread
                   ORDER BY n."createdAt" DESC, n.id DESC LIMIT least(most, 200)) m ON true
    LEFT JOIN public."Message" q ON q.id = m."replyToId"
    CROSS JOIN LATERAL (SELECT coalesce(array_agg(e.emoji ORDER BY e."createdAt", e.id), '{}') AS emojis,
                               coalesce(array_agg(e."profileId" ORDER BY e."createdAt", e.id), '{}') AS reactors
                          FROM public."MessageReaction" e WHERE e."messageId" = m.id) r
   ORDER BY m."createdAt" DESC, m.id DESC
$$;

-- Whether the thread has a review: the page shows no second form.
CREATE OR REPLACE FUNCTION public.own_thread_reviewed(thread text, who uuid, session uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT public.in_thread(thread, who, session) AND EXISTS (SELECT 1 FROM public."Review" r WHERE r."conversationId" = thread)
$$;

-- The deal the two have confirmed or asked for, and `compliance`: what moderation says today of the listing it is about.
CREATE OR REPLACE FUNCTION public.own_deal(thread text, who uuid, session uuid)
RETURNS TABLE ("listingId" text, "sellerId" text, "sellerProfileId" text, "buyerProfileId" text, kind text, "confirmedAt" timestamp(3),
  "revokedAt" timestamp(3), "declinedAt" timestamp(3), "confirmCount" integer, "reviewId" text, "updatedAt" timestamp(3), compliance text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT d."listingId", d."sellerId", d."sellerProfileId"::text, d."buyerProfileId"::text, d.kind, d."confirmedAt", d."revokedAt", d."declinedAt",
         d."confirmCount", d."reviewId", d."updatedAt",
         CASE WHEN l.id IS NULL OR NOT l.verified OR l."verificationNotes" = 'licence:held' THEN 'taken_down' ELSE l."complianceStatus" END
    FROM public."DealConfirmation" d LEFT JOIN public."Listing" l ON l.id = d."listingId"
   WHERE d."conversationId" = thread AND public.in_thread(thread, who, session)
$$;

-- Whether the buyer of an own thread may rate the talk (eno-messages: chat_review_server.rs): times and counts, no text.
CREATE OR REPLACE FUNCTION public.own_talk(thread text, who uuid, session uuid)
RETURNS TABLE (first_reply timestamp(3), buyer_messages bigint, accepted boolean, buyer_created_at timestamp(3), phone_verified boolean,
  chat_reviewed boolean, has_deal_row boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT (SELECT min(m."createdAt") FROM public."Message" m WHERE m."conversationId" = c.id AND m."senderProfileId" = c."sellerProfileId"
            AND m."deletedAt" IS NULL AND m.kind IN ('text', 'offer')),
         (SELECT count(*) FROM public."Message" m WHERE m."conversationId" = c.id AND m."senderProfileId" = who
            AND m."deletedAt" IS NULL AND m.kind IN ('text', 'offer')),
         EXISTS (SELECT 1 FROM public."Message" m WHERE m."conversationId" = c.id AND m.kind = 'offer' AND m."offerStatus" = 'accepted'),
         (SELECT p."createdAt" FROM public."Profile" p WHERE p.id = who),
         EXISTS (SELECT 1 FROM public."TrustEvent" e WHERE e."subjectProfileId" = who AND e.reason = 'phone_verified'),
         EXISTS (SELECT 1 FROM public."Review" r WHERE r."sellerId" = c."sellerId" AND r."authorProfileId" = who AND r.basis = 'chat'),
         EXISTS (SELECT 1 FROM public."DealConfirmation" d WHERE d."conversationId" = c.id)
    FROM public."Conversation" c WHERE c.id = thread AND c."buyerProfileId" = who AND public.in_thread(thread, who, session)
$$;

-- The notices that lead to an own thread are read, but none that came after `until`. How many.
CREATE OR REPLACE FUNCTION public.read_thread_notices(thread text, who uuid, session uuid, until timestamp) RETURNS bigint
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  WITH done AS (UPDATE public."Notification" n SET read = true
                 WHERE n."recipientId" = who AND n."conversationId" = thread AND n.read = false AND n."createdAt" <= until
                   AND public.in_thread(thread, who, session) RETURNING 1)
  SELECT count(*) FROM done
$$;

-- A new thread of this person about a listing (eno-chat: conversations.rs). The shop and its owner are the listing's own, whatever the service
-- thinks. A second one about the same listing breaks the unique key, as an INSERT does. Not into a teacher's profile: those threads have a cap a
-- day, which Next counts. ⛔ At most 30 an hour for one person, counted here: the route counts every attempt, so it never comes to this.
CREATE OR REPLACE FUNCTION public.begin_thread(new_id text, who uuid, session uuid, about text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  may boolean;
  now_at timestamp(3) := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
BEGIN
  PERFORM 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who;
  IF NOT FOUND THEN RETURN 'no_session'; END IF;
  IF new_id !~ '^[a-z0-9]{20,40}$' THEN RAISE EXCEPTION 'not an id'; END IF;
  BEGIN
    SELECT r.success INTO may FROM public.rl_check('thread-begin', who::text, 30, 3600) r;
  EXCEPTION WHEN undefined_table OR undefined_function THEN may := true;   -- As the route's own limit. ⛔ Not on a lock, which a caller can cause.
  END;
  IF NOT may THEN RETURN 'too_many'; END IF;
  INSERT INTO public."Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageAt", "createdAt")
    SELECT new_id, l.id, who, s.id, s."ownerId", now_at, now_at FROM public."Listing" l JOIN public."Seller" s ON s.id = l."sellerId"
     WHERE l.id = about AND l.verified AND l."listingType" <> 'teacher' AND s."ownerId" IS DISTINCT FROM who;
  IF NOT FOUND THEN RETURN 'not_found'; END IF;
  RETURN 'ok';
END $$;

-- Points an own thread at another listing of the same shop. ⛔ One with an open or accepted offer, a deal or a visa case stays: `stays`. The lock
-- is the one under which a deal is confirmed. A thread of the person about that listing breaks the unique key.
CREATE OR REPLACE FUNCTION public.move_thread(thread text, who uuid, session uuid, about text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  c record;
BEGIN
  PERFORM 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who;
  IF NOT FOUND THEN RETURN 'no_session'; END IF;
  SELECT t."sellerId" AS shop, t."visaApplicationId" AS visa, t."listingId" AS listing INTO c
    FROM public."Conversation" t WHERE t.id = thread AND t."buyerProfileId" = who FOR UPDATE;
  IF NOT FOUND THEN RETURN 'not_found'; END IF;
  IF c.visa IS NOT NULL
     OR EXISTS (SELECT 1 FROM public."Message" m WHERE m."conversationId" = thread AND m.kind = 'offer' AND m."offerStatus" IN ('pending', 'accepted'))
     OR EXISTS (SELECT 1 FROM public."DealConfirmation" d WHERE d."conversationId" = thread)
     OR EXISTS (SELECT 1 FROM public."Listing" l WHERE l.id = c.listing AND l."listingType" = 'teacher') THEN RETURN 'stays'; END IF;
  UPDATE public."Conversation" t SET "listingId" = l.id FROM public."Listing" l
   WHERE t.id = thread AND l.id = about AND l."sellerId" = c.shop AND l.verified AND l."listingType" <> 'teacher';
  IF NOT FOUND THEN RETURN 'not_found'; END IF;
  RETURN 'moved';
END $$;

REVOKE ALL ON FUNCTION public.in_thread(text, uuid, uuid), public.own_thread(text, uuid, uuid, text[]), public.own_messages(text, uuid, uuid, integer),
  public.own_thread_reviewed(text, uuid, uuid), public.own_deal(text, uuid, uuid), public.own_talk(text, uuid, uuid),
  public.read_thread_notices(text, uuid, uuid, timestamp), public.begin_thread(text, uuid, uuid, text), public.move_thread(text, uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role;
