-- What the login of the Rust service (scripts/db-gate/grants.toml) may do in the nightly jobs whose rows it may not read: proofs of employment, votes,
-- unfinished profiles, Zalo numbers and the record of sign-ins. Each does one step of a job, answers with a number (or with ids), and hands out
-- no text of a row. No time a caller names reaches past what the clock allows: the lines ending in "the clock", which tests that replay another time
-- take out. The rules behind the steps are in the TypeScript named beside each.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-timers.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know it. Undo: drop the functions named in the REVOKE at the end.

-- src/lib/schools/employment.ts sweepProofRetention, its first two steps. `only`: some schools, for tests; null is all.
CREATE OR REPLACE FUNCTION public.close_late_school_proofs(at timestamp, reason text, only_schools text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  at := least(at, now() AT TIME ZONE 'utc');   -- the clock
  UPDATE public."SchoolEmployment" SET status = 'rejected', "rejectReason" = reason, "decidedAt" = at, "decidedBy" = 'retention',
         "linkedinUrl" = NULL, challenge = NULL, "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE status = 'pending' AND "purgeAt" < at AND (only_schools IS NULL OR "schoolId" = ANY (only_schools));
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

CREATE OR REPLACE FUNCTION public.erase_school_proof_links(at timestamp, only_schools text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  at := least(at, now() AT TIME ZONE 'utc');   -- the clock
  UPDATE public."SchoolEmployment" SET "linkedinUrl" = NULL, challenge = NULL, "updatedAt" = now() AT TIME ZONE 'utc'
   WHERE "purgeAt" < at AND ("linkedinUrl" IS NOT NULL OR challenge IS NOT NULL) AND (only_schools IS NULL OR "schoolId" = ANY (only_schools));
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- The same job's last step: only superseded votes go. An account's newest one for a school stays, unless it took the vote back.
CREATE OR REPLACE FUNCTION public.prune_school_votes(before timestamp, only_schools text[]) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  before := least(before, now() AT TIME ZONE 'utc' - interval '729 days');   -- the clock
  DELETE FROM public."SchoolVoteEvent" e
   WHERE e.at < before
     AND (e.value = 0 OR EXISTS (SELECT 1 FROM public."SchoolVoteEvent" n
          WHERE n."schoolId" = e."schoolId" AND n."profileId" = e."profileId" AND (n.at > e.at OR (n.at = e.at AND n.id > e.id))))
     AND (only_schools IS NULL OR e."schoolId" = ANY (only_schools));
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- src/lib/teachers/draft.ts purgeStaleTeacherDrafts
CREATE OR REPLACE FUNCTION public.purge_teacher_drafts(before timestamp) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  before := least(before, now() AT TIME ZONE 'utc' - interval '89 days');   -- the clock
  DELETE FROM public."TeacherDraft" WHERE "updatedAt" < before;
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- src/lib/teachers/zalo.ts sweepZalo: the codes of days gone by, and the counts of a teacher who deleted the profile. `today` is a day in Vietnam.
CREATE OR REPLACE FUNCTION public.erase_cover_view_keys(today text) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  today := least(today, to_char(now() AT TIME ZONE 'Asia/Ho_Chi_Minh', 'YYYY-MM-DD'));   -- the clock
  UPDATE public."TeacherZaloReveal" SET "poolKey" = NULL WHERE "poolKey" IS NOT NULL AND day < today;
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

CREATE OR REPLACE FUNCTION public.drop_orphan_cover_views(today text) RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  today := least(today, to_char(now() AT TIME ZONE 'Asia/Ho_Chi_Minh', 'YYYY-MM-DD'));   -- the clock
  DELETE FROM public."TeacherZaloReveal" WHERE "teacherProfileId" IS NULL AND day < today;
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

-- Whose number is still there although the cover is off: ids alone. And one of them erased, only while that is so.
CREATE OR REPLACE FUNCTION public.cover_numbers_to_drop(most bigint) RETURNS TABLE (teacher text, account uuid)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT t.id, t."profileId" FROM public."TeacherProfile" t JOIN public."TeacherPrivate" p ON p."teacherProfileId" = t.id
   WHERE p."coverZalo" IS NOT NULL AND t."coverOpen" = false ORDER BY t.id LIMIT most
$$;

CREATE OR REPLACE FUNCTION public.drop_cover_number(teacher text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  UPDATE public."TeacherPrivate" p SET "coverZalo" = NULL, "coverZaloWithdrawnAt" = now() AT TIME ZONE 'utc'
    FROM public."TeacherProfile" t
   WHERE p."teacherProfileId" = teacher AND t.id = teacher AND t."coverOpen" = false AND p."coverZalo" IS NOT NULL;
  RETURN FOUND;
END $$;

-- src/lib/sign-in-record.ts sweepSignInRecords, whole: it has no argument, so nobody can ask it for more.
CREATE OR REPLACE FUNCTION public.sweep_sign_in_records() RETURNS bigint
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE n bigint;
BEGIN
  UPDATE public.sign_in_record r SET ended_seen_at = now()
   WHERE r.ended_seen_at IS NULL AND NOT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = r.session_id);
  DELETE FROM public.sign_in_record WHERE ended_seen_at < now() - interval '400 days';
  GET DIAGNOSTICS n = ROW_COUNT;
  RETURN n;
END $$;

REVOKE ALL ON FUNCTION public.close_late_school_proofs(timestamp, text, text[]), public.erase_school_proof_links(timestamp, text[]),
  public.prune_school_votes(timestamp, text[]), public.purge_teacher_drafts(timestamp), public.erase_cover_view_keys(text),
  public.drop_orphan_cover_views(text), public.cover_numbers_to_drop(bigint), public.drop_cover_number(text), public.sweep_sign_in_records()
  FROM PUBLIC, anon, authenticated, service_role;
