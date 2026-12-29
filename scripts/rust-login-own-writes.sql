-- What a signed-in person writes, and what is asked before it, where the login of the Rust service (scripts/db-gate/grants.toml) has no right on
-- the table: the log of consents, and of other people's rows the little a notice or a message needs. role.mjs lets that login call these; nobody
-- else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-own-writes.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- The newest line of a person about price alerts (eno-listings: price_alerts.rs). Of the line only what the switch is read from.
CREATE OR REPLACE FUNCTION public.own_price_alerts(who text) RETURNS TABLE (action text, notice text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT a.action, a.detail ->> 'notice' FROM public.compliance_audit a
   WHERE a."subjectType" = 'profile' AND a."subjectId" = who AND a.action IN ('saved.price_alerts.on', 'saved.price_alerts.off')
   ORDER BY a.id DESC LIMIT 1
$$;

-- What the next line of the log is chained to (eno-trust: compliance_audit.rs). Asked for under the lock of the log.
CREATE OR REPLACE FUNCTION public.audit_chain_head() RETURNS text
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT a."rowHash"::text FROM public.compliance_audit a ORDER BY a.id DESC LIMIT 1
$$;

-- Adds a person's own choice to the log, and nothing else: a choice in the cookie card, or the switch of the price alerts by its own account.
-- Its subject is an account or the id of a consent (src/lib/consent-value.ts: in an old browser no uuid), its time is now, and what it says is short. The lock is the one of src/lib/compliance/audit.ts, and a line that does not follow the newest one is refused.
CREATE OR REPLACE FUNCTION public.audit_append_choice(at timestamp, actor text, act text, about text, subject text, said jsonb, prev text, hash text)
RETURNS void
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  IF ((act = 'consent.recorded' AND about = 'consent')
      OR (act IN ('saved.price_alerts.on', 'saved.price_alerts.off') AND about = 'profile' AND actor = subject)) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a choice of a person' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF (subject ~ CASE WHEN about = 'profile' THEN '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' ELSE '^[A-Za-z0-9_-]{8,64}$' END
      AND length(coalesce(actor, '')) <= 64 AND octet_length(said::text) <= 2048
      AND at BETWEEN (clock_timestamp() AT TIME ZONE 'UTC') - interval '5 minutes' AND (clock_timestamp() AT TIME ZONE 'UTC') + interval '5 minutes') IS NOT TRUE THEN
    RAISE EXCEPTION 'not a line of this log' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  IF (hash ~ '^[0-9a-f]{64}$') IS NOT TRUE THEN
    RAISE EXCEPTION 'not a hash' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtext('compliance_audit'));
  IF prev IS DISTINCT FROM (SELECT a."rowHash"::text FROM public.compliance_audit a ORDER BY a.id DESC LIMIT 1) THEN
    RAISE EXCEPTION 'the log has moved on' USING ERRCODE = 'serialization_failure';
  END IF;
  INSERT INTO public.compliance_audit ("occurredAt", "actorType", "actorId", action, "subjectType", "subjectId", detail, "prevHash", "rowHash")
  VALUES (at, 'user', actor, act, about, subject, said, prev, hash);
END $$;

