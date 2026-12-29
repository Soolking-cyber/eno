SELECT json_build_object(
  'said', (SELECT json_agg(json_build_array("conversationId", right("senderProfileId"::text, 1), kind, body, "offerStatus", "metaJson") ORDER BY "createdAt", id) FROM public."Message"),
  'threads', (SELECT json_agg(json_build_array(id, "lastMessageText", "buyerUnread", "sellerUnread", "sellerDeletedAt" IS NULL) ORDER BY id) FROM public."Conversation" WHERE "lastMessageAt" <> '2026-02-03'),
  'bells', (SELECT json_agg(json_build_array(right("recipientId"::text, 1), type, title, body, "actorName", "conversationId", "listingId", url, read, id ~ '^c[0-9a-z]{24}$',
      "createdAt" BETWEEN (now() AT TIME ZONE 'UTC') - interval '5 minutes' AND (now() AT TIME ZONE 'UTC') + interval '1 minute') ORDER BY "createdAt", id) FROM public."Notification"),
  'consents', (SELECT json_agg(json_build_array(conversation_id, right(granter_id::text, 1), right(grantee_id::text, 1), copy_version, granted_at > now() - interval '5 minutes', revoked_at > now() - interval '5 minutes') ORDER BY 1, 2, 3) FROM public.call_consent),
  'calls', (SELECT json_agg(json_build_array(id, state, end_reason, caller_relay_user, callee_relay_user) ORDER BY id) FROM public.call_session),
  'sent', (SELECT json_agg(json_build_array(topic, event, payload - 'idempotencyKey') ORDER BY topic, payload ->> 'kind') FROM realtime.messages WHERE topic LIKE 'call:%' OR topic LIKE 'ring:%'),
  'counted', (SELECT json_agg(json_build_array(name, key, count) ORDER BY name, key) FROM public.rl_window)
)::text
