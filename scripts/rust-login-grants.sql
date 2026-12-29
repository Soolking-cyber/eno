-- What the login of the Rust service (scripts/db-gate/grants.toml) may do to a sign-in grant: a row of "ApiKey" whose prefix begins with `oag_`, made
-- when a person connects an app or an agent. The login has no right on that table. One function for each step; a grant lives from `grant_redeem` on, is
-- found by the id in what the caller showed and changes only for the hash of what they showed. No answer holds a hash, and none of these touches the
-- key of a shop's program. role.mjs lets the login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-grants.sql     as postgres, before `role.mjs --apply`
--
-- After scripts/rust-login-partner-keys.sql, whose `api_key_used` the token endpoint calls too. Idempotent as long as no answer changes its columns.
-- Prisma does not know them. The rules are those of src/lib/api/oauth-grant.ts and agent-auth.ts: `revokedAt` at the epoch is a grant nobody has
-- redeemed, `oag_9da3acdf4e` begins the prefix of an agent's grant, and a grant ends 180 days after it was made.

-- Whether this person may have a connection to this shop, or without a shop at all. For the functions below, not for the login.
CREATE OR REPLACE FUNCTION public.grant_may_act(person uuid, shop text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."Profile" p WHERE p.id = person AND p."enforcementState" NOT IN ('held', 'suspended')
    AND (shop IS NULL OR (p."accountType" = 'business' AND EXISTS (SELECT 1 FROM public."Seller" s WHERE s.id = shop AND s."ownerId" = person))))
$$;

