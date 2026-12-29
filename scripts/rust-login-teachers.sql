-- Teachers and schools: what the login of the Rust service (scripts/db-gate/grants.toml) reads and writes for the person who asks, where it has
-- no right on the table. role.mjs lets that login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-teachers.sql     as postgres, before `role.mjs --apply`
--
-- `who` and `session`: a person and a session of theirs that the auth server still has. The service has the id of a session from the visitor's
-- token alone; no right of its login shows one. Without such a session a read is empty and a write is refused.
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- Fails here, and not at the first visitor, where the owner of these functions may not read the sessions.
SELECT id, user_id FROM auth.sessions LIMIT 0;

-- For the functions below; the login may not call these two.
CREATE OR REPLACE FUNCTION public.is_own_session(who uuid, session uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who)
$$;

CREATE OR REPLACE FUNCTION public.want_own_session(who uuid, session uuid) RETURNS void
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  IF public.is_own_session(who, session) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a session of this person' USING ERRCODE = 'insufficient_privilege';
  END IF;
END $$;

-- ── The teacher's own ──

-- The weekly check-in (eno-teachers: check_in.rs).
CREATE OR REPLACE FUNCTION public.own_check_in(who uuid, session uuid)
RETURNS TABLE (status text, job_types text[], cover_open boolean, cover_slots text[], listed boolean, confirmed_at timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT t.status, coalesce(t."jobTypes", '{}'), t."coverOpen", coalesce(t."coverSlots", '{}'),
         coalesce(l.status = 'active' AND l.verified, false), l."availabilityConfirmedAt"
    FROM public."TeacherProfile" t LEFT JOIN public."Listing" l ON l.id = t."listingId"
   WHERE t."profileId" = who AND public.is_own_session(who, session)
$$;

-- "Yes, I'm still available": two times and nothing else, of a profile that is live. `missing`, `not_live` or `ok`, the time, and whether the
-- free periods of urgent cover are confirmed with it.
CREATE OR REPLACE FUNCTION public.own_check_in_yes(who uuid, session uuid) RETURNS TABLE (outcome text, confirmed_at timestamp(3), cover boolean)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  own record;
BEGIN
  PERFORM public.want_own_session(who, session);
  PERFORM pg_advisory_xact_lock(hashtext('teacher:' || who));
  confirmed_at := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  SELECT t.id, t.status, t."coverOpen" AS open, t."listingId" AS listing INTO own FROM public."TeacherProfile" t WHERE t."profileId" = who;
  IF NOT FOUND THEN
    outcome := 'missing'; RETURN NEXT; RETURN;
  END IF;
  UPDATE public."Listing" l SET "availabilityConfirmedAt" = own_check_in_yes.confirmed_at, "updatedAt" = own_check_in_yes.confirmed_at
   WHERE l.id = own.listing AND own.status = 'live' AND l."listingType" = 'teacher' AND l.status = 'active' AND l.verified;
  IF NOT FOUND THEN
    outcome := 'not_live'; RETURN NEXT; RETURN;
  END IF;
  IF own.open THEN
    UPDATE public."TeacherProfile" t SET "coverConfirmedAt" = own_check_in_yes.confirmed_at, "updatedAt" = own_check_in_yes.confirmed_at
     WHERE t.id = own.id;
  END IF;
  outcome := 'ok'; cover := own.open; RETURN NEXT;
END $$;

-- The unfinished profile (eno-teachers: draft.rs).
CREATE OR REPLACE FUNCTION public.own_draft(who uuid, session uuid)
RETURNS TABLE (data text, step text, rev integer, generation uuid, "updatedAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT d.data::text, d.step, d.rev, d.gen, d."updatedAt" FROM public."TeacherDraft" d
   WHERE d."profileId" = who AND public.is_own_session(who, session)
$$;

-- Saves it over the revision `base` of the generation `was`, or as a new one where that is 0 or null. `saved`, `stale`, `gone` or
-- `teacher_exists`; the last three write nothing.
CREATE OR REPLACE FUNCTION public.own_draft_save(who uuid, session uuid, said jsonb, at_step text, base integer, was uuid)
RETURNS TABLE (outcome text, rev integer, generation uuid, saved_at timestamp(3))
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  -- jsonb puts a space after each colon and comma, so its text is longer than what was sent.
  IF (jsonb_typeof(said) = 'object' AND octet_length(said::text) <= 131072 AND base >= 0
      AND at_step IN ('plans', 'where', 'teaching', 'about', 'cover', 'finish')) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a draft' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtext('teacher:' || who));
  saved_at := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  IF EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."profileId" = who) THEN
    outcome := 'teacher_exists';
  ELSIF base = 0 OR was IS NULL THEN
    INSERT INTO public."TeacherDraft" AS d ("profileId", data, step, rev, gen, "createdAt", "updatedAt")
    VALUES (who, said, at_step, 1, coalesce(was, gen_random_uuid()), saved_at, saved_at)
    ON CONFLICT DO NOTHING RETURNING d.rev, d.gen INTO own_draft_save.rev, own_draft_save.generation;
    outcome := CASE WHEN FOUND THEN 'saved' ELSE 'stale' END;
  ELSE
    UPDATE public."TeacherDraft" d SET data = said, step = at_step, rev = base + 1, "updatedAt" = saved_at
     WHERE d."profileId" = who AND d.rev = base AND d.gen = was RETURNING d.rev, d.gen INTO own_draft_save.rev, own_draft_save.generation;
    outcome := CASE WHEN FOUND THEN 'saved'
                    WHEN EXISTS (SELECT 1 FROM public."TeacherDraft" d WHERE d."profileId" = who) THEN 'stale'
                    ELSE 'gone' END;
  END IF;
  RETURN NEXT;
END $$;

-- "Start over", of the revision the tab saw. Whether a draft is still there, because another device has saved a newer one.
CREATE OR REPLACE FUNCTION public.own_draft_drop(who uuid, session uuid, seen integer, was uuid) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  PERFORM pg_advisory_xact_lock(hashtext('teacher:' || who));
  DELETE FROM public."TeacherDraft" d WHERE d."profileId" = who AND d.rev = seen AND d.gen = was;
  RETURN EXISTS (SELECT 1 FROM public."TeacherDraft" d WHERE d."profileId" = who);
END $$;

-- "Zalo for urgent cover" as its teacher sees it, with the own number, and the schools that have seen it, the newest first
-- (eno-teachers: zalo.rs).
CREATE OR REPLACE FUNCTION public.own_cover_zalo(who uuid, session uuid)
RETURNS TABLE (id text, "coverOpen" boolean, "coverConsentVersion" text, phone text, "coverZalo" text, "coverZaloAt" timestamp(3),
  "coverZaloVersion" text, "coverZaloWithdrawnAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT t.id, t."coverOpen", t."coverConsentVersion", p.phone, p."coverZalo", p."coverZaloAt", p."coverZaloVersion", p."coverZaloWithdrawnAt"
    FROM public."TeacherProfile" t LEFT JOIN public."TeacherPrivate" p ON p."teacherProfileId" = t.id
   WHERE t."profileId" = who AND public.is_own_session(who, session)
$$;

CREATE OR REPLACE FUNCTION public.own_zalo_seen_by(who uuid, session uuid, most bigint) RETURNS TABLE (name text, at timestamp(3), total bigint)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r."viewerName", r."revealedAt", count(*) OVER () FROM public."TeacherZaloReveal" r
    JOIN public."TeacherProfile" t ON t.id = r."teacherProfileId"
   WHERE t."profileId" = who AND public.is_own_session(who, session)
   ORDER BY r."revealedAt" DESC, r.id LIMIT most
$$;

-- The switch of the job messages (eno-teachers: job_dms_consent.rs): the row, if there is one; whether there is a teacher profile; and whether
-- eno may switch it on, which is not so for the listings `never`.
CREATE OR REPLACE FUNCTION public.own_job_messages(who uuid, session uuid, never text[])
RETURNS TABLE (chosen boolean, "optIn" boolean, "optInAt" timestamp(3), "noticeVersion" text, "withdrawnAt" timestamp(3), "invitedAt" timestamp(3),
  "pausedAt" timestamp(3), teacher boolean, may_start boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT c."profileId" IS NOT NULL, coalesce(c."optIn", false), c."optInAt", c."noticeVersion", c."withdrawnAt", c."invitedAt", c."pausedAt",
         coalesce(t.status IN ('live', 'hidden'), false),
         coalesce(t.status = 'live' AND l.status = 'active' AND l.verified AND l.id <> ALL (never), false)
    FROM (SELECT who AS id) me
    LEFT JOIN public."TeacherJobDmConsent" c ON c."profileId" = me.id
    LEFT JOIN public."TeacherProfile" t ON t."profileId" = me.id
    LEFT JOIN public."Listing" l ON l.id = t."listingId"
   WHERE public.is_own_session(who, session)
$$;

-- Switches them on under the notice that was shown, or off, now. ⛔ Off always goes through. A choice the row says already keeps the time at which
-- it was first said; on again after a pause gets a new one, so that the answer that paused it is older. False: on, without a teacher profile.
CREATE OR REPLACE FUNCTION public.own_job_messages_set(who uuid, session uuid, "on" boolean, shown text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  own public."TeacherJobDmConsent"%ROWTYPE;
  at timestamp(3);
BEGIN
  PERFORM public.want_own_session(who, session);
  IF "on" IS NULL OR ("on" AND (shown ~ '^20[0-9]{2}-[0-9]{2}-[0-9]{2}[a-z]?$') IS NOT TRUE) THEN
    RAISE EXCEPTION 'not a choice' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  PERFORM set_config('lock_timeout', '3000ms', true);
  PERFORM pg_advisory_xact_lock(hashtext('teacher-job-dm:' || who));
  -- Under the lock: an off that waited for a message is stamped after it.
  at := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  IF "on" AND NOT EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."profileId" = who AND t.status IN ('live', 'hidden')) THEN
    RETURN false;
  END IF;
  SELECT * INTO own FROM public."TeacherJobDmConsent" c WHERE c."profileId" = who;
  IF "on" AND NOT (own."optIn" IS TRUE AND own."noticeVersion" IS NOT DISTINCT FROM shown AND own."pausedAt" IS NULL) THEN
    INSERT INTO public."TeacherJobDmConsent" AS c ("profileId", "optIn", "optInAt", "noticeVersion", "pausedAt", "updatedAt")
    VALUES (who, true, at, shown, NULL, at)
    ON CONFLICT ("profileId") DO UPDATE SET "optIn" = true, "optInAt" = at, "noticeVersion" = shown, "pausedAt" = NULL, "updatedAt" = at;
  ELSIF NOT "on" AND NOT (own."optIn" IS FALSE AND own."withdrawnAt" IS NOT NULL) THEN
    INSERT INTO public."TeacherJobDmConsent" AS c ("profileId", "optIn", "withdrawnAt", "updatedAt") VALUES (who, false, at, at)
    ON CONFLICT ("profileId") DO UPDATE SET "optIn" = false, "withdrawnAt" = at, "updatedAt" = at;
  END IF;
  RETURN true;
END $$;

-- The own private intro video: its name in the storage, which is no address.
CREATE OR REPLACE FUNCTION public.own_video_file(who uuid, session uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."videoPath" FROM public."TeacherProfile" t JOIN public."TeacherPrivate" p ON p."teacherProfileId" = t.id
   WHERE t."profileId" = who AND public.is_own_session(who, session)
$$;

-- ── A teacher and a school in one chat ──

-- Whether a school may be shown anything a teacher shares: it is not suspended, and neither of the two has blocked the other. For the functions
-- below; the login may not call it.
CREATE OR REPLACE FUNCTION public.may_be_shown(school uuid, teacher uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."Profile" p WHERE p.id = school AND p."enforcementState" <> 'suspended')
     AND NOT EXISTS (SELECT 1 FROM public."ForumUserBlock" b WHERE (b."blockerProfileId" = school AND b."blockedProfileId" = teacher)
                                                                OR (b."blockerProfileId" = teacher AND b."blockedProfileId" = school))
$$;

-- The thread, for one of its two sides and nobody else (eno-teachers: share.rs). Of the phone and the video only whether there is one; the name of
-- the video's file for the school alone, while the profile is live, the video is sent on request, and the teacher's switch is on.
CREATE OR REPLACE FUNCTION public.own_teacher_thread(who uuid, session uuid, thread text)
RETURNS TABLE (id text, "buyerProfileId" uuid, "sellerId" text, "listingId" text, "listingLive" boolean, "teacherProfileId" text, "teacherUserId" uuid,
  "fullName" text, "videoOnRequest" boolean, "hasVideo" boolean, "videoPath" text, "hasPhone" boolean, "phoneShared" boolean,
  "contactRevokedAt" timestamp(3), "requestedAt" timestamp(3), "sharedAt" timestamp(3), "revokedAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT c.id, c."buyerProfileId", c."sellerId", l.id, l.status = 'active' AND l.verified AND t.status = 'live', t.id, t."profileId", t."fullName",
         t."videoOnRequest", coalesce(p."videoPath", '') <> '',
         CASE WHEN c."buyerProfileId" = who AND l.status = 'active' AND l.verified AND t.status = 'live' AND t."videoOnRequest"
                   AND v."sharedAt" IS NOT NULL AND v."revokedAt" IS NULL AND public.may_be_shown(who, t."profileId") THEN nullif(p."videoPath", '') END,
         coalesce(p.phone, '') <> '', s."phoneShared", s."revokedAt", v."requestedAt", v."sharedAt", v."revokedAt"
    FROM public."Conversation" c
    JOIN public."Listing" l ON l.id = c."listingId" AND l."listingType" = 'teacher'
    JOIN public."TeacherProfile" t ON t."listingId" = l.id AND t."profileId" = c."sellerProfileId"
    LEFT JOIN public."TeacherPrivate" p ON p."teacherProfileId" = t.id
    LEFT JOIN public."TeacherContactShare" s ON s."conversationId" = c.id
    LEFT JOIN public."TeacherVideoShare" v ON v."conversationId" = c.id
   WHERE c.id = thread AND who IN (c."buyerProfileId", t."profileId") AND public.is_own_session(who, session)
$$;

-- The teacher behind a thread, for its school alone, while the profile is live and the teacher's switch for the contact details is on. For the two
-- functions below; the login may not call it. A school that is suspended, and two who have blocked one another in either direction, get nothing
-- here either; the service refuses them before it asks, with the reason, and the seats of a store's reviewers too.
CREATE OR REPLACE FUNCTION public.teacher_shared_with(who uuid, session uuid, thread text)
RETURNS TABLE (teacher text, listing text, with_phone boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT t.id, l.id, s."phoneShared"
    FROM public."Conversation" c
    JOIN public."Listing" l ON l.id = c."listingId" AND l."listingType" = 'teacher' AND l.status = 'active' AND l.verified
    JOIN public."TeacherProfile" t ON t."listingId" = l.id AND t."profileId" = c."sellerProfileId" AND t.status = 'live'
    JOIN public."TeacherContactShare" s ON s."conversationId" = c.id AND s."revokedAt" IS NULL
   WHERE c.id = thread AND c."buyerProfileId" = who AND public.is_own_session(who, session) AND public.may_be_shown(who, t."profileId")
$$;

-- The contact details (eno-teachers: routes/contact.rs), and in the same breath the sign of a lead, once for each listing and viewer: nobody reads
-- them without it. ⛔ The phone only where the share named it. No row: not shared, or no longer.
CREATE OR REPLACE FUNCTION public.teacher_contact(who uuid, session uuid, thread text, new_id text)
RETURNS TABLE (phone text, email text, has_cv boolean)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  shared record;
BEGIN
  IF (new_id ~ '^c[a-z0-9]{24}$') IS NOT TRUE THEN
    RAISE EXCEPTION 'not an id' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  SELECT * INTO shared FROM public.teacher_shared_with(who, session, thread);
  IF NOT FOUND THEN
    RETURN;
  END IF;
  INSERT INTO public."ContactReveal" (id, "listingId", "viewerId", "createdAt")
  VALUES (new_id, shared.listing, who::text, date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC'))
  ON CONFLICT DO NOTHING;
  RETURN QUERY SELECT CASE WHEN shared.with_phone THEN p.phone END, p.email, coalesce(p."cvPath", '') <> ''
    FROM (SELECT 1) one LEFT JOIN public."TeacherPrivate" p ON p."teacherProfileId" = shared.teacher;
END $$;

-- The CV that goes with them: its name in the storage, which is no address, and the name it was sent under.
CREATE OR REPLACE FUNCTION public.teacher_cv_file(who uuid, session uuid, thread text) RETURNS TABLE ("cvPath" text, "cvFileName" text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."cvPath", p."cvFileName" FROM public.teacher_shared_with(who, session, thread) s
    JOIN public."TeacherPrivate" p ON p."teacherProfileId" = s.teacher
$$;

-- ── Schools ──

-- Whether an account's vote or review of a school counts (eno-schools: queries.rs, `Switches::SITE`): a person in good standing with a teacher
-- profile, not the owner of the school's own shop. For the functions below; the login may not call it.
CREATE OR REPLACE FUNCTION public.counts_for_school(who uuid, shop text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."Profile" p
    WHERE p.id = who AND p."createdAt" <= now() AT TIME ZONE 'UTC' AND coalesce(p."accountType", 'individual') <> 'business'
      AND p."enforcementState" = 'good_standing' AND p."trustTier" <> 'restricted'
      AND (shop IS NULL OR NOT EXISTS (SELECT 1 FROM public."Seller" s WHERE s.id = shop AND s."ownerId" = p.id))
      AND EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."profileId" = p.id))
$$;

-- How many votes count for each of these schools, and for each of these reviews that is public. Never who gave them.
CREATE OR REPLACE FUNCTION public.school_vote_counts(schools text[]) RETURNS TABLE (id text, up bigint, down bigint)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT v."schoolId", count(*) FILTER (WHERE v.value = 1), count(*) FILTER (WHERE v.value = -1)
    FROM public."SchoolVote" v JOIN public."School" s ON s.id = v."schoolId"
   WHERE v."schoolId" = ANY (schools) AND public.counts_for_school(v."profileId", s."sellerId") GROUP BY v."schoolId" ORDER BY v."schoolId"
$$;

CREATE OR REPLACE FUNCTION public.school_review_vote_counts(reviews text[]) RETURNS TABLE (id text, up bigint, down bigint)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, count(v.*) FILTER (WHERE v.value = 1), count(v.*) FILTER (WHERE v.value = -1)
    FROM public."SchoolReview" r JOIN public."School" s ON s.id = r."schoolId"
    LEFT JOIN public."SchoolReviewVote" v ON v."reviewId" = r.id AND v."profileId" <> r."profileId"
                                         AND public.counts_for_school(v."profileId", s."sellerId")
   WHERE r.id = ANY (reviews) AND r.status = 'published' AND s.status = 'active' AND public.counts_for_school(r."profileId", s."sellerId")
     AND NOT EXISTS (SELECT 1 FROM public."SchoolEmployment" e
                      WHERE e."profileId" = r."profileId" AND e."schoolId" = s.id AND e.status = 'rejected')
   GROUP BY r.id ORDER BY r.id
$$;

-- The own votes. Asked for with every page of a school, so by the person alone.
CREATE OR REPLACE FUNCTION public.own_school_votes(who uuid, session uuid, schools text[]) RETURNS TABLE (id text, value integer)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT v."schoolId", v.value FROM public."SchoolVote" v
   WHERE v."profileId" = who AND v."schoolId" = ANY (schools) AND public.is_own_session(who, session) ORDER BY v."schoolId"
$$;

CREATE OR REPLACE FUNCTION public.own_review_votes(who uuid, session uuid, reviews text[]) RETURNS TABLE (id text, value integer)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT v."reviewId", v.value FROM public."SchoolReviewVote" v
   WHERE v."profileId" = who AND v."reviewId" = ANY (reviews) AND public.is_own_session(who, session) ORDER BY v."reviewId"
$$;

-- What decides whether this person may vote (eno-schools: queries.rs, `write_eligibility`). Of the phone only whether there is one.
CREATE OR REPLACE FUNCTION public.own_school_standing(who uuid, session uuid)
RETURNS TABLE ("accountType" text, "enforcementState" text, "trustTier" text, "createdAt" timestamp(3), "hasPhone" boolean, teacher boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."accountType", p."enforcementState", p."trustTier", p."createdAt", coalesce(p.phone, '') <> '',
         EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."profileId" = p.id)
    FROM public."Profile" p WHERE p.id = who AND public.is_own_session(who, session)
$$;

-- The own review of a school, and the own suggestions (eno-schools: routes/id_review.rs, routes/suggest.rs).
CREATE OR REPLACE FUNCTION public.own_school_review(who uuid, session uuid, school text)
RETURNS TABLE (id text, "current" boolean, tenure text, "leftYear" integer, "showLeftYear" boolean, role text, employment text, district text, pros text,
  cons text, advice text, "goodTags" text[], "badTags" text[], "payAmount" integer, "payCurrency" text, "payPeriod" text, status text,
  "rejectReason" text, "updatedAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, r."current", r.tenure, r."leftYear", r."showLeftYear", r.role, r.employment, r.district, r.pros, r.cons, r.advice,
         coalesce(r."goodTags", '{}'), coalesce(r."badTags", '{}'), r."payAmount", r."payCurrency", r."payPeriod", r.status, r."rejectReason",
         r."updatedAt"
    FROM public."SchoolReview" r WHERE r."schoolId" = school AND r."profileId" = who AND public.is_own_session(who, session)
$$;

CREATE OR REPLACE FUNCTION public.own_school_suggestions(who uuid, session uuid)
RETURNS TABLE (id text, name text, kind text, status text, "rejectReason" text, "createdAt" timestamp(3), slug text, school text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT g.id, g.name, g.kind, g.status, CASE WHEN g.status = 'rejected' THEN g."rejectReason" END, g."createdAt", s.slug, s.name
    FROM public."SchoolSuggestion" g LEFT JOIN public."School" s ON s.id = g."schoolId" AND s.status = 'active'
   WHERE g."profileId" = who AND public.is_own_session(who, session) ORDER BY g."createdAt" DESC, g.id LIMIT 20
$$;

-- A vote for or against a school, or 0 to take it back, which always goes through (eno-schools: routes/id_vote.rs). False: this account may not.
-- ⚠️ `public` is in the search path of the two functions whose tables have a trigger: the trigger names its tables without a schema.
CREATE OR REPLACE FUNCTION public.own_school_vote_set(who uuid, session uuid, school text, vote integer) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE at timestamp(3) := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
BEGIN
  PERFORM public.want_own_session(who, session);
  IF vote = 0 THEN
    DELETE FROM public."SchoolVote" v WHERE v."schoolId" = school AND v."profileId" = who;
    RETURN true;
  END IF;
  IF (vote IN (1, -1)) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a vote' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  INSERT INTO public."SchoolVote" AS v ("schoolId", "profileId", value, "createdAt", "updatedAt")
  SELECT s.id, who, vote, at, at FROM public."School" s
   WHERE s.id = school AND s.status = 'active' AND public.counts_for_school(who, s."sellerId")
  ON CONFLICT ("schoolId", "profileId") DO UPDATE SET value = excluded.value, "updatedAt" = excluded."updatedAt";
  RETURN FOUND;
END $$;

-- A review somebody votes on or reports: whether it is public, and whether this person wrote it or owns the school's shop. ⛔ Never who wrote it.
CREATE OR REPLACE FUNCTION public.school_review_for(who uuid, session uuid, review text) RETURNS TABLE (shown boolean, own boolean, of_own_school boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.status = 'published' AND s.status = 'active', r."profileId" = who, coalesce(o."ownerId" = who, false)
    FROM public."SchoolReview" r JOIN public."School" s ON s.id = r."schoolId" LEFT JOIN public."Seller" o ON o.id = s."sellerId"
   WHERE r.id = review AND public.is_own_session(who, session)
$$;

CREATE OR REPLACE FUNCTION public.own_review_vote_set(who uuid, session uuid, review text, vote integer) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE at timestamp(3) := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
BEGIN
  PERFORM public.want_own_session(who, session);
  IF vote = 0 THEN
    DELETE FROM public."SchoolReviewVote" v WHERE v."reviewId" = review AND v."profileId" = who;
    RETURN true;
  END IF;
  IF (vote IN (1, -1)) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a vote' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  INSERT INTO public."SchoolReviewVote" AS v ("reviewId", "profileId", value, "createdAt", "updatedAt")
  SELECT r.id, who, vote, at, at FROM public."SchoolReview" r JOIN public."School" s ON s.id = r."schoolId"
   WHERE r.id = review AND r.status = 'published' AND s.status = 'active' AND r."profileId" <> who AND public.counts_for_school(who, s."sellerId")
  ON CONFLICT ("reviewId", "profileId") DO UPDATE SET value = excluded.value, "updatedAt" = excluded."updatedAt";
  RETURN FOUND;
END $$;

-- "Add this school", waiting for a moderator. `made`, `twice` (this person has suggested it and nobody has decided) or `many` (three wait
-- already).
CREATE OR REPLACE FUNCTION public.own_school_suggest(who uuid, session uuid, new_id text, called text, of_kind text, site text, areas text[], words text,
  key text, domain text) RETURNS TABLE (outcome text, made_at timestamp(3))
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  -- The route takes 120 and 300 letters. An address is kept with each letter beyond ASCII as up to twelve, and in the key an `&` is a word.
  IF (new_id ~ '^c[a-z0-9]{24}$' AND length(called) BETWEEN 2 AND 120 AND length(of_kind) BETWEEN 1 AND 40 AND length(coalesce(site, '')) <= 4000
      AND cardinality(areas) <= 1 AND length(coalesce(areas[1], '')) <= 60 AND length(words) <= 500 AND length(key) BETWEEN 1 AND 4000
      AND length(coalesce(domain, '')) <= 4000) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a suggestion' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  -- One account's suggestions are decided one after the other, so two at once cannot both pass the limit.
  PERFORM pg_advisory_xact_lock(hashtext('school-suggest:' || who));
  made_at := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  IF EXISTS (SELECT 1 FROM public."SchoolSuggestion" g WHERE g."profileId" = who AND g.status = 'pending' AND g."nameKey" = key) THEN
    outcome := 'twice';
  ELSIF (SELECT count(*) FROM public."SchoolSuggestion" g WHERE g."profileId" = who AND g.status = 'pending') >= 3 THEN
    outcome := 'many';
  ELSE
    INSERT INTO public."SchoolSuggestion" (id, "profileId", name, kind, website, districts, note, "nameKey", host, status, "createdAt", "updatedAt")
    VALUES (new_id, who, called, of_kind, site, areas, words, key, domain, 'pending', made_at, made_at);
    outcome := 'made';
  END IF;
  RETURN NEXT;
END $$;

-- A word to the moderators about a public review, or, where `review_only` is false, about a school of any status and perhaps one of its reviews.
-- `made`, `missing`, `own` (their own review) or `open` (they have reported it already).
CREATE OR REPLACE FUNCTION public.own_school_report(who uuid, session uuid, new_id text, review_only boolean, of_school text, of_review text, why text,
  words text, answer_to text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
  at timestamp(3) := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  about record;
BEGIN
  PERFORM public.want_own_session(who, session);
  IF (review_only IS NOT NULL AND new_id ~ '^c[a-z0-9]{24}$' AND length(why) BETWEEN 1 AND 40 AND length(coalesce(words, '')) <= 3000
      AND length(coalesce(answer_to, '')) <= 200) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a report' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  IF review_only THEN
    SELECT r."schoolId" AS school, r."profileId" AS writer INTO about FROM public."SchoolReview" r JOIN public."School" s ON s.id = r."schoolId"
     WHERE r.id = of_review AND r.status = 'published' AND s.status = 'active';
    IF NOT FOUND THEN
      RETURN 'missing';
    ELSIF about.writer = who THEN
      RETURN 'own';
    ELSIF EXISTS (SELECT 1 FROM public."SchoolReport" p WHERE p."reviewId" = of_review AND p."reporterProfileId" = who AND p.status = 'open') THEN
      RETURN 'open';
    END IF;
    INSERT INTO public."SchoolReport" (id, "schoolId", "reviewId", kind, "reporterProfileId", reason, detail, status, "createdAt")
    VALUES (new_id, about.school, of_review, 'review_report', who, why, words, 'open', at);
  ELSE
    IF NOT EXISTS (SELECT 1 FROM public."School" s WHERE s.id = of_school)
       OR (of_review IS NOT NULL AND NOT EXISTS (SELECT 1 FROM public."SchoolReview" r WHERE r.id = of_review AND r."schoolId" = of_school)) THEN
      RETURN 'missing';
    END IF;
    INSERT INTO public."SchoolReport" (id, "schoolId", "reviewId", kind, "reporterProfileId", reason, detail, "contactEmail", status, "createdAt")
    VALUES (new_id, of_school, of_review, 'school_complaint', who, why, words, answer_to, 'open', at);
  END IF;
  RETURN 'made';
END $$;

REVOKE ALL ON FUNCTION public.is_own_session(uuid, uuid), public.want_own_session(uuid, uuid), public.may_be_shown(uuid, uuid), public.own_check_in(uuid, uuid),
  public.own_check_in_yes(uuid, uuid), public.own_draft(uuid, uuid), public.own_draft_save(uuid, uuid, jsonb, text, integer, uuid),
  public.own_draft_drop(uuid, uuid, integer, uuid), public.own_cover_zalo(uuid, uuid), public.own_zalo_seen_by(uuid, uuid, bigint),
  public.own_job_messages(uuid, uuid, text[]), public.own_job_messages_set(uuid, uuid, boolean, text), public.own_video_file(uuid, uuid),
  public.own_teacher_thread(uuid, uuid, text), public.teacher_shared_with(uuid, uuid, text), public.teacher_contact(uuid, uuid, text, text),
  public.teacher_cv_file(uuid, uuid, text), public.counts_for_school(uuid, text), public.school_vote_counts(text[]),
  public.school_review_vote_counts(text[]), public.own_school_votes(uuid, uuid, text[]), public.own_review_votes(uuid, uuid, text[]),
  public.own_school_standing(uuid, uuid), public.own_school_review(uuid, uuid, text), public.own_school_suggestions(uuid, uuid), public.own_school_vote_set(uuid, uuid, text, integer),
  public.school_review_for(uuid, uuid, text), public.own_review_vote_set(uuid, uuid, text, integer),
  public.own_school_suggest(uuid, uuid, text, text, text, text, text[], text, text, text),
  public.own_school_report(uuid, uuid, text, boolean, text, text, text, text, text)
  FROM PUBLIC, anon, authenticated, service_role;
