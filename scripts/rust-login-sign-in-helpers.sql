-- What the login of the Rust service (scripts/db-gate/grants.toml) may do to a hand-off and to a carried form: it has no right on `auth_handoff`
-- or `kv_store`. A hand-off is found by the hash of its secret alone, one function for each step, and each refuses a row that has ended. Google's
-- code leaves the table through `handoff_redeem` only, and only for the pair that the browser showed. Nothing here can put a code there: that is
-- /auth/callback, which is Next's. role.mjs lets the login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-sign-in-helpers.sql     as postgres, before `role.mjs --apply`
--
-- Idempotent as long as no answer changes its columns. Prisma does not know them. The rules are those of src/lib/auth/handoff.ts: 15 minutes for a
-- hand-off, 5 for a pair, 5 guesses.

-- An app begins. Only a row nobody has signed in for may start again. Also clears away what has ended. The address is where /auth/escape sends the
-- browser, so it is the site's own auth server and nothing else.
CREATE OR REPLACE FUNCTION public.handoff_open(nonce text, url text) RETURNS void
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  IF NOT coalesce(starts_with(url, 'https://sb.eno.vn/auth/v1/authorize?'), false) THEN
    RAISE EXCEPTION 'handoff_open: not an address of the auth server';
  END IF;
  INSERT INTO public.auth_handoff AS h (nonce_hash, auth_url, state, created_at, expires_at)
    VALUES (nonce, url, 'pending', now(), now() + interval '15 minutes')
    ON CONFLICT (nonce_hash) DO UPDATE
      SET auth_url = EXCLUDED.auth_url, code = NULL, pair_hmac = NULL, pair_expires = NULL, browser_hash = NULL, attempts = 0,
          created_at = now(), expires_at = EXCLUDED.expires_at
      WHERE h.state = 'pending';
  DELETE FROM public.auth_handoff WHERE ctid IN (SELECT ctid FROM public.auth_handoff WHERE expires_at < now() FOR UPDATE SKIP LOCKED);
END
$$;

-- Where the browser goes, while nobody has signed in.
CREATE OR REPLACE FUNCTION public.handoff_url(nonce text) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT auth_url FROM public.auth_handoff WHERE nonce_hash = nonce AND state = 'pending' AND expires_at > now()
$$;

-- How far it is, for the app that asks again and again. The code is not in it. A pair that has ended can be shown anew.
CREATE OR REPLACE FUNCTION public.handoff_state(nonce text) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT CASE WHEN state = 'awaiting_pair' AND pair_expires < now() THEN 'awaiting_consent' ELSE state END
    FROM public.auth_handoff WHERE nonce_hash = nonce AND expires_at > now()
$$;

-- The visitor said yes, in the browser that signed in: `browser` is the hash of the secret only that browser has.
CREATE OR REPLACE FUNCTION public.handoff_consent(nonce text, browser text, pair text) RETURNS boolean
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  WITH shown AS (
    UPDATE public.auth_handoff SET state = 'awaiting_pair', pair_hmac = pair, pair_expires = now() + interval '5 minutes', attempts = 0
     WHERE nonce_hash = nonce AND browser_hash = browser AND expires_at > now()
       AND (state = 'awaiting_consent' OR (state = 'awaiting_pair' AND (pair_expires IS NULL OR pair_expires < now())))
    RETURNING 1)
  SELECT count(*) > 0 FROM shown
$$;

-- The visitor said no, in that browser.
CREATE OR REPLACE FUNCTION public.handoff_void(nonce text, browser text) RETURNS void
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  UPDATE public.auth_handoff SET state = 'void', code = NULL, pair_hmac = NULL WHERE nonce_hash = nonce AND browser_hash = browser
$$;

-- The pair the visitor typed, for Google's code. `outcome`: ok, wrong, exhausted, expired or gone. The row is locked from the first look to the end,
-- so many guesses at once count one after another. The right pair gives the code again, for an answer that got lost. A pair that has ended costs no
-- guess; the last guess ends the pair and not the code.
CREATE OR REPLACE FUNCTION public.handoff_redeem(nonce text, pair text, OUT outcome text, OUT code text)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  h public.auth_handoff;
BEGIN
  SELECT * INTO h FROM public.auth_handoff r WHERE r.nonce_hash = nonce AND r.expires_at > now() FOR UPDATE;
  IF NOT FOUND OR h.state = 'void' THEN
    outcome := 'gone';
  ELSIF h.attempts >= 5 THEN
    outcome := 'exhausted';
  ELSIF h.state <> 'awaiting_pair' THEN
    outcome := 'gone';
  ELSIF h.pair_expires <= now() THEN
    outcome := 'expired';
  ELSIF coalesce(h.code, '') = '' OR coalesce(h.pair_hmac, '') = '' THEN
    UPDATE public.auth_handoff r SET attempts = r.attempts + 1 WHERE r.nonce_hash = nonce;
    outcome := 'gone';
  ELSIF h.pair_hmac = pair THEN
    UPDATE public.auth_handoff r SET attempts = 0 WHERE r.nonce_hash = nonce;
    outcome := 'ok';
    code := h.code;
  ELSIF h.attempts = 4 THEN
    UPDATE public.auth_handoff r SET attempts = 5, state = 'awaiting_consent', pair_hmac = NULL WHERE r.nonce_hash = nonce;
    outcome := 'exhausted';
  ELSE
    UPDATE public.auth_handoff r SET attempts = r.attempts + 1 WHERE r.nonce_hash = nonce;
    outcome := 'wrong';
  END IF;
END
$$;

-- The answers of a carried form are in the form: `false` takes their place until the token ends, so that nothing is written under it again. For the
-- keys of a carry alone, and never a new row.
CREATE OR REPLACE FUNCTION public.carry_drop(token_hash text) RETURNS void
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  UPDATE public.kv_store SET value = 'false'::jsonb WHERE key = 'carry:' || token_hash AND (expires_at IS NULL OR expires_at > now())
$$;

REVOKE ALL ON FUNCTION public.handoff_open(text, text), public.handoff_url(text), public.handoff_state(text), public.handoff_consent(text, text, text),
  public.handoff_void(text, text), public.handoff_redeem(text, text), public.carry_drop(text)
  FROM PUBLIC, anon, authenticated, service_role;
