-- What a shop changes about its API keys and webhooks, where the login of the Rust service (scripts/db-gate/grants.toml) has no right on
-- "ApiKey" or "WebhookEndpoint". role.mjs lets that login call these; nobody else may but the owner. In the dashboard a person acts with a
-- session that the auth server still has; a partner with the id of a key, which only the hash of the key leads to (api_key_caller). Every value
-- that the caller has no say in is written here.
--
--   psql "$DIRECT_URL" -X -v ON_ERROR_STOP=1 --single-transaction -f scripts/rust-login-partner-writes.sql     as postgres, before `role.mjs --apply`
--
-- After rust-login-partner-keys.sql. Idempotent as long as no answer changes its columns. Prisma does not know them.

-- The shop of a person with a business account. For the functions below; the login may not call it.
CREATE OR REPLACE FUNCTION public.shop_of_session(who uuid, session uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id FROM public."Seller" s JOIN public."Profile" p ON p.id = s."ownerId"
   WHERE p.id = who AND p."accountType" = 'business' AND EXISTS (SELECT 1 FROM auth.sessions a WHERE a.id = session AND a.user_id = who)
$$;

-- The shop of a key that may change it. For the functions below; the login may not call it.
CREATE OR REPLACE FUNCTION public.shop_of_writing_key(key text) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT k."sellerId" FROM public."ApiKey" k WHERE k.id = key AND k."revokedAt" IS NULL AND 'listings:write' = ANY (string_to_array(k.scopes, ' '))
$$;

-- A new webhook of a shop, and when it was made; null when the shop has its ten. A tab or a line's end in an address counts for nothing, as in
-- every URL; the service has parsed it. The lock is the one of src/lib/webhook-endpoints.ts. For the two
-- functions after it; the login may not call it.
CREATE OR REPLACE FUNCTION public.webhook_insert(shop text, new_id text, address text, wanted text, signing text) RETURNS timestamp(3)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE made timestamp(3) := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
BEGIN
  IF shop IS NULL THEN
    RAISE EXCEPTION 'no shop to change' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF (new_id ~ '^c[a-z0-9]{24}$' AND lower(regexp_replace(address, '[\x01-\x20]', '', 'g')) ~ '^https:' AND signing ~ '^whsec_[A-Za-z0-9+/]{32}$'
      AND (wanted = '*' OR string_to_array(wanted, ' ') <@ ARRAY['listing.created', 'listing.updated', 'listing.status_changed', 'listing.deleted'])
      AND wanted <> '') IS NOT TRUE THEN
    RAISE EXCEPTION 'not a webhook' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtext('webhooks:' || shop));
  IF (SELECT count(*) FROM public."WebhookEndpoint" w WHERE w."sellerId" = shop) >= 10 THEN
    RETURN NULL;
  END IF;
  INSERT INTO public."WebhookEndpoint" (id, "sellerId", url, events, secret, enabled, "failureCount", "createdAt")
  VALUES (new_id, shop, address, wanted, signing, true, 0, made);
  RETURN made;
END $$;

-- The two doors to it (eno-partner: webhook_endpoints.rs).
CREATE OR REPLACE FUNCTION public.own_webhook_add(who uuid, session uuid, new_id text, address text, wanted text, signing text) RETURNS timestamp(3)
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT public.webhook_insert(public.shop_of_session(who, session), new_id, address, wanted, signing)
$$;

CREATE OR REPLACE FUNCTION public.webhook_add_by_key(key text, new_id text, address text, wanted text, signing text) RETURNS timestamp(3)
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT public.webhook_insert(public.shop_of_writing_key(key), new_id, address, wanted, signing)
$$;