-- The language a notice is written in for its reader (eno-trust: dispute.rs; eno-messages: messages.rs).
CREATE OR REPLACE FUNCTION public.language_of(who uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p.locale FROM public."Profile" p WHERE p.id = who
$$;

-- What a person is called in the notice of another (eno-messages: messages.rs). An address comes back only where there is no name, and is masked
-- by the caller.
CREATE OR REPLACE FUNCTION public.called_in_a_notice(who uuid) RETURNS TABLE (name text, email text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."displayName", CASE WHEN coalesce(p."displayName", '') = '' THEN p.email END FROM public."Profile" p WHERE p.id = who
$$;

-- Whether this person may report (eno-chat: report.rs).
CREATE OR REPLACE FUNCTION public.own_reporting(who uuid) RETURNS TABLE ("falseReportStrikes" integer, "reportCooldownUntil" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."falseReportStrikes", p."reportCooldownUntil" FROM public."Profile" p WHERE p.id = who
$$;

-- Which of two people has blocked the other (eno-trust: user_blocks.rs).
CREATE OR REPLACE FUNCTION public.blocked_between(one uuid, other uuid) RETURNS SETOF uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT b."blockerProfileId" FROM public."ForumUserBlock" b
   WHERE (b."blockerProfileId" = one AND b."blockedProfileId" = other) OR (b."blockerProfileId" = other AND b."blockedProfileId" = one)
$$;

-- Whether a person has one of these addresses, whatever its case and the white space around it, as JavaScript knows it (eno-core:
-- review_seat_listings.rs).
CREATE OR REPLACE FUNCTION public.has_one_of_the_addresses(who uuid, addresses text[]) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."Profile" p WHERE p.id = who AND lower(btrim(p.email,
    E'\t\n\u000B\f\r \u00A0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200A\u2028\u2029\u202F\u205F\u3000\uFEFF')) = ANY (addresses))
$$;

-- What a message without a card does to its thread (eno-messages: messages.rs): its time, the beginning of it as the line in the inbox (140
-- UTF-16 units, as JavaScript counts them), and one more unread for the other side. Only a message this transaction has written. The greeting of
-- a partner leaves time and line. One person on both sides has nothing unread. Whether there was such a message.
DROP FUNCTION IF EXISTS public.touch_thread(text, timestamp, text, integer, integer, uuid);
CREATE OR REPLACE FUNCTION public.touch_thread(message text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  UPDATE public."Conversation" c
     SET "lastMessageAt" = CASE WHEN m.kind = 'partner_welcome' THEN c."lastMessageAt" ELSE m."createdAt" END,
         "lastMessageText" = CASE WHEN m.kind = 'partner_welcome' THEN c."lastMessageText" ELSE (
           SELECT coalesce(string_agg(cut.one, '' ORDER BY cut.place), '') FROM (
             SELECT u.one, u.place, sum(CASE WHEN ascii(u.one) > 65535 THEN 2 ELSE 1 END) OVER (ORDER BY u.place) AS units
               FROM string_to_table(left(m.body, 140), NULL) WITH ORDINALITY AS u(one, place)) cut
            WHERE cut.units <= 140) END,
         "buyerUnread" = c."buyerUnread" + CASE WHEN m."senderProfileId" = c."buyerProfileId" THEN 0 ELSE 1 END,
         "sellerUnread" = c."sellerUnread"
           + CASE WHEN m."senderProfileId" = c."buyerProfileId" AND c."sellerProfileId" IS DISTINCT FROM m."senderProfileId" THEN 1 ELSE 0 END
    FROM public."Message" m
   WHERE m.id = message AND m."metaJson" IS NULL AND m.xmin = pg_current_xact_id()::xid AND c.id = m."conversationId";
  RETURN FOUND;
END $$;

-- The reports of a person about the same thing (eno-chat: report.rs), as the unique indexes on open reports have it (scripts/unique-constraints.mjs):
-- the chat; or the listing; or the shop itself, by its account or, without one, by its own id. The open one first, then the newest that were settled
-- in one of these ways. Nothing of what was said.
CREATE OR REPLACE FUNCTION public.own_reports_about(who uuid, chat text, listing text, person uuid, shop text, settled text[])
RETURNS TABLE (id text, status text, "resolvedAt" timestamp(3), "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, r.status, r."resolvedAt", r."createdAt" FROM public."Report" r
   WHERE r."reporterProfileId" = who AND r."conversationId" IS NOT DISTINCT FROM chat
     AND (chat IS NOT NULL OR (r."listingId" IS NOT DISTINCT FROM listing
     AND (listing IS NOT NULL OR (r."targetProfileId" IS NOT DISTINCT FROM person
     AND (person IS NOT NULL OR r."targetSellerId" = shop)))))
     AND (r.status = 'open' OR r.status = ANY (settled))
   ORDER BY r.status = 'open' DESC, CASE WHEN r.status = 'open' THEN r.id END, r."createdAt" DESC, r.id DESC LIMIT 10
$$;

-- The same for a report about a review or a help text, which is named by the start of the case's first system row (eno-messages: reported_content.rs).
CREATE OR REPLACE FUNCTION public.own_reports_about_words(who uuid, token text, settled text[])
RETURNS TABLE (id text, status text, "resolvedAt" timestamp(3), "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.id, r.status, r."resolvedAt", r."createdAt" FROM public."Report" r
   WHERE r."reporterProfileId" = who AND (r.status = 'open' OR r.status = ANY (settled))
     AND EXISTS (SELECT 1 FROM public."DisputeMessage" m WHERE m."reportId" = r.id AND m."senderRole" = 'system' AND starts_with(m.body, token))
   ORDER BY r.status = 'open' DESC, CASE WHEN r.status = 'open' THEN r."createdAt" END, CASE WHEN r.status = 'open' THEN r.id END,
     r."createdAt" DESC, r.id DESC LIMIT 10
$$;

CREATE OR REPLACE FUNCTION public.open_reports_on(listing text) RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT count(*) FROM public."Report" r WHERE r."listingId" = listing AND r.status = 'open'
$$;

-- A public text that can be reported, and whose it is. A help text only while it is shown, and a post only of a member.
CREATE OR REPLACE FUNCTION public.reportable_review(which text) RETURNS TABLE (rating integer, text text, author text, "authorProfileId" uuid, shop text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r.rating, r.text, r.author, r."authorProfileId", s.name
    FROM public."Review" r JOIN public."Seller" s ON s.id = r."sellerId" WHERE r.id = which
$$;

CREATE OR REPLACE FUNCTION public.reportable_help_text(which text, is_post boolean)
RETURNS TABLE (title text, body text, "authorName" text, "authorProfileId" uuid, "displayName" text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p.title, c.body, c."authorName", c."authorProfileId", a."displayName"
    FROM public."ForumComment" c JOIN public."ForumPost" p ON p.id = c."postId" LEFT JOIN public."Profile" a ON a.id = c."authorProfileId"
   WHERE NOT is_post AND c.id = which AND c.status = 'published'
  UNION ALL
  SELECT p.title, p.body, p."authorName", p."authorProfileId", a."displayName"
    FROM public."ForumPost" p LEFT JOIN public."Profile" a ON a.id = p."authorProfileId"
   WHERE is_post AND p.id = which AND p.status IN ('published', 'locked') AND NOT p.official
$$;

-- The case somebody appeals against (eno-chat: report_appeal.rs): its two sides and where it stands.
CREATE OR REPLACE FUNCTION public.report_to_appeal(which text)
RETURNS TABLE ("targetProfileId" uuid, "reporterProfileId" uuid, status text, "appealedAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT r."targetProfileId", r."reporterProfileId", r.status, r."appealedAt" FROM public."Report" r WHERE r.id = which
$$;

-- An appeal opens a decided case again (eno-chat: report_appeal.rs), and only for the side that was reported. The window for the evidence is the
-- one of src/lib/dispute.ts, 72 hours from now. Whether there was such a case.
DROP FUNCTION IF EXISTS public.appeal_report(text, uuid, text, text, timestamp, timestamp);
CREATE OR REPLACE FUNCTION public.appeal_report(which text, who uuid, note text, images text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  at timestamp(3) := clock_timestamp() AT TIME ZONE 'UTC';
BEGIN
  UPDATE public."Report" r
     SET status = 'open', "appealNote" = note, "appealImages" = images, "appealedAt" = at, "resolvedBy" = NULL, "resolvedAt" = NULL,
         "decisionNote" = NULL, "evidenceUntil" = at + interval '72 hours', "lastMessageAt" = at
   WHERE r.id = which AND r."targetProfileId" = who AND r.status <> 'open';
  RETURN FOUND;
END $$;

-- The newest message of a thread that is still shown, for somebody who has written in it (eno-chat: conversations_id_messages_mid.rs): its id and
-- as much of it as the inbox shows.
CREATE OR REPLACE FUNCTION public.newest_shown(who uuid, thread text) RETURNS TABLE (id text, line text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT m.id, left(m.body, 140) FROM public."Message" m
   WHERE m."conversationId" = thread AND m."deletedAt" IS NULL
     AND EXISTS (SELECT 1 FROM public."Message" own WHERE own."conversationId" = thread AND own."senderProfileId" = who)
   ORDER BY m."createdAt" DESC, m.id DESC LIMIT 1
$$;

REVOKE ALL ON FUNCTION public.own_price_alerts(text), public.audit_chain_head(),
  public.audit_append_choice(timestamp, text, text, text, text, jsonb, text, text), public.language_of(uuid), public.called_in_a_notice(uuid),
  public.own_reporting(uuid), public.blocked_between(uuid, uuid), public.has_one_of_the_addresses(uuid, text[]), public.touch_thread(text),
  public.own_reports_about(uuid, text, text, uuid, text, text[]), public.own_reports_about_words(uuid, text, text[]), public.open_reports_on(text),
  public.reportable_review(text), public.reportable_help_text(text, boolean), public.report_to_appeal(text),
  public.appeal_report(text, uuid, text, text), public.newest_shown(uuid, text)
  FROM PUBLIC, anon, authenticated, service_role;
