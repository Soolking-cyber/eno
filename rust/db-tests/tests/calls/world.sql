-- The people, threads and switch of the cases in cases.jsonl. Loaded before every case, over whatever the last one left.
TRUNCATE public.call_session, public.call_lock, public.call_negotiation, public.call_signal_key, public.call_abandon, public.call_consent,
  public.call_config, public.call_telemetry, public.rl_window;
DELETE FROM public."Report" WHERE "reporterProfileId"::text LIKE '00000000-0000-4000-8000-0000000000b_';
DELETE FROM public."EnforcementAction" WHERE "profileId"::text LIKE '00000000-0000-4000-8000-0000000000b_';
DELETE FROM public.identity_verifications WHERE "profileId"::text LIKE '00000000-0000-4000-8000-0000000000b_';
DELETE FROM public."ForumUserBlock" WHERE "blockerProfileId"::text LIKE '00000000-0000-4000-8000-0000000000b_';
DELETE FROM public."Notification" WHERE "recipientId"::text LIKE '00000000-0000-4000-8000-0000000000b_';
DELETE FROM public."Conversation" WHERE id LIKE 'own-call-%';
DELETE FROM public."Listing" WHERE id LIKE 'own-call-%';
DELETE FROM public."Seller" WHERE id LIKE 'own-call-%' OR name = 'own-call desk';
DELETE FROM public."Profile" WHERE id::text LIKE '00000000-0000-4000-8000-0000000000b_';
INSERT INTO public."Category" (id, name, "nameVi", slug, icon, color)
SELECT 'l1-electronics', 'electronics', 'electronics', 'electronics', 'i', 'c' WHERE NOT EXISTS (SELECT 1 FROM public."Category" WHERE slug = 'electronics');
INSERT INTO public."Profile" (id, email, "displayName", "avatarUrl", "createdAt", "updatedAt") VALUES
  ('00000000-0000-4000-8000-0000000000b1', 'b1@own.example.test', 'Alpha "Ạ" 😀', 'https://x/a.webp', '2025-03-01 10:00:00.123', now()),
  ('00000000-0000-4000-8000-0000000000b2', 'b2@own.example.test', 'Beta', NULL, '2025-04-01', now()),
  ('00000000-0000-4000-8000-0000000000b3', 'b3@own.example.test', NULL, NULL, '2025-05-01', now()),
  ('00000000-0000-4000-8000-0000000000b5', 'b5@own.example.test', '', NULL, '2025-05-02', now()),
  ('00000000-0000-4000-8000-0000000000b7', 'b7@own.example.test', 'Desk', NULL, '2025-05-03', now()),
  ('00000000-0000-4000-8000-0000000000b8', 'ai-review@eno.vn', 'Seat', NULL, '2025-05-04', now());
INSERT INTO public.identity_verifications (id, "profileId", tier, method, status, "decidedAt", "subjectHash", "fullName")
SELECT 'own-call-' || n, ('00000000-0000-4000-8000-0000000000b' || n)::uuid, 'enhanced', 'document', 'verified', now(), md5('own-call-' || n), 'never shown'
  FROM unnest(ARRAY[1, 2, 8]) n;
INSERT INTO public."Seller" (id, name, "ownerId") VALUES
  ('own-call-s2', 'Beta shop', '00000000-0000-4000-8000-0000000000b2'), ('own-call-s7', 'Desk shop', '00000000-0000-4000-8000-0000000000b7');
INSERT INTO public."Seller" (id, name) SELECT 'eno-jobs-desk', 'own-call desk' ON CONFLICT DO NOTHING;
INSERT INTO public."Listing" (id, title, description, price, "priceUnit", currency, condition, location, city, images, "categoryId", "subcategorySlug",
  "listingType", "sellerId", verified, status, "updatedAt")
SELECT 'own-call-' || l.id, l.title, 'x', 5, 'VND', '₫', 'used', 'x', 'Hồ Chí Minh', '[]', (SELECT id FROM public."Category" WHERE slug = 'electronics'),
       'phones-tablets', l.kind, l.shop, true, l.status, now()
  FROM (VALUES ('l1', 'Xe máy "cũ" 🚲', 'sell', 'own-call-s2', 'active'), ('l2', 'Teacher', 'teacher', 'own-call-s2', 'hidden'),
               ('l7', 'Desk thing', 'sell', 'own-call-s7', 'active')) l (id, title, kind, shop, status);