-- Ends a webhook of the shop of a key (eno-partner: v1_webhooks_id.rs). Whether there was one.
CREATE OR REPLACE FUNCTION public.webhook_end_by_key(key text, hook text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  DELETE FROM public."WebhookEndpoint" w WHERE w.id = hook AND w."sellerId" = public.shop_of_writing_key(key);
  RETURN FOUND;
END $$;

-- The webhooks of a person's shop, newest first (eno-partner: webhooks.rs). ⛔ Never the secrets: the page that shows one is Next's.
CREATE OR REPLACE FUNCTION public.own_webhooks(who uuid, session uuid)
RETURNS TABLE (id text, url text, events text, enabled boolean, "failureCount" integer, "lastError" text, "lastDeliveryAt" timestamp(3),
  "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT w.id, w.url, w.events, w.enabled, w."failureCount", w."lastError", w."lastDeliveryAt", w."createdAt"
    FROM public."WebhookEndpoint" w WHERE w."sellerId" = public.shop_of_session(who, session) ORDER BY w."createdAt" DESC, w.id DESC
$$;

-- On or off, and the end (eno-partner: webhooks_id.rs). Whether there was one. Switched on again, it starts without its old failures.
CREATE OR REPLACE FUNCTION public.own_webhook_switch(who uuid, session uuid, hook text, "on" boolean) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  UPDATE public."WebhookEndpoint" w
     SET enabled = "on", "failureCount" = CASE WHEN "on" THEN 0 ELSE w."failureCount" END, "lastError" = CASE WHEN "on" THEN NULL ELSE w."lastError" END
   WHERE w.id = hook AND w."sellerId" = public.shop_of_session(who, session) AND "on" IS NOT NULL;
  RETURN FOUND;
END $$;

CREATE OR REPLACE FUNCTION public.own_webhook_end(who uuid, session uuid, hook text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
  DELETE FROM public."WebhookEndpoint" w WHERE w.id = hook AND w."sellerId" = public.shop_of_session(who, session);
  RETURN FOUND;
END $$;

-- The API keys of a person's shop, newest first (eno-partner: keys.rs), never their hashes. A sign-in that waits for its code is no key yet.
CREATE OR REPLACE FUNCTION public.own_api_keys(who uuid, session uuid)
RETURNS TABLE (id text, name text, prefix text, scopes text, "lastUsedAt" timestamp(3), "revokedAt" timestamp(3), "createdAt" timestamp(3))
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT k.id, k.name, k.prefix, k.scopes, k."lastUsedAt", k."revokedAt", k."createdAt"
    FROM public."ApiKey" k WHERE k."sellerId" = public.shop_of_session(who, session) AND k."revokedAt" IS DISTINCT FROM timestamp 'epoch'
   ORDER BY k."createdAt" DESC, k.id DESC
$$;

-- A new key of that shop, and when it was made; null when the shop has its ten. Only the hash is kept. An account that is held or suspended gets none.
CREATE OR REPLACE FUNCTION public.own_api_key_add(who uuid, session uuid, new_id text, called text, shown text, hash text, may text) RETURNS timestamp(3)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  shop text := public.shop_of_session(who, session);
  made timestamp(3) := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
BEGIN
  IF shop IS NULL OR EXISTS (SELECT 1 FROM public."Profile" p WHERE p.id = who AND p."enforcementState" IN ('held', 'suspended')) THEN
    RAISE EXCEPTION 'no shop to change' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF (new_id ~ '^c[a-z0-9]{24}$' AND length(called) <= 60 AND shown ~ '^eno_live_[A-Za-z0-9]{7}$' AND hash ~ '^[0-9a-f]{64}$' AND may <> ''
      AND string_to_array(may, ' ') <@ ARRAY['listings:read', 'analytics:read', 'listings:write', 'media:write', 'ads:write']) IS NOT TRUE THEN
    RAISE EXCEPTION 'not a key' USING ERRCODE = 'invalid_parameter_value';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtext('api-keys:' || shop));
  IF (SELECT count(*) FROM public."ApiKey" k WHERE k."sellerId" = shop AND k."revokedAt" IS NULL) >= 10 THEN
    RETURN NULL;
  END IF;
  INSERT INTO public."ApiKey" (id, "sellerId", "profileId", name, prefix, "hashedKey", scopes, "createdAt")
  VALUES (new_id, shop, who, called, shown, hash, may, made);
  RETURN made;
END $$;

-- Ends a key of that shop for good (eno-partner: keys_id.rs). Whether there is such a key; one that has an end keeps its date.
CREATE OR REPLACE FUNCTION public.own_api_key_end(who uuid, session uuid, key text) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE ended timestamp(3);
BEGIN
  SELECT k."revokedAt" INTO ended FROM public."ApiKey" k WHERE k.id = key AND k."sellerId" = public.shop_of_session(who, session) FOR UPDATE;
  IF NOT FOUND THEN
    RETURN false;
  END IF;
  IF ended IS NULL THEN
    UPDATE public."ApiKey" k SET "revokedAt" = date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC') WHERE k.id = key;
    IF NOT FOUND THEN
      RAISE EXCEPTION 'the key is still good' USING ERRCODE = 'no_data_found';
    END IF;
  END IF;
  RETURN true;
END $$;

REVOKE ALL ON FUNCTION public.shop_of_session(uuid, uuid), public.shop_of_writing_key(text), public.webhook_insert(text, text, text, text, text),
  public.own_webhook_add(uuid, uuid, text, text, text, text), public.webhook_add_by_key(text, text, text, text, text),
  public.webhook_end_by_key(text, text), public.own_webhooks(uuid, uuid), public.own_webhook_switch(uuid, uuid, text, boolean),
  public.own_webhook_end(uuid, uuid, text), public.own_api_keys(uuid, uuid),
  public.own_api_key_add(uuid, uuid, text, text, text, text, text), public.own_api_key_end(uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role;
