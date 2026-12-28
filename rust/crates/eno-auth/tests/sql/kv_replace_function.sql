-- `kv_replace` (decision 38): puts another value in the place of one that is there and has not ended. It keeps the end, and never makes a
-- row. A person runs this file as `postgres`; the grant to `eno_rust` is a line of `scripts/db-gate/grants.toml`.

-- All or nothing: a new function in `public` is open to `anon` until the last statement.
BEGIN;

-- Whether there was one.
CREATE OR REPLACE FUNCTION public.kv_replace(p_key text, p_value jsonb) RETURNS boolean
  LANGUAGE plpgsql SECURITY DEFINER SET search_path TO 'public', 'pg_temp' AS $fn$
BEGIN
  UPDATE kv_store SET value = p_value WHERE key = p_key AND (expires_at IS NULL OR expires_at > now());
  RETURN found;
END
$fn$;

REVOKE ALL ON FUNCTION public.kv_replace(text, jsonb) FROM PUBLIC, anon, authenticated, service_role;

COMMIT;
