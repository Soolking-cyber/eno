-- Four people who all agreed to be called by each other, in four conversations. The last one has a name no broadcast accepts.
TRUNCATE public.call_session, public.call_lock, public.call_negotiation, public.call_signal_key, public.call_abandon, public.call_consent,
  public.call_config, public.call_telemetry, public."ForumUserBlock", realtime.messages;
INSERT INTO public."Profile" (id, "unsubscribeToken", "updatedAt")
SELECT ('00000000-0000-4000-8000-00000000000' || n)::uuid, 'calls-' || n, now() FROM generate_series(1, 4) n ON CONFLICT DO NOTHING;
INSERT INTO public.call_consent (conversation_id, granter_id, grantee_id, copy_version)
SELECT convo, a.id, b.id, 'test' FROM public."Profile" a, public."Profile" b, unnest(ARRAY['ab', 'cd', 'mixed', 'bad name!']) convo
WHERE a."unsubscribeToken" LIKE 'calls-%' AND b."unsubscribeToken" LIKE 'calls-%' AND a.id <> b.id;
