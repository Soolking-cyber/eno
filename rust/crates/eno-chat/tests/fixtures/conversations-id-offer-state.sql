SELECT concat_ws(E'\n',
  (SELECT string_agg(concat_ws('|', CASE WHEN id LIKE 'c%' THEN 'new' ELSE id END, kind, coalesce("offerStatus", '-'), right("senderProfileId"::text, 1), "conversationId", coalesce("offerAmount"::text, '-'), coalesce("replyToId", "metaJson", '-'), body), E'\n' ORDER BY "createdAt", id COLLATE "C") FROM "Message"),
  (SELECT string_agg(concat_ws('|', id, "buyerUnread", "sellerUnread", "lastMessageText", "lastMessageAt" > '2025-04-01', status), E'\n' ORDER BY id) FROM (SELECT c.*, l.status FROM "Conversation" c LEFT JOIN "Listing" l ON l.id = c."listingId") c),
  (SELECT string_agg(concat_ws('|', 'bell', right("recipientId"::text, 1), type, title, body, coalesce("actorName", '-'), "conversationId", coalesce("listingId", '-'), coalesce(url, '-'), read), E'\n' ORDER BY "createdAt") FROM "Notification"),
  (SELECT string_agg(k, E'\n') FROM (SELECT concat_ws('|', name, key, sum(count)) k FROM rl_window GROUP BY name, key ORDER BY key COLLATE "C") w))
