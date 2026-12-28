-- Only for a throwaway database: what surrounds the functions on the server, and the service's login.
-- GoTrue's tables as it leaves them: row security on, no policy.
ALTER TABLE auth.users ENABLE ROW LEVEL SECURITY;
ALTER TABLE auth.identities ENABLE ROW LEVEL SECURITY;
-- As apply-facebook-connect.sh leaves them.
REVOKE ALL ON FUNCTION auth.eno_connect_facebook(uuid, text, jsonb), auth.eno_disconnect_facebook(uuid, uuid) FROM PUBLIC;
-- As Supabase sets it: a new function in `public` may be called by all three.
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT EXECUTE ON FUNCTIONS TO anon, authenticated, service_role;
DO $do$ BEGIN
  IF to_regrole('eno_rust_facebook_test') IS NULL THEN CREATE ROLE eno_rust_facebook_test LOGIN NOINHERIT NOSUPERUSER NOBYPASSRLS; END IF;
  -- Reads the tables, but row security hides the rows: an owner of the functions that is no use.
  IF to_regrole('eno_facebook_blind_test') IS NULL THEN CREATE ROLE eno_facebook_blind_test NOLOGIN NOBYPASSRLS; END IF;
END $do$;
GRANT USAGE ON SCHEMA public TO eno_rust_facebook_test;
GRANT USAGE ON SCHEMA auth TO eno_facebook_blind_test;
GRANT CREATE ON SCHEMA public TO eno_facebook_blind_test;
GRANT SELECT ON auth.users, auth.identities, auth.eno_facebook_connected TO eno_facebook_blind_test;
