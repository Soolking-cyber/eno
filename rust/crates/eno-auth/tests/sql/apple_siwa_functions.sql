-- What the Rust service may ask of GoTrue's tables for Sign in with Apple. Its login has no right on schema `auth` and no BYPASSRLS, so
-- each question is one function that runs as `postgres`, as the TypeScript app does today. A person runs this file as `postgres`; the
-- grants to `eno_rust` are lines of `scripts/db-gate/grants.toml`.

-- All or nothing: a new function in `public` is open to `anon` until the last statement.
BEGIN;

-- Whether this login exists. `readable` is false when the table shows no row at all.
CREATE OR REPLACE FUNCTION public.apple_siwa_auth_user(person uuid, OUT readable boolean, OUT present boolean)
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
  SELECT EXISTS (SELECT 1 FROM auth.users), EXISTS (SELECT 1 FROM auth.users u WHERE u.id = person)
$fn$;

-- Whether a living account other than `person` holds this Apple ID, or `person` again with a profile.
CREATE OR REPLACE FUNCTION public.apple_siwa_identity(sub text, person uuid, OUT visible boolean, OUT held boolean)
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
  SELECT NOT row_security_active('auth.identities'::regclass),
         EXISTS (SELECT 1 FROM auth.identities i
                 WHERE i.provider_id = sub AND lower(i.provider) = 'apple'
                   AND (i.user_id <> person OR EXISTS (SELECT 1 FROM public."Profile" p WHERE p.id = i.user_id)))
$fn$;

-- Which provider a sign-in code came from. Two rows are as good as none, so no more are read.
CREATE OR REPLACE FUNCTION public.apple_siwa_code_provider(code text)
  RETURNS TABLE (provider_type text, user_id uuid)
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
  SELECT f.provider_type, f.user_id FROM auth.flow_state f WHERE f.auth_code = code LIMIT 2
$fn$;

-- Whether the three functions above can see what they read.
CREATE OR REPLACE FUNCTION public.apple_siwa_auth_tables()
  RETURNS TABLE (name text, readable boolean)
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
  SELECT t.name, has_table_privilege(c.rel, 'SELECT') AND NOT row_security_active(c.rel)
  FROM (VALUES ('flow_state'), ('identities'), ('users')) AS t(name)
  CROSS JOIN LATERAL (SELECT to_regclass('auth.' || t.name) AS rel) c
$fn$;

REVOKE ALL ON FUNCTION public.apple_siwa_auth_user(uuid), public.apple_siwa_identity(text, uuid),
  public.apple_siwa_code_provider(text), public.apple_siwa_auth_tables() FROM PUBLIC, anon, authenticated, service_role;

COMMIT;
