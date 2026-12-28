-- Turns an empty copy of the site's tables into the test database of `apple_siwa`. Only for a throwaway database.
-- GoTrue's tables as it leaves them: row security on, no policy.
CREATE TABLE IF NOT EXISTS auth.flow_state (id uuid PRIMARY KEY DEFAULT gen_random_uuid(), auth_code text NOT NULL, provider_type text, user_id uuid)
-- next
ALTER TABLE auth.flow_state ENABLE ROW LEVEL SECURITY
-- next
ALTER TABLE auth.identities ENABLE ROW LEVEL SECURITY
-- next
ALTER TABLE auth.users ENABLE ROW LEVEL SECURITY
-- next
-- A profile or an identity without a login is a case too.
DO $do$ DECLARE c record; BEGIN
  FOR c IN SELECT conrelid::regclass AS t, conname FROM pg_constraint WHERE contype = 'f' AND confrelid = 'auth.users'::regclass LOOP
    EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', c.t, c.conname);
  END LOOP;
END $do$
-- next
CREATE TABLE IF NOT EXISTS public.siwa_marker (n int NOT NULL)
-- next
-- The database switches row security on for every new table.
ALTER TABLE public.siwa_marker DISABLE ROW LEVEL SECURITY
-- next
-- As Supabase sets it: a new function in `public` may be called by all three.
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT EXECUTE ON FUNCTIONS TO anon, authenticated, service_role
-- next
-- An UPDATE of this one account's rows fails.
CREATE OR REPLACE FUNCTION public.siwa_refuse() RETURNS trigger LANGUAGE plpgsql AS $fn$ BEGIN RAISE EXCEPTION 'refused'; END $fn$
-- next
CREATE OR REPLACE TRIGGER siwa_refuse BEFORE UPDATE ON public.apple_siwa_token
  FOR EACH ROW WHEN (OLD.user_id = '00000000-0000-4000-8000-0000000000ff'::uuid) EXECUTE FUNCTION public.siwa_refuse()
-- next
-- The service's login: no BYPASSRLS, nothing on schema `auth`, and the grants and policies `role.mjs` makes from the lines this unit asks for.
DO $do$ BEGIN
  IF to_regrole('eno_rust_siwa_test') IS NULL THEN CREATE ROLE eno_rust_siwa_test LOGIN NOSUPERUSER NOBYPASSRLS; END IF;
END $do$
-- next
GRANT USAGE ON SCHEMA public TO eno_rust_siwa_test
-- next
GRANT SELECT (user_id, client_id, apple_sub, token_enc, updated_at, queued_at, next_attempt_at, attempts, last_error),
  INSERT (user_id, client_id, apple_sub, token_enc),
  UPDATE (apple_sub, token_enc, updated_at, queued_at, next_attempt_at, attempts, last_error), DELETE ON public.apple_siwa_token TO eno_rust_siwa_test
-- next
GRANT SELECT (id) ON public."Profile" TO eno_rust_siwa_test
-- next
GRANT INSERT ON public.siwa_marker TO eno_rust_siwa_test
-- next
DROP POLICY IF EXISTS siwa_test ON public.apple_siwa_token
-- next
CREATE POLICY siwa_test ON public.apple_siwa_token FOR ALL TO eno_rust_siwa_test USING (true) WITH CHECK (true)
-- next
DROP POLICY IF EXISTS siwa_test ON public."Profile"
-- next
CREATE POLICY siwa_test ON public."Profile" FOR SELECT TO eno_rust_siwa_test USING (true)
