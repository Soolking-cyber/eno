-- The everyday settings of a signed-in person: saved searches, the two switches for mails, the language, and the devices that get notices. The
-- login of the Rust service (scripts/db-gate/grants.toml) has no right on "SavedSearch", "PushSubscription" or "NativePushToken", and none on
-- these columns of "Profile". role.mjs lets that login call these; nobody else may but the owner.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-everyday.sql     as postgres, before `role.mjs --apply`
--
-- `who` and `session`: a person and a session of theirs that the auth server still has, as in scripts/rust-login-teachers.sql, which must be there.
-- Without such a session a read is empty and a write is refused.
-- ⛔ No function gives back an address or a key of a device, or says whose a device is that is not the caller's.
-- Idempotent as long as no answer changes its columns. Prisma does not know them.

-- ── Saved searches (eno-listings: routes/saved_searches.rs, saved_searches_id.rs) ──

CREATE OR REPLACE FUNCTION public.own_searches(who uuid, session uuid)
RETURNS TABLE (id text, label text, params text, notify boolean, "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id, s.label, s.params, s.notify, s."createdAt" FROM public."SavedSearch" s
   WHERE s."profileId" = who AND public.is_own_session(who, session) ORDER BY s."createdAt" DESC, s.id DESC
$$;

-- `made`; `there` with the row that has these filters already, also for somebody at the limit; `full`; or `no_label`, where none can be kept.
-- A new search alerts about what is listed from now on.
CREATE OR REPLACE FUNCTION public.own_search_save(who uuid, session uuid, new_id text, called text, filters text)
RETURNS TABLE (outcome text, id text, label text)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  at timestamp(3) := clock_timestamp() AT TIME ZONE 'UTC';
BEGIN
  PERFORM public.want_own_session(who, session);
  SELECT 'there', s.id, s.label INTO outcome, id, label FROM public."SavedSearch" s WHERE s."profileId" = who AND s.params = filters;
  IF FOUND THEN
    RETURN NEXT; RETURN;
  END IF;
  IF (SELECT count(*) FROM public."SavedSearch" s WHERE s."profileId" = who) >= 20 THEN
    outcome := 'full'; RETURN NEXT; RETURN;
  END IF;
  IF called IS NULL THEN
    outcome := 'no_label'; RETURN NEXT; RETURN;
  END IF;
  IF (new_id ~ '^c[a-z0-9]{24}$' AND length(called) <= 120 AND octet_length(filters) <= 262144) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a saved search' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  -- Two saves at once: the unique index stops this one, and the other's row is the answer.
  INSERT INTO public."SavedSearch" AS s (id, "profileId", label, params, notify, "lastNotifiedAt", "createdAt")
  VALUES (new_id, who, called, filters, true, at, at) ON CONFLICT ("profileId", params) DO NOTHING
  RETURNING 'made', s.id, s.label INTO outcome, id, label;
  IF NOT FOUND THEN
    SELECT 'there', s.id, s.label INTO STRICT outcome, id, label FROM public."SavedSearch" s WHERE s."profileId" = who AND s.params = filters;
  END IF;
  RETURN NEXT;
END $$;

-- The last alert's time stays: turning alerts on again brings what was listed meanwhile. Whether there was such a search of this person.
CREATE OR REPLACE FUNCTION public.own_search_notify(who uuid, session uuid, which text, turned_on boolean) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  UPDATE public."SavedSearch" s SET notify = turned_on WHERE s.id = which AND s."profileId" = who;
  RETURN FOUND;
END $$;

CREATE OR REPLACE FUNCTION public.own_search_drop(who uuid, session uuid, which text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  DELETE FROM public."SavedSearch" s WHERE s.id = which AND s."profileId" = who;
  RETURN FOUND;
END $$;

-- ── The profile (eno-account: routes/profile_digest_prefs.rs, profile_locale.rs) ──

CREATE OR REPLACE FUNCTION public.own_mail_switches(who uuid, session uuid) RETURNS TABLE (weekly boolean, daily boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT p."weeklyDigestOptIn", p."dailyReminderOptIn" FROM public."Profile" p WHERE p.id = who AND public.is_own_session(who, session)
$$;

-- `which`: `weekly` or `daily`. Whether there is such a profile.
CREATE OR REPLACE FUNCTION public.own_mail_switch_set(who uuid, session uuid, which text, turned_on boolean) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  IF (which IN ('weekly', 'daily') AND turned_on IS NOT NULL) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a switch' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  UPDATE public."Profile" p
     SET "weeklyDigestOptIn" = CASE which WHEN 'weekly' THEN turned_on ELSE p."weeklyDigestOptIn" END,
         "dailyReminderOptIn" = CASE which WHEN 'daily' THEN turned_on ELSE p."dailyReminderOptIn" END,
         "updatedAt" = clock_timestamp() AT TIME ZONE 'UTC'
   WHERE p.id = who;
  RETURN FOUND;
END $$;

-- The language of notices and mails, written only where it changes. The service knows the languages; here only the shape of a code is asked for.
-- False: the auth server no longer has this session.
CREATE OR REPLACE FUNCTION public.own_language_set(who uuid, session uuid, code text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  IF public.is_own_session(who, session) IS NOT TRUE THEN
    RETURN false;
  END IF;
  IF (code ~ '^[a-z]{2,3}(-[A-Za-z]{2,8})?$') IS NOT TRUE THEN
    RAISE EXCEPTION 'not a language' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  UPDATE public."Profile" p SET locale = code, "updatedAt" = clock_timestamp() AT TIME ZONE 'UTC'
   WHERE p.id = who AND p.locale IS DISTINCT FROM code;
  RETURN true;
END $$;

-- ── Devices (eno-account: routes/push_*.rs) ──
-- An address belongs to one account: whoever is signed in on the device registers it again and so takes it over. Only somebody who has the address
-- can name it, and that is the device.

-- The service has read the address as a browser does and knows the push services. Here only what every way of writing `https:` has in common.
CREATE OR REPLACE FUNCTION public.own_browser_save(who uuid, session uuid, new_id text, address text, key text, secret text, agent text) RETURNS void
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  IF (new_id ~ '^c[a-z0-9]{24}$' AND regexp_replace(address, '[\x01-\x20]', '', 'g') ~* '^https:' AND key <> '' AND secret <> '' AND length(coalesce(agent, '')) <= 255) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a subscription' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  INSERT INTO public."PushSubscription" (id, "profileId", endpoint, p256dh, auth, "userAgent", "createdAt")
  VALUES (new_id, who, address, key, secret, agent, clock_timestamp() AT TIME ZONE 'UTC')
  ON CONFLICT (endpoint) DO UPDATE SET "profileId" = EXCLUDED."profileId", p256dh = EXCLUDED.p256dh, auth = EXCLUDED.auth, "userAgent" = EXCLUDED."userAgent";
END $$;

CREATE OR REPLACE FUNCTION public.own_browser_drop(who uuid, session uuid, address text) RETURNS void
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  DELETE FROM public."PushSubscription" s WHERE s.endpoint = address AND s."profileId" = who;
END $$;

-- Whether this address is registered at all, and whether to the caller. No row: the auth server no longer has this session.
CREATE OR REPLACE FUNCTION public.own_browser(who uuid, session uuid, address text) RETURNS TABLE (known boolean, mine boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM public."PushSubscription" s WHERE s.endpoint = address),
         EXISTS (SELECT 1 FROM public."PushSubscription" s WHERE s.endpoint = address AND s."profileId" = who)
   WHERE public.is_own_session(who, session)
$$;

CREATE OR REPLACE FUNCTION public.own_device_save(who uuid, session uuid, new_id text, device text, runs text) RETURNS void
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  IF (new_id ~ '^c[a-z0-9]{24}$' AND device <> '' AND runs IN ('ios', 'android')) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a device' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  INSERT INTO public."NativePushToken" (id, "profileId", token, platform, "createdAt")
  VALUES (new_id, who, device, runs, clock_timestamp() AT TIME ZONE 'UTC')
  ON CONFLICT (token) DO UPDATE SET "profileId" = EXCLUDED."profileId", platform = EXCLUDED.platform;
END $$;

CREATE OR REPLACE FUNCTION public.own_device_drop(who uuid, session uuid, device text) RETURNS void
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  PERFORM public.want_own_session(who, session);
  DELETE FROM public."NativePushToken" t WHERE t.token = device AND t."profileId" = who;
END $$;

REVOKE ALL ON FUNCTION public.own_searches(uuid, uuid), public.own_search_save(uuid, uuid, text, text, text),
  public.own_search_notify(uuid, uuid, text, boolean), public.own_search_drop(uuid, uuid, text), public.own_mail_switches(uuid, uuid),
  public.own_mail_switch_set(uuid, uuid, text, boolean), public.own_language_set(uuid, uuid, text),
  public.own_browser_save(uuid, uuid, text, text, text, text, text), public.own_browser_drop(uuid, uuid, text), public.own_browser(uuid, uuid, text),
  public.own_device_save(uuid, uuid, text, text, text), public.own_device_drop(uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role;
