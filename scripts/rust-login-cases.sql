-- The cases of a person (reports with their room), the shops their blocks hide, and the own review of a school, for a signed-in person. The login of
-- the Rust service (scripts/db-gate/grants.toml) has no right to read a case, a message of one, a block of a shop or a review of a school, and none
-- to change them. role.mjs lets that login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-cases.sql     as postgres, before `role.mjs --apply`
--
-- `who` and `session`: a person and a session of theirs that the auth server still has, as in scripts/rust-login-teachers.sql, which must be there.
-- Without such a session a read is empty (but for the hidden shops) and a write is refused.
-- ⛔ No function tells the reported side who reported. The two writes of a case give the service the account that hears of it, and nothing about it.
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- ── Cases (eno-chat: routes/disputes*.rs) ──

-- `reporter`, `respondent`, or null for somebody who is in no case with this id. For the functions below; the login may not call it.
CREATE OR REPLACE FUNCTION public.side_in_case(which text, who uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT CASE WHEN r."reporterProfileId" = who THEN 'reporter'
              WHEN r."targetProfileId" = who OR EXISTS (SELECT 1 FROM public."Seller" s WHERE s.id = r."targetSellerId" AND s."ownerId" = who) THEN 'respondent' END
    FROM public."Report" r WHERE r.id = which
$$;

-- The newest hundred, of either side. `withdrawn` instead of the name of whoever decided.
CREATE OR REPLACE FUNCTION public.own_cases(who uuid, session uuid)
RETURNS TABLE (id text, reported boolean, reason text, status text, withdrawn boolean, "createdAt" timestamp(3), "evidenceUntil" timestamp(3),
  "lastMessageAt" timestamp(3), messages bigint, "listingId" text, title text, images text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, coalesce(r."reporterProfileId" = who, false), r.reason, r.status, coalesce(r."resolvedBy" = 'withdrawn-by-reporter', false), r."createdAt",
         r."evidenceUntil", r."lastMessageAt", (SELECT count(*) FROM public."DisputeMessage" m WHERE m."reportId" = r.id), l.id, l.title, l.images
    FROM public."Report" r LEFT JOIN public."Listing" l ON l.id = r."listingId"
   WHERE public.is_own_session(who, session)
     AND (r."reporterProfileId" = who OR r."targetProfileId" = who OR r."targetSellerId" IN (SELECT s.id FROM public."Seller" s WHERE s."ownerId" = who))
   ORDER BY r."createdAt" DESC, r.id LIMIT 100
$$;

-- One case for one of its two sides; no row for everybody else. The chat it came from and the name of the other side go to the reporter alone, and
-- an address only where there is no name: the service masks it. ⛔ The reported side gets the text as it was filed, without what the reporter added
-- later for the team (src/lib/report-detail.ts detailForReportedSide, the same pattern). `submitted`: this side has written its one statement.
CREATE OR REPLACE FUNCTION public.own_case(who uuid, session uuid, which text)
RETURNS TABLE (id text, side text, submitted boolean, reason text, detail text, status text, "listingId" text, "conversationId" text,
  "evidenceUntil" timestamp(3), "decisionNote" text, "sellerResponse" text, "sellerRespondedAt" timestamp(3), "appealNote" text, "appealImages" text,
  "appealedAt" timestamp(3), withdrawn boolean, "resolvedAt" timestamp(3), "createdAt" timestamp(3), shop text, person text, address text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, own.side, EXISTS (SELECT 1 FROM public."DisputeMessage" m WHERE m."reportId" = r.id AND m."senderProfileId" = who), r.reason,
         CASE WHEN own.side = 'reporter' THEN r.detail
              ELSE regexp_replace(r.detail, '(^|\n\n)\[Update [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}\](\n.*)?$', '') END,
         r.status, r."listingId", CASE WHEN own.side = 'reporter' THEN r."conversationId" END, r."evidenceUntil",
         CASE WHEN r.status <> 'open' THEN r."decisionNote" END, r."sellerResponse", r."sellerRespondedAt", r."appealNote", r."appealImages", r."appealedAt",
         coalesce(r."resolvedBy" = 'withdrawn-by-reporter', false), r."resolvedAt", r."createdAt", s.name, p."displayName",
         CASE WHEN coalesce(s.name, '') = '' AND coalesce(p."displayName", '') = '' THEN p.email END
    FROM (SELECT public.side_in_case(which, who) AS side WHERE public.is_own_session(who, session)) own
    JOIN public."Report" r ON r.id = which
    LEFT JOIN public."Seller" s ON own.side = 'reporter' AND s.id = r."targetSellerId"
    LEFT JOIN public."Profile" p ON own.side = 'reporter' AND p.id = r."targetProfileId"
   WHERE own.side IS NOT NULL
$$;

-- What was said in an own case, the oldest first. ⛔ Never whose account wrote it: only the side.
CREATE OR REPLACE FUNCTION public.own_case_messages(who uuid, session uuid, which text)
RETURNS TABLE (id text, "senderRole" text, body text, images text, "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT m.id, m."senderRole", m.body, m.images, m."createdAt" FROM public."DisputeMessage" m
   WHERE m."reportId" = which AND public.is_own_session(who, session) AND public.side_in_case(which, who) IS NOT NULL
   ORDER BY m."createdAt", m.id
$$;

-- The one statement of a side. `made`, with the account that hears of it (null: nobody, or the writer); `missing`; `closed`, the case or its window;
-- or `twice`. The lock has the words of src/lib/dispute.ts, so that the two servers wait for each other. The pictures lie in the folder of this case,
-- and leave the list of files to delete: the statement holds them now.
CREATE OR REPLACE FUNCTION public.own_case_statement(who uuid, session uuid, which text, new_id text, said text, files text[])
RETURNS TABLE (outcome text, other uuid)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  at timestamp(3);
  mine text;
  r record;
BEGIN
  PERFORM public.want_own_session(who, session);
  IF (new_id ~ '^c[a-z0-9]{24}$' AND length(said) <= 2000 AND cardinality(files) <= 6 AND (said <> '' OR cardinality(files) > 0)
      AND NOT EXISTS (SELECT 1 FROM unnest(files) f
                       WHERE (length(f) < 300 AND starts_with(f, 'disputes/' || which || '/') AND substr(f, length('disputes/' || which || '/') + 1) ~ '^[A-Za-z0-9_-]+\.[A-Za-z0-9]{2,5}$') IS NOT TRUE)) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a statement' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  mine := public.side_in_case(which, who);
  IF mine IS NULL THEN outcome := 'missing'; RETURN NEXT; RETURN; END IF;
  PERFORM pg_advisory_xact_lock(hashtext('dispute-stmt:' || which || ':' || who));
  IF EXISTS (SELECT 1 FROM public."DisputeMessage" m WHERE m."reportId" = which AND m."senderProfileId" = who) THEN
    outcome := 'twice'; RETURN NEXT; RETURN;
  END IF;
  -- Held until the statement stands: an admin who decides the case at this moment waits, or has decided it.
  SELECT c."reporterProfileId" AS reporter, c."targetProfileId" AS target, c."targetSellerId" AS shop, c.status, c."evidenceUntil" AS until INTO r
    FROM public."Report" c WHERE c.id = which FOR NO KEY UPDATE;
  at := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  IF (r.status = 'open' AND r.until > at) IS NOT TRUE THEN outcome := 'closed'; RETURN NEXT; RETURN; END IF;
  INSERT INTO public."DisputeMessage" (id, "reportId", "senderProfileId", "senderRole", body, images, "createdAt")
  VALUES (new_id, which, who, mine, said, CASE WHEN cardinality(files) > 0 THEN array_to_json(files)::text END, at);
  UPDATE public."Report" c SET "lastMessageAt" = at,
         "sellerRespondedAt" = CASE WHEN mine = 'respondent' THEN coalesce(c."sellerRespondedAt", at) ELSE c."sellerRespondedAt" END WHERE c.id = which;
  DELETE FROM public."StorageTombstone" t WHERE t.bucket = 'evidence' AND t.path = ANY (files);
  outcome := 'made';
  other := CASE WHEN mine = 'respondent' THEN r.reporter ELSE coalesce(r.target, (SELECT s."ownerId" FROM public."Seller" s WHERE s.id = r.shop)) END;
  other := nullif(other, who);
  RETURN NEXT;
END $$;

-- The reporter takes an open case back: once, whichever server is asked. ⛔ Never one that is under appeal: only the team decides that one. No row
-- where there was nothing to take back; else the account that hears of it, or null.
CREATE OR REPLACE FUNCTION public.own_case_withdraw(who uuid, session uuid, which text) RETURNS TABLE (other uuid)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  RETURN QUERY
    UPDATE public."Report" r SET status = 'dismissed', "resolvedBy" = 'withdrawn-by-reporter',
           "resolvedAt" = date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC')
     WHERE r.id = which AND r.status = 'open' AND r."reporterProfileId" = who AND r."appealedAt" IS NULL
    RETURNING nullif(coalesce(r."targetProfileId", (SELECT s."ownerId" FROM public."Seller" s WHERE s.id = r."targetSellerId")), who);
END $$;

-- ── Blocks (eno-trust: user_blocks.rs) ──

-- The shops this person has blocked, the newest first and at most a thousand, and then those of own chats, as the buyer, with one of `people`, whom the
-- service knows to be blocked. A shop's id is public; that a buyer has a shop is not, so nothing is looked up by its owner.
-- Refused without the session, unlike the other reads: an empty list would show the shops again.
CREATE OR REPLACE FUNCTION public.own_shops_to_hide(who uuid, session uuid, people uuid[]) RETURNS SETOF text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  RETURN QUERY SELECT shop FROM (
    (SELECT b."sellerId" AS shop, 0 AS part, b."createdAt" AS at FROM public."SellerBlock" b WHERE b."blockerProfileId" = who
      ORDER BY b."createdAt" DESC, b."sellerId" LIMIT 1000)
    UNION ALL
    SELECT DISTINCT c."sellerId", 1, NULL::timestamp FROM public."Conversation" c WHERE c."buyerProfileId" = who AND c."sellerProfileId" = ANY (people)) h
   ORDER BY part, at DESC, shop;
END $$;

-- ── The own review of a school (eno-schools: routes/id_review.rs) ──

-- Writes it or writes it anew. ⛔ Either way it waits for a moderator, and what was said and voted about the old text goes with it. No row: the school
-- is not listed, or this account may not write (`counts_for_school`). `again`: there was one, so the pages of the school are refreshed.
CREATE OR REPLACE FUNCTION public.own_school_review_save(who uuid, session uuid, new_id text, school text, said jsonb)
RETURNS TABLE (again boolean, slug text, id text, "current" boolean, tenure text, "leftYear" integer, "showLeftYear" boolean, role text, employment text,
  district text, pros text, cons text, advice text, "goodTags" text[], "badTags" text[], "payAmount" integer, "payCurrency" text, "payPeriod" text,
  status text, "rejectReason" text, "updatedAt" timestamp(3))
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
#variable_conflict use_column
DECLARE
  at timestamp(3) := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  n record;
  saved public."SchoolReview";
BEGIN
  PERFORM public.want_own_session(who, session);
  SELECT * INTO n FROM jsonb_to_record(said) AS x("current" boolean, tenure text, "leftYear" integer, "showLeftYear" boolean, role text, employment text,
    district text, pros text, cons text, advice text, "goodTags" text[], "badTags" text[], "payAmount" integer, "payCurrency" text, "payPeriod" text,
    "payVnd" integer, "fxRate" double precision, flags text[]);
  -- The checks of the table hold the rest.
  IF (new_id ~ '^c[a-z0-9]{24}$' AND length(coalesce(n.district, '')) <= 60 AND cardinality(n."goodTags") <= 40 AND cardinality(n."badTags") <= 40
      AND cardinality(n.flags) <= 10 AND length(array_to_string(n."goodTags" || n."badTags" || n.flags, '')) <= 4000) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a review' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  INSERT INTO public."SchoolReview" AS r (id, "schoolId", "profileId", "current", tenure, "leftYear", "showLeftYear", role, employment, district, pros,
    cons, advice, "goodTags", "badTags", "payAmount", "payCurrency", "payPeriod", "payVnd", "fxRate", "fxDate", flags, status, "submittedAt", "createdAt",
    "updatedAt")
  SELECT new_id, s.id, who, n."current", n.tenure, n."leftYear", n."showLeftYear", n.role, n.employment, n.district, n.pros, n.cons, n.advice,
    n."goodTags", n."badTags", n."payAmount", n."payCurrency", n."payPeriod", n."payVnd", n."fxRate", CASE WHEN n."fxRate" IS NOT NULL THEN at END,
    n.flags, 'pending', at, at, at
    FROM public."School" s WHERE s.id = school AND s.status = 'active' AND public.counts_for_school(who, s."sellerId")
  ON CONFLICT ("schoolId", "profileId") DO UPDATE SET "current" = excluded."current", tenure = excluded.tenure, "leftYear" = excluded."leftYear",
    "showLeftYear" = excluded."showLeftYear", role = excluded.role, employment = excluded.employment, district = excluded.district,
    pros = excluded.pros, cons = excluded.cons, advice = excluded.advice, "goodTags" = excluded."goodTags", "badTags" = excluded."badTags",
    "payAmount" = excluded."payAmount", "payCurrency" = excluded."payCurrency", "payPeriod" = excluded."payPeriod", "payVnd" = excluded."payVnd",
    "fxRate" = excluded."fxRate", "fxDate" = excluded."fxDate", flags = excluded.flags, status = excluded.status, "moderatedAt" = NULL,
    "moderatedBy" = NULL, "rejectReason" = NULL, "submittedAt" = excluded."submittedAt", "replyText" = NULL, "replyAt" = NULL,
    "updatedAt" = excluded."updatedAt"
  RETURNING r.* INTO saved;
  IF NOT FOUND THEN RETURN; END IF;
  -- A statement of its own: it sees a vote that came while the one above waited for the row.
  DELETE FROM public."SchoolReviewVote" v WHERE v."reviewId" = saved.id;
  RETURN QUERY SELECT saved.id <> new_id, s.slug, saved.id, saved."current", saved.tenure, saved."leftYear", saved."showLeftYear", saved.role,
    saved.employment, saved.district, saved.pros, saved.cons, saved.advice, saved."goodTags", saved."badTags", saved."payAmount", saved."payCurrency",
    saved."payPeriod", saved.status, saved."rejectReason", saved."updatedAt" FROM public."School" s WHERE s.id = saved."schoolId";
END $$;

-- Takes the own review back: its text, its pay and its votes are gone. The name of the school in its address, or null where there was none.
-- `public` is in its search path because a trigger of the reports about it names its table without a schema.
CREATE OR REPLACE FUNCTION public.own_school_review_drop(who uuid, session uuid, school text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE called text;
BEGIN
  PERFORM public.want_own_session(who, session);
  DELETE FROM public."SchoolReview" r USING public."School" s WHERE r."schoolId" = school AND r."profileId" = who AND s.id = r."schoolId" RETURNING s.slug INTO called;
  RETURN called;
END $$;

REVOKE ALL ON FUNCTION public.side_in_case(text, uuid), public.own_cases(uuid, uuid), public.own_case(uuid, uuid, text), public.own_case_messages(uuid, uuid, text),
  public.own_case_statement(uuid, uuid, text, text, text, text[]), public.own_case_withdraw(uuid, uuid, text), public.own_shops_to_hide(uuid, uuid, uuid[]),
  public.own_school_review_save(uuid, uuid, text, text, jsonb), public.own_school_review_drop(uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role;
