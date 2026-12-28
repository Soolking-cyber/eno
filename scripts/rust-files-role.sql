-- The storage login of the Rust service (setting ENO_RS_FILES_KEY): what /api/upload and /api/upload/video/* do with files, and nothing else.
-- The key is a token with `"role": "eno_rust_files"`, signed with the secret the storage server checks tokens with. The storage server then
-- works as this role, so the policies below decide. No password: nobody can connect to the database with it.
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
GRANT eno_rust_files TO authenticator;

GRANT USAGE ON SCHEMA storage TO eno_rust_files;
GRANT SELECT ON storage.buckets TO eno_rust_files;
GRANT SELECT, INSERT, DELETE ON storage.objects TO eno_rust_files;

-- Whatever a policy for everybody allows, now or later: this role stays within the two buckets, and removes clips alone.
DROP POLICY IF EXISTS eno_rust_files_only ON storage.objects;
CREATE POLICY eno_rust_files_only ON storage.objects AS RESTRICTIVE FOR ALL TO eno_rust_files
  USING (bucket_id IN ('listings', 'listing-videos')) WITH CHECK (bucket_id IN ('listings', 'listing-videos'));
DROP POLICY IF EXISTS eno_rust_files_only_clips ON storage.objects;
CREATE POLICY eno_rust_files_only_clips ON storage.objects AS RESTRICTIVE FOR DELETE TO eno_rust_files USING (bucket_id = 'listing-videos');

-- New photos and clips. No UPDATE anywhere: a file that is there is never replaced.
DROP POLICY IF EXISTS eno_rust_files_add ON storage.objects;
CREATE POLICY eno_rust_files_add ON storage.objects FOR INSERT TO eno_rust_files
  WITH CHECK (bucket_id IN ('listings', 'listing-videos'));
-- The storage server reads a row back after it wrote or removed one.
DROP POLICY IF EXISTS eno_rust_files_see ON storage.objects;
CREATE POLICY eno_rust_files_see ON storage.objects FOR SELECT TO eno_rust_files
  USING (bucket_id IN ('listings', 'listing-videos'));
-- Only a clip that turned out to be none.
DROP POLICY IF EXISTS eno_rust_files_remove ON storage.objects;
CREATE POLICY eno_rust_files_remove ON storage.objects FOR DELETE TO eno_rust_files
  USING (bucket_id = 'listing-videos');