INSERT INTO public."Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageAt", "lastMessageText") VALUES
  ('own-call-t1', 'own-call-l1', '00000000-0000-4000-8000-0000000000b1', 'own-call-s2', '00000000-0000-4000-8000-0000000000b2', '2026-01-01', 'before'),
  ('own-call-t2', 'own-call-l2', '00000000-0000-4000-8000-0000000000b1', 'own-call-s2', '00000000-0000-4000-8000-0000000000b2', '2026-01-01', 'before'),
  ('own-call-t3', 'own-call-l1', '00000000-0000-4000-8000-0000000000b3', 'own-call-s2', '00000000-0000-4000-8000-0000000000b2', '2026-01-01', 'before'),
  ('own-call-t4', 'own-call-l7', '00000000-0000-4000-8000-0000000000b1', 'own-call-s7', '00000000-0000-4000-8000-0000000000b7', '2026-01-01', 'before'),
  ('own-call-t5', NULL, '00000000-0000-4000-8000-0000000000b1', 'own-call-s2', '00000000-0000-4000-8000-0000000000b2', '2026-01-01', 'before'),
  ('own-call-t6', NULL, '00000000-0000-4000-8000-0000000000b1', 'eno-jobs-desk', '00000000-0000-4000-8000-0000000000b5', '2026-01-01', 'before'),
  ('own-call-t8', 'own-call-l1', '00000000-0000-4000-8000-0000000000b8', 'own-call-s2', '00000000-0000-4000-8000-0000000000b2', '2026-01-01', 'before');
INSERT INTO public.call_config (id, mode, cohort, video, relay) VALUES (1, 'all', '{}', true, 'cloudflare');
-- Last, because taking the rows of the case before away tells the phones too.
TRUNCATE realtime.messages;
-- One call, with what differs from: it began to ring just now, by the first person to the second, sound alone.
CREATE OR REPLACE FUNCTION pg_temp.a_call(o jsonb) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
  now_is text := coalesce(o->>'state', 'ringing');
  up boolean := now_is NOT IN ('ringing', 'ended');
  acc numeric := CASE WHEN o ? 'acc' THEN (o->>'acc')::numeric WHEN up THEN 60 END;
  conn numeric := CASE WHEN o ? 'conn' THEN (o->>'conn')::numeric WHEN now_is = 'connected' THEN 40 END;
  a_second interval := '1 second';
BEGIN
  INSERT INTO public.call_session (id, conversation_id, caller_id, callee_id, caller_hash, callee_hash, media, state, end_reason, protocol_version, edition,
    relay_provider, caller_tab, callee_tab, caller_commit, caller_caps, callee_caps, caller_relay_user, callee_relay_user, ringing_at, accepted_at,
    connected_at, ended_at, caller_heartbeat_at, callee_heartbeat_at)
  VALUES (coalesce(o->>'id', 'c1111111-1111-4111-8111-11111111111a')::uuid, coalesce(o->>'conv', 'own-call-t1'),
    CASE WHEN o ? 'caller' THEN (o->>'caller')::uuid ELSE '00000000-0000-4000-8000-0000000000b1' END,
    CASE WHEN o ? 'callee' THEN (o->>'callee')::uuid ELSE '00000000-0000-4000-8000-0000000000b2' END,
    repeat('0', 64), repeat('1', 64), coalesce(o->>'media', 'audio'), now_is, o->>'reason', coalesce((o->>'v')::int, 2), 'marketplace',
    coalesce(o->>'relay', 'cloudflare'), 'tab-a', CASE WHEN acc IS NOT NULL THEN 'tab-b' END, repeat('0', 64),
    CASE WHEN now_is <> 'ended' THEN '{"v":1,"n":1.50}'::jsonb END, CASE WHEN up THEN '{"w":"é"}'::jsonb END,
    CASE WHEN now_is <> 'ended' THEN 'r/a' END, CASE WHEN up THEN 'rb' END,
    now() - coalesce((o->>'ring')::numeric, CASE WHEN up THEN 80 ELSE 0 END)::float8 * a_second, now() - acc::float8 * a_second,
    now() - conn::float8 * a_second, now() - (o->>'ended')::float8 * a_second, now() - coalesce((o->'hb'->>0)::float8, 0) * a_second,
    CASE WHEN up THEN now() - coalesce((o->'hb'->>1)::float8, 0) * a_second END);
END $$;
