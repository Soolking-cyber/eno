-- Written by oracle/db.ts from infra/vn-node/apply-facebook-connect.sh: the live functions, on tables with the columns they use.
ALTER TABLE auth.users ADD COLUMN IF NOT EXISTS updated_at timestamptz;
ALTER TABLE auth.identities ALTER COLUMN id SET DEFAULT gen_random_uuid(), ADD COLUMN IF NOT EXISTS last_sign_in_at timestamptz, ADD COLUMN IF NOT EXISTS created_at timestamptz, ADD COLUMN IF NOT EXISTS updated_at timestamptz;
CREATE TABLE IF NOT EXISTS auth.sessions (id uuid PRIMARY KEY, user_id uuid NOT NULL);
CREATE TABLE IF NOT EXISTS auth.eno_facebook_refused_emails (email text PRIMARY KEY);
CREATE TABLE IF NOT EXISTS auth.eno_facebook_connected (
  user_id uuid PRIMARY KEY REFERENCES auth.users(id) ON DELETE CASCADE,
  connected_at timestamptz NOT NULL DEFAULT now()
);
CREATE OR REPLACE FUNCTION auth.eno_connect_facebook(p_user uuid, p_provider_id text, p_identity jsonb) RETURNS text
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, auth AS $fn$
DECLARE acct text; fbem text;
BEGIN
  IF p_provider_id IS NULL OR p_provider_id !~ '^[0-9]{5,30}$' OR p_identity IS NULL OR p_identity->>'sub' IS DISTINCT FROM p_provider_id THEN RETURN 'bad_input'; END IF;
  SELECT lower(coalesce(u.email, '')) INTO acct FROM auth.users u WHERE u.id = p_user FOR UPDATE;
  IF NOT FOUND THEN RETURN 'no_account'; END IF;
  IF acct = '' THEN RETURN 'no_email'; END IF;
  fbem := lower(coalesce(p_identity->>'email', ''));
  IF EXISTS (SELECT 1 FROM auth.eno_facebook_refused_emails r WHERE r.email IN (acct, fbem)) THEN RETURN 'operator'; END IF;
  IF EXISTS (SELECT 1 FROM auth.identities i WHERE i.provider = 'facebook' AND i.user_id = p_user) THEN
    IF EXISTS (SELECT 1 FROM auth.identities i WHERE i.provider = 'facebook' AND i.user_id = p_user AND i.provider_id = p_provider_id) THEN RETURN 'already'; END IF;
    RETURN 'other_facebook';
  END IF;
  IF EXISTS (SELECT 1 FROM auth.identities i WHERE i.provider = 'facebook' AND i.provider_id = p_provider_id) THEN RETURN 'held_elsewhere'; END IF;
  BEGIN
    PERFORM set_config('eno.fb_link', 'on', true);
    INSERT INTO auth.identities (provider_id, user_id, identity_data, provider, last_sign_in_at, created_at, updated_at)
      VALUES (p_provider_id, p_user, p_identity, 'facebook', now(), now(), now());
    PERFORM set_config('eno.fb_link', '', true);
    INSERT INTO auth.eno_facebook_connected (user_id) VALUES (p_user) ON CONFLICT (user_id) DO UPDATE SET connected_at = now();
  EXCEPTION WHEN unique_violation THEN
    RETURN 'held_elsewhere';
  END;
  UPDATE auth.users u SET updated_at = now(), raw_app_meta_data = jsonb_set(coalesce(u.raw_app_meta_data, '{}'::jsonb), '{providers}', (
    SELECT coalesce(jsonb_agg(DISTINCT s.p), '[]'::jsonb) FROM (
      SELECT i.provider AS p FROM auth.identities i WHERE i.user_id = u.id
      UNION
      SELECT jsonb_array_elements_text(CASE WHEN jsonb_typeof(u.raw_app_meta_data->'providers') = 'array' THEN u.raw_app_meta_data->'providers' ELSE '[]'::jsonb END)
    ) s
  )) WHERE u.id = p_user;
  RETURN 'ok';
END
$fn$;
CREATE OR REPLACE FUNCTION auth.eno_disconnect_facebook(p_user uuid, p_keep_session uuid) RETURNS text
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, auth AS $fn$
BEGIN
  PERFORM 1 FROM auth.users u WHERE u.id = p_user FOR UPDATE;
  IF NOT EXISTS (SELECT 1 FROM auth.identities i WHERE i.user_id = p_user AND lower(i.provider) = 'facebook') THEN RETURN 'not_connected'; END IF;
  -- Only a Facebook row Connect made: that mailbox was proved. An account MADE with Facebook keeps it (its mailbox may be dead).
  IF NOT EXISTS (SELECT 1 FROM auth.eno_facebook_connected c WHERE c.user_id = p_user) THEN RETURN 'only_way_in'; END IF;
  DELETE FROM auth.eno_facebook_connected c WHERE c.user_id = p_user;
  DELETE FROM auth.identities i WHERE i.user_id = p_user AND lower(i.provider) = 'facebook';
  -- A session opened through Facebook must not outlive the connection: every other session ends here, refresh tokens with them.
  DELETE FROM auth.sessions s WHERE s.user_id = p_user AND s.id IS DISTINCT FROM p_keep_session;
  -- What GoTrue merged in at a Facebook sign-in goes too, so Facebook's address doesn't stay in the session's metadata, but only
  -- if Facebook wrote it last: Google's or Apple's values aren't this function's. Names stay: they only ever seeded a profile.
  UPDATE auth.users u SET updated_at = now(),
    raw_user_meta_data = CASE WHEN u.raw_user_meta_data->>'iss' LIKE 'https://graph.facebook.com/%'
      THEN u.raw_user_meta_data - 'iss' - 'sub' - 'provider_id' - 'picture' - 'avatar_url' - 'email' - 'email_verified' - 'phone_verified'
      ELSE u.raw_user_meta_data END,
    raw_app_meta_data = jsonb_set(coalesce(u.raw_app_meta_data, '{}'::jsonb), '{providers}', (
    SELECT coalesce(jsonb_agg(DISTINCT s.p), '[]'::jsonb) FROM (
      SELECT i.provider AS p FROM auth.identities i WHERE i.user_id = u.id
      UNION
      SELECT jsonb_array_elements_text(CASE WHEN jsonb_typeof(u.raw_app_meta_data->'providers') = 'array' THEN u.raw_app_meta_data->'providers' ELSE '[]'::jsonb END)
    ) s WHERE lower(s.p) <> 'facebook'
  )) WHERE u.id = p_user;
  RETURN 'ok';
END
$fn$;
