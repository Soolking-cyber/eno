-- Everything a call can leave, as one text. A time that a case began with is
-- in seconds after the ringing, any other was set by a route. New keys, ids and the seconds of a length are hidden.
SELECT regexp_replace(regexp_replace(regexp_replace(jsonb_build_object(
  'calls', (SELECT jsonb_agg(to_jsonb(s) || (SELECT jsonb_object_agg(k, CASE WHEN extract(microseconds FROM v - s.ringing_at) % 1000000 = 0
      THEN extract(epoch FROM v - s.ringing_at)::int::text WHEN v IS NOT NULL THEN 'by a route' END) FROM (VALUES
      ('ringing_at', s.ringing_at), ('accepted_at', s.accepted_at), ('ready_at', s.ready_at), ('connected_at', s.connected_at), ('ended_at', s.ended_at),
      ('caller_heartbeat_at', s.caller_heartbeat_at), ('callee_heartbeat_at', s.callee_heartbeat_at)) t (k, v)) ORDER BY s.id) FROM public.call_session s),
  'locks', (SELECT jsonb_agg(jsonb_build_array(profile_id, call_id) ORDER BY profile_id) FROM public.call_lock),
  'negotiations', (SELECT jsonb_agg(to_jsonb(n) - 'updated_at' - 'created_at' ORDER BY call_id, neg_id) FROM public.call_negotiation n),
  'keys', (SELECT jsonb_agg(jsonb_build_array(call_id, sender, idem) ORDER BY call_id, sender, idem) FROM public.call_signal_key),
  'telemetry', (SELECT jsonb_agg(jsonb_build_array(role, seq, payload) ORDER BY role, seq) FROM public.call_telemetry),
  'sent', (SELECT jsonb_agg(jsonb_build_array(topic, event, private, payload) ORDER BY ctid) FROM realtime.messages),
  'lines', (SELECT jsonb_agg(jsonb_build_array(m."conversationId", m."senderProfileId", m.kind, m.body, m."offerStatus", m."metaJson", m."replyToId") ORDER BY m."createdAt", m.id)
    FROM public."Message" m WHERE m."conversationId" LIKE 'own-call-%'),
  'threads', (SELECT jsonb_agg(jsonb_build_array(c.id, c."lastMessageText", c."lastMessageAt" > '2026-02-01', c."buyerUnread", c."sellerUnread", c."buyerDeletedAt",
      c."sellerDeletedAt") ORDER BY c.id) FROM public."Conversation" c WHERE c.id LIKE 'own-call-%' AND c."lastMessageText" <> 'before'),
  'bells', (SELECT jsonb_agg(to_jsonb(n) - 'id' - 'createdAt' ORDER BY n."createdAt", n.id) FROM public."Notification" n
    WHERE n."recipientId"::text LIKE '00000000-0000-4000-8000-0000000000b_')
)::text, 'box-[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}', 'box-*', 'g'), '(· (\d+:)?\d+:\d)\d', '\1_', 'g'), '"(id|createdAt)": "(c[a-z0-9]{24}|20[-0-9T:.]+)"', '"\1": "*"', 'g')
