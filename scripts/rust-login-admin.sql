-- What the admin pages ask of the Rust service (scripts/db-gate/grants.toml) and its login may not read or change by itself. Each function
-- wants an admin's id and a session of that admin which the auth server still has, and looks at both here: the word of the service is not enough.
-- They answer with numbers, never with a row of a person.
--
--   ADMIN_EMAILS="$(…as the Next container has it…)" psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-admin.sql
--
-- As postgres, before `role.mjs --apply`; again after every change of ADMIN_EMAILS. Idempotent. Prisma does not know any of it.
-- Undo: drop the functions named in the REVOKE at the end, then the table.

-- Fails here, and not at the first admin, where the owner of these functions may not read the accounts.
SELECT s.id, u.email FROM auth.sessions s JOIN auth.users u ON u.id = s.user_id LIMIT 0;

-- The addresses of ADMIN_EMAILS. The login of the service has no right on it.
CREATE TABLE IF NOT EXISTS public.admin_address (address text PRIMARY KEY CHECK (address <> '' AND address = lower(btrim(address))));
ALTER TABLE public.admin_address ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON public.admin_address FROM PUBLIC, anon, authenticated, service_role;

-- Without the variable the list stays as it is; a list of nobody lets nobody in.
\getenv admins ADMIN_EMAILS
\if :{?admins}
DELETE FROM public.admin_address WHERE address <> ALL (SELECT lower(btrim(a)) FROM unnest(string_to_array(:'admins', ',')) a);
INSERT INTO public.admin_address SELECT DISTINCT lower(btrim(a)) FROM unnest(string_to_array(:'admins', ',')) a WHERE btrim(a) <> ''
  ON CONFLICT DO NOTHING;
\endif
SELECT count(*) AS admins FROM public.admin_address;

-- For the functions below alone. EA403 is what the service knows this refusal by (eno-session: admin.rs).
CREATE OR REPLACE FUNCTION public.want_admin(who uuid, session uuid) RETURNS void
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM auth.sessions s JOIN auth.users u ON u.id = s.user_id JOIN public.admin_address a ON a.address = lower(u.email)
                  WHERE s.id = want_admin.session AND s.user_id = who) THEN
    RAISE EXCEPTION 'not a live session of an admin' USING ERRCODE = 'EA403';
  END IF;
END $$;

-- Admin › Partners, the number on the badge (eno-base: partner_leads.rs).
CREATE OR REPLACE FUNCTION public.admin_new_leads(who uuid, session uuid) RETURNS bigint
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_admin(who, session);
  RETURN (SELECT count(*) FROM public."Feedback" f WHERE f.kind = 'business' AND f.status = 'open');
END $$;

-- Admin › Partner inbox (eno-messages: partner_inbox.rs): how many chats and messages wait at these shops. `hidden[i]` is a thread that `unseen_by[i]`
-- does not see. A shop where nothing waits has no row.
CREATE OR REPLACE FUNCTION public.admin_waiting_chats(who uuid, session uuid, shops text[], unseen_by text[], hidden text[])
RETURNS TABLE (shop text, chats bigint, messages bigint)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_admin(who, session);
  RETURN QUERY SELECT c."sellerId", count(*), sum(c."sellerUnread")::bigint FROM public."Conversation" c
    WHERE c."sellerId" = ANY (shops) AND c."sellerUnread" > 0 AND (c."sellerDeletedAt" IS NULL OR c."lastMessageAt" > c."sellerDeletedAt")
      AND NOT EXISTS (SELECT 1 FROM unnest(unseen_by, hidden) h(by_shop, thread) WHERE h.by_shop = c."sellerId" AND h.thread = c.id)
    GROUP BY c."sellerId";
END $$;

-- The probe of /api/admin/i18n-health takes the row of its own sentence out again: one in its language, made a moment ago.
CREATE OR REPLACE FUNCTION public.admin_forget_probe(who uuid, session uuid, probe text) RETURNS void
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_admin(who, session);
  DELETE FROM public."Translation" t WHERE t.hash = probe AND t.target = 'ru' AND t."createdAt" > now() AT TIME ZONE 'utc' - interval '10 minutes';
END $$;

REVOKE ALL ON FUNCTION public.want_admin(uuid, uuid), public.admin_new_leads(uuid, uuid), public.admin_waiting_chats(uuid, uuid, text[], text[], text[]),
  public.admin_forget_probe(uuid, uuid, text) FROM PUBLIC, anon, authenticated, service_role;