-- What decides whether a person can connect their shop, and which it is.
CREATE OR REPLACE FUNCTION public.shop_to_connect(person uuid) RETURNS TABLE ("accountType" text, "enforcementState" text, id text, name text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."accountType", p."enforcementState", s.id, s.name
    FROM public."Profile" p LEFT JOIN public."Seller" s ON s."ownerId" = p.id WHERE p.id = person
$$;

-- The scopes of the living grants one app holds of one person. `app`: the first 14 characters of the prefix, which stand for the app.
CREATE OR REPLACE FUNCTION public.scopes_granted(person uuid, app text) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT k.scopes FROM public."ApiKey" k
   WHERE k."profileId" = person AND k."revokedAt" IS NULL AND app ~ '^oag_[0-9a-f]{10}$' AND starts_with(k.prefix, app)
     AND k."createdAt" > (now() AT TIME ZONE 'UTC') - interval '180 days'
$$;

-- Allow: a grant that nobody can use yet, with the hash of nothing anybody has. False when the person may not connect this shop. Clears away the ones
-- of the same kind that were never redeemed: of an app after 10 minutes, of an agent after 40. A failure of that is
-- a warning in the log and stops nobody.
CREATE OR REPLACE FUNCTION public.grant_begin(grant_id text, person uuid, shop text, called text, new_prefix text, granted text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  utc timestamp := now() AT TIME ZONE 'UTC';
  agent boolean := starts_with(new_prefix, 'oag_9da3acdf4e');
BEGIN
  IF new_prefix !~ '^oag_[0-9a-f]{22}$' OR granted !~ '^([a-z]+:(read|write)( [a-z]+:(read|write))*)?$' OR (agent AND shop IS NULL) THEN
    RAISE EXCEPTION 'not a sign-in grant';
  END IF;
  BEGIN
    DELETE FROM public."ApiKey" WHERE id IN (
      SELECT k.id FROM public."ApiKey" k
       WHERE k."revokedAt" = timestamp 'epoch' AND k."lastUsedAt" IS NULL AND starts_with(k.prefix, 'oag_')
         AND CASE WHEN agent THEN starts_with(k.prefix, left(new_prefix, 18)) AND k."createdAt" < utc - interval '40 minutes'
                  ELSE NOT starts_with(k.prefix, 'oag_9da3acdf4e') AND k."createdAt" < utc - interval '10 minutes' END
       FOR UPDATE SKIP LOCKED);
  EXCEPTION WHEN OTHERS THEN
    RAISE WARNING 'grants nobody redeemed were not cleared away: %', SQLSTATE;
  END;
  IF NOT public.grant_may_act(person, shop) THEN
    RETURN false;
  END IF;
  INSERT INTO public."ApiKey" (id, "sellerId", "profileId", name, prefix, "hashedKey", scopes, "revokedAt", "createdAt")
    VALUES (grant_id, shop, person, called, new_prefix, encode(sha256(convert_to('eno-pending:' || gen_random_uuid() || gen_random_uuid(), 'UTF8')), 'hex'),
      granted, timestamp 'epoch', utc);
  RETURN true;
END
$$;

-- The grant comes to life, once: `fresh` is the hash of what the app or the agent holds from now on. `family`: `oag_` for an app, the first 18
-- characters for an agent of this site. `outcome`: ok, missing, shop or person (may no longer connect; nothing changes), used (a second time: then it
-- ends). Of one app the three newest grants for this person and shop stay.
CREATE OR REPLACE FUNCTION public.grant_redeem(grant_id text, fresh text, family text, OUT outcome text, OUT "sellerId" text, OUT "profileId" uuid,
  OUT scopes text, OUT "createdAt" timestamp(3))
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  k public."ApiKey";
  utc timestamp := now() AT TIME ZONE 'UTC';
  agent boolean := family <> 'oag_';
BEGIN
  IF fresh !~ '^[0-9a-f]{64}$' OR family !~ '^oag_(9da3acdf4e[0-9a-f]{4})?$' THEN
    RAISE EXCEPTION 'not a sign-in grant';
  END IF;
  SELECT * INTO k FROM public."ApiKey" g WHERE g.id = grant_id AND starts_with(g.prefix, family) FOR UPDATE;
  IF NOT FOUND OR (NOT agent AND starts_with(k.prefix, 'oag_9da3acdf4e')) THEN
    outcome := 'missing';
    RETURN;
  END IF;
  IF (agent AND k."sellerId" IS NULL) OR NOT public.grant_may_act(k."profileId", k."sellerId") THEN
    outcome := CASE WHEN k."sellerId" IS NULL THEN 'person' ELSE 'shop' END;
    RETURN;
  END IF;
  IF k."lastUsedAt" IS NOT NULL OR k."revokedAt" IS DISTINCT FROM timestamp 'epoch' THEN
    UPDATE public."ApiKey" g SET "revokedAt" = utc WHERE g.id = grant_id AND g."revokedAt" IS NULL;
    outcome := 'used';
    RETURN;
  END IF;
  UPDATE public."ApiKey" g SET "revokedAt" = NULL, "lastUsedAt" = utc, "hashedKey" = fresh WHERE g.id = grant_id;
  -- Its name in the settings, and the older ones: what fails here is a warning in the log, and the grant lives.
  BEGIN
    UPDATE public."ApiKey" g SET name = CASE WHEN agent THEN 'AI agent (connected ' || to_char(utc, 'YYYY-MM-DD') || ')'
        ELSE regexp_replace(g.name, ' \(sign-in pending\)', ' (signed in ' || to_char(utc, 'YYYY-MM-DD') || ')') END
      WHERE g.id = grant_id;
  EXCEPTION WHEN OTHERS THEN
    RAISE WARNING 'a grant was not renamed: %', SQLSTATE;
  END;
  IF NOT agent THEN
    BEGIN
      UPDATE public."ApiKey" g SET "revokedAt" = utc WHERE g."revokedAt" IS NULL AND g.id IN (
        SELECT o.id FROM public."ApiKey" o
         WHERE o."profileId" = k."profileId" AND o."sellerId" IS NOT DISTINCT FROM k."sellerId" AND o."revokedAt" IS NULL
           AND starts_with(o.prefix, left(k.prefix, 14))
         ORDER BY o."createdAt" DESC, o.id DESC OFFSET 3);
    EXCEPTION WHEN OTHERS THEN
      RAISE WARNING 'older grants were not ended: %', SQLSTATE;
    END;
  END IF;
  outcome := 'ok';
  "sellerId" := k."sellerId";
  "profileId" := k."profileId";
  scopes := k.scopes;
  "createdAt" := k."createdAt";
END
$$;

-- Ends a living grant of an app: its code came a second time, too late to be redeemed.
CREATE OR REPLACE FUNCTION public.grant_end(grant_id text) RETURNS void
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  UPDATE public."ApiKey" SET "revokedAt" = now() AT TIME ZONE 'UTC'
   WHERE id = grant_id AND "revokedAt" IS NULL AND starts_with(prefix, 'oag_') AND NOT starts_with(prefix, 'oag_9da3acdf4e')
$$;

-- Whether this grant once had the token of this hash and replaced it. For the functions below, not for the login.
CREATE OR REPLACE FUNCTION public.grant_replaced(grant_id text, shown text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public.kv_store
    WHERE key = 'oauth:rt-prev:' || shown AND (expires_at IS NULL OR expires_at > clock_timestamp()) AND value ->> 'keyId' = grant_id)
$$;

-- A refresh token for the next one. `shown` and `fresh` are hashes, `app` as above, `asked` the scopes the app wants now. `outcome`: ok; revoked,
-- invalid, client (another app's) and scope change nothing; expired, shop and person end the grant, and so does replayed, a token that was
-- replaced before. The memory of the old token is written in the same step: whoever comes with it meanwhile waits for the row and then finds it.
CREATE OR REPLACE FUNCTION public.grant_renew(grant_id text, shown text, fresh text, app text, asked text[], OUT outcome text, OUT "sellerId" text,
  OUT "profileId" uuid, OUT scopes text)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  k public."ApiKey";
  utc timestamp := now() AT TIME ZONE 'UTC';
BEGIN
  IF fresh !~ '^[0-9a-f]{64}$' OR app !~ '^oag_[0-9a-f]{10}$' THEN
    RAISE EXCEPTION 'not a sign-in grant';
  END IF;
  SELECT * INTO k FROM public."ApiKey" g WHERE g.id = grant_id AND starts_with(g.prefix, 'oag_') AND g."revokedAt" IS NULL FOR UPDATE;
  IF NOT FOUND THEN
    outcome := 'revoked';
  ELSIF starts_with(k.prefix, 'oag_9da3acdf4e') THEN
    outcome := 'invalid';
  ELSIF NOT starts_with(k.prefix, app) THEN
    outcome := 'client';
  ELSIF k."createdAt" < utc - interval '180 days' THEN
    outcome := 'expired';
  ELSIF NOT public.grant_may_act(k."profileId", k."sellerId") THEN
    outcome := CASE WHEN k."sellerId" IS NULL THEN 'person' ELSE 'shop' END;
  ELSIF NOT asked <@ regexp_split_to_array(btrim(k.scopes, E' \t\n\r'), '\s+') THEN
    outcome := 'scope';
  ELSIF k."hashedKey" = shown THEN
    UPDATE public."ApiKey" g SET "hashedKey" = fresh, "lastUsedAt" = utc WHERE g.id = grant_id;
    PERFORM public.kv_set('oauth:rt-prev:' || shown, jsonb_build_object('keyId', grant_id, 'at', floor(extract(epoch FROM now()))::bigint), 15552000, false);
    outcome := 'ok';
    "sellerId" := k."sellerId";
    "profileId" := k."profileId";
    scopes := k.scopes;
  ELSIF public.grant_replaced(grant_id, shown) THEN
    outcome := 'replayed';
  ELSE
    outcome := 'invalid';
  END IF;
  IF outcome IN ('expired', 'shop', 'person', 'replayed') THEN
    UPDATE public."ApiKey" g SET "revokedAt" = utc WHERE g.id = grant_id;
  END IF;
END
$$;

-- An app signs out with its refresh token, or with one that a refresh replaced meanwhile. revoked, unknown or client.
CREATE OR REPLACE FUNCTION public.grant_sign_out(grant_id text, shown text, app text) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  k public."ApiKey";
BEGIN
  SELECT * INTO k FROM public."ApiKey" g WHERE g.id = grant_id AND starts_with(g.prefix, 'oag_') AND g."revokedAt" IS NULL FOR UPDATE;
  IF NOT FOUND OR starts_with(k.prefix, 'oag_9da3acdf4e') OR (k."hashedKey" <> shown AND NOT public.grant_replaced(grant_id, shown)) THEN
    RETURN 'unknown';
  ELSIF app !~ '^oag_[0-9a-f]{10}$' OR NOT starts_with(k.prefix, app) THEN
    RETURN 'client';
  END IF;
  UPDATE public."ApiKey" g SET "revokedAt" = now() AT TIME ZONE 'UTC' WHERE g.id = grant_id;
  RETURN 'revoked';
END
$$;

-- An agent shows its assertion for an access token. `outcome`: ok, invalid, scope; expired and shop end the grant.
CREATE OR REPLACE FUNCTION public.agent_grant_shown(grant_id text, shown text, family text, asked text[], OUT outcome text, OUT "sellerId" text,
  OUT "profileId" uuid, OUT scopes text)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  k public."ApiKey";
  utc timestamp := now() AT TIME ZONE 'UTC';
BEGIN
  SELECT * INTO k FROM public."ApiKey" g
   WHERE g.id = grant_id AND g."hashedKey" = shown AND family ~ '^oag_9da3acdf4e[0-9a-f]{4}$' AND starts_with(g.prefix, family) AND g."revokedAt" IS NULL
   FOR UPDATE;
  IF NOT FOUND THEN
    outcome := 'invalid';
  ELSIF k."createdAt" < utc - interval '180 days' THEN
    outcome := 'expired';
  ELSIF k."sellerId" IS NULL OR NOT public.grant_may_act(k."profileId", k."sellerId") THEN
    outcome := 'shop';
  ELSIF NOT asked <@ regexp_split_to_array(btrim(k.scopes, E' \t\n\r'), '\s+') THEN
    outcome := 'scope';
  ELSE
    BEGIN
      UPDATE public."ApiKey" g SET "lastUsedAt" = utc WHERE g.id = grant_id;
    EXCEPTION WHEN OTHERS THEN
      RAISE WARNING 'the last use of a grant was not noted: %', SQLSTATE;
    END;
    outcome := 'ok';
    "sellerId" := k."sellerId";
    "profileId" := k."profileId";
    scopes := k.scopes;
  END IF;
  IF outcome IN ('expired', 'shop') THEN
    UPDATE public."ApiKey" g SET "revokedAt" = utc WHERE g.id = grant_id;
  END IF;
END
$$;

-- An agent's grant whose registration was answered by another press at the same moment. Only one that nobody has redeemed.
CREATE OR REPLACE FUNCTION public.agent_grant_drop(grant_id text) RETURNS void
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  DELETE FROM public."ApiKey"
   WHERE id = grant_id AND starts_with(prefix, 'oag_9da3acdf4e') AND "revokedAt" = timestamp 'epoch' AND "lastUsedAt" IS NULL
$$;

-- The line in the bell of the person who allowed an agent just now, in fixed words: the bell translates them by their exact text.
CREATE OR REPLACE FUNCTION public.agent_allowed_notice(notice_id text, grant_id text) RETURNS void
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  INSERT INTO public."Notification" (id, "recipientId", type, title, body, url, "actorName", read, "createdAt")
    SELECT notice_id, k."profileId", 'system', 'An AI agent was allowed to connect to your shop',
           'If this was not you, disconnect it now in Dashboard › Developers.', '/dashboard/dev', 'eno.vn', false, now() AT TIME ZONE 'UTC'
      FROM public."ApiKey" k
     WHERE k.id = grant_id AND starts_with(k.prefix, 'oag_9da3acdf4e') AND k."createdAt" > (now() AT TIME ZONE 'UTC') - interval '5 minutes'
$$;

-- The key of a shop's program, traded for a token: as `api_key_caller`, with its prefix, which is the client id. Never a sign-in grant.
CREATE OR REPLACE FUNCTION public.api_key_credentials(hash text) RETURNS TABLE (id text, "sellerId" text, "profileId" uuid, scopes text, prefix text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT k.id, k."sellerId", k."profileId", k.scopes, k.prefix FROM public."ApiKey" k
   WHERE k."hashedKey" = hash AND k."revokedAt" IS NULL AND k."sellerId" IS NOT NULL AND NOT starts_with(k.prefix, 'oag_')
$$;

REVOKE ALL ON FUNCTION public.grant_may_act(uuid, text), public.shop_to_connect(uuid), public.scopes_granted(uuid, text),
  public.grant_begin(text, uuid, text, text, text, text), public.grant_redeem(text, text, text), public.grant_end(text),
  public.grant_replaced(text, text), public.grant_renew(text, text, text, text, text[]), public.grant_sign_out(text, text, text),
  public.agent_grant_shown(text, text, text, text[]), public.agent_grant_drop(text), public.agent_allowed_notice(text, text),
  public.api_key_credentials(text)
  FROM PUBLIC, anon, authenticated, service_role;
