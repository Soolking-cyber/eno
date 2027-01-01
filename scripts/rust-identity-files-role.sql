-- The storage login for the papers of sellers (setting ENO_RS_IDENTITY_FILES_KEY of the Rust service): it adds new files to the bucket of identity
-- and business papers, and nothing else. It replaces and removes none, and sees one only in the two minutes after it was added, because the storage
-- server reads back what it wrote: staff open them through Next, and the sweep removes them.
-- A login of its own, apart from `eno_rust_files` and `eno_rust_private_files`: neither of those reaches this bucket, and this one no other.
--
-- The key is made, renewed and refused by the database API as that of scripts/rust-files-role.sql, with `role: "eno_rust_identity_files"`.
-- When it ends, an upload through Rust is refused: `eno-route.sh off seller-identity-documents` and `off seller-verification-documents` give
-- them back to Next.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-identity-files-role.sql     as a superuser
--
-- Idempotent. Undo: DROP the three policies, REVOKE the grants, DROP ROLE eno_rust_identity_files; every token of the role then ends.

DO $$ BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'eno_rust_identity_files') THEN
    CREATE ROLE eno_rust_identity_files NOLOGIN NOINHERIT;
  END IF;
END $$;
ALTER ROLE eno_rust_identity_files NOLOGIN NOINHERIT NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
GRANT eno_rust_identity_files TO supabase_storage_admin;
REVOKE eno_rust_identity_files FROM authenticator;
DO $$ BEGIN
  IF pg_has_role('authenticator', 'eno_rust_identity_files', 'MEMBER') THEN
    RAISE EXCEPTION 'authenticator is still a member of eno_rust_identity_files, through another role or by a grant of another login';
  END IF;
END $$;

GRANT USAGE ON SCHEMA storage TO eno_rust_identity_files;
GRANT SELECT ON storage.buckets TO eno_rust_identity_files;
GRANT SELECT, INSERT ON storage.objects TO eno_rust_identity_files;

-- Whatever a policy for everybody allows, now or later: this role stays within the one bucket, and sees a file for two minutes at most.
DROP POLICY IF EXISTS eno_identity_files_only ON storage.objects;
CREATE POLICY eno_identity_files_only ON storage.objects AS RESTRICTIVE FOR ALL TO eno_rust_identity_files
  USING (bucket_id = 'business-verification' AND created_at > now() - interval '2 minutes')
  WITH CHECK (bucket_id = 'business-verification');
DROP POLICY IF EXISTS eno_identity_files_add ON storage.objects;
CREATE POLICY eno_identity_files_add ON storage.objects FOR INSERT TO eno_rust_identity_files
  WITH CHECK (bucket_id = 'business-verification');
-- The storage server reads a row back right after it wrote it.
DROP POLICY IF EXISTS eno_identity_files_see ON storage.objects;
CREATE POLICY eno_identity_files_see ON storage.objects FOR SELECT TO eno_rust_identity_files
  USING (bucket_id = 'business-verification' AND created_at > now() - interval '2 minutes');
