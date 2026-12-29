-- The storage login for a teacher's CV and intro video (setting ENO_RS_PRIVATE_FILES_KEY of the Rust service): it makes links of ten minutes to a
-- file of the two private buckets, and nothing else. Which file, and for whom, is the service's to say, after the functions of
-- scripts/rust-login-teachers.sql have looked at the teacher's switch.
-- A login of its own, apart from `eno_rust_files`: the one that adds the photos of visitors sees no private file, and this one adds and removes none.
--
-- The key is made, renewed and refused by the database API as that of scripts/rust-files-role.sql, with `role: "eno_rust_private_files"`.
-- When it ends, a CV and a video open through Rust with an error: `eno-route.sh off teacher-files` gives them back to Next.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-private-files-role.sql     as a superuser
--
-- Idempotent. Undo: DROP the two policies, REVOKE the grants, DROP ROLE eno_rust_private_files; every token of the role then ends.

DO $$ BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'eno_rust_private_files') THEN
    CREATE ROLE eno_rust_private_files NOLOGIN NOINHERIT;
  END IF;
END $$;
ALTER ROLE eno_rust_private_files NOLOGIN NOINHERIT NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
GRANT eno_rust_private_files TO supabase_storage_admin;
REVOKE eno_rust_private_files FROM authenticator;
DO $$ BEGIN
  IF pg_has_role('authenticator', 'eno_rust_private_files', 'MEMBER') THEN
    RAISE EXCEPTION 'authenticator is still a member of eno_rust_private_files, through another role or by a grant of another login';
  END IF;
END $$;

GRANT USAGE ON SCHEMA storage TO eno_rust_private_files;
GRANT SELECT ON storage.buckets, storage.objects TO eno_rust_private_files;

-- Whatever a policy for everybody allows, now or later: this role stays within the two buckets. It has no right to add, change or remove.
DROP POLICY IF EXISTS eno_private_files_only ON storage.objects;
CREATE POLICY eno_private_files_only ON storage.objects AS RESTRICTIVE FOR ALL TO eno_rust_private_files
  USING (bucket_id IN ('teacher-cvs', 'teacher-videos')) WITH CHECK (false);
DROP POLICY IF EXISTS eno_private_files_see ON storage.objects;
CREATE POLICY eno_private_files_see ON storage.objects FOR SELECT TO eno_rust_private_files
  USING (bucket_id IN ('teacher-cvs', 'teacher-videos'));
