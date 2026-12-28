SELECT concat_ws(E'\n',
  (SELECT string_agg(concat_ws('|', "messageId", right("profileId"::text, 2), emoji, CASE WHEN id LIKE 'c%' THEN 'new' ELSE id END, "createdAt" BETWEEN (now() AT TIME ZONE 'UTC') - interval '1 minute' AND (now() AT TIME ZONE 'UTC') + interval '1 minute'), E'\n' ORDER BY "messageId", "profileId", emoji COLLATE "C") FROM "MessageReaction"),
  (SELECT string_agg(concat_ws('|', id, "deletedAt"), E'\n' ORDER BY id) FROM "Message"),
  (SELECT string_agg(k, E'\n') FROM (SELECT concat_ws('|', name, key, sum(count)) k FROM rl_window GROUP BY name, key ORDER BY key COLLATE "C") w))
