-- The storage login of the Rust service (setting ENO_RS_FILES_KEY): what /api/upload and /api/upload/video/* do with files, and nothing else.
-- The key is a token with `"role": "eno_rust_files"`, signed with the secret the storage server checks tokens with. The storage server then
-- works as this role, so the policies below decide. No password: nobody can connect to the database with it.
--
-- ⛔ The database API (PostgREST) checks tokens with the same secret, and works as whatever role a token names if its own login,
-- `authenticator`, is a member of it. So that login is none, and the API answers 403 to this token whatever is granted to everybody, now or
-- later. The member is the login of the storage server, `supabase_storage_admin` (the user in its DATABASE_URL; another one there needs
-- the grant instead, or uploads answer 500).
--
-- ⛔ The key ends: `exp` half a year ahead (the service takes no token of this role without one, and warns in the log of its start when fewer
-- than 30 days are left). A new one, on the server, with JWT_SECRET of the storage server in the environment:
--
--   bun -e 'const p = (v) => Buffer.from(JSON.stringify(v)).toString("base64url"), now = Math.floor(Date.now() / 1000)
--     const text = p({ alg: "HS256", typ: "JWT" }) + "." + p({ role: "eno_rust_files", iat: now, exp: now + 180 * 86400 })
--     console.log(text + "." + new Bun.CryptoHasher("sha256", process.env.JWT_SECRET).update(text).digest("base64url"))'
--
-- To renew it, put it into eno-rs.env as ENO_RS_FILES_KEY and deploy the same release again. The old one works until its own end, so nothing
-- stops in between. After that end uploads through Rust answer 500: `eno-route.sh off upload` and `off upload-video` give them back to Next.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-files-role.sql     as a superuser: it makes a role and policies
--
-- Idempotent. Undo: DROP the five policies, REVOKE the grants, DROP ROLE eno_rust_files; every token of the role then ends.

DO $$ BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'eno_rust_files') THEN
    CREATE ROLE eno_rust_files NOLOGIN NOINHERIT;
  END IF;
END $$;
ALTER ROLE eno_rust_files NOLOGIN NOINHERIT NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
GRANT eno_rust_files TO supabase_storage_admin;
REVOKE eno_rust_files FROM authenticator;
DO $$ BEGIN
  IF pg_has_role('authenticator', 'eno_rust_files', 'MEMBER') THEN
    RAISE EXCEPTION 'authenticator is still a member of eno_rust_files, through another role or by a grant of another login';
  END IF;
END $$;

GRANT USAGE ON SCHEMA storage TO eno_rust_files;
GRANT SELECT ON storage.buckets TO eno_rust_files;
GRANT SELECT, INSERT, DELETE ON storage.objects TO eno_rust_files;

-- Whatever a policy for everybody allows, now or later: this role stays within the two buckets, and removes
-- clips alone, and those only within two hours: a clip a listing shows for longer is out of its reach.
DROP POLICY IF EXISTS eno_files_only ON storage.objects;
CREATE POLICY eno_files_only ON storage.objects AS RESTRICTIVE FOR ALL TO eno_rust_files
  USING (bucket_id IN ('listings', 'listing-videos')) WITH CHECK (bucket_id IN ('listings', 'listing-videos'));
DROP POLICY IF EXISTS eno_files_only_clips ON storage.objects;
CREATE POLICY eno_files_only_clips ON storage.objects AS RESTRICTIVE FOR DELETE TO eno_rust_files
  USING (bucket_id = 'listing-videos' AND created_at > now() - interval '2 hours');

-- New photos and clips. No UPDATE anywhere: a file that is there is never replaced.
DROP POLICY IF EXISTS eno_files_add ON storage.objects;
CREATE POLICY eno_files_add ON storage.objects FOR INSERT TO eno_rust_files
  WITH CHECK (bucket_id IN ('listings', 'listing-videos'));
-- The storage server reads a row back after it wrote or removed one.
DROP POLICY IF EXISTS eno_files_see ON storage.objects;
CREATE POLICY eno_files_see ON storage.objects FOR SELECT TO eno_rust_files
  USING (bucket_id IN ('listings', 'listing-videos'));
-- Only a clip that turned out to be none, which is asked right after its upload.
DROP POLICY IF EXISTS eno_files_remove ON storage.objects;
CREATE POLICY eno_files_remove ON storage.objects FOR DELETE TO eno_rust_files
  USING (bucket_id = 'listing-videos' AND created_at > now() - interval '2 hours');
