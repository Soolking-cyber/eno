-- What the Rust service may ask of GoTrue's tables for Connect Facebook. Its login has no right on schema `auth` and no BYPASSRLS: read
-- directly, somebody connected would look not connected, without an error. So each question is one function that runs as `postgres`, as the
-- TypeScript app does today. A person runs this file as `postgres`, after infra/vn-node/apply-facebook-connect.sh; the grants to
-- `eno_rust` are lines of `scripts/db-gate/grants.toml`.

-- All or nothing: a new function in `public` is open to `anon` until the last statement.
BEGIN;

-- What the row in the settings needs. No row: no such account.
CREATE OR REPLACE FUNCTION public.facebook_connect_state(person uuid)
  RETURNS TABLE (connected boolean, made_by_connect boolean, email text)
  LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
BEGIN
  -- Rows that are hidden from the owner of this function are an error, never a `no`.
  IF row_security_active('auth.users'::regclass) OR row_security_active('auth.identities'::regclass)
    OR row_security_active('auth.eno_facebook_connected'::regclass) THEN
    RAISE insufficient_privilege USING MESSAGE = 'row security hides schema auth';
  END IF;
  RETURN QUERY SELECT EXISTS (SELECT 1 FROM auth.identities i WHERE i.user_id = u.id AND lower(i.provider) = 'facebook'),
                      EXISTS (SELECT 1 FROM auth.eno_facebook_connected c WHERE c.user_id = u.id),
                      u.email::text
               FROM auth.users u WHERE u.id = person;
END
$fn$;

-- The Facebook id this account has connected, or NULL.
CREATE OR REPLACE FUNCTION public.facebook_connect_id(person uuid) RETURNS text
  LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
BEGIN
  IF row_security_active('auth.identities'::regclass) THEN
    RAISE insufficient_privilege USING MESSAGE = 'row security hides schema auth';
  END IF;
  RETURN (SELECT i.provider_id FROM auth.identities i
          WHERE i.user_id = person AND lower(i.provider) = 'facebook' ORDER BY i.id LIMIT 1);
END
$fn$;

-- The two functions of apply-facebook-connect.sh, which decide everything themselves.
CREATE OR REPLACE FUNCTION public.facebook_connect_add(person uuid, facebook text, identity jsonb) RETURNS text
  LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = '' AS $fn$ SELECT auth.eno_connect_facebook(person, facebook, identity) $fn$;
CREATE OR REPLACE FUNCTION public.facebook_connect_remove(person uuid, keep_session uuid) RETURNS text
  LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = '' AS $fn$ SELECT auth.eno_disconnect_facebook(person, keep_session) $fn$;

REVOKE ALL ON FUNCTION public.facebook_connect_state(uuid), public.facebook_connect_id(uuid),
  public.facebook_connect_add(uuid, text, jsonb), public.facebook_connect_remove(uuid, uuid) FROM PUBLIC, anon, authenticated, service_role;

COMMIT;
