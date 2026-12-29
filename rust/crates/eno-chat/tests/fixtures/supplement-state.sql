SELECT coalesce(array_agg(k ORDER BY k COLLATE "C"), '{}') k FROM (
  SELECT concat_ws('|', id, status, md5((to_jsonb(r) - 'detail' - 'd0')::text), coalesce(length(d) || ' ' || CASE WHEN length(d) < 700 THEN d ELSE left(d, 40) || md5(d) || right(d, 60) END, '-')) k
    FROM (SELECT x.*, replace(replace(detail, to_char(now() AT TIME ZONE 'utc', 'YYYY-MM-DD HH24:MI'), '<now>'), to_char(now() AT TIME ZONE 'utc' - interval '1 minute', 'YYYY-MM-DD HH24:MI'), '<now>') d0 FROM "Report" x) r,
      LATERAL (SELECT replace(d0, 'ORIGIN_NOW', 'ORIGIN') d) y
  UNION ALL SELECT concat_ws('|', 'limit', name, key, sum(count)) FROM rl_window GROUP BY name, key
  UNION ALL SELECT 'bell' FROM "Notification" UNION ALL SELECT 'said' FROM "DisputeMessage") x
