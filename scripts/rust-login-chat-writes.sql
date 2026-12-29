-- What a message, a reaction and an addition to a report need of rows on which the login of the Rust service (scripts/db-gate/grants.toml)
-- has no right. role.mjs lets that login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-chat-writes.sql     as postgres, after
--   rust-login-own-writes.sql and before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- A text or an offer of a person in an own thread (eno-messages: messages.rs), for a session of that person which the auth server still has: the
-- login of the service has no right to write such words itself. In a support thread, which nobody owns, staff may answer; who is staff the service
-- decides. An offer counters those before it: the caller holds the lock of the thread's offers. The answer is the time and, of the message that
-- is answered, as much as a quote may be; or why nothing was written: no_session, forbidden, blocked.
CREATE OR REPLACE FUNCTION public.send_message(message text, thread text, who uuid, session uuid, said text, is_offer boolean, amount double precision,
  answers text)
RETURNS TABLE (refused text, at timestamp(3), quoted text, words text, sender uuid, deleted timestamp(3))
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  now_at timestamp(3) := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  answered text;
  c record;
BEGIN
  IF (length(said) <= 2000 AND CASE WHEN is_offer THEN amount > 0 ELSE amount IS NULL AND said <> '' END) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a message' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  PERFORM 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who;
  IF NOT FOUND THEN refused := 'no_session'; RETURN NEXT; RETURN; END IF;
  SELECT "buyerProfileId" AS buyer, "sellerProfileId" AS seller, "sellerId" AS shop INTO c FROM public."Conversation" WHERE id = thread;
  IF (who IN (c.buyer, c.seller) OR c.shop = 'eno-support-desk') IS NOT TRUE THEN refused := 'forbidden'; RETURN NEXT; RETURN; END IF;
  IF who IN (c.buyer, c.seller) AND EXISTS (SELECT 1 FROM public.blocked_between(c.buyer, c.seller)) THEN
    refused := 'blocked'; RETURN NEXT; RETURN;
  END IF;
  IF is_offer THEN
    UPDATE public."Message" m SET "offerStatus" = 'countered' WHERE m."conversationId" = thread AND m.kind = 'offer' AND m."offerStatus" = 'pending';
  END IF;
  SELECT m.id INTO answered FROM public."Message" m WHERE m.id = answers AND m."conversationId" = thread;
  INSERT INTO public."Message" (id, "conversationId", "senderProfileId", body, kind, "createdAt", "offerAmount", "offerStatus", "replyToId")
    VALUES (message, thread, who, said, CASE WHEN is_offer THEN 'offer' ELSE 'text' END, now_at, amount, CASE WHEN is_offer THEN 'pending' END, answered);
  IF NOT public.touch_thread(message) THEN RAISE EXCEPTION 'no thread'; END IF;
  RETURN QUERY SELECT NULL::text, now_at, q.id, CASE WHEN q."deletedAt" IS NULL THEN left(q.body, 200) ELSE '' END, q."senderProfileId", q."deletedAt"
    FROM (SELECT 1) one LEFT JOIN public."Message" q ON q.id = answered;
END $$;

-- Whether the newest message of a thread is this text of this person, and not taken back; null without a message (eno-teachers: dm_quota.rs).
CREATE OR REPLACE FUNCTION public.said_last(thread text, who uuid, said text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT coalesce(m."senderProfileId" = who AND m."deletedAt" IS NULL AND m.body = said, false) FROM public."Message" m
   WHERE m."conversationId" = thread ORDER BY m."createdAt" DESC, m.id DESC LIMIT 1
$$;

-- Whether a thread is about a visa application, and never which one (eno-core: ios_hide_visa_server.rs).
CREATE OR REPLACE FUNCTION public.has_visa_case(thread text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."Conversation" c WHERE c.id = thread AND c."visaApplicationId" IS NOT NULL)
$$;

-- Holds a message until the end of the transaction, so that it is not taken back under a reaction (eno-chat: messages_id_reactions.rs). False
-- where it is not there, was taken back, or the person is not in its thread.
CREATE OR REPLACE FUNCTION public.hold_message(message text, who uuid) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM 1 FROM public."Message" m JOIN public."Conversation" c ON c.id = m."conversationId"
    WHERE m.id = message AND m."deletedAt" IS NULL AND who IN (c."buyerProfileId", c."sellerProfileId") FOR NO KEY UPDATE OF m;
  RETURN FOUND;
END $$;

-- The reporter adds to an own open report, with a session as above (eno-chat: reports_id_supplement.rs). The text stays here: the answer is one word. `addition` is the
-- block with its time, by which the other side's view cuts it off again. 6,000 in UTF-16 units, as TypeScript counts.
CREATE OR REPLACE FUNCTION public.supplement_report(which text, who text, session uuid, addition text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  r record;
  filed text;
BEGIN
  IF (addition LIKE '[Update ____-__-__ __:__]' || chr(10) || '%') IS NOT TRUE THEN
    RAISE EXCEPTION 'not an addition' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  IF NOT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = session AND s.user_id::text = who) THEN RETURN 'no_session'; END IF;
  SELECT "reporterProfileId"::text AS reporter, status, detail INTO r FROM public."Report" WHERE id = which FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN 'not_found'; END IF;
  IF r.reporter IS DISTINCT FROM who THEN RETURN 'forbidden'; END IF;
  IF r.status <> 'open' THEN RETURN 'already_resolved'; END IF;
  filed := coalesce(nullif(r.detail, '') || chr(10) || chr(10), '') || addition;
  IF length(filed) + length(regexp_replace(filed, '[^\U00010000-\U0010FFFF]', '', 'g')) > 6000 THEN RETURN 'too_large'; END IF;
  UPDATE public."Report" SET detail = filed WHERE id = which;
  RETURN 'ok';
END $$;

REVOKE ALL ON FUNCTION public.send_message(text, text, uuid, uuid, text, boolean, double precision, text), public.said_last(text, uuid, text), public.has_visa_case(text), public.hold_message(text, uuid),
  public.supplement_report(text, text, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role;
