SELECT concat_ws(E'\n',
  (SELECT string_agg(concat_ws('|', replace(key, to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD'), 'DAY'), value::text, round(extract(epoch FROM expires_at - now())/3600)), E'\n' ORDER BY key COLLATE "C") FROM kv_store WHERE expires_at > now()),
  (SELECT 'saved ' || count(*) FROM "Translation"),
  (SELECT string_agg(k, E'\n') FROM (SELECT concat_ws('|', name, key, sum(count)) k FROM rl_window GROUP BY name, key ORDER BY key COLLATE "C") w))
