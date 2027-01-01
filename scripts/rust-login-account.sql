-- What the login of the Rust service (scripts/db-gate/grants.toml) needs for the copy a person takes of their data (GET /api/account/export) and may not
-- read itself: the schema `auth` and the record of sign-ins. role.mjs lets the login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-account.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know them. They only read. Each answers for a person and a session of that person which the auth server still has. Without
-- one it is an error and never an empty answer: the copy would say that there is nothing.

-- Fails here, and not at the first visitor, where the owner of these functions may not read what they read.
SELECT id, user_id FROM auth.sessions LIMIT 0;
SELECT provider, created_at, last_sign_in_at, identity_data FROM auth.identities LIMIT 0;
SELECT id, payload, created_at FROM auth.audit_log_entries LIMIT 0;

-- src/app/api/account/export/route.ts, `signInMethods`.
CREATE OR REPLACE FUNCTION public.own_sign_in_methods(who uuid, session uuid)
RETURNS TABLE (provider text, "linkedAt" timestamptz, "lastSignInAt" timestamptz, shared jsonb)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who) THEN
    RAISE EXCEPTION 'no such session' USING ERRCODE = 'insufficient_privilege';
  END IF;
  RETURN QUERY SELECT i.provider::text, i.created_at, i.last_sign_in_at, i.identity_data
    FROM auth.identities i WHERE i.user_id = who ORDER BY i.created_at, i.provider;
END $$;

-- src/lib/sign-in-record.ts signInExportOf: its two reads.
CREATE OR REPLACE FUNCTION public.own_sign_ins(who uuid, session uuid)
RETURNS TABLE (signed_in_at timestamptz, first_seen_at timestamptz, ip text, signed_out_at timestamptz, sign_out_ip text, ended_seen_at timestamptz)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who) THEN
    RAISE EXCEPTION 'no such session' USING ERRCODE = 'insufficient_privilege';
  END IF;
  RETURN QUERY SELECT r.signed_in_at, r.first_seen_at, host(r.first_seen_ip), r.signed_out_at, host(r.sign_out_ip), r.ended_seen_at
    FROM public.sign_in_record r WHERE r.profile_id = who ORDER BY r.signed_in_at, r.session_id;
END $$;

CREATE OR REPLACE FUNCTION public.own_sign_in_log(who uuid, session uuid) RETURNS TABLE (action text, at timestamptz)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = session AND s.user_id = who) THEN
    RAISE EXCEPTION 'no such session' USING ERRCODE = 'insufficient_privilege';
  END IF;
  RETURN QUERY SELECT l.payload->>'action', l.created_at FROM auth.audit_log_entries l
    WHERE l.payload->>'actor_id' = who::text AND l.payload->>'action' IN ('login', 'logout', 'user_signedup') ORDER BY l.created_at, l.id;
END $$;

REVOKE ALL ON FUNCTION public.own_sign_in_methods(uuid, uuid), public.own_sign_ins(uuid, uuid), public.own_sign_in_log(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role;
