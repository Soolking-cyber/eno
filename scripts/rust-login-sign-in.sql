-- What the login of the Rust service (scripts/db-gate/grants.toml) needs to sign somebody in and out: it has no right on `sign_in_record`, on the
-- schema `auth`, or on the address and the number of a profile. role.mjs lets the login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-sign-in.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent. Prisma does not know them. The rows are those of src/lib/sign-in-record.ts.

-- Fails here, and not at the first visitor, where the owner of these functions may not read the sessions.
SELECT id, created_at FROM auth.sessions LIMIT 0;

-- The first request of a session. The auth server's own time of the sign-in where it still has the session, the token's otherwise.
CREATE OR REPLACE FUNCTION public.note_sign_in(session uuid, who uuid, token_time timestamptz, address inet) RETURNS void
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  INSERT INTO public.sign_in_record (session_id, profile_id, signed_in_at, first_seen_ip)
    VALUES (session, who, coalesce((SELECT s.created_at FROM auth.sessions s WHERE s.id = session), token_time), address)
    ON CONFLICT (session_id) DO NOTHING
$$;

-- The row of the sign-in may not be there yet. The latest sign-out stands: after one that failed the person is still signed in. Never a row of
-- somebody else.
CREATE OR REPLACE FUNCTION public.note_sign_out(session uuid, who uuid, token_time timestamptz, address inet) RETURNS void
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  INSERT INTO public.sign_in_record AS r (session_id, profile_id, signed_in_at, first_seen_ip, signed_out_at, sign_out_ip)
    VALUES (session, who, coalesce((SELECT s.created_at FROM auth.sessions s WHERE s.id = session), token_time), address, now(), address)
    ON CONFLICT (session_id) DO UPDATE SET signed_out_at = now(), sign_out_ip = EXCLUDED.sign_out_ip
      WHERE r.profile_id = EXCLUDED.profile_id
$$;

-- Whether the account with this address, or with this number, belongs to an official partner: the accounts that may sign in with a password.
-- One of the two is given. Yes or no, and never whose it is.
CREATE OR REPLACE FUNCTION public.is_partner_account(address text, number text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."Profile" p JOIN public."Seller" s ON s."ownerId" = p.id
                  WHERE (p.email = address OR p.phone = number) AND s."officialPartner")
$$;

REVOKE ALL ON FUNCTION public.note_sign_in(uuid, uuid, timestamptz, inet), public.note_sign_out(uuid, uuid, timestamptz, inet),
  public.is_partner_account(text, text)
  FROM PUBLIC, anon, authenticated, service_role;
